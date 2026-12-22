//! 参照モデルの網 (`svsim_logic_ref::switch_net`、plan M2 §3.8) を MIR に組み、runtime で解く。
//!
//! 節点 `i` は信号 `i` (1 ビット)、スイッチ `j` の制御は信号 `n + j`。電荷は次の手順で与える: 上書きしない全節点を
//! `force` し (trireg は電荷の値、ほかは z)、枠と制御を書いてから、一度に `release` する。`release` は網をその場で
//! 解き、trireg は上書きの最後の値を電荷にする (§4.9.6) ので、与えた電荷での 1 回の `solve` の値がすぐに読める。

use super::*;
use svsim_logic_ref::strength::{RefSVal, RefWired};
use svsim_logic_ref::value::RefLogic;
use svsim_logic_ref::{RefNetNode, RefSwitch, RefSwitchKind};

/// 組んだ網。`prog` の最後の文は `release` (その直後に値を読む)。
pub struct Built {
    pub nets: Nets,
    pub prog: Vec<Step>,
    /// `forced` の節点の上書きの位置。
    pub forced: Option<usize>,
    /// 書くと網をもう一度解かせる変数 (値には効かない)。
    pub tick: usize,
}

pub fn kind_of(k: RefSwitchKind) -> SwitchKind {
    let resistive = k.is_resistive();
    match k {
        RefSwitchKind::Tran | RefSwitchKind::Rtran => SwitchKind::Tran { resistive },
        RefSwitchKind::Tranif0 | RefSwitchKind::Rtranif0 => SwitchKind::Tranif {
            ctl_high: false,
            resistive,
        },
        RefSwitchKind::Tranif1 | RefSwitchKind::Rtranif1 => SwitchKind::Tranif {
            ctl_high: true,
            resistive,
        },
    }
}

pub fn logic_char(l: RefLogic) -> char {
    match l {
        RefLogic::Zero => '0',
        RefLogic::One => '1',
        RefLogic::X => 'x',
        RefLogic::Z => 'z',
    }
}

/// 参照の強さ (符号付きの位置の絶対値)。
fn strength(l: i8) -> Strength {
    Strength::from_u8(l.unsigned_abs()).unwrap()
}

/// 点 `pos` の値 (`point`) か、`pos` から HiZ までの範囲 (`!point`) を出すドライバの強度と値。
fn half(pos: i8, point: bool) -> (DriveStrength, char) {
    let (s, z) = (strength(pos), Strength::HighZ);
    match (pos > 0, point) {
        (false, true) => (ds(s, z), '0'),
        (true, true) => (ds(z, s), '1'),
        (false, false) => (ds(s, z), 'x'),
        (true, false) => (ds(z, s), 'x'),
    }
}

/// 電荷強度の点 (駆動強度では書けない) の元になる trireg の信号の番号 (`base` から 6 個)。
fn lib_index(base: usize, pos: i8) -> usize {
    let c = match strength(pos) {
        Strength::Small => 0,
        Strength::Medium => 1,
        Strength::Large => 2,
        s => panic!("{s:?}"),
    };
    base + 2 * c + usize::from(pos > 0)
}

/// 値が `Su0`/`Su1` に確定する電源にできる節点か (§4.9.4)。
pub fn can_be_rail(n: &RefNetNode) -> bool {
    n.kind == RefWired::Wire
        && n.charge.is_none()
        && n.forced.is_none()
        && n.own.is_point()
        && n.own.lo().abs() == 7
}

/// 網を組む。自分のドライバの値は 120 通り全部を作れる: 駆動強度の点は 4 値の枠、電荷強度の点は、電荷を保持した
/// trireg を `nmos` で通したもの (制御 1 なら点、x なら HiZ までの範囲)。`Pu0`/`Pu1`・`Su0`/`Su1` は、偶数番の
/// 節点では `tri0`/`tri1`・`supply0`/`supply1` の暗黙のドライバで作る。
///
/// `rails` なら [`can_be_rail`] の節点を網に入れず、スイッチの端子の電源にする (両端とも電源のスイッチは除く)。
pub fn build(nodes: &[RefNetNode], sws: &[RefSwitch], rails: bool) -> Built {
    let (n, m) = (nodes.len(), sws.len());
    let mut spec = Spec::default();
    for _ in 0..n {
        spec = spec.sig(SignalKind::Net, L1);
    }
    for _ in 0..m + 3 {
        spec = spec.var(L1);
    }
    let (one, unk, tick) = (n + m, n + m + 1, n + m + 2);
    let lib = n + m + 3;
    for _ in 0..6 {
        spec = spec.sig(SignalKind::Net, L1);
    }
    let mut nets = Nets::new(spec.initial());
    // 枠に書く値。
    let mut prog: Vec<(u32, char)> = vec![];
    let mut at = 0; // 次の節点の番号
    let mut terms = vec![];
    for (i, node) in nodes.iter().enumerate() {
        let is_rail = rails && can_be_rail(node);
        let (lo, hi) = (node.own.lo(), node.own.hi());
        // [lo, hi] を、点と「点から HiZ まで」の範囲の組に分ける (§28.12。同じ側なら弱い方の端が点)。
        let mut parts: Vec<(i8, bool)> = if lo == hi {
            vec![(lo, true)]
        } else if hi < 0 {
            vec![(lo, false), (hi, true)]
        } else if lo > 0 {
            vec![(hi, false), (lo, true)]
        } else {
            vec![(lo, false), (hi, false)]
        };
        let kind = match (node.kind, node.charge, lo) {
            (RefWired::Wand, ..) => ResKind::Wand,
            (RefWired::Wor, ..) => ResKind::Wor,
            (_, Some((c, _)), _) => ResKind::Trireg {
                charge: strength(c),
            },
            _ if lo != hi || (i % 2 == 1 && !is_rail) => ResKind::Wire,
            (.., -7) => ResKind::Supply0,
            (.., 7) => ResKind::Supply1,
            (.., -5) => ResKind::Tri0,
            (.., 5) => ResKind::Tri1,
            _ => ResKind::Wire,
        };
        if !matches!(
            kind,
            ResKind::Wire | ResKind::Wand | ResKind::Wor | ResKind::Trireg { .. }
        ) {
            parts.clear(); // 暗黙のドライバ
        }
        let mut u = Unit::new(kind, ResMode::Strength, 1, i as u32, 0);
        terms.push(if is_rail { rail(i as u32, 0) } else { at });
        if !is_rail {
            u.comp = Some(0);
            at += 1;
        }
        for (pos, point) in parts.into_iter().filter(|p| p.0 != 0) {
            let k = if strength(pos).is_charge() {
                let k = nets.slot_with(i as u32, SlotFormat::Strength, ST);
                let pin = |sig: usize, out, reads_strength| GatePin {
                    sig: sid(sig),
                    elem: None,
                    bit: 0,
                    out,
                    reads_strength,
                };
                nets.gates.push((
                    GateKind::Mos {
                        ctl_high: true,
                        resistive: false,
                    },
                    vec![
                        pin(i, Some(GateOut::Slot(DrvSlotId::from_u32(k))), false),
                        pin(lib_index(lib, pos), None, true),
                        pin(if point { one } else { unk }, None, false),
                    ],
                    None,
                ));
                k
            } else {
                let (s, v) = half(pos, point);
                let k = nets.slot(i as u32, s);
                prog.push((k, v));
                k
            };
            u.taps.push((k, 0));
        }
        nets.units.push(u);
    }
    for (c, charge) in [Strength::Small, Strength::Medium, Strength::Large]
        .into_iter()
        .enumerate()
    {
        for v in 0..2 {
            let sig = (lib + 2 * c + v) as u32;
            let k = nets.slot(sig, ST);
            nets.units.push(
                Unit::new(ResKind::Trireg { charge }, ResMode::Strength, 1, sig, 0).taps(&[(k, 0)]),
            );
            prog.push((k, ['0', '1'][v]));
            prog.push((k, 'z'));
        }
    }
    if at > 0 {
        let sw = |(j, s): (usize, &RefSwitch)| {
            let kind = kind_of(s.kind);
            let ctl = matches!(kind, SwitchKind::Tranif { .. }).then(|| SwitchCtl {
                sig: sid(n + j),
                elem: None,
                bit: 0,
            });
            (kind, terms[s.a], terms[s.b], ctl)
        };
        let both = |s: &Switch| s.1 >= RAIL && s.2 >= RAIL;
        let mut all: Vec<Switch> = sws.iter().enumerate().map(sw).collect();
        all.retain(|s| !both(s));
        // 節点 0 の自己ループ: 制御を書くと網を解き直す。値は変えない。
        let ctl = Some(SwitchCtl {
            sig: sid(tick),
            elem: None,
            bit: 0,
        });
        all.push((kind_of(RefSwitchKind::Tranif1), 0, 0, ctl));
        nets.comps.push(all);
    }

    // 上書きの位置: 0 = 網の `forced` の節点、1 = ほかの節点。
    let mut order: Vec<Step> = vec![];
    let sites = [true, false].map(|forced| {
        let of: Vec<usize> = (0..n)
            .filter(|&i| terms[i] < RAIL && nodes[i].forced.is_some() == forced)
            .collect();
        let v: String = of
            .iter()
            .map(|&i| match (nodes[i].forced, nodes[i].charge) {
                (Some(v), _) | (None, Some((_, v))) => logic_char(v),
                (None, None) => 'z',
            })
            .collect();
        (!of.is_empty()).then(|| {
            nets.forces
                .push(of.iter().map(|&i| (i as u32, 0, 1)).collect());
            order.push(force_str(nets.forces.len() - 1, &v));
            nets.forces.len() - 1
        })
    });
    order.extend([st1(one, '1'), st1(unk, 'x'), st1(tick, '0')]);
    let base = nets.spec.sigs.len();
    order.extend(prog.into_iter().map(|(k, v)| st1(base + k as usize, v)));
    for (j, s) in sws.iter().enumerate() {
        order.push(st1(n + j, logic_char(s.ctl)));
    }
    order.push(delay(1));
    order.extend(sites[1].map(release));
    Built {
        nets,
        prog: order,
        forced: sites[0],
        tick,
    }
}

/// 節点の値を記録するステップ。
pub fn read(out: &Rc<RefCell<Vec<Vec<RefSVal>>>>, n: usize) -> Step {
    let out = out.clone();
    step(move |cx| {
        let v = (0..n).map(|i| {
            let v: SVal = cx.strength_of(sid(i), None, 0);
            RefSVal::from_plan(v.lo(), v.hi())
        });
        out.borrow_mut().push(v.collect());
        None
    })
}

/// runtime で解いた節点の値: `release` の直後、残りの事象が済んだ後、もう一度解かせた後。`forced` の節点があれば、
/// さらにその `release` の直後と、残りの事象が済んだ後。
pub fn run(
    nodes: &[RefNetNode],
    sws: &[RefSwitch],
    rails: bool,
    order: SchedOrder,
) -> Vec<Vec<RefSVal>> {
    let b = build(nodes, sws, rails);
    let out = Rc::default();
    let get = || read(&out, nodes.len());
    let mut prog = b.prog;
    prog.extend([get(), delay(1), get(), st1(b.tick, '1'), delay(1), get()]);
    if let Some(site) = b.forced {
        prog.extend([release(site), get(), delay(1), get()]);
    }
    run_ok(&mut sim_with(&b.nets, vec![prog], order));
    out.borrow().clone()
}
