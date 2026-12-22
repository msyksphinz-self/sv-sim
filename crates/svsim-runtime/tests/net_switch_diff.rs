//! スイッチ網の解法と総当たりの参照モデル (svsim-logic-ref、plan M2 §3.8) の差分テスト (test-plan M2-TC21、R-6)。
//! 節点 ≤ 6、スイッチ ≤ 6 の乱数の網を MIR から組んで実行し、`net::switch::solve` の結果を比べる。
//!
//! 確かめること:
//! - 総当たりと、強度まで含めて全件一致 (plan §4.9、v1.7: 制御 x/z のスイッチのオン/オフの組ごとに解く)。
//! - 制御 x/z のスイッチが上限 (8 個) を超える網は、総当たりの範囲を含む ([`above_the_enumeration_limit`])。
//!
//! 件数は環境変数 `PROPTEST_CASES` で変えられる。

mod net_common;

use net_common::*;
use svsim_logic::strength::SVal;
use svsim_logic::strength::Strength::{self, *};
use svsim_logic_ref::strength::{RefSVal, RefWired, format_strength};
use svsim_logic_ref::switch::{RefNode, RefSwitch, RefSwitchKind, solve_network_bruteforce};
use svsim_logic_ref::value::RefLogic;
use svsim_mir::*;

fn rng(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

fn kind_of(k: RefSwitchKind) -> SwitchKind {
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

fn logic_char(l: RefLogic) -> char {
    match l {
        RefLogic::Zero => '0',
        RefLogic::One => '1',
        RefLogic::X => 'x',
        RefLogic::Z => 'z',
    }
}

const CTL: [RefLogic; 4] = [RefLogic::Zero, RefLogic::One, RefLogic::X, RefLogic::Z];

fn unknown(s: &RefSwitch) -> bool {
    s.kind.conduction(s.ctl).is_none()
}

fn random_switches(s: &mut u64, n: usize) -> Vec<RefSwitch> {
    (0..rng(s) % 7)
        .map(|_| RefSwitch {
            kind: RefSwitchKind::ALL[(rng(s) % 6) as usize],
            a: (rng(s) % n as u64) as usize,
            b: (rng(s) % n as u64) as usize,
            ctl: CTL[(rng(s) % 4) as usize],
        })
        .collect()
}

/// 網の部分の MIR (信号 0..n = 節点、n..n+m = スイッチの制御) の土台。
struct Builder {
    nets: Nets,
    prog: Vec<Step>,
}

/// 参照の強さ (符号付きの位置の絶対値)。
fn strength(l: i8) -> Strength {
    Strength::from_u8(l.unsigned_abs()).unwrap()
}

/// 点 `pos` の値 (`point`) か、`pos` から HiZ までの範囲 (`!point`) を出すドライバの強度と値。
fn half(pos: i8, point: bool) -> (DriveStrength, char) {
    let s = strength(pos);
    match (pos > 0, point) {
        (false, true) => (ds(s, HighZ), '0'),
        (true, true) => (ds(HighZ, s), '1'),
        (false, false) => (ds(s, HighZ), 'x'),
        (true, false) => (ds(HighZ, s), 'x'),
    }
}

/// 電荷強度の点 (駆動強度では書けない) の元になる trireg の信号の番号 (`base` から 6 個)。
fn lib_index(base: usize, pos: i8) -> usize {
    let c = match strength(pos) {
        Small => 0,
        Medium => 1,
        Large => 2,
        s => panic!("{s:?}"),
    };
    base + 2 * c + usize::from(pos > 0)
}

/// 節点の自分のドライバの値が `own` になる網を組む。駆動強度の点は 4 値の枠、電荷強度の点は、電荷を保持した
/// trireg を `nmos` で通したもの (制御 1 なら点、x なら HiZ までの範囲)。120 通り全部を作れる。
fn build(nodes: &[RefNode], sws: &[RefSwitch]) -> Builder {
    let (n, m) = (nodes.len(), sws.len());
    let mut spec = Spec::default();
    for _ in 0..n {
        spec = spec.sig(SignalKind::Net, L1);
    }
    for _ in 0..m + 2 {
        spec = spec.var(L1);
    }
    let (one, unk) = (n + m, n + m + 1);
    let lib = n + m + 2;
    for _ in 0..6 {
        spec = spec.sig(SignalKind::Net, L1);
    }
    let mut nets = Nets::new(spec.initial());
    let mut prog = vec![st1(one, '1'), st1(unk, 'x')];
    for (i, node) in nodes.iter().enumerate() {
        let kind = match node.kind {
            RefWired::Wire => ResKind::Wire,
            RefWired::Wand => ResKind::Wand,
            RefWired::Wor => ResKind::Wor,
        };
        let mut u = Unit::new(kind, ResMode::Strength, 1, i as u32, 0);
        u.comp = Some(0);
        let (lo, hi) = (node.own.lo(), node.own.hi());
        // [lo, hi] を、点と「点から HiZ まで」の範囲の組に分ける (§28.12。同じ側なら弱い方の端が点)。
        let parts: Vec<(i8, bool)> = if lo == hi {
            vec![(lo, true)]
        } else if hi < 0 {
            vec![(lo, false), (hi, true)]
        } else if lo > 0 {
            vec![(hi, false), (lo, true)]
        } else {
            vec![(lo, false), (hi, false)]
        };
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
                prog.push(st1(nets.slot_sig(k), v));
                k
            };
            u.taps.push((k, 0));
        }
        nets.units.push(u);
    }
    for (c, charge) in [Small, Medium, Large].into_iter().enumerate() {
        for v in 0..2 {
            let sig = (lib + 2 * c + v) as u32;
            let k = nets.slot(sig, ST);
            nets.units.push(
                Unit::new(ResKind::Trireg { charge }, ResMode::Strength, 1, sig, 0).taps(&[(k, 0)]),
            );
            prog.push(st1(nets.slot_sig(k), ['0', '1'][v]));
            prog.push(st1(nets.slot_sig(k), 'z'));
        }
    }
    add_comp(&mut nets, n, sws);
    for (j, s) in sws.iter().enumerate() {
        prog.push(st1(n + j, logic_char(s.ctl)));
    }
    Builder { nets, prog }
}

/// 網 0 のスイッチを足す (`j` 番目の制御は信号 `n + j`)。
fn add_comp(nets: &mut Nets, n: usize, sws: &[RefSwitch]) {
    nets.comps.push(
        sws.iter()
            .enumerate()
            .map(|(j, s)| {
                let kind = kind_of(s.kind);
                let ctl = matches!(kind, SwitchKind::Tranif { .. }).then(|| SwitchCtl {
                    sig: sid(n + j),
                    elem: None,
                    bit: 0,
                });
                (kind, s.a as u32, s.b as u32, ctl)
            })
            .collect(),
    );
}

/// 節点の値を記録するステップ。
fn read(out: &std::rc::Rc<std::cell::RefCell<Vec<Vec<RefSVal>>>>, n: usize) -> Step {
    let out = out.clone();
    step(move |cx| {
        let v = (0..n)
            .map(|i| {
                let v: SVal = cx.strength_of(sid(i), None, 0);
                RefSVal::from_plan(v.lo(), v.hi())
            })
            .collect();
        out.borrow_mut().push(v);
        None
    })
}

/// runtime で解いた節点の値。
fn run(nodes: &[RefNode], sws: &[RefSwitch]) -> Vec<RefSVal> {
    let Builder { nets, mut prog } = build(nodes, sws);
    let out = std::rc::Rc::default();
    prog.extend([delay(1), read(&out, nodes.len())]);
    run_ok(&mut sim(&nets, vec![prog]));
    let mut out = out.borrow_mut();
    out.pop().unwrap()
}

/// 差の数え上げ。
#[derive(Default, Debug)]
struct Stats {
    cases: u64,
    /// 制御 x/z のスイッチ (両端が違う節点) を持つ網。
    with_unknown: u64,
}

impl Stats {
    fn add(
        &mut self,
        what: &dyn Fn() -> String,
        sws: &[RefSwitch],
        got: &[RefSVal],
        want: &[RefSVal],
    ) {
        let unk = sws.iter().any(|s| unknown(s) && s.a != s.b);
        assert_eq!(got, want, "{}", what());
        self.cases += 1;
        self.with_unknown += u64::from(unk);
    }
}

fn cases(default: u64) -> u64 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// 総当たりの組み合わせの数を `budget` 以下にした乱数の網。
fn driven_networks(count: u64, seed: u64, budget: u64) -> Stats {
    let all = RefSVal::all();
    let mut s = seed;
    let mut stats = Stats::default();
    for case in 0..count {
        let n = 1 + (rng(&mut s) % 6) as usize;
        let sws = random_switches(&mut s, n);
        let mut left = budget >> sws.iter().filter(|w| unknown(w)).count();
        let nodes: Vec<RefNode> = (0..n)
            .map(|_| {
                let kind = RefWired::ALL[(rng(&mut s) % 6).saturating_sub(3) as usize];
                let v = all[(rng(&mut s) % 120) as usize];
                let points = v.points().count() as u64;
                let own = if rng(&mut s).is_multiple_of(4) {
                    RefSVal::HIZ
                } else if points <= left {
                    left /= points;
                    v
                } else {
                    RefSVal::at(v.lo())
                };
                RefNode { kind, own }
            })
            .collect();
        let want = solve_network_bruteforce(&nodes, &sws);
        let got = run(&nodes, &sws);
        stats.add(
            &|| format!("case {case}: {nodes:?} {sws:?}"),
            &sws,
            &got,
            &want,
        );
    }
    stats
}

/// TC21: 乱数の網 1 万個 (全種類のスイッチ × 制御 0/1/x/z × 源 120 通り)。
#[test]
fn random_networks() {
    let st = driven_networks(cases(10_000), 0x2100_0001, 300);
    println!("{st:?}");
    assert!(st.with_unknown > st.cases / 5);
}

#[test]
#[ignore = "long: 200k networks with wide sources"]
fn random_networks_long() {
    println!("{:?}", driven_networks(cases(200_000), 0x2100_0002, 3_000));
}

/// 源 120 通りの組み立て ([`build`]) が正しいこと: スイッチの無い網では自分のドライバの値がそのまま見える。
#[test]
fn all_120_sources() {
    for own in RefSVal::all() {
        let nodes = [RefNode {
            kind: RefWired::Wire,
            own,
        }];
        assert_eq!(run(&nodes, &[]), [own]);
    }
}

/// 1 個のスイッチの全件: 6 種 × 制御 4 値 × 源の点の組 (15 × 8)。
#[test]
fn single_switch_points() {
    for kind in RefSwitchKind::ALL {
        for ctl in CTL {
            for a in -7i8..=7 {
                for b in (-7i8..=7).step_by(2) {
                    let node = |p| RefNode {
                        kind: RefWired::Wire,
                        own: RefSVal::at(p),
                    };
                    let nodes = [node(a), node(b)];
                    let sws = [RefSwitch {
                        kind,
                        a: 0,
                        b: 1,
                        ctl,
                    }];
                    assert_eq!(
                        run(&nodes, &sws),
                        solve_network_bruteforce(&nodes, &sws),
                        "{kind:?} {ctl:?} {a} {b}"
                    );
                }
            }
        }
    }
}

/// 1 つの制御 x のスイッチを 2 つの源が通る最小の網 (plan §4.9、v1.7): a = St0 –tran– b = Pu1 –tranif1(x)– c。
/// c に届くのは「St0 か切断」で、「b だけ届く」ことは無い。源ごとに hull を取る方式 (M2-T11) では 65X になり、c に
/// Pu0 のドライバがあると 4 値まで違った (0 と x)。
#[test]
fn shared_unknown_switch() {
    use svsim_logic_ref::strength::parse_strength;
    let sws = [
        RefSwitch {
            kind: RefSwitchKind::Tran,
            a: 0,
            b: 1,
            ctl: RefLogic::X,
        },
        RefSwitch {
            kind: RefSwitchKind::Tranif1,
            a: 1,
            b: 2,
            ctl: RefLogic::X,
        },
    ];
    for (c, want_c) in [("HiZ", "StL"), ("Pu0", "650")] {
        let nodes = ["St0", "Pu1", c].map(|v| RefNode {
            kind: RefWired::Wire,
            own: parse_strength(v),
        });
        let f = |v: Vec<RefSVal>| v.into_iter().map(format_strength).collect::<Vec<_>>();
        assert_eq!(
            f(solve_network_bruteforce(&nodes, &sws)),
            ["St0", "St0", want_c]
        );
        assert_eq!(f(run(&nodes, &sws)), ["St0", "St0", want_c]);
    }
}

/// 制御 x のスイッチが 8 個までは厳密、9 個からは源ごとの方式 (広めの範囲、4 値は正しい値か x)。網は
/// [`shared_unknown_switch`] の c を、制御 x のスイッチ `k - 1` 個で別々の節点に延ばしたもの。
#[test]
fn above_the_enumeration_limit() {
    use svsim_logic_ref::strength::parse_strength;
    for (k, want_c) in [(7, "650"), (8, "650"), (9, "65X")] {
        let mut nodes = vec![];
        for v in ["St0", "Pu1", "Pu0"].into_iter().chain(vec!["HiZ"; k - 1]) {
            nodes.push(RefNode {
                kind: RefWired::Wire,
                own: parse_strength(v),
            });
        }
        let sw = |kind, a, b| RefSwitch {
            kind,
            a,
            b,
            ctl: RefLogic::X,
        };
        let mut sws = vec![
            sw(RefSwitchKind::Tran, 0, 1),
            sw(RefSwitchKind::Tranif1, 1, 2),
        ];
        sws.extend((0..k - 1).map(|i| sw(RefSwitchKind::Tranif1, 2, 3 + i)));
        let got = run(&nodes, &sws);
        assert_eq!(format_strength(got[2]), want_c, "{k}");
        for (g, w) in got.iter().zip(&solve_network_bruteforce(&nodes, &sws)) {
            assert_eq!(g.hull(*w), *g, "{k} {got:?}");
            if k <= 8 {
                assert_eq!(g, w, "{k} {got:?}");
            }
        }
    }
}

/// 電荷だけの網 (plan §4.9 の 5、V-85): 全節点が trireg で駆動が無ければ、電荷を源とみなした総当たりと同じ計算に
/// なる。切り離した状態で電荷を入れてから、制御を与える。制御 x/z のスイッチが無ければ、もう一度解いても同じ
/// (あるときの割合は `net::switch` の単体テスト `repeated_solve_stability` が測る)。
#[test]
fn charge_networks() {
    let mut s = 0x2100_0003u64;
    let mut stats = Stats::default();
    let mut unstable = 0;
    for case in 0..cases(3_000) {
        let n = 1 + (rng(&mut s) % 5) as usize;
        let mut sws = random_switches(&mut s, n);
        sws.truncate(5);
        for w in &mut sws {
            // 電荷を入れる間は切っておくので、制御のあるスイッチだけを使う。
            w.kind = match w.kind {
                RefSwitchKind::Tran => RefSwitchKind::Tranif1,
                RefSwitchKind::Rtran => RefSwitchKind::Rtranif1,
                k => k,
            };
        }
        let mut spec = Spec::default();
        for _ in 0..n {
            spec = spec.sig(SignalKind::Net, L1);
        }
        for _ in &sws {
            spec = spec.var(L1);
        }
        let mut nets = Nets::new(spec.initial());
        let mut prog: Vec<Step> = vec![];
        for (j, w) in sws.iter().enumerate() {
            let off = matches!(w.kind, RefSwitchKind::Tranif0 | RefSwitchKind::Rtranif0);
            prog.push(st1(n + j, if off { '1' } else { '0' }));
        }
        let mut nodes = vec![];
        for i in 0..n {
            let charge = [Small, Medium, Large][(rng(&mut s) % 3) as usize];
            let l = charge.to_u8() as i8;
            // x の電荷は組み合わせの数が多いので少なめに。
            let (v, own) = match rng(&mut s) % 7 {
                0..=2 => ('0', RefSVal::at(-l)),
                3..=5 => ('1', RefSVal::at(l)),
                _ => ('x', RefSVal::new(-l, l)),
            };
            let k = nets.slot(i as u32, ST);
            let mut u = Unit::new(
                ResKind::Trireg { charge },
                ResMode::Strength,
                1,
                i as u32,
                0,
            )
            .taps(&[(k, 0)]);
            u.comp = Some(0);
            nets.units.push(u);
            prog.push(st1(nets.slot_sig(k), v));
            nodes.push(RefNode {
                kind: RefWired::Wire,
                own,
            });
        }
        add_comp(&mut nets, n, &sws);
        prog.push(delay(1));
        prog.extend((0..n).map(|i| st1(nets.slot_sig(i as u32), 'z')));
        prog.push(delay(1));
        prog.extend(
            sws.iter()
                .enumerate()
                .map(|(j, w)| st1(n + j, logic_char(w.ctl))),
        );
        let out = std::rc::Rc::default();
        prog.extend([delay(1), read(&out, n)]);
        // 同じ状態でもう一度解かせる (制御を変えて同じ時刻のうちに戻す)。
        if !sws.is_empty() {
            let c = logic_char(sws[0].ctl);
            prog.extend([
                st1(n, if c == '0' { '1' } else { '0' }),
                st1(n, c),
                delay(1),
                read(&out, n),
            ]);
        }
        run_ok(&mut sim(&nets, vec![prog]));
        let out = out.borrow();
        let want = solve_network_bruteforce(&nodes, &sws);
        stats.add(
            &|| format!("case {case}: {nodes:?} {sws:?}"),
            &sws,
            &out[0],
            &want,
        );
        // 電荷は解いた結果の 4 値で更新される (§4.7) ので、制御 x/z のスイッチがあると、解き直しで値が変わる
        // ことがまれにある (V-84/V-85)。無ければ必ず同じ。
        if !sws.iter().any(|w| unknown(w) && w.a != w.b) {
            assert_eq!(out.last(), out.first(), "case {case}: {nodes:?} {sws:?}");
        }
        unstable += u64::from(out.last() != out.first());
    }
    println!("{stats:?} unstable={unstable}");
}
