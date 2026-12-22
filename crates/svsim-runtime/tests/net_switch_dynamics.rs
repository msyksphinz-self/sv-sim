//! スイッチ網の時間の進み方を、runtime とは別に計算した値・別の組み方と比べる乱数のテスト (M2-T11b のレビュアの照合。
//! plan M2 §4.9.5、§4.7)。1 回の解の値の照合は `net_switch_diff.rs` と `src/net/switch_tests.rs`。
//!
//! 長い版: `cargo test --release -p svsim-runtime --test net_switch_dynamics -- --ignored`。

mod net_common;

use std::collections::BTreeMap;

use net_common::circuit::*;
use net_common::*;
use svsim_logic::strength::Strength::*;
use svsim_logic_ref::strength::{RefSVal, RefWired, resolve};
use svsim_logic_ref::value::RefLogic;
use svsim_logic_ref::{RefNetNode, RefSwitch, RefSwitchKind, solve_network_worlds};
use svsim_mir::*;
use svsim_runtime::*;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        let v = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d);
        self.0 = v.wrapping_add(0x1405_7b7e_f767_814f);
        ((self.0 >> 33) % n as u64) as usize
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
}

// ---- 制御に輪の無い網 ----

/// 1 段の回路。制御とゲートの入力は、前の段までの節点か入力だけ。
struct Level {
    kind: ResKind,
    nodes: Vec<String>,
    /// (種類 `n p N P`、端子、端子、制御)。
    switches: Vec<(char, String, String, String)>,
    /// (出力、入力)。強度 pull の `not`。
    nots: Vec<(String, String)>,
    /// 強度 strong のドライバを持つ節点。
    driven: Option<String>,
}

const INPUTS: [&str; 3] = ["i0", "i1", "i2"];

fn random_levels(r: &mut Rng) -> Vec<Level> {
    let mut avail: Vec<String> = INPUTS.map(String::from).to_vec();
    let mut levels = vec![];
    for l in 0..2 + r.below(6) {
        let nodes: Vec<String> = (0..1 + r.below(3)).map(|k| format!("n{l}_{k}")).collect();
        let from = |r: &mut Rng| avail[r.below(avail.len())].clone();
        let mut level = Level {
            kind: r.pick(&[
                W,
                W,
                W,
                ResKind::Wand,
                ResKind::Wor,
                ResKind::Tri0,
                ResKind::Tri1,
            ]),
            switches: vec![],
            nots: vec![],
            driven: (r.below(5) == 0).then(|| nodes[0].clone()),
            nodes,
        };
        let gates = r.below(4) == 0;
        for n in &level.nodes {
            let c = from(r);
            if gates {
                level.nots.push((n.clone(), c));
            } else if r.below(5) > 0 {
                let (lo, hi) = (r.pick(&['n', 'N']), r.pick(&['p', 'P']));
                level.switches.extend([
                    (lo, "gnd".into(), n.clone(), c.clone()),
                    (hi, "vdd".into(), n.clone(), c),
                ]);
            }
        }
        for _ in 0..r.below(3) {
            let (a, b) = (r.below(level.nodes.len()), r.below(level.nodes.len()));
            if a != b {
                let (a, b) = (level.nodes[a].clone(), level.nodes[b].clone());
                let kind = r.pick(&['n', 'N', 'p', 'P']);
                level.switches.push((kind, a, b, from(r)));
            }
        }
        avail.extend(level.nodes.iter().cloned());
        levels.push(level);
    }
    levels
}

fn ref_logic(c: char) -> RefLogic {
    match c {
        '0' => RefLogic::Zero,
        '1' => RefLogic::One,
        'z' => RefLogic::Z,
        _ => RefLogic::X,
    }
}

/// 強さ `s` のドライバの値。
fn driver(v: char, s: i8) -> RefSVal {
    match v {
        '0' => RefSVal::at(-s),
        '1' => RefSVal::at(s),
        'z' => RefSVal::HIZ,
        _ => RefSVal::new(-s, s),
    }
}

/// 段を順に参照モデルで 1 回ずつ解いた、落ち着いた値。`value` は入力の値、`drive` は `driven` の節点のドライバの値。
fn settled(
    levels: &[Level],
    mut value: BTreeMap<String, char>,
    drive: &BTreeMap<String, char>,
) -> String {
    let mut out = String::new();
    for l in levels {
        let kind = match l.kind {
            ResKind::Wand => RefWired::Wand,
            ResKind::Wor => RefWired::Wor,
            _ => RefWired::Wire,
        };
        let mut nodes: Vec<RefNetNode> = [-7, 7]
            .map(|v| RefNetNode::new(RefWired::Wire, RefSVal::at(v)))
            .to_vec();
        for n in &l.nodes {
            let mut own = vec![];
            if l.driven.as_ref() == Some(n) {
                own.push(driver(drive[n], 6));
            }
            if let Some((_, i)) = l.nots.iter().find(|x| x.0 == *n) {
                let v = match value[i] {
                    '0' => '1',
                    '1' => '0',
                    _ => 'x',
                };
                own.push(driver(v, 5));
            }
            match l.kind {
                ResKind::Tri0 => own.push(RefSVal::at(-5)),
                ResKind::Tri1 => own.push(RefSVal::at(5)),
                _ => {}
            }
            nodes.push(RefNetNode::new(kind, resolve(kind, &own)));
        }
        let index = |n: &str| match n {
            "gnd" => 0,
            "vdd" => 1,
            n => 2 + l.nodes.iter().position(|x| x == n).unwrap(),
        };
        let switches: Vec<RefSwitch> = l
            .switches
            .iter()
            .map(|(kind, a, b, c)| RefSwitch {
                kind: match kind {
                    'n' => RefSwitchKind::Tranif1,
                    'N' => RefSwitchKind::Rtranif1,
                    'p' => RefSwitchKind::Tranif0,
                    _ => RefSwitchKind::Rtranif0,
                },
                a: index(a),
                b: index(b),
                ctl: ref_logic(value[c]),
            })
            .collect();
        let v = solve_network_worlds(&nodes, &switches);
        for (n, v) in l.nodes.iter().zip(&v[2..]) {
            let c = reference::logic_char(v.to_logic());
            value.insert(n.clone(), c);
            out.push(c);
        }
    }
    out
}

/// 制御に輪が無ければ、落ち着いた値は 1 通り。並べ方・実行順・ネットの遅延によらず、段ごとに解いた値と同じ。
fn compare_acyclic(count: u64, seed: u64) {
    let (mut runs, mut known) = (0, 0);
    for case in 0..count {
        let mut r = Rng(seed + case);
        let levels = random_levels(&mut r);
        // 節点を種類ごとの組にし、組の中は乱数の順に並べる。
        let mut groups: Vec<(ResKind, Vec<&str>)> = vec![];
        for l in &levels {
            let i = groups.iter().position(|g| g.0 == l.kind);
            let i = i.unwrap_or_else(|| {
                groups.push((l.kind, vec![]));
                groups.len() - 1
            });
            for n in &l.nodes {
                let at = r.below(groups[i].1.len() + 1);
                groups[i].1.insert(at, n);
            }
        }
        let groups: Vec<(ResKind, String)> = groups.iter().map(|g| (g.0, g.1.join(" "))).collect();
        let groups: Vec<(ResKind, &str)> = groups.iter().map(|g| (g.0, &*g.1)).collect();
        let devs: Vec<String> = levels
            .iter()
            .flat_map(|l| &l.switches)
            .map(|(k, a, b, c)| format!("{k} {a} {b} {c}"))
            .collect();
        if devs.is_empty() {
            continue;
        }
        let driven: Vec<&str> = levels.iter().filter_map(|l| l.driven.as_deref()).collect();
        let all: Vec<&str> = levels
            .iter()
            .flat_map(|l| l.nodes.iter().map(|n| &**n))
            .collect();
        let (mut value, mut drive) = (BTreeMap::new(), BTreeMap::new());
        let (mut lines, mut want) = (vec![], vec![]);
        for step in 0..6 {
            let mut set = String::new();
            for (k, &n) in INPUTS.iter().chain(&driven).enumerate() {
                if step == 0 || r.below(2) == 0 {
                    let v = r.pick(&['0', '1', '0', '1', '0', '1', 'x', 'z']);
                    let map = if k < INPUTS.len() {
                        &mut value
                    } else {
                        &mut drive
                    };
                    map.insert(n.to_string(), v);
                    set += &format!("{n}={v} ");
                }
            }
            // 遅延 (3 以下) × 段の数 (7 以下) より長く待つ。
            lines.push(set);
            lines.extend(vec![String::new(); 30]);
            lines.push(format!(": {}", all.join(" ")));
            want.push(settled(&levels, value.clone(), &drive));
        }
        known += want.iter().filter(|w| w.contains(['0', '1'])).count();
        let lines: Vec<&str> = lines.iter().map(|l| &**l).collect();
        let delayed = r.below(3) == 0;
        for layout in LAYOUTS {
            let mut c = circuit(
                &groups,
                &INPUTS.join(" "),
                &driven.join(" "),
                &devs.join(";"),
                layout,
            );
            for (o, i) in levels.iter().flat_map(|l| &l.nots) {
                c.not_gate(o, i);
            }
            if delayed {
                for (k, u) in c.nets.units.iter_mut().enumerate().skip(2).step_by(2) {
                    u.delay = Some(DelaySpec::uniform(1 + k as u64 % 3));
                }
            }
            let shuffle = SchedOrder::Shuffle { seed: case };
            for order in [SchedOrder::Fifo, SchedOrder::Reverse, shuffle] {
                let t = trace();
                let prog = c.program(&t, &lines, false);
                run_ok(&mut sim_with(&c.nets, vec![prog], order));
                assert_eq!(
                    *t.borrow(),
                    want,
                    "case {case} {layout:?} {order} delayed {delayed}\n{groups:?}\n{devs:?}\n{lines:?}"
                );
                runs += 1;
            }
        }
    }
    println!("{runs} runs, {known} known lines");
    assert!(runs > 8 * count && known as u64 > 3 * count);
}

#[test]
fn acyclic_networks_settle_to_the_reference() {
    compare_acyclic(60, 0x11bf_0001);
}

#[test]
#[ignore = "long: 10k circuits; run with --release"]
fn acyclic_networks_settle_to_the_reference_long() {
    compare_acyclic(10_000, 0x11bf_1000);
}

// ---- 網の有無 ----

/// 同じネットを、単独の単位と、駆動の無い相手を `rtran` でつないだ網とで動かすと、いつ見ても同じ (強度を含む)。
/// 種類・減衰・遅延・`force`/`release` を混ぜる。遅延のあるネットの `force` だけは、単独の単位と網で予約の扱いが違う
/// (§4.9.6: 網は `release` したビットを遅延なしで書く) ので混ぜない。
fn compare_lone(count: u64, seed: u64) {
    let trireg = |charge| ResKind::Trireg { charge };
    for case in 0..count {
        let mut r = Rng(seed + case * 77);
        let kind = r.pick(&[
            trireg(Small),
            trireg(Medium),
            trireg(Large),
            W,
            ResKind::Tri1,
            ResKind::Wand,
        ]);
        let holds = matches!(kind, ResKind::Trireg { .. });
        // 期限と見る時刻が重ならないように、遅延と減衰は偶数、見るのは奇数の時刻。
        let decay = (holds && r.below(2) == 0).then(|| 2 * r.below(6) as u64);
        let net_delay = (r.below(2) == 0).then(|| DelaySpec {
            rise: 2 + 2 * r.below(4) as u64,
            fall: 2 + 2 * r.below(4) as u64,
            turnoff: None,
        });
        let forces = if net_delay.is_some() { 0 } else { 2 };
        let drive = ds(
            r.pick(&[Weak, Strong, Pull, HighZ]),
            r.pick(&[Weak, Strong, Pull]),
        );
        let steps: Vec<(usize, char, &str, usize)> = (0..14)
            .map(|_| {
                (
                    r.below(8),
                    r.pick(&['0', '1', 'x', 'z', 'z']),
                    r.pick(&["0", "1", "x", "z"]),
                    1 + r.below(4),
                )
            })
            .collect();
        let order = r.pick(&[
            SchedOrder::Fifo,
            SchedOrder::Reverse,
            SchedOrder::Shuffle { seed: case },
        ]);
        let run = |in_net: bool| {
            let spec = Spec::default()
                .sig(SignalKind::Net, L1)
                .sig(SignalKind::Net, L1);
            let mut n = Nets::new(spec.initial());
            let k = n.slot(0, drive);
            let comp = in_net.then_some(0);
            let mut u = Unit::new(kind, ResMode::Strength, 1, 0, 0).taps(&[(k, 0)]);
            (u.decay, u.delay, u.comp) = (decay, net_delay, comp);
            n.units.push(u);
            let mut other = Unit::new(W, ResMode::Strength, 1, 1, 0);
            other.comp = comp;
            n.units.push(other);
            if in_net {
                n.comps
                    .push(vec![(SwitchKind::Tran { resistive: true }, 0, 1, None)]);
            }
            n.forces.push(vec![(0, 0, 1)]);
            let (t, slot) = (trace(), n.slot_sig(k));
            let mut p = vec![];
            for &(op, v, forced, wait) in &steps {
                match op {
                    0 if forces > 0 => p.push(force_str(0, forced)),
                    1 if forces > 0 => p.extend([release(0), show(&t, 0)]),
                    _ => p.push(st1(slot, v)),
                }
                p.extend([delay(1), show(&t, 0)]);
                for _ in 1..wait {
                    p.extend([delay(2), show(&t, 0)]);
                }
                p.push(delay(1));
            }
            p.push(delay(1));
            for _ in 0..12 {
                p.extend([delay(2), show(&t, 0)]);
            }
            run_ok(&mut sim_with(&n, vec![p], order));
            t.borrow().clone()
        };
        assert_eq!(
            run(true),
            run(false),
            "case {case} {kind:?} decay {decay:?} delay {net_delay:?} {drive:?} {order} {steps:?}"
        );
    }
}

#[test]
fn a_net_behaves_the_same_alone_and_in_a_network() {
    compare_lone(3_000, 0x11bf_0002);
}

#[test]
#[ignore = "long: 200k nets; run with --release"]
fn a_net_behaves_the_same_alone_and_in_a_network_long() {
    compare_lone(200_000, 0x11bf_0003);
}

// ---- スナップショット ----

/// 電荷・減衰・遅延・`force` の途中のスナップショットから、同じ Simulation でも新しい Simulation でも同じ続きになる。
#[test]
fn snapshots_in_the_middle_of_network_activity() {
    let names = ["a", "b", "c", "d", "e", "f"];
    let mut done = 0;
    for case in 0..120 {
        let mut r = Rng(0x11bf_0004 + case);
        let groups = [
            (ResKind::Trireg { charge: Small }, "a b"),
            (ResKind::Trireg { charge: Large }, "c d"),
            (W, "e f"),
        ];
        let devs: Vec<String> = (0..7)
            .filter_map(|_| {
                let (a, b) = (r.pick(&names), r.pick(&names));
                let (kind, ctl) = (
                    r.pick(&['n', 'p', 'N', 'P']),
                    r.pick(&["g", "h", "k", "e", "f"]),
                );
                (a != b).then(|| format!("{kind} {a} {b} {ctl}"))
            })
            .collect();
        if devs.is_empty() {
            continue;
        }
        let layout = r.pick(&LAYOUTS);
        let mut c = circuit(&groups, "g h k", "a c e", &devs.join(";"), layout);
        for u in c.nets.units.iter_mut().skip(2) {
            if matches!(u.kind, ResKind::Trireg { .. }) && r.below(2) == 0 {
                u.decay = Some(1 + r.below(6) as u64);
            }
            if r.below(3) == 0 {
                u.delay = Some(DelaySpec::uniform(1 + r.below(4) as u64));
            }
        }
        let forced = ["b", "e"].map(|n| c.place(n));
        let site = forced.map(|(sig, bit)| (sig as u32, bit, 1));
        c.nets.forces.push(site.to_vec());
        let t = trace();
        let mut prog = vec![];
        for _ in 0..25 {
            match r.below(6) {
                0 => prog.push(force_str(0, r.pick(&["01", "10", "xz", "z0"]))),
                1 => prog.push(release(0)),
                _ => {}
            }
            let (name, v) = (
                r.pick(&["g", "h", "k", "a", "c", "e"]),
                r.pick(&['0', '1', 'x', 'z', 'z']),
            );
            prog.extend(c.line(&t, &format!("{name}={v} : a b c d e f"), true));
        }
        let order = r.pick(&[
            SchedOrder::Fifo,
            SchedOrder::Reverse,
            SchedOrder::Shuffle { seed: case },
        ]);
        let mut s = sim_with(&c.nets, vec![prog.clone()], order);
        if !s.run_until(r.below(25) as u64).is_paused() {
            continue; // 本当に発振する回路
        }
        let (snap, sched, before) = (s.snapshot(), s.sched().clone(), s.content_hashes());
        let from = t.borrow().len();
        let end = s.run().reason;
        let (after, rest) = (s.content_hashes(), t.borrow()[from..].to_vec());
        for fresh in [false, true] {
            t.borrow_mut().clear();
            if fresh {
                s = sim_with(&c.nets, vec![prog.clone()], order);
            }
            s.restore(&snap);
            assert!(s.content_hashes() == before && *s.sched() == sched);
            assert_eq!(s.run().reason, end, "case {case}");
            assert_eq!(*t.borrow(), rest, "case {case}");
            assert!(s.content_hashes() == after, "case {case}");
        }
        done += 1;
    }
    assert!(done > 60, "{done}");
}

// ---- トランジスタの乗算器 ----

/// トランジスタの NAND で組む回路。
struct Cmos {
    devs: Vec<String>,
    nodes: Vec<String>,
    /// 電源の名前 (gnd, vdd)。
    supply: (&'static str, &'static str),
}

impl Cmos {
    fn nand(&mut self, a: &str, b: &str) -> String {
        let (gnd, vdd) = self.supply;
        let k = self.nodes.len();
        let (o, m) = (format!("o{k}"), format!("m{k}"));
        self.devs.push(format!(
            "p {vdd} {o} {a}; p {vdd} {o} {b}; n {gnd} {m} {a}; n {m} {o} {b}"
        ));
        self.nodes.extend([o.clone(), m]);
        o
    }
    fn and(&mut self, a: &str, b: &str) -> String {
        let x = self.nand(a, b);
        self.nand(&x, &x)
    }
    /// (和、桁上げ)。
    fn half(&mut self, a: &str, b: &str) -> (String, String) {
        let x = self.nand(a, b);
        let (y, z) = (self.nand(a, &x), self.nand(b, &x));
        (self.nand(&y, &z), x)
    }
    fn full(&mut self, a: &str, b: &str, c: &str) -> (String, String) {
        let (s, x) = self.half(a, b);
        let (s, y) = self.half(&s, c);
        (s, self.nand(&x, &y))
    }
}

/// `n` × `n` ビットの配列の乗算器。電源が端子 (網は段ごと) でも節点 (網は全体で 1 つ) でも、発振とみなされずに
/// 正しい積になる (再実行の上限と、`COMP_FRONT_AFTER` を超えた後の順)。
fn multiplier(n: usize) {
    for supply in [("gnd", "vdd"), ("vss", "vcc")] {
        let mut c = Cmos {
            devs: vec![],
            nodes: vec![],
            supply,
        };
        let mut acc: Vec<String> = (0..n).map(|i| c.and(&format!("a{i}"), "b0")).collect();
        acc.push("zero".into());
        let mut out = vec![acc.remove(0)];
        for j in 1..n {
            let (mut carry, mut next) = ("zero".to_string(), vec![]);
            for (i, a) in acc.iter().enumerate() {
                let p = c.and(&format!("a{i}"), &format!("b{j}"));
                let (s, k) = c.full(a, &p, &carry);
                next.push(s);
                carry = k;
            }
            next.push(carry);
            out.push(next.remove(0));
            acc = next;
        }
        out.extend(acc);
        let inputs: Vec<String> = (0..n)
            .flat_map(|i| [format!("a{i}"), format!("b{i}")])
            .collect();
        let nodes = c.nodes.join(" ");
        let mut groups = vec![(W, &*nodes)];
        if supply.0 == "vss" {
            groups.extend([(ResKind::Supply0, "vss"), (ResKind::Supply1, "vcc")]);
        }
        let max = (1u64 << n) - 1;
        let pairs = [
            (0, 0),
            (max, max),
            (0, max),
            (max, max),
            (max / 3, max),
            (max, max / 3 * 2),
            (1, max),
            (max, 1),
        ];
        let lines: Vec<String> = pairs
            .iter()
            .map(|&(a, b)| {
                let bit = |v: u64, i: usize| v >> i & 1;
                let set: Vec<String> = (0..n)
                    .map(|i| format!("a{i}={} b{i}={}", bit(a, i), bit(b, i)))
                    .collect();
                format!("zero=0 {}: {}", set.join(" "), out.join(" "))
            })
            .collect();
        let lines: Vec<&str> = lines.iter().map(|l| &**l).collect();
        for layout in LAYOUTS {
            let inputs = format!("{} zero", inputs.join(" "));
            let c = circuit(&groups, &inputs, "", &c.devs.join(";"), layout);
            for order in [
                SchedOrder::Fifo,
                SchedOrder::Reverse,
                SchedOrder::Shuffle { seed: 1 },
            ] {
                let t = trace();
                let prog = c.program(&t, &lines, false);
                run_ok(&mut sim_with(&c.nets, vec![prog], order));
                for (got, (a, b)) in t.borrow().iter().zip(pairs) {
                    let want: String = (0..2 * n)
                        .map(|i| if (a * b) >> i & 1 == 1 { '1' } else { '0' })
                        .collect();
                    assert_eq!(*got, want, "{a} * {b} {supply:?} {layout:?} {order}");
                }
            }
        }
    }
}

#[test]
fn transistor_multiplier() {
    multiplier(4);
}

#[test]
#[ignore = "long: 8 x 8 bits; run with --release"]
fn transistor_multiplier_long() {
    multiplier(8);
}
