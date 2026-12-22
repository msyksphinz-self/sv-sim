//! スイッチで組んだ回路の時間の進み方 (plan M2 §4.9.5、§4.9.7、§13.3 の T11b の 7、W-17・W-35〜W-39・W-41)。
//!
//! 同じ回路を、節点ごとに別のネット (スカラ) と、種類ごとに 1 本のベクタ (昇順・逆順) で組み、`fifo`・`reverse`・
//! `shuffle` 20 通りの順で動かす。電源は端子 ([`SwitchTerm::Rail`])。

mod net_common;

use net_common::circuit::*;
use net_common::*;
use svsim_logic::strength::Strength::*;
use svsim_mir::*;
use svsim_runtime::*;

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

// ---- 帰還がゲート・連続代入を通る回路 (`sched.rs` の `COMP_FRONT_AFTER`) ----

/// 帰還の素子。
#[derive(Clone, Copy, Debug)]
enum Feedback {
    /// `not (pull0, pull1) (q, qb);`
    Gate,
    /// `assign (pull0, pull1) q = ~qb;`
    Assign,
}

/// 全体を実行する上限 (`max_delta`)。[`Feedback::Assign`] のプロセスの長さより短いこと。
const FEW: u64 = 1_000;

/// [`Circuit`] に、`(出力, 入力)` のインバータを足して実行する: (記録した値、終わり方)。
fn run_feedback(
    mut c: Circuit,
    inverters: &[(&str, &str)],
    feedback: Feedback,
    lines: &[&str],
    order: SchedOrder,
) -> (Vec<String>, ExitReason) {
    let t = trace();
    let mut assigns = vec![];
    for &(out, inp) in inverters {
        match feedback {
            Feedback::Gate => c.not_gate(out, inp),
            Feedback::Assign => assigns.push((c.pull_slot(out), c.place(inp))),
        }
    }
    for (_, inp) in &assigns {
        c.nets.spec = c.nets.spec.clone().initial();
        c.nets.spec = c.nets.spec.clone().sens(&[(inp.0 as u32, EdgeFilter::Any)]);
    }
    let mut progs = vec![c.program(&t, lines, false)];
    for (i, &(k, (sig, bit))) in assigns.iter().enumerate() {
        let slot = c.nets.slot_sig(k);
        // 入力を読んで書き、次の変化を待つ。
        let eval = step(move |cx| {
            let v = bin(cx.design(), cx.arena(), sig);
            let v = match v.chars().rev().nth(bit as usize).unwrap() {
                '0' => '1',
                '1' => '0',
                _ => 'x',
            };
            let (a, b) = bit_of(v);
            put(cx, slot, 0, 1, a, b);
            Some(Suspend::Wait {
                sens: SensId::from_u32(i as u32),
            })
        });
        progs.push(vec![eval; 3 * FEW as usize]);
    }
    let mut s = Simulation::new(
        std::sync::Arc::new(c.nets.build()),
        StepBackend { progs },
        SimOptions {
            sched_order: order,
            max_delta: FEW,
            ..SimOptions::default()
        },
        Box::new(MemorySink::new()),
    );
    let reason = s.run().reason;
    let v = t.borrow().clone();
    (v, reason)
}

/// W-35 のゲート版と連続代入版: 両側を 1 (0) にして同時に放しても落ち着き、その後の書き込みと保持も正しい。
/// `fifo` では、網の解決が 2 つのインバータの後に回ると、どちらも古い値を読んで同時に反転し続ける。
#[test]
fn feedback_through_gates_and_assigns_settles() {
    const PASS: &str = "n bl q wl; n blb qb wl";
    for layout in LAYOUTS {
        for feedback in [Feedback::Gate, Feedback::Assign] {
            for groups in [&[(W, "q qb"), (W, "bl blb")][..], &[(W, "q qb bl blb")]] {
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
                    for order in orders() {
                        let c = circuit(groups, "wl", "bl blb", PASS, layout);
                        let nots = [("q", "qb"), ("qb", "q")];
                        let (v, end) = run_feedback(c, &nots, feedback, &lines, order);
                        let what = format!("{layout:?} {feedback:?} {order} {v:?}");
                        assert_eq!(end, ExitReason::NoEvents, "{what}");
                        assert_eq!(v[0], both.repeat(2), "{what}");
                        assert!(complementary(&v[1]), "{what}");
                        assert_eq!(v[2..], ["01", "01", "01", "10", "10"], "{what}");
                    }
                }
            }
        }
    }
}

/// 帰還がゲート・連続代入を通る本当の発振 (奇数段のリング) は、どの順でも `RT0002` で止まる。
#[test]
fn ring_through_gates_and_assigns_stops() {
    for layout in LAYOUTS {
        for feedback in [Feedback::Gate, Feedback::Assign] {
            for order in orders() {
                let c = circuit(&[(W, "a b c d")], "en", "d", "n d a en", layout);
                let nots = [("b", "a"), ("c", "b"), ("a", "c")];
                let lines = ["d=0 en=1: a b c", "en=0: a b c"];
                let (v, end) = run_feedback(c, &nots, feedback, &lines, order);
                let what = format!("{layout:?} {feedback:?} {order} {v:?}");
                assert_eq!(v, ["010"], "{what}");
                let ExitReason::Error(e) = end else {
                    panic!("{what} {end:?}")
                };
                assert_eq!(e.code(), codes::RT0002, "{what}");
            }
        }
    }
}

/// 自分を起こし続ける網 (リング) も Active を占めない: 同じ時刻に、長い手渡しの後で他のプロセスが止められる。
#[test]
fn a_busy_network_does_not_starve_the_others() {
    let devs = "p vdd a en; p vdd a c; n gnd m en; n m a c; \
                p vdd b a; n gnd b a; p vdd c b; n gnd c b";
    for layout in [Layout::Up, Layout::Down] {
        let mut c = circuit(&[(W, "a b c m")], "en i0 i1", "", devs, layout);
        let (en, i0, i1) = (c.place("en").0, c.place("i0").0, c.place("i1").0);
        // 2 つのプロセスが 100 回ずつ手渡した後で en = 0。
        c.nets.spec = c.nets.spec.clone().initial().initial();
        for i in [i0, i1] {
            c.nets.spec = c.nets.spec.clone().sens(&[(i as u32, EdgeFilter::Any)]);
        }
        let pass = |s: usize, out: usize| {
            let flip = step(move |cx| {
                let v = bin(cx.design(), cx.arena(), out);
                put(cx, out, 0, 1, u64::from(v != "1"), 0);
                None
            });
            std::iter::repeat_n([wait(s), flip], 100).flatten()
        };
        let mut second: Vec<Step> = pass(0, i1).collect();
        second.push(st1(en, '0'));
        let t = trace();
        let lines = ["en=0: a b c", "en=1 i0=1: a b c"];
        let progs = vec![c.program(&t, &lines, false), second, pass(1, i0).collect()];
        run_ok(&mut sim(&c.nets, progs));
        assert_eq!(*t.borrow(), ["101", "101"], "{layout:?}");
    }
}

/// 減衰した電荷がつながった相手から戻る節点は、最後の値だけが見える (x も、x → 1 の posedge も起きない。§6.6.4、
/// §28.16.2)。遅延のあるネットでも、番号の順・実行順によらず同じ。
#[test]
fn decayed_charge_restored_by_a_neighbor_has_no_glitch() {
    let small = ResKind::Trireg { charge: Small };
    let large = ResKind::Trireg { charge: Large };
    for (delayed, want) in [(false, ["1 a=1", "29 a=x"]), (true, ["3 a=1", "29 a=x"])] {
        for order in orders() {
            let groups = [(small, "a"), (large, "b")];
            let mut c = circuit(&groups, "g", "b", "n a b g", Layout::Scalar);
            let a = c.place("a").0;
            let of = |u: &&mut Unit| u.members[0].0 == a as u32;
            let unit = c.nets.units.iter_mut().find(of).unwrap();
            unit.decay = Some(10);
            unit.delay = delayed.then(|| DelaySpec::uniform(2));
            c.nets.spec = (c.nets.spec.clone().initial()).sens(&[(a as u32, EdgeFilter::Any)]);
            let t = trace();
            // 6 から保持し、16 に減衰する (b の電荷 1 が戻る)。
            let mut prog = c.program(&t, &["", "g=1 b=1"], false);
            prog.extend([delay(4), st1(c.nets.slot_sig(0), 'z'), delay(13)]);
            let g = c.place("g").0;
            prog.push(step(move |cx| {
                assert_eq!(pv(cx.strength_of(sid(a), None, 0)), "La1");
                None
            }));
            // 19 に b から駆動し直し、切り離して保持させると、10 後に x になる。
            let b = c.nets.slot_sig(0);
            prog.extend([st1(b, '1'), delay(0), st1(g, '0')]);
            run_ok(&mut sim_with(
                &c.nets,
                vec![prog, watcher(&t, "a", a, 0, 9)],
                order,
            ));
            assert_eq!(*t.borrow(), want, "{order} delayed {delayed}");
        }
    }
}
