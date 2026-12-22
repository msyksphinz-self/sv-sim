//! 双方向のスイッチ (`tran`/`rtran`/`tranif0/1`/`rtranif0/1`。IEEE 1800-2023 §28.8、§28.13、§28.14、
//! M2 plan.md §4.9.4、M2-T14b)。
//!
//! 端子は elab のドライバ表の `DriverKind::Switch` (ネットの 1 ビット。V-120)。コラプス・静的な別名 (§4.5) は組
//! (`NetClass`) に反映済みなので、階層をまたぐ網も [`crate::nets::build`] の単位をたどるだけで作れる。
//!
//! - **節点** = 単位のビット、**辺** = スイッチ。網 ([`Component`]) は、節点どうしのスイッチでつながる単位の集まりで、
//!   入った単位の全ビットを節点にする。
//! - **電源の境界**: 値が `Su0`/`Su1` に確定する電源の単位 (`rails`) は節点にせず [`SwitchTerm::Rail`] にし、
//!   それをまたいで網をつながない (電源を共有するだけの回路が 1 つの網にならないように)。確定しない電源 (反対の側の
//!   supply のドライバがある、`force` の対象) はふつうの節点にする。
//! - **表に入れないスイッチ** (何も変えないもの): 両端が電源の境界、片方の端子が範囲外の選択 (§11.5.1。つながる先が無い)。
//! - **制御** (`tranif` 系だけ): ゲートの入力と同じ規則 ([`crate::gates::pin_table`]) で、解決した後の信号のビットか、
//!   定数・式の隠れたネットを読む。
//! - 遅延のある `tranif` (§28.8 の turn-on/turn-off) は sema が `UN0221` で止める (M2 の制限、§4.11)。
//!
//! 費用は O((スイッチ + ビット) log N)。番号はインスタンス・ゲート・単位の番号の順だけで決まる。

use svsim_common::{Idx, IndexVec};
use svsim_elab::{DriverKind, ElabDesign, NetDecl};
use svsim_logic::strength::Strength;
use svsim_mir::net::{overlapping_segs, sens_pos};
use svsim_mir::{
    BitSensTable, CompId, CompNode, Component, InstId, NetTable, ResKind, SignalId, SignalInfo,
    StoreKind, SwitchCtl, SwitchInfo, SwitchKind, SwitchTerm, UnitId,
};
use svsim_sema::hir::GateType;

use crate::nets::Built;

/// 双方向のスイッチの種類。それ以外のゲートは `None`。
pub fn switch_kind(k: GateType) -> Option<SwitchKind> {
    use GateType as T;
    let tranif = |ctl_high, resistive| SwitchKind::Tranif {
        ctl_high,
        resistive,
    };
    Some(match k {
        T::Tran => SwitchKind::Tran { resistive: false },
        T::Rtran => SwitchKind::Tran { resistive: true },
        T::Tranif0 => tranif(false, false),
        T::Tranif1 => tranif(true, false),
        T::Rtranif0 => tranif(false, true),
        T::Rtranif1 => tranif(true, true),
        _ => return None,
    })
}

/// 単位ごとの、スイッチの端子として電源の境界 ([`SwitchTerm::Rail`]) にできるか。条件は検証器
/// (`verify_net.rs` の `rail_ok`) と同じ: 電源の種別で、反対の側を supply の強さで駆動しうる枠が無く (あれば `SuX`
/// になりうる)、どのメンバも上書きの対象でない。
fn rails(t: &NetTable, signals: &IndexVec<SignalId, SignalInfo>) -> Vec<bool> {
    let mut out = vec![false; t.units.len()];
    for (id, u) in t.units.iter_enumerated() {
        let supply1 = match u.kind {
            ResKind::Supply0 => false,
            ResKind::Supply1 => true,
            _ => continue,
        };
        let opposed = t.unit_taps(id).iter().any(|x| {
            let s = t.slots[x.slot].strength;
            (if supply1 { s.s0 } else { s.s1 }) == Strength::Supply
        });
        let forced = || {
            let ms = t.unit_members(id);
            ms.iter()
                .any(|m| signals[m.sig].store == StoreKind::Overridable)
        };
        out[id.index()] = !opposed && !forced();
    }
    out
}

/// 素集合の代表 (経路の半分化)。根は組の最小の番号。
fn find(parent: &mut [u32], mut x: u32) -> u32 {
    while parent[x as usize] != x {
        parent[x as usize] = parent[parent[x as usize] as usize];
        x = parent[x as usize];
    }
    x
}

/// スイッチの端子 1 個: ((インスタンス, ゲート, 端子), 単位, 単位のビット)。
type Term = ((InstId, u32, u32), UnitId, u32);

/// 全端子を (インスタンス, ゲート, 端子) の順に並べる。範囲外の端子は elab が落としてある。
fn terminals(
    elab: &ElabDesign,
    t: &NetTable,
    signals: &IndexVec<SignalId, SignalInfo>,
    sig_of: impl Fn(NetDecl) -> SignalId,
) -> Vec<Term> {
    let mut v: Vec<Term> = Vec::new();
    for d in &elab.drivers.drivers {
        let DriverKind::Switch { gate, term } = d.kind else {
            continue;
        };
        let bit = d.bits.map_or(0, |b| b.0);
        let net = signals[sig_of((d.inst, d.decl))].net.as_ref();
        let segs = net.map_or(&[][..], |n| {
            overlapping_segs(t.segs_of(&n.segs), d.elem, bit, bit + 1)
        });
        let g = segs
            .first()
            .expect("the net bit of a switch terminal is in a resolution unit");
        let at = g.unit_bit_lo + (bit - g.sig_bit_lo);
        v.push(((d.writer, gate, term), g.unit, at));
    }
    v.sort_unstable();
    v
}

/// 網の表 (`comps`/`comp_nodes`/`switches`/`comp_sens` と [`svsim_mir::NetUnit::comp`]) を作る。
///
/// `sig_of` は宣言の実体の信号、`input` は (インスタンス, ゲート, 端子) の制御の (信号, 要素, ビット)。`signals` の
/// 上書きの対象の印が付いた後に呼ぶ。
pub fn build(
    elab: &ElabDesign,
    b: &mut Built,
    signals: &IndexVec<SignalId, SignalInfo>,
    sig_of: impl Fn(NetDecl) -> SignalId,
    input: impl Fn(InstId, u32, u32) -> (SignalId, Option<u64>, u32),
) {
    let t = &mut b.table;
    let terms = terminals(elab, t, signals, sig_of);
    if terms.is_empty() {
        return;
    }
    let rail = rails(t, signals);
    // 単位の素集合。網の単位の全ビットが節点になるので、ビットでなく単位でつなぐ。
    let mut parent: Vec<u32> = (0..t.units.len() as u32).collect();
    let mut in_comp = vec![false; t.units.len()];
    // 表に入れるスイッチ: (端子 a, 端子 b)。
    let mut kept: Vec<[Term; 2]> = Vec::new();
    for pair in terms.chunk_by(|x, y| (x.0.0, x.0.1) == (y.0.0, y.0.1)) {
        let &[x, y] = pair else {
            continue; // 片方の端子が範囲外 (モジュールの doc)
        };
        let nodes = [x, y].map(|e| (!rail[e.1.index()]).then_some(e.1.as_u32()));
        if nodes == [None, None] {
            continue; // 両端が電源 (W-14)
        }
        for u in nodes.into_iter().flatten() {
            in_comp[u as usize] = true;
        }
        if let [Some(p), Some(q)] = nodes {
            let (p, q) = (find(&mut parent, p), find(&mut parent, q));
            parent[p.max(q) as usize] = p.min(q);
        }
        kept.push([x, y]);
    }

    // 網の番号は最小の単位の順。節点は網ごとに (単位, ビット) の順。
    let mut comp_of_root: Vec<Option<CompId>> = vec![None; t.units.len()];
    let mut n_comps = 0;
    let mut units: Vec<(CompId, UnitId)> = Vec::new();
    for u in (0..t.units.len() as u32).filter(|&u| in_comp[u as usize]) {
        let root = find(&mut parent, u) as usize;
        let c = *comp_of_root[root].get_or_insert_with(|| {
            n_comps += 1;
            CompId::new(n_comps - 1)
        });
        units.push((c, UnitId::new(u as usize)));
        t.units[UnitId::new(u as usize)].comp = Some(c);
    }
    units.sort_unstable();
    // 単位のビット 0 の節点の番号 (網の先頭からの相対)。
    let mut base = vec![0u32; t.units.len()];
    for us in units.chunk_by(|x, y| x.0 == y.0) {
        let start = t.comp_nodes.len() as u32;
        for &(_, unit) in us {
            base[unit.index()] = t.comp_nodes.len() as u32 - start;
            let bits = 0..t.units[unit].width;
            t.comp_nodes.extend(bits.map(|bit| CompNode { unit, bit }));
        }
        t.comps.push(Component {
            nodes: start..t.comp_nodes.len() as u32,
            switches: 0..0,
        });
    }

    let mut switches: Vec<(CompId, SwitchInfo)> = Vec::with_capacity(kept.len());
    let mut sens: Vec<(SignalId, u64, CompId)> = Vec::new();
    for [x, y] in kept {
        let (inst, gate, _) = x.0;
        let g = &elab.hir.modules[elab.spec_of(inst).module].gates[gate as usize];
        let kind = switch_kind(g.kind).expect("a switch terminal belongs to a switch");
        let [ca, cb] = [x, y].map(|e| t.units[e.1].comp);
        let comp = ca.or(cb).expect("one terminal is a node");
        let ctl = matches!(kind, SwitchKind::Tranif { .. }).then(|| {
            let (sig, elem, bit) = input(inst, gate, 2);
            sens.push((sig, sens_pos(elem, bit), comp));
            SwitchCtl { sig, elem, bit }
        });
        let [a, b] = [x, y].map(|(_, unit, bit)| match rail[unit.index()] {
            true => SwitchTerm::Rail { unit, bit },
            false => SwitchTerm::Node(base[unit.index()] + bit),
        });
        let info = SwitchInfo {
            kind,
            a,
            b,
            ctl,
            inst,
            span: g.span,
        };
        switches.push((comp, info));
    }
    // 網の中ではインスタンス・ゲートの順のまま (安定な整列)。
    switches.sort_by_key(|s| s.0);
    for ss in switches.chunk_by(|x, y| x.0 == y.0) {
        let start = t.switches.len() as u32;
        t.switches.extend(ss.iter().map(|s| s.1));
        t.comps[ss[0].0].switches = start..t.switches.len() as u32;
    }
    t.comp_sens = BitSensTable::from_entries(signals.len(), sens);
}
