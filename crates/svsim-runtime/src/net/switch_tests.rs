//! 部分の計算 ([`Part::solve`]) と参照モデル (`svsim_logic_ref::switch_net`、plan M2 §3.8) の差分テスト、網全体の
//! 作業量と時間 (plan M2 §13.3 の T11b の 2・3・6)。MIR から組んだ網の値は `tests/net_switch*.rs`。
//!
//! 長い版と時間の測定: `cargo test --release -p svsim-runtime --lib switch -- --ignored --nocapture`。

use std::cell::Cell;
use std::time::Instant;

use super::super::net_common::{self as nc, *};
use super::*;
use crate::{ExitReason, MemorySink, SchedOrder, SimOptions, Simulation};
use svsim_logic_ref::strength::{RefSVal, RefWired};
use svsim_logic_ref::value::RefLogic;
use svsim_logic_ref::{
    RefNetNode, RefSwitch, RefSwitchKind, explain_solution, settle_network, settle_network_detail,
    solve_by_merging,
};
use svsim_mir::{ResMode, SignalKind, SwitchCtl};

thread_local! {
    /// このスレッドで解いた網の作業量の合計 ([`Solver::run`] が足す)。
    pub(super) static WORK: Cell<u64> = const { Cell::new(0) };
}

// ---- 乱数の網 ----

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n as u64) as usize
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
    fn chance(&mut self, num: usize, den: usize) -> bool {
        self.below(den) < num
    }
}

/// 網の作り方。
#[derive(Clone, Copy)]
struct Shape {
    kinds: &'static [RefWired],
    switches: &'static [RefSwitchKind],
    /// 確定した網だけ (点の `own`、制御 0/1、x でない電荷・上書き)。
    definite: bool,
    supply: bool,
    charge: bool,
    force: bool,
}

const FULL: Shape = Shape {
    kinds: &[
        RefWired::Wire,
        RefWired::Wire,
        RefWired::Wand,
        RefWired::Wor,
    ],
    switches: &RefSwitchKind::ALL,
    definite: false,
    supply: true,
    charge: true,
    force: true,
};
const WIRE: Shape = Shape {
    kinds: &[RefWired::Wire],
    ..FULL
};

/// 節点 `n` 個、スイッチ `m` 個の網。3 つに 2 つは、使う強さを 1〜3 種に絞る (同じ強さの逆の値が並ぶ網を増やす)。
fn random_net(r: &mut Rng, sh: Shape, n: usize, m: usize) -> (Vec<RefNetNode>, Vec<RefSwitch>) {
    let top = if sh.supply { 7 } else { 6 };
    let levels: Vec<i8> = if r.chance(1, 3) {
        (1..=top).collect()
    } else {
        (0..1 + r.below(3))
            .map(|_| 1 + r.below(top as usize) as i8)
            .collect()
    };
    let quiet = 1 + r.below(4);
    let nodes = (0..n)
        .map(|_| {
            let mut p = |z| {
                if z && r.chance(1, 4) {
                    0
                } else {
                    r.pick(&levels) * r.pick(&[1, -1])
                }
            };
            let (a, b) = (p(false), p(true));
            let own = if r.chance(quiet, 6) {
                RefSVal::HIZ
            } else if sh.definite || r.chance(1, 2) {
                RefSVal::at(a)
            } else {
                RefSVal::new(a.min(b), a.max(b))
            };
            let mut node = RefNetNode::new(r.pick(sh.kinds), own);
            let known = [RefLogic::Zero, RefLogic::One, RefLogic::Z, RefLogic::X];
            if sh.charge && node.kind == RefWired::Wire && r.chance(1, 2) {
                let held = if sh.definite || r.chance(3, 4) {
                    r.pick(&known[..2])
                } else {
                    RefLogic::X
                };
                node.charge = Some((r.pick(&[1, 2, 4]), held));
            }
            if sh.force && r.chance(1, 8) {
                node.forced = Some(r.pick(&known[..if sh.definite { 3 } else { 4 }]));
            }
            node
        })
        .collect();
    let switches = (0..m)
        .map(|_| RefSwitch {
            kind: r.pick(sh.switches),
            a: r.below(n),
            b: r.below(n),
            ctl: if sh.definite || r.chance(1, 2) {
                r.pick(&[RefLogic::Zero, RefLogic::One])
            } else {
                r.pick(&[RefLogic::X, RefLogic::Z])
            },
        })
        .collect();
    (nodes, switches)
}

// ---- 核を直接使う ----

fn to_sval(v: RefSVal) -> SVal {
    SVal::new(v.plan_lo(), v.plan_hi())
}
fn to_logic(v: RefLogic) -> Logic {
    match v {
        RefLogic::Zero => Logic::L0,
        RefLogic::One => Logic::L1,
        RefLogic::X => Logic::X,
        RefLogic::Z => Logic::Z,
    }
}

/// 網の全体を 1 つの部分として組む (つながっていなくてもよい)。
fn part_of(nodes: &[RefNetNode], sws: &[RefSwitch]) -> Part {
    let mut p = Part::default();
    p.clear();
    for (i, n) in nodes.iter().enumerate() {
        p.nodes.push(Node {
            kind: match n.kind {
                RefWired::Wire => WiredKind::Wire,
                RefWired::Wand => WiredKind::Wand,
                RefWired::Wor => WiredKind::Wor,
            },
            own: to_sval(n.own),
            forced: n
                .forced
                .map(|v| SVal::from_logic(to_logic(v), DriveStrength::STRONG)),
            capacity: n.charge.map(|c| Strength::from_u8(c.0 as u8).unwrap()),
            charge: n.charge.map_or(Logic::X, |c| to_logic(c.1)),
            fades: false,
        });
        for (k, s) in sws.iter().enumerate() {
            let to = match (s.a == i, s.b == i) {
                (true, false) => s.b,
                (false, true) => s.a,
                _ => continue,
            };
            let gate = match s.kind.conduction(s.ctl) {
                Some(false) => continue,
                Some(true) => ALWAYS,
                None => p.gate(k as u32),
            };
            p.edges.push(Edge {
                to: to as u32,
                resistive: s.kind.is_resistive(),
                gate,
            });
        }
        p.first.push(p.edges.len() as u32);
    }
    p
}

fn solved(p: &Part) -> Vec<RefSVal> {
    p.solved
        .iter()
        .map(|s| RefSVal::from_plan(s.value.lo(), s.value.hi()))
        .collect()
}

const UNLIMITED: u64 = u64::MAX >> 20;

/// 参照モデルと全件一致すること (値、保持の状態)。解いた値を電荷にして解き直しても変わらないこと。
fn compare(count: usize, seed: u64, sh: Shape, max_nodes: usize, max_switches: usize) {
    let mut r = Rng(seed);
    let mut ties = 0;
    for case in 0..count {
        let (n, m) = (1 + r.below(max_nodes), r.below(max_switches + 1));
        let (mut nodes, sws) = random_net(&mut r, sh, n, m);
        let want = settle_network_detail(&nodes, &sws);
        let mut p = part_of(&nodes, &sws);
        assert!(!p.solve(UNLIMITED));
        assert_eq!(solved(&p), want.values, "case {case}\n{nodes:?}\n{sws:?}");
        for (i, s) in p.solved.iter().enumerate() {
            let held = want.drive[i] == RefSVal::HIZ && nodes[i].forced.is_none();
            assert_eq!(s.held, held, "case {case} node {i}\n{nodes:?}\n{sws:?}");
        }
        for (n, h) in nodes.iter_mut().zip(&want.held) {
            n.charge = n.charge.zip(*h).map(|((c, _), h)| (c, h));
        }
        let mut p = part_of(&nodes, &sws);
        p.solve(UNLIMITED);
        assert_eq!(
            solved(&p),
            want.values,
            "again, case {case}\n{nodes:?}\n{sws:?}"
        );
        let tie = |v: &RefSVal| v.lo() < 0 && v.lo() == -v.hi();
        ties += usize::from(want.values.iter().any(tie));
    }
    println!("{count} networks, {ties} with a tie");
    assert!(ties * 10 > count);
}

/// §4.9.1、§4.9.2: 全種類のスイッチ × 制御 0/1/x/z × `wire`/`wand`/`wor`/`trireg`/supply/上書き。
#[test]
fn matches_the_reference() {
    compare(3_000, 0x11b_0001, FULL, 5, 5);
    compare(2_000, 0x11b_0002, WIRE, 5, 6);
}

#[test]
#[ignore = "long: 400k networks"]
fn matches_the_reference_long() {
    compare(200_000, 0x11b_0003, FULL, 6, 7);
    compare(200_000, 0x11b_0004, WIRE, 6, 7);
}

/// 総当たりをしない場合の保証 (§4.9.3): 範囲は正しい範囲を含み、4 値は正しい値か x。`wire` 系だけなら正確。
fn compare_wide(count: usize, seed: u64) {
    let mut r = Rng(seed);
    let (mut wide, mut wide4) = (0, 0);
    for case in 0..count {
        let (n, m) = (1 + r.below(5), r.below(7));
        let (nodes, sws) = random_net(&mut r, FULL, n, m);
        let want = settle_network(&nodes, &sws);
        let mut p = part_of(&nodes, &sws);
        let limited = p.solve(0);
        let got = solved(&p);
        let what = || format!("case {case}\n{nodes:?}\n{sws:?}\n{got:?}\n{want:?}");
        assert!(limited || got == want, "{}", what());
        let (mut differs, mut differs4) = (false, false);
        for (g, w) in got.iter().zip(&want) {
            assert_eq!(g.hull(*w), *g, "{}", what());
            let l = g.to_logic();
            assert!(l == w.to_logic() || l == RefLogic::X, "{}", what());
            differs |= g != w;
            differs4 |= l != w.to_logic();
        }
        wide += usize::from(differs);
        wide4 += usize::from(differs4);
    }
    println!("{count} networks, {wide} wider ({wide4} in 4-state)");
    assert!(wide > 0);
}

#[test]
fn without_enumeration_the_range_is_wider() {
    compare_wide(4_000, 0x11b_0005);
}

#[test]
#[ignore = "long: 200k networks"]
fn without_enumeration_the_range_is_wider_long() {
    compare_wide(200_000, 0x11b_0006);
}

/// 大きい確定した網 (節点 〜200) の値を、性質の検査器で確かめる (§3.8)。`wand`/`wor` は電荷なしで。
fn check_large(count: usize, seed: u64) {
    const KINDS: [(&[RefWired], bool); 3] = [
        (&[RefWired::Wire], true),
        (&[RefWired::Wire, RefWired::Wand], false),
        (&[RefWired::Wire, RefWired::Wor], false),
    ];
    let mut r = Rng(seed);
    for i in 0..count {
        let (kinds, charge) = KINDS[i % 3];
        let sh = Shape {
            kinds,
            charge,
            definite: true,
            ..FULL
        };
        let n = 100 + r.below(101);
        let m = n / 2 + r.below(n);
        let (nodes, sws) = random_net(&mut r, sh, n, m);
        let mut p = part_of(&nodes, &sws);
        p.solve(UNLIMITED);
        assert_eq!(
            explain_solution(&nodes, &sws, &solved(&p)),
            Ok(()),
            "case {i}"
        );
    }
}

#[test]
fn large_networks_pass_the_checker() {
    check_large(60, 0x11b_0007);
}

#[test]
#[ignore = "long: 6k networks of up to 200 nodes"]
fn large_networks_pass_the_checker_long() {
    check_large(6_000, 0x11b_0008);
}

/// W-31 (E-1): 強さの変わらない網は、縮めた 1 本のネットと同じ (定義に依らない基準)。
fn compare_merged(count: usize, seed: u64) {
    const TRAN: &[RefSwitchKind] = &[
        RefSwitchKind::Tran,
        RefSwitchKind::Tranif0,
        RefSwitchKind::Tranif1,
    ];
    const KINDS: [&[RefWired]; 3] = [&[RefWired::Wire], &[RefWired::Wand], &[RefWired::Wor]];
    let mut r = Rng(seed);
    for i in 0..count {
        let sh = Shape {
            kinds: KINDS[i % 3],
            switches: TRAN,
            definite: false,
            supply: false,
            charge: false,
            force: false,
        };
        let (n, m) = (1 + r.below(12), r.below(16));
        let (nodes, sws) = random_net(&mut r, sh, n, m);
        let mut p = part_of(&nodes, &sws);
        assert!(!p.solve(UNLIMITED));
        assert_eq!(
            solved(&p),
            solve_by_merging(&nodes, &sws),
            "case {i}\n{nodes:?}\n{sws:?}"
        );
    }
}

#[test]
fn matches_the_merged_net() {
    compare_merged(3_000, 0x11b_0009);
}

#[test]
#[ignore = "long: 300k networks"]
fn matches_the_merged_net_long() {
    compare_merged(300_000, 0x11b_000a);
}

/// 値が節点の番号・スイッチの順と向きに依らない (決定性)。
#[test]
fn independent_of_numbering() {
    let mut r = Rng(0x11b_000b);
    for case in 0..5_000 {
        let n = 1 + r.below(12);
        let m = r.below(16);
        let (nodes, sws) = random_net(&mut r, FULL, n, m);
        let limit = r.pick(&[0, 200, ENUMERATION_LIMIT]);
        let mut p = part_of(&nodes, &sws);
        let wide = p.solve(limit);
        let base = solved(&p);
        let mut to: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            to.swap(i, r.below(i + 1));
        }
        let mut moved = nodes.clone();
        for i in 0..n {
            moved[to[i]] = nodes[i];
        }
        let mut turned: Vec<RefSwitch> = sws
            .iter()
            .map(|s| RefSwitch {
                a: to[s.b],
                b: to[s.a],
                ..*s
            })
            .collect();
        for i in (1..m).rev() {
            turned.swap(i, r.below(i + 1));
        }
        let mut p = part_of(&moved, &turned);
        assert_eq!(p.solve(limit), wide, "case {case}");
        let got = solved(&p);
        for i in 0..n {
            assert_eq!(got[to[i]], base[i], "case {case}\n{nodes:?}\n{sws:?}");
        }
    }
}

// ---- 網全体の作業量と時間 ----

const W: ResKind = ResKind::Wire;
const fn tif(ctl_high: bool, resistive: bool) -> SwitchKind {
    SwitchKind::Tranif {
        ctl_high,
        resistive,
    }
}

/// 節点の並べ方。
#[derive(Clone, Copy, PartialEq, Debug)]
enum Layout {
    /// 節点ごとに別のネット (網も別)。
    Scalar,
    /// ベクタ 1 本。段 `i` の出力のビットは昇順・逆順・乱数。
    Up,
    Down,
    Shuffled,
}

/// 電源を共有するインバータの N 段の鎖。信号 0 = 入力の変数、1・2 = `supply0`・`supply1`、3.. = 出力。
/// 戻り値は網と、段 `i` の出力の (信号, ビット)。
fn chain(n: u32, layout: Layout, ring: bool) -> (Nets, Vec<(usize, u32)>) {
    let mut bits: Vec<u32> = (0..n).collect();
    match layout {
        Layout::Scalar | Layout::Up => {}
        Layout::Down => bits.reverse(),
        Layout::Shuffled => {
            let mut r = Rng(0x11b_000c);
            for i in (1..n as usize).rev() {
                bits.swap(i, r.below(i + 1));
            }
        }
    }
    let scalar = layout == Layout::Scalar;
    let mut spec = Spec::default().var(L1);
    let mut place = |i: u32| {
        if scalar {
            (3 + i as usize, 0)
        } else {
            (3, bits[i as usize])
        }
    };
    let out: Vec<_> = (0..n).map(&mut place).collect();
    for _ in 0..2 {
        spec = spec.sig(SignalKind::Net, L1);
    }
    for _ in 0..if scalar { n } else { 1 } {
        let w = if scalar { 1 } else { n };
        spec = spec.sig(SignalKind::Net, svsim_mir::VType::int(w, false, true));
    }
    let mut nets = Nets::new(spec.initial());
    let st = ResMode::Strength;
    nets.units.push(Unit::new(ResKind::Supply0, st, 1, 1, 0));
    nets.units.push(Unit::new(ResKind::Supply1, st, 1, 2, 0));
    nets.comps = vec![vec![]; if scalar { n as usize } else { 1 }];
    if scalar {
        for i in 0..n {
            let mut u = Unit::new(W, st, 1, 3 + i, 0);
            u.comp = Some(i);
            nets.units.push(u);
        }
    } else {
        let mut u = Unit::new(W, st, n, 3, 0);
        u.comp = Some(0);
        nets.units.push(u);
    }
    for i in 0..n as usize {
        let (sig, bit) = match i {
            0 if ring => out[n as usize - 1],
            0 => (0, 0),
            _ => out[i - 1],
        };
        let ctl = Some(SwitchCtl {
            sig: sid(sig),
            elem: None,
            bit,
        });
        let (comp, node) = if scalar { (i, 0) } else { (0, out[i].1) };
        nets.comps[comp].extend([
            (tif(true, false), rail(0, 0), node, ctl),
            (tif(false, false), rail(1, 0), node, ctl),
        ]);
    }
    (nets, out)
}

/// 入力を `k` 回変える間の (作業量, 秒)。
fn chain_cost(n: u32, layout: Layout, order: SchedOrder, k: u32) -> (u64, f64) {
    let (nets, out) = chain(n, layout, false);
    let mut prog = vec![nc::st1(0, '0'), nc::delay(1)];
    for i in 0..k {
        prog.extend([nc::st1(0, if i % 2 == 0 { '1' } else { '0' }), nc::delay(1)]);
    }
    let mut s = sim_with(&nets, vec![prog], order);
    assert!(s.run_until(0).is_paused());
    WORK.with(|w| w.set(0));
    let t = Instant::now();
    run_ok(&mut s);
    let secs = t.elapsed().as_secs_f64();
    for (i, &(sig, bit)) in out.iter().enumerate() {
        let v = bin(s.design(), s.arena(), sig).into_bytes();
        let want = (k % 2 == 1) != (i % 2 == 0);
        assert_eq!(v[v.len() - 1 - bit as usize], b'0' + u8::from(want), "{i}");
    }
    (WORK.with(|w| w.get()) / u64::from(k), secs / f64::from(k))
}

/// 完了条件 6: 入力の変化 1 回の作業量が、番号の並びによらず N に比例し、スカラの 4 倍以内。
#[test]
fn chain_work_is_linear() {
    use Layout::*;
    for order in [SchedOrder::Fifo, SchedOrder::Reverse] {
        for n in [16, 64, 256] {
            let scalar = chain_cost(n, Scalar, order, 2).0;
            assert_eq!(scalar, 3 * u64::from(n));
            for layout in [Up, Down, Shuffled] {
                let work = chain_cost(n, layout, order, 2).0;
                println!("{order} N={n} {layout:?}: {work}, scalar {scalar}");
                assert!(work <= 4 * scalar, "{n} {layout:?} {work}");
            }
        }
    }
}

#[test]
#[ignore = "measurement; run with --release"]
fn chain_time() {
    use Layout::*;
    for layout in [Scalar, Up, Down, Shuffled] {
        let run = |n| {
            (0..5)
                .map(|_| chain_cost(n, layout, SchedOrder::Fifo, 50))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap()
        };
        let (a, b) = (run(256), run(1024));
        let ratio = b.1 / a.1;
        println!(
            "{layout:?}: N=256 {} work {:.1} us, N=1024 {} work {:.1} us, ratio {ratio:.1}",
            a.0,
            a.1 * 1e6,
            b.0,
            b.1 * 1e6
        );
        assert!(ratio < 8.0);
    }
}

/// 2,047 段のリングが止まるまでの時間 (上限は大きさの 2 乗に比例する)。
#[test]
#[ignore = "measurement; run with --release"]
fn longer_ring_time() {
    let max_delta = SimOptions::default().max_delta;
    let (secs, code) = ring(2047, Layout::Up, SchedOrder::Fifo, max_delta);
    println!("2047 stages: {secs:.2} s {code}");
    assert_eq!(code, "RT0002");
}

/// 完了条件 7: ベクタ 1 本の 1,023 段のリングの発振が、既定の上限のまま `RT0002` で 10 秒以内に止まる。
#[test]
#[ignore = "run with --release"]
fn long_ring_stops() {
    for order in [SchedOrder::Fifo, SchedOrder::Reverse] {
        for layout in [Layout::Up, Layout::Down, Layout::Shuffled] {
            let (secs, code) = ring(1023, layout, order, SimOptions::default().max_delta);
            println!("{order} {layout:?}: {secs:.2} s {code}");
            assert_eq!(code, "RT0002");
            assert!(secs < 10.0);
        }
    }
}

/// 発振するリングを走らせる: (秒, 診断コード)。初期値の x から抜けるために、段 0 の出力を一度 `force` する。
fn ring(n: u32, layout: Layout, order: SchedOrder, max_delta: u64) -> (f64, &'static str) {
    let (mut nets, out) = chain(n, layout, true);
    nets.forces.push(vec![(out[0].0 as u32, out[0].1, 1)]);
    let prog = vec![nc::force_str(0, "0"), nc::delay(1), nc::release(0)];
    let mut s = Simulation::new(
        std::sync::Arc::new(nets.build()),
        StepBackend { progs: vec![prog] },
        SimOptions {
            sched_order: order,
            max_delta,
            ..SimOptions::default()
        },
        Box::new(MemorySink::new()),
    );
    let t = Instant::now();
    let r = s.run();
    let ExitReason::Error(e) = r.reason else {
        panic!("{:?}", r.reason)
    };
    (t.elapsed().as_secs_f64(), e.code().0)
}

/// 電源を (`Rail` でなく) 節点にした [`chain`]。網は 1 つで、電源が全部の段をつなぐので、どの段を解くのも網全体に
/// なる。スカラなら節点は段の順、ベクタなら `layout` の順。
fn chain_with_supply_nodes(n: u32, layout: Layout) -> (Nets, Vec<(usize, u32)>) {
    let (mut nets, out) = chain(n, layout, false);
    for u in &mut nets.units {
        u.comp = Some(0);
    }
    let scalar = layout == Layout::Scalar;
    let old = std::mem::take(&mut nets.comps);
    let mut all = vec![];
    for (i, comp) in old.into_iter().enumerate() {
        let first = 2 + if scalar { i as u32 } else { 0 };
        for (k, (kind, _, node, ctl)) in comp.into_iter().enumerate() {
            all.push((kind, k as u32 % 2, first + node, ctl));
        }
    }
    nets.comps = vec![all];
    (nets, out)
}

/// 発振しない深い網は、作業量が大きさ N (節点 + スイッチ) の 2 乗に比例しても `RT0002` で止まらない (§4.9.5 の
/// 数え方)。戻り値は (入力の変化 1 回の作業量 / N², 秒)。
fn deep_chain(n: u32, layout: Layout, order: SchedOrder, max_delta: u64) -> (f64, f64) {
    let (nets, out) = chain_with_supply_nodes(n, layout);
    let size = f64::from(3 * n + 2);
    let prog = vec![nc::st1(0, '0'), nc::delay(1), nc::st1(0, '1'), nc::delay(1)];
    let mut s = Simulation::new(
        std::sync::Arc::new(nets.build()),
        StepBackend { progs: vec![prog] },
        SimOptions {
            sched_order: order,
            max_delta,
            ..SimOptions::default()
        },
        Box::new(MemorySink::new()),
    );
    assert!(s.run_until(0).is_paused());
    WORK.with(|w| w.set(0));
    let t = Instant::now();
    run_ok(&mut s);
    let secs = t.elapsed().as_secs_f64();
    for (i, &(sig, bit)) in out.iter().enumerate() {
        let v = bin(s.design(), s.arena(), sig).into_bytes();
        let want = b'0' + u8::from(i % 2 == 1);
        assert_eq!(v[v.len() - 1 - bit as usize], want, "{i}");
    }
    (WORK.with(|w| w.get()) as f64 / (size * size), secs)
}

#[test]
#[ignore = "run with --release"]
fn deep_chains_finish() {
    let max_delta = SimOptions::default().max_delta;
    for layout in [Layout::Scalar, Layout::Up, Layout::Down, Layout::Shuffled] {
        for n in [1_024, 2_048, 4_096, 8_192] {
            let (ratio, secs) = deep_chain(n, layout, SchedOrder::Fifo, max_delta);
            println!("{layout:?} N={n}: work {ratio:.2} size^2, {secs:.2} s");
        }
    }
}

/// [`deep_chain`] の速い版: 上限を小さくしても止まらず、作業量は 0.5·N² 以内 (数え方の定数 4 の根拠)。
#[test]
fn deep_chain_is_not_an_oscillation() {
    for order in [SchedOrder::Fifo, SchedOrder::Reverse] {
        for layout in [Layout::Scalar, Layout::Up, Layout::Down, Layout::Shuffled] {
            let (ratio, _) = deep_chain(384, layout, order, 1_000);
            assert!((0.3..0.5).contains(&ratio), "{order} {layout:?} {ratio}");
        }
    }
}

/// リングの発振は、1 時刻の作業量が `max(16·max_delta, 4·N²)` (N = 節点 + スイッチ) に達すると止まる。
#[test]
fn ring_stops_early() {
    const MAX_DELTA: u64 = 10_000;
    for n in [15, 63, 255] {
        WORK.with(|w| w.set(0));
        let (_, code) = ring(n, Layout::Up, SchedOrder::Fifo, MAX_DELTA);
        assert_eq!(code, "RT0002");
        let work = WORK.with(|w| w.get()) as f64;
        let limit = (16 * MAX_DELTA).max(4 * u64::from(3 * n).pow(2)) as f64;
        // 再実行の回数も 1 回ずつ数えるので、少し早く止まる。
        assert!((0.5..1.05).contains(&(work / limit)), "{n}: {work} {limit}");
    }
}

/// 総当たりの費用も作業量に数える (§4.9.5: 再実行の上限)。総当たりをする部分のある網の発振が、長く続かない。
#[test]
fn enumeration_counts_as_work() {
    // w0 -x- w1 -x- ... -x- w10 (`wor`)。
    let nodes = vec![RefNetNode::new(RefWired::Wor, RefSVal::at(6)); 11];
    let work = |ctl| {
        let sws: Vec<RefSwitch> = (0..10)
            .map(|i| RefSwitch {
                kind: RefSwitchKind::Tranif1,
                a: i,
                b: i + 1,
                ctl,
            })
            .collect();
        let nc::reference::Built { nets, prog, .. } = nc::reference::build(&nodes, &sws, false);
        let mut s = sim(&nets, vec![prog]);
        run_ok(&mut s);
        solve(&mut s.test_cx(), <CompId as svsim_common::Idx>::new(0)).unwrap()
    };
    // 節点 11 個と、両向きの辺 20 個。
    assert_eq!(work(RefLogic::One), 31);
    let size = 31 << 10;
    assert_eq!(work(RefLogic::X), 31 + (size - 31) / ENUMERATION_DISCOUNT);
}

/// 1 つながりの網を 1 回解く時間 (完了条件 6: 制御 x のスイッチ 64 個と節点 1,025 個で 1 ms 以内)。
#[test]
#[ignore = "measurement; run with --release"]
fn solve_time() {
    for (n, unknown) in [
        (200_usize, 0_usize),
        (200, 64),
        (1_025, 64),
        (10_000, 0),
        (10_000, 640),
    ] {
        for (name, kind) in [("wire", RefWired::Wire), ("wor", RefWired::Wor)] {
            let mut r = Rng(0x11b_000d);
            let nodes: Vec<RefNetNode> = (0..n)
                .map(|i| {
                    let v = if i % 4 == 0 {
                        r.pick(&[-6, 6, 5, -5])
                    } else {
                        0
                    };
                    let kind = if i % 3 == 0 { kind } else { RefWired::Wire };
                    RefNetNode::new(kind, RefSVal::at(v))
                })
                .collect();
            let every = (n - 1).checked_div(unknown).unwrap_or(n);
            let sws: Vec<RefSwitch> = (1..n)
                .map(|i| RefSwitch {
                    kind: if i % 5 == 0 {
                        RefSwitchKind::Rtranif1
                    } else {
                        RefSwitchKind::Tranif1
                    },
                    a: i,
                    b: r.below(i),
                    ctl: if i % every == 0 && i / every <= unknown {
                        RefLogic::X
                    } else {
                        RefLogic::One
                    },
                })
                .collect();
            // MIR から組んで、制御の無関係な変化で網を解かせる。
            let time = network_time(&nodes, &sws);
            println!("{n} nodes, {unknown} unknown, {name}: {:.3} ms", time * 1e3);
            assert!(n != 1_025 || time < 1e-3);
        }
    }
}

/// 網 1 つを 1 回解く時間 (秒)。
fn network_time(nodes: &[RefNetNode], sws: &[RefSwitch]) -> f64 {
    let nc::reference::Built { nets, prog, .. } = nc::reference::build(nodes, sws, false);
    let mut s = sim(&nets, vec![prog]);
    run_ok(&mut s);
    let mut cx = s.test_cx();
    let c = <CompId as svsim_common::Idx>::new(0);
    solve(&mut cx, c).unwrap();
    (0..20)
        .map(|_| {
            let t = Instant::now();
            solve(&mut cx, c).unwrap();
            t.elapsed().as_secs_f64()
        })
        .fold(f64::MAX, f64::min)
}
