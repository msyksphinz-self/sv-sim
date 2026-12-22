//! ゲートの表 (IEEE 1800-2023 §28.3〜§28.7、§28.9、M2 plan.md §4.10、M2-T14b)。
//!
//! ゲートは MIR の本体を作らず、インスタンスごとの表 ([`GateInfo`]・[`GatePin`]) にする。
//!
//! - **出力**: 端子は 1 ビット (§28.3。V-120) で、elab のドライバ表の 1 項目が対応する。ネットが解決単位なら
//!   1 ビットの枠 ([`GateOut::Slot`])、そうでなければネットに直接書く ([`GateOut::Direct`])。z/L/H を出しうる
//!   種類は、elab のドライバが 1 個でも必ず単位にする ([`crate::nets::judge`])。範囲外のビットの端子は何も駆動しない
//!   ので落とし (§11.5.1)、出力が 1 つも残らないゲートは作らない。
//! - **入力** ([`PinSrc`]): 信号のビット (定数の選択、広い式の最下位ビット) は直接読む。定数は値ごとに 1 つの
//!   隠れたネット、それ以外の式は端子ごとの隠れたネット ([`SignalKind::Hidden`]) と、それに書く連続代入
//!   ([`crate::design::ProcSource::GateInput`]、局所番号の規則 (6)) にする。
//! - `pullup`/`pulldown` は定数のドライバ (`nets.rs`)、`tran` 系は `switches.rs` (制御の端子は、ここの入力と同じ
//!   [`pin_table`] に載せる)。
//!
//! [`SignalKind::Hidden`]: svsim_mir::SignalKind::Hidden

use std::collections::HashMap;

use svsim_common::Idx;
use svsim_elab::{DriverKind, ElabDesign, HierTarget, SiteKey, Specialization};
use svsim_logic::Logic;
use svsim_logic::strength::GateFn;
use svsim_mir::{
    CsrTable, DelaySpec, GateId, GateInfo, GateKind, GateOut, GatePin, InstId, SignalId, VType,
};
use svsim_sema::hir::{GateDef, GateType, TerminalRole};
use svsim_sema::typeck::{ConvKind, SelectKind, TExprId, TExprKind};
use svsim_sema::types::DeclType;

use crate::layout::array_layout_of;
use crate::nets::{Built, static_ticks};
use crate::slots::ReadLeaf;
use crate::switches::switch_kind;

/// 表に載せる種類。`pullup`/`pulldown` と双方向のスイッチは `None`。
pub fn gate_kind(k: GateType) -> Option<GateKind> {
    use GateType as T;
    let bufif = |inv, ctl_high| GateKind::Bufif { inv, ctl_high };
    let mos = |ctl_high, resistive| GateKind::Mos {
        ctl_high,
        resistive,
    };
    Some(match k {
        T::And => GateKind::Nary(GateFn::And),
        T::Nand => GateKind::Nary(GateFn::Nand),
        T::Or => GateKind::Nary(GateFn::Or),
        T::Nor => GateKind::Nary(GateFn::Nor),
        T::Xor => GateKind::Nary(GateFn::Xor),
        T::Xnor => GateKind::Nary(GateFn::Xnor),
        T::Buf => GateKind::Buf { inv: false },
        T::Not => GateKind::Buf { inv: true },
        T::Bufif0 => bufif(false, false),
        T::Bufif1 => bufif(false, true),
        T::Notif0 => bufif(true, false),
        T::Notif1 => bufif(true, true),
        T::Nmos => mos(true, false),
        T::Pmos => mos(false, false),
        T::Rnmos => mos(true, true),
        T::Rpmos => mos(false, true),
        T::Cmos => GateKind::Cmos { resistive: false },
        T::Rcmos => GateKind::Cmos { resistive: true },
        T::Pullup
        | T::Pulldown
        | T::Tran
        | T::Rtran
        | T::Tranif0
        | T::Tranif1
        | T::Rtranif0
        | T::Rtranif1 => return None,
    })
}

/// 入力の端子のつなぎ方 (特殊化で共通)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PinSrc {
    /// 信号 (配列なら要素) のビットを直接読む。
    Bit {
        /// 信号。
        leaf: ReadLeaf,
        /// 配列の要素の通し番号。
        elem: Option<u64>,
        /// ビット。
        bit: u32,
    },
    /// 定数の最下位ビット。
    Const(Logic),
    /// 隠れたネットを通す式。
    Expr,
}

/// 端子が入力 (制御を含む) か。
pub fn is_input(g: &GateDef, i: usize) -> bool {
    matches!(
        g.terminal_role(i),
        TerminalRole::Input | TerminalRole::Control
    )
}

/// 特殊化 `sp` の、階層名の解決先の宣言の型 (解決先の特殊化はインスタンスによらない)。
fn hier_type<'a>(
    elab: &'a ElabDesign,
    sp: &Specialization,
    e: svsim_sema::hir::ExprId,
) -> Option<&'a DeclType> {
    let k = *sp.site_index.get(&SiteKey::Expr(e))? as usize;
    match elab.insts[*sp.insts.first()?].hier_refs.get(k)? {
        HierTarget::Signal { inst, decl } => Some(elab.spec_of(*inst).typed.decl_type(*decl)),
        _ => None,
    }
}

/// 入力の端子の式 `root` の最下位ビットの読み方。範囲外の選択なども [`PinSrc::Expr`] に任せる (普通の式の規則で
/// 評価する)。
pub fn pin_src(elab: &ElabDesign, sp: &Specialization, root: TExprId) -> PinSrc {
    let t = &sp.typed;
    let mut e = root;
    // 最下位ビットを変えない演算を外す。
    loop {
        match &t.texprs[e].kind {
            TExprKind::Conv {
                kind: ConvKind::Extend { .. } | ConvKind::Truncate | ConvKind::ToFourState,
                arg,
            } => {
                e = *arg;
            }
            TExprKind::MinTypMax { chosen } => e = *chosen,
            TExprKind::Concat(v) => match v.last() {
                Some(l) => e = *l,
                None => return PinSrc::Expr,
            },
            TExprKind::Const(c) => {
                return match t.consts[*c].as_logic() {
                    Some((v, _)) => PinSrc::Const(v.bit(0)),
                    None => PinSrc::Expr,
                };
            }
            _ => break,
        }
    }
    let mut bit = 0i64;
    if let TExprKind::Select {
        base,
        sel: SelectKind::BitsConst { lo, .. },
    } = t.texprs[e].kind
    {
        bit = lo;
        e = base;
    }
    let mut idx = Vec::new();
    while let TExprKind::Select {
        base,
        sel: SelectKind::Elem { index },
    } = t.texprs[e].kind
    {
        let TExprKind::Const(c) = t.texprs[index].kind else {
            return PinSrc::Expr;
        };
        let Some(i) = t.consts[c].to_i64() else {
            return PinSrc::Expr;
        };
        idx.push(i);
        e = base;
    }
    idx.reverse();
    let (leaf, ty) = match t.texprs[e].kind {
        TExprKind::Signal(d) => (ReadLeaf::Decl(d), t.decl_type(d)),
        TExprKind::Hier(h) => match hier_type(elab, sp, h) {
            Some(ty) => (ReadLeaf::Hier(h), ty),
            None => return PinSrc::Expr,
        },
        _ => return PinSrc::Expr,
    };
    let VType::Int { width, .. } = ty.vtype else {
        return PinSrc::Expr;
    };
    if !(0..i64::from(width)).contains(&bit) {
        return PinSrc::Expr;
    }
    let elem = match array_layout_of(ty) {
        Ok(None) if idx.is_empty() => None,
        Ok(Some(a)) => match a.linear_index(&idx) {
            Some(x) => Some(x),
            None => return PinSrc::Expr,
        },
        _ => return PinSrc::Expr,
    };
    PinSrc::Bit {
        leaf,
        elem,
        bit: bit as u32,
    }
}

/// 全インスタンスのゲートを `b` の表に足す。
///
/// - `sig_of`: ドライバの対象の宣言の実体の信号。
/// - `input`: (インスタンス, ゲート, 端子) の入力の (信号, 要素, ビット)。
pub fn build(
    elab: &ElabDesign,
    b: &mut Built,
    sig_of: impl Fn(svsim_elab::NetDecl) -> SignalId,
    input: impl Fn(InstId, u32, u32) -> (SignalId, Option<u64>, u32),
) {
    // 出力の端子 → ドライバ (引き当て専用)。
    let mut outs: HashMap<(InstId, u32, u32), u32> = HashMap::new();
    for (k, d) in elab.drivers.drivers.iter().enumerate() {
        if let DriverKind::Gate { gate, term } = d.kind {
            outs.insert((d.writer, gate, term), k as u32);
        }
    }
    if outs.is_empty() {
        return;
    }
    for (iid, inst) in elab.insts.iter_enumerated() {
        let sp = &elab.specs[inst.spec];
        let m = &elab.hir.modules[sp.module];
        let delays = &elab.drivers.delays[inst.spec].gates;
        for (gi, g) in m.gates.iter().enumerate() {
            let gi = gi as u32;
            let Some(kind) = gate_kind(g.kind) else {
                continue;
            };
            let start = b.table.gate_pins.len() as u32;
            let mut strength = None;
            for term in 0..g.terminals.len() as u32 {
                let Some(&k) = outs.get(&(iid, gi, term)) else {
                    continue; // 入力か、範囲外で何も駆動しない出力
                };
                let d = &elab.drivers.drivers[k as usize];
                strength = Some(d.strength);
                b.table.gate_pins.push(GatePin {
                    sig: sig_of((d.inst, d.decl)),
                    elem: d.elem,
                    bit: d.bits.map_or(0, |x| x.0),
                    out: Some(match b.slot_of.get(&k) {
                        Some(&s) => GateOut::Slot(s),
                        None => GateOut::Direct,
                    }),
                    reads_strength: false,
                });
            }
            let Some(strength) = strength else {
                continue; // 出力が無い
            };
            let ins = (0..g.terminals.len()).filter(|&i| is_input(g, i));
            for (n, term) in ins.enumerate() {
                let (sig, elem, bit) = input(iid, gi, term as u32);
                b.table.gate_pins.push(GatePin {
                    sig,
                    elem,
                    bit,
                    out: None,
                    reads_strength: kind.strength_input() == Some(n),
                });
            }
            let delay = delays
                .binary_search_by_key(&gi, |x| x.0)
                .ok()
                .map(|k| {
                    let v: Vec<u64> = delays[k]
                        .1
                        .values
                        .iter()
                        .map(|v| static_ticks(v, sp.timescale, elab.time_precision))
                        .collect();
                    let rise = v.first().copied().unwrap_or(0);
                    DelaySpec {
                        rise,
                        fall: v.get(1).copied().unwrap_or(rise),
                        turnoff: v.get(2).copied(),
                    }
                })
                .filter(|d| !d.is_zero());
            b.table.gates.push(GateInfo {
                kind,
                pins: start..b.table.gate_pins.len() as u32,
                strength,
                delay,
                inst: iid,
                span: g.span,
            });
        }
    }
}

/// 入力の信号 → ゲートの表を作る (`n_sigs` は全信号の数)。
pub fn build_sens(b: &mut Built, n_sigs: usize) {
    if b.table.gates.is_empty() {
        return;
    }
    let mut all: Vec<(SignalId, GateId)> = Vec::new();
    let mut strong: Vec<(SignalId, GateId)> = Vec::new();
    for (gid, g) in b.table.gates.iter_enumerated() {
        for p in &b.table.gate_pins[g.pins.start as usize..g.pins.end as usize] {
            if p.out.is_none() {
                all.push((p.sig, gid));
                if p.reads_strength {
                    strong.push((p.sig, gid));
                }
            }
        }
    }
    b.table.gate_sens = csr(all, n_sigs);
    b.table.gate_strength_sens = csr(strong, n_sigs);
}

/// (信号, 値) の組から CSR の表を作る (`n` は全信号の数)。
pub(crate) fn csr<V: Copy + Ord + Idx>(
    mut v: Vec<(SignalId, V)>,
    n: usize,
) -> CsrTable<SignalId, V> {
    v.sort_unstable();
    v.dedup();
    let mut starts = Vec::with_capacity(n + 1);
    starts.push(0);
    let mut at = 0;
    for s in 0..n {
        at += v[at..].partition_point(|x| x.0.index() <= s);
        starts.push(at as u32);
    }
    CsrTable::from_raw(starts, v.into_iter().map(|x| x.1).collect())
}

/// 入力の端子 (双方向のスイッチの制御を含む) のつなぎ方の表: `[gate][terminal]` (それ以外の端子は `None`)。
pub type PinTable = Vec<Vec<Option<PinSrc>>>;

/// 特殊化の全ゲートの入力の端子を調べる。
pub fn pin_table(elab: &ElabDesign, sp: &Specialization) -> PinTable {
    let m = &elab.hir.modules[sp.module];
    m.gates
        .iter()
        .map(|g| {
            let table = gate_kind(g.kind).is_some() || switch_kind(g.kind).is_some();
            (0..g.terminals.len())
                .map(|i| {
                    (table && is_input(g, i)).then(|| match sp.typed.root(g.terminals[i]) {
                        Some(r) => pin_src(elab, sp, r),
                        None => PinSrc::Expr,
                    })
                })
                .collect()
        })
        .collect()
}
