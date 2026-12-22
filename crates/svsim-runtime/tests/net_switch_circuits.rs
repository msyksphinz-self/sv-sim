//! スイッチで組んだ回路の時間の進み方 (plan M2 §4.9.5、§4.9.7、§13.3 の T11b の 7、W-17・W-35〜W-39・W-41)。
//!
//! 同じ回路を、節点ごとに別のネット (スカラ) と、種類ごとに 1 本のベクタ (昇順・逆順) で組み、`fifo`・`reverse`・
//! `shuffle` 20 通りの順で動かす。電源は端子 ([`SwitchTerm::Rail`])。

mod net_common;

use net_common::*;
use svsim_logic::strength::Strength::*;
use svsim_mir::*;
use svsim_runtime::*;

const W: ResKind = ResKind::Wire;

/// 節点の並べ方。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Layout {
    Scalar,
    Up,
    Down,
}

/// 組んだ回路。名前で信号を引く。
struct Circuit {
    nets: Nets,
    /// 節点と入力の (名前、信号、ビット)。
    names: Vec<(String, usize, u32)>,
    /// ドライバの (節点の名前、枠)。
    drivers: Vec<(String, u32)>,
}

/// `groups` = 節点の組 (種類、名前の列)、`inputs` = 入力の変数、`drivers` = 強度 strong のドライバを持つ節点、
/// `devices` = トランジスタ `"<種類> <端子> <端子> <制御>"` の `;` 区切り。種類 `n`/`p` は `tranif1`/`tranif0`、
/// `N`/`P` は `rtranif1`/`rtranif0`。端子 `vdd`/`gnd` は電源。
fn circuit(
    groups: &[(ResKind, &str)],
    inputs: &str,
    drivers: &str,
    devices: &str,
    layout: Layout,
) -> Circuit {
    let mut spec = Spec::default();
    let mut names = vec![];
    for i in inputs.split_whitespace() {
        names.push((i.to_string(), names.len(), 0));
        spec = spec.var(L1);
    }
    let supply = names.len();
    let mut units = vec![];
    for sup in [ResKind::Supply0, ResKind::Supply1] {
        spec = spec.sig(SignalKind::Net, L1);
        let sig = (supply + units.len()) as u32;
        units.push(Unit::new(sup, ResMode::Strength, 1, sig, 0));
    }
    let mut next = supply + 2;
    let mut nodes: Vec<(String, usize)> = vec![]; // (名前, 単位)。番号順 = 単位とビットの順
    for &(kind, group) in groups {
        let mut group: Vec<&str> = group.split_whitespace().collect();
        if layout == Layout::Down {
            group.reverse();
        }
        let each = if layout == Layout::Scalar {
            1
        } else {
            group.len()
        };
        for net in group.chunks(each) {
            spec = spec.sig(SignalKind::Net, VType::int(each as u32, false, true));
            for (bit, name) in net.iter().enumerate() {
                nodes.push((name.to_string(), units.len()));
                names.push((name.to_string(), next, bit as u32));
            }
            let u = Unit::new(kind, ResMode::Strength, each as u32, next as u32, 0);
            units.push(u);
            next += 1;
        }
    }
    let node = |name: &str| nodes.iter().position(|n| n.0 == name);
    let place = |name: &str| {
        let n = names.iter().find(|n| n.0 == name);
        n.map(|n| (n.1, n.2)).unwrap_or_else(|| panic!("{name}"))
    };

    // 網 = 節点どうしのスイッチと、同じ単位のビットでつながった成分。
    let devs: Vec<Vec<&str>> = devices
        .split(';')
        .map(|d| d.split_whitespace().collect())
        .collect();
    let mut comp: Vec<usize> = nodes.iter().map(|n| n.1).collect();
    for d in &devs {
        if let (Some(a), Some(b)) = (node(d[1]), node(d[2])) {
            let (keep, gone) = (comp[a].min(comp[b]), comp[a].max(comp[b]));
            for c in &mut comp {
                if *c == gone {
                    *c = keep;
                }
            }
        }
    }
    let mut ids = comp.clone();
    ids.sort_unstable();
    ids.dedup();
    let comp: Vec<usize> = comp.iter().map(|c| ids.binary_search(c).unwrap()).collect();
    let mut nets = Nets::new(spec.initial());
    nets.comps = vec![vec![]; ids.len()];
    for d in &devs {
        let c = comp[node(d[1]).or(node(d[2])).unwrap()];
        let term = |name: &str| match name {
            "gnd" => rail(0, 0),
            "vdd" => rail(1, 0),
            _ => {
                let i = node(name).unwrap_or_else(|| panic!("{name}"));
                (0..i).filter(|&j| comp[j] == c).count() as u32
            }
        };
        let kind = SwitchKind::Tranif {
            ctl_high: d[0].eq_ignore_ascii_case("n"),
            resistive: d[0] == "N" || d[0] == "P",
        };
        let (sig, bit) = place(d[3]);
        let ctl = Some(SwitchCtl {
            sig: sid(sig),
            elem: None,
            bit,
        });
        nets.comps[c].push((kind, term(d[1]), term(d[2]), ctl));
    }
    for (i, n) in nodes.iter().enumerate() {
        units[n.1].comp = Some(comp[i] as u32);
    }
    let mut slots = vec![];
    for name in drivers.split_whitespace() {
        let (sig, bit) = place(name);
        let k = nets.slot(sig as u32, ST);
        nets.slots[k as usize].bits = Some((bit, bit + 1));
        units[nodes[node(name).unwrap()].1].taps.push((k, 0));
        slots.push((name.to_string(), k));
    }
    nets.units = units;
    Circuit {
        nets,
        names,
        drivers: slots,
    }
}

impl Circuit {
    /// 1 行を実行するステップ: `名前=値` (入力の変数かドライバ) を順に書き、`#1` 進め、`: 名前...` の値を記録する。
    fn line(&self, t: &Trace, line: &str, strengths: bool) -> Vec<Step> {
        let (set, get) = line.split_once(':').unwrap_or((line, ""));
        let mut prog = vec![];
        for s in set.split_whitespace() {
            let (name, v) = s.split_once('=').unwrap();
            let v = v.chars().next().unwrap();
            let sig = match self.drivers.iter().find(|d| d.0 == name) {
                Some(d) => self.nets.slot_sig(d.1),
                None => self.names.iter().find(|n| n.0 == name).unwrap().1,
            };
            prog.push(st1(sig, v));
        }
        prog.push(delay(1));
        let get: Vec<(usize, u32)> = get
            .split_whitespace()
            .map(|g| {
                let n = self.names.iter().find(|n| n.0 == g).unwrap();
                (n.1, n.2)
            })
            .collect();
        let t = t.clone();
        prog.push(step(move |cx| {
            let text = |&(sig, bit): &(usize, u32)| {
                if strengths {
                    return pv(cx.strength_of(sid(sig), None, bit)) + " ";
                }
                let v = bin(cx.design(), cx.arena(), sig);
                v.chars().rev().nth(bit as usize).unwrap().to_string()
            };
            let s: String = get.iter().map(text).collect();
            if !s.is_empty() {
                t.borrow_mut().push(s.trim_end().to_string());
            }
            None
        }));
        prog
    }

    fn program(&self, t: &Trace, lines: &[&str], strengths: bool) -> Vec<Step> {
        lines
            .iter()
            .flat_map(|l| self.line(t, l, strengths))
            .collect()
    }

    /// 全部の順で走らせ、記録した値の列を `check` に渡す。
    fn run(&self, lines: &[&str], strengths: bool, check: impl Fn(&[String], SchedOrder)) {
        for order in orders() {
            let t = trace();
            let prog = self.program(&t, lines, strengths);
            run_ok(&mut sim_with(&self.nets, vec![prog], order));
            check(&t.borrow(), order);
        }
    }
}

fn orders() -> impl Iterator<Item = SchedOrder> {
    [SchedOrder::Fifo, SchedOrder::Reverse]
        .into_iter()
        .chain((0..20).map(|seed| SchedOrder::Shuffle { seed }))
}

const LAYOUTS: [Layout; 3] = [Layout::Scalar, Layout::Up, Layout::Down];

/// 弱いインバータ (Pu) のたすき掛け (q、qb) と、書き込みのトランジスタ。
const CELL: &str = "P vdd q qb; N gnd q qb; P vdd qb q; N gnd qb q; n bl q wl; n blb qb wl";
const BIT_LINE: ResKind = ResKind::Trireg { charge: Medium };

/// `q qb` が互いに逆。
fn complementary(s: &str) -> bool {
    s == "01" || s == "10"
}

/// W-35 (a): たすき掛けのインバータの両側を同じ値にして、同時に放す。落ち着き、その後の書き込みと保持も正しい。
#[test]
fn cross_coupled_inverters_settle() {
    for layout in LAYOUTS {
        let c = circuit(&[(W, "q qb bl blb")], "wl", "bl blb", CELL, layout);
        for both in ["1", "0"] {
            let start = format!("bl={both} blb={both} wl=1: q qb");
            let lines = [
                &start,
                "wl=0: q qb",
                "bl=0 blb=1 wl=1: q qb",
                "wl=0: q qb",
                "bl=1 blb=0: q qb",
                "wl=1: q qb",
                "wl=0: q qb",
            ];
            c.run(&lines, false, |v, order| {
                assert_eq!(v[0], both.repeat(2), "{layout:?} {order}");
                assert!(complementary(&v[1]), "{layout:?} {order} {v:?}");
                assert_eq!(v[2..], ["01", "01", "01", "10", "10"], "{layout:?} {order}");
            });
        }
    }
}

/// W-35 (b): トランジスタの NAND の SR ラッチ、S = R = 0 → 1。
#[test]
fn nand_latch_settles() {
    let devs = "p vdd q s; p vdd q qb; n gnd m1 s; n m1 q qb; \
                p vdd qb r; p vdd qb q; n gnd m2 r; n m2 qb q";
    for layout in LAYOUTS {
        let c = circuit(&[(W, "q qb m1 m2")], "s r", "", devs, layout);
        let lines = [
            "s=0 r=0: q qb",
            "s=1 r=1: q qb",
            "r=0: q qb",
            "r=1: q qb",
            "s=0: q qb",
            "s=1: q qb",
        ];
        c.run(&lines, false, |v, order| {
            assert_eq!(v[0], "11");
            assert!(complementary(&v[1]), "{layout:?} {order} {v:?}");
            assert_eq!(v[2..], ["01", "01", "10", "10"], "{layout:?} {order}");
        });
    }
}

/// W-35 (c): 等化トランジスタつきの SRAM の列 (ビット線は trireg)。両側に 0 を書いて閉じる → 書き込み →
/// プリチャージと等化 → 読み出し。
#[test]
fn sram_column_with_equalizer() {
    let devs = format!("{CELL}; n bl blb eq; P vdd bl pc; P vdd blb pc");
    for layout in LAYOUTS {
        let groups = [(W, "q qb"), (BIT_LINE, "bl blb")];
        let c = circuit(&groups, "wl eq pc", "bl blb", &devs, layout);
        let mut lines = vec!["eq=0 pc=1 bl=0 blb=0 wl=1: q qb", "wl=0: q qb"];
        for write in ["bl=1 blb=0 wl=1", "bl=0 blb=1 wl=1"] {
            lines.extend([
                write,
                "wl=0",
                "bl=z blb=z: q qb",
                "pc=0 eq=1: bl blb",
                "pc=1 eq=0: q qb bl blb",
                "wl=1: q qb bl blb",
                "wl=0: q qb",
            ]);
        }
        c.run(&lines, false, |v, order| {
            assert_eq!(v[0], "00");
            assert!(complementary(&v[1]), "{layout:?} {order} {v:?}");
            assert_eq!(
                v[2..],
                [
                    "10", "11", "1011", "1010", "10", //
                    "01", "11", "0111", "0101", "01"
                ],
                "{layout:?} {order}"
            );
        });
    }
}

/// W-17: インバータの 3 段の鎖、入力 x → 0 → 1 (電源は値を中継しない) [V-128]。
#[test]
fn w17_inverter_chain() {
    let devs = "p vdd a i; n gnd a i; p vdd b a; n gnd b a; p vdd c b; n gnd c b";
    for layout in LAYOUTS {
        let c = circuit(&[(W, "a b c")], "i", "", devs, layout);
        let lines = ["i=x: a b c", "i=0: a b c", "i=1: a b c"];
        c.run(&lines, false, |v, _| assert_eq!(v, ["xxx", "101", "010"]));
    }
}

/// W-36: 伝送ゲートのラッチ (帰還つき)。取り込み、閉じる、閉じたまま d を変える、開く。
#[test]
fn w36_transmission_gate_latch() {
    let devs = "p vdd gb g; n gnd gb g; n d n g; p d n gb; p vdd q n; n gnd q n; \
                p vdd fb q; n gnd fb q; n fb n gb; p fb n g";
    for layout in LAYOUTS {
        let c = circuit(&[(W, "d n gb q fb")], "g", "d", devs, layout);
        let lines = ["d=1 g=1: n q", "g=0: n q", "d=0: n q", "g=1: n q"];
        c.run(&lines, false, |v, order| {
            assert_eq!(v, ["10", "10", "10", "01"], "{layout:?} {order}");
        });
    }
}

/// W-37: 弱いインバータの SRAM。書き込み → 保持 → プリチャージ → 切る → 読み出し → 反転の書き込み。
#[test]
fn w37_sram_with_weak_inverters() {
    let devs = format!("{CELL}; P vdd bl pc; P vdd blb pc");
    for layout in LAYOUTS {
        let groups = [(W, "q qb"), (BIT_LINE, "bl blb")];
        let c = circuit(&groups, "wl pc", "bl blb", &devs, layout);
        let lines = [
            "pc=1 wl=0: q qb",
            "bl=1 blb=0 wl=1: q qb",
            "wl=0: q qb",
            "bl=z blb=z pc=0: bl blb",
            "pc=1: bl blb",
            "wl=1: bl blb q qb",
            "wl=0: q qb",
            "bl=0 blb=1 wl=1: q qb",
            "wl=0 bl=z blb=z: q qb",
            "pc=0: q qb",
            "wl=1: q qb", // プリチャージを切らずに読むと、セルの 0 側 (Pu) と衝突する
        ];
        c.run(&lines, true, |v, order| {
            assert_eq!(
                v[..10],
                [
                    "PuX PuX",
                    "St1 St0",
                    "Pu1 Pu0",
                    "Pu1 Pu1",
                    "Me1 Me1",
                    "Pu1 Pu0 Pu1 Pu0",
                    "Pu1 Pu0",
                    "St0 St1",
                    "Pu0 Pu1",
                    "Pu0 Pu1"
                ],
                "{layout:?} {order}"
            );
            assert!(v[10].contains('X'), "{layout:?} {order} {v:?}");
        });
    }
}

/// W-38: `tranif` (St) のインバータの SRAM への書き込みは x のまま (St どうしの衝突。強度モデルの帰結)。
#[test]
fn w38_sram_with_strong_inverters() {
    let devs = CELL.replace('P', "p").replace('N', "n");
    for layout in LAYOUTS {
        let c = circuit(&[(W, "q qb bl blb")], "wl", "bl blb", &devs, layout);
        let lines = ["wl=0: q qb", "bl=1 blb=0 wl=1: q qb", "wl=0: q qb"];
        c.run(&lines, false, |v, _| assert_eq!(v, ["xx", "xx", "xx"]));
    }
}

/// W-39: プリチャージした trireg と内部の trireg の電荷の共有 → 切る → 放電 [V-85]。
#[test]
fn w39_dynamic_gate() {
    let groups = [(BIT_LINE, "p"), (ResKind::Trireg { charge: Small }, "m")];
    let devs = "p vdd p pc; n p m s; n m gnd d";
    for layout in LAYOUTS {
        let c = circuit(&groups, "pc s d", "", devs, layout);
        let lines = [
            "s=0 d=1 pc=0",
            "d=0 pc=1: p m",
            "s=1: p m",
            "s=0: p m",
            "d=1: p m",
            "s=1: p m",
            "d=0 s=0: p m",
        ];
        c.run(&lines, true, |v, _| {
            let want = [
                "Me1 Sm0", "Me1 Me1", "Me1 Sm1", "Me1 St0", "St0 St0", "Me0 Sm0",
            ];
            assert_eq!(v, want);
        });
    }
}

/// W-41: 許可つきのリング (NAND + インバータ 2 段)、en = x → 0 → 1: x、確定、`RT0002`。
#[test]
fn w41_ring_oscillator() {
    let devs = "p vdd a en; p vdd a c; n gnd m en; n m a c; \
                p vdd b a; n gnd b a; p vdd c b; n gnd c b";
    let lines = ["en=x: a b c", "en=0: a b c", "en=1: a b c"];
    for layout in LAYOUTS {
        let c = circuit(&[(W, "a b c m")], "en", "", devs, layout);
        for order in orders() {
            let t = trace();
            let mut s = Simulation::new(
                std::sync::Arc::new(c.nets.build()),
                StepBackend {
                    progs: vec![c.program(&t, &lines, false)],
                },
                SimOptions {
                    sched_order: order,
                    max_delta: 2_000,
                    ..SimOptions::default()
                },
                Box::new(MemorySink::new()),
            );
            let r = s.run();
            let ExitReason::Error(e) = r.reason else {
                panic!("{:?}", r.reason)
            };
            assert_eq!(e.code(), codes::RT0002);
            assert_eq!(*t.borrow(), ["xxx", "101"], "{layout:?} {order}");
        }
    }
}

/// §4.9.3: `wor` と制御 x のスイッチ 17 個の部分は総当たりをせず、注記 `RT0020` を網ごとに 1 回だけ出す。
#[test]
fn enumeration_limit_is_reported_once() {
    for (k, notes) in [(4, 0), (17, 1)] {
        let names: Vec<String> = (0..=k).map(|i| format!("n{i}")).collect();
        let devs: Vec<String> = (0..k).map(|i| format!("n n{i} n{} u", i + 1)).collect();
        let groups = [(ResKind::Wor, &*names.join(" "))];
        let c = circuit(&groups, "u", "n0", &devs.join(";"), Layout::Up);
        let t = trace();
        let lines = ["u=x n0=1", "n0=0", "n0=1"].map(|l| format!("{l}: n0 n{k}"));
        let lines: Vec<&str> = lines.iter().map(|l| l.as_str()).collect();
        let sink = MemorySink::new();
        let mut s = Simulation::new(
            std::sync::Arc::new(c.nets.build()),
            StepBackend {
                progs: vec![c.program(&t, &lines, false)],
            },
            SimOptions::default(),
            Box::new(sink.clone()),
        );
        run_ok(&mut s);
        assert_eq!(*t.borrow(), ["1x", "0x", "1x"]);
        let d = sink.diags();
        assert_eq!(d.len(), notes, "{k}");
        assert!(d.iter().all(|d| d.code == codes::RT0020));
    }
}
