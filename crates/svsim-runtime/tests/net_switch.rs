//! スイッチ網 (IEEE 1800-2023 §28.8、§28.13、§28.14、§6.6.4 (記憶)。plan M2 §4.9)。
//! test-plan M2-TC28 と、固定の網 W-1〜W-42 (plan §4.9.7、§13.3)。乱数の網の差分は `net_switch_diff.rs`、時間の進み方
//! (互いに制御し合う回路) は `net_switch_circuits.rs`。

mod net_common;

use net_common::reference::run;
use net_common::*;
use svsim_logic::strength::Strength::{self, *};
use svsim_logic_ref::strength::{RefSVal, RefWired, format_strength, parse_strength};
use svsim_logic_ref::value::RefLogic;
use svsim_logic_ref::{RefNetNode, RefSwitch, RefSwitchKind, settle_network};
use svsim_mir::*;
use svsim_runtime::*;

const TRAN: SwitchKind = SwitchKind::Tran { resistive: false };
const RTRAN: SwitchKind = SwitchKind::Tran { resistive: true };
const fn tif(ctl_high: bool, resistive: bool) -> SwitchKind {
    SwitchKind::Tranif {
        ctl_high,
        resistive,
    }
}
const IF1: SwitchKind = tif(true, false);

/// 1 ビットの節点 (信号 0..n) と制御の変数 (信号 n..n + ctls)、`initial` 1 個の網。スイッチの最後の要素は
/// 制御の変数の番号。
fn net(kinds: &[ResKind], sws: &[(SwitchKind, u32, u32, Option<usize>)], ctls: usize) -> Nets {
    let mut spec = Spec::default();
    for _ in kinds {
        spec = spec.sig(SignalKind::Net, L1);
    }
    for _ in 0..ctls {
        spec = spec.var(L1);
    }
    let mut n = Nets::new(spec.initial());
    for (i, &k) in kinds.iter().enumerate() {
        let mut u = Unit::new(k, ResMode::Strength, 1, i as u32, 0);
        u.comp = Some(0);
        n.units.push(u);
    }
    n.comps.push(
        sws.iter()
            .map(|&(k, a, b, c)| {
                let ctl = c.map(|c| SwitchCtl {
                    sig: sid(kinds.len() + c),
                    elem: None,
                    bit: 0,
                });
                (k, a, b, ctl)
            })
            .collect(),
    );
    n
}

/// 節点 `node` のドライバの枠を足し、枠の信号の番号を返す。
fn drv(n: &mut Nets, node: u32, s: DriveStrength) -> usize {
    let k = n.slot(node, s);
    n.units[node as usize].taps.push((k, 0));
    n.slot_sig(k)
}

/// 全節点の `%v` を 1 行で記録する。
fn show_all(t: &Trace, nodes: usize) -> Step {
    let t = t.clone();
    step(move |cx| {
        let v: Vec<String> = (0..nodes)
            .map(|i| pv(cx.strength_of(sid(i), None, 0)))
            .collect();
        // メンバの 4 値は、強度の値の 4 値と必ず同じ。
        for i in 0..nodes {
            let l = cx.strength_of(sid(i), None, 0).to_logic();
            let want = ["0", "1", "x", "z"][match l {
                svsim_logic::Logic::L0 => 0,
                svsim_logic::Logic::L1 => 1,
                svsim_logic::Logic::X => 2,
                svsim_logic::Logic::Z => 3,
            }];
            assert_eq!(bin(cx.design(), cx.arena(), i), want);
        }
        t.borrow_mut().push(format!("{} {}", cx.now(), v.join(" ")));
        None
    })
}

// ---------------------------------------------------------------------------------------------
// 値の決まった網 (plan §4.9.7 の表と §13.3 の W-13〜W-42)
// ---------------------------------------------------------------------------------------------

const ORDERS: [SchedOrder; 3] = [
    SchedOrder::Fifo,
    SchedOrder::Reverse,
    SchedOrder::Shuffle { seed: 3 },
];

/// 節点の列 (空白で区切る)。`[&||][*電荷/]駆動[!上書き]`: `&` は wand、`|` は wor、`*Me1/HiZ` は電荷 Me1 を持つ trireg、
/// `St1!x` は x で上書き中。
fn nodes_of(s: &str) -> Vec<RefNetNode> {
    s.split_whitespace()
        .map(|t| {
            let (t, forced) = match t.split_once('!') {
                Some((t, v)) => (t, RefLogic::from_char(v.chars().next().unwrap())),
                None => (t, None),
            };
            let (kind, t) = match t.as_bytes()[0] {
                b'&' => (RefWired::Wand, &t[1..]),
                b'|' => (RefWired::Wor, &t[1..]),
                _ => (RefWired::Wire, t),
            };
            let (charge, own) = match t.strip_prefix('*') {
                Some(t) => {
                    let (c, own) = t.split_once('/').unwrap();
                    let c = parse_strength(c);
                    (Some((c.hi().max(-c.lo()), c.to_logic())), own)
                }
                None => (None, t),
            };
            RefNetNode {
                charge,
                forced,
                ..RefNetNode::new(kind, parse_strength(own))
            }
        })
        .collect()
}

/// スイッチの列。`0t1`: `t` = tran、`r` = rtran、`n`/`p` = tranif1/0、`N`/`P` = rtranif1/0 (`0n1:x` は制御 x)。
fn switches_of(s: &str) -> Vec<RefSwitch> {
    s.split_whitespace()
        .map(|t| {
            let (t, ctl) = t.split_once(':').unwrap_or((t, "x"));
            let i = t.find(|c: char| c.is_alphabetic()).unwrap();
            let kind = match t.as_bytes()[i] {
                b't' => RefSwitchKind::Tran,
                b'r' => RefSwitchKind::Rtran,
                b'n' => RefSwitchKind::Tranif1,
                b'p' => RefSwitchKind::Tranif0,
                b'N' => RefSwitchKind::Rtranif1,
                b'P' => RefSwitchKind::Rtranif0,
                c => panic!("{c}"),
            };
            RefSwitch {
                kind,
                a: t[..i].parse().unwrap(),
                b: t[i + 1..].parse().unwrap(),
                ctl: RefLogic::from_char(ctl.chars().next().unwrap()).unwrap(),
            }
        })
        .collect()
}

/// 網の値が `want` になる。電源を節点にした形と端子 (`Rail`) にした形、節点とスイッチの番号を逆にした形、
/// 取り出しの 3 つの順のどれでも同じで、もう一度解いても変わらない。参照モデルの値とも同じ。
#[track_caller]
fn check(id: &str, nodes: &str, sws: &str, want: &str) {
    let (nodes, sws) = (nodes_of(nodes), switches_of(sws));
    let text = |v: &[RefSVal]| {
        let v: Vec<String> = v.iter().map(|&v| format_strength(v)).collect();
        v.join(" ")
    };
    assert_eq!(text(&settle_network(&nodes, &sws)), want, "{id}: reference");
    let n = nodes.len();
    let turned: Vec<RefNetNode> = nodes.iter().rev().copied().collect();
    let turned_sws: Vec<RefSwitch> = sws
        .iter()
        .rev()
        .map(|s| RefSwitch {
            a: n - 1 - s.b,
            b: n - 1 - s.a,
            ..*s
        })
        .collect();
    for rails in [false, true] {
        for order in ORDERS {
            for (when, v) in ["at once", "later", "again"]
                .into_iter()
                .zip(run(&nodes, &sws, rails, order))
            {
                assert_eq!(text(&v), want, "{id}: rails {rails} {order} {when}");
            }
            for mut v in run(&turned, &turned_sws, rails, order).into_iter().take(3) {
                v.reverse();
                assert_eq!(text(&v), want, "{id}: rails {rails} {order} renumbered");
            }
        }
    }
}

/// W-1〜W-12 [V-81、V-85〜V-87]。
#[test]
fn w1_to_w12() {
    check(
        "W-1",
        "St1 HiZ HiZ HiZ HiZ",
        "0t1 1r2 2r3 3r4",
        "St1 St1 Pu1 We1 Me1",
    );
    check("W-2", "Su1 HiZ HiZ", "0t1 1r2", "Su1 St1 Pu1");
    for (c, b) in [("0", "Pu0"), ("1", "St1"), ("x", "56X"), ("z", "56X")] {
        check("W-3", "St1 Pu0", &format!("0n1:{c}"), &format!("St1 {b}"));
    }
    check("W-4", "St0 HiZ St1", "0t1 1t2", "StX StX StX");
    check("W-5", "St0 HiZ St1", "0r1 1t2", "St0 St1 St1");
    check("W-6", "We0 Pu1", "0p1:x", "35X Pu1");
    check("W-7", "Su1 HiZ", "0N1:x", "Su1 PuH");
    check(
        "W-8",
        "St1 HiZ HiZ HiZ",
        "0r1 1r3 0t2 2r3",
        "St1 Pu1 St1 Pu1",
    );
    check("W-9", "St1 HiZ We0", "0n1:x 1n2:x", "St1 36X 36X");
    check("W-10", "StL Pu1", "0t1", "65X 65X");
    check("W-11 off", "*La1/HiZ *Sm0/HiZ", "0n1:0", "La1 Sm0");
    check("W-11 on", "*La1/HiZ *Sm0/HiZ", "0n1:1", "La1 La1");
    check("W-12", "St0 Pu1", "0r1", "St0 PuX");
}

/// W-13〜W-17: 電源は値を中継しない (§28.13) [V-126〜V-128]。
#[test]
fn w13_to_w17_supplies() {
    check("W-13", "St1 Su0 HiZ", "0t1 1t2", "StX Su0 St0");
    check("W-14", "Su1 Su0 HiZ", "0t1 1t2", "Su1 Su0 St0");
    check("W-15", "St1 Su0 HiZ", "0r1 1r2", "St1 Su0 Pu0");
    for (i, want) in [
        ("01", "St1 St0"),
        ("11", "St0 St0"),
        ("x1", "StX St0"),
        ("x0", "StX St1"),
    ] {
        let (a, b) = i.split_at(1);
        check(
            "W-16",
            "Su1 Su0 HiZ HiZ",
            &format!("0p2:{a} 1n2:{a} 0p3:{b} 1n3:{b}"),
            &format!("Su1 Su0 {want}"),
        );
    }
}

/// W-18〜W-29、W-34 の固定の網 [V-84〜V-87、V-111、V-125、V-129〜V-131]。
#[test]
fn w18_to_w34() {
    check("W-18", "*Me1/HiZ *Sm0/HiZ HiZ", "0n1:1 1r2", "Me1 Me1 Sm1");
    check(
        "W-18 off",
        "*Me1/HiZ *Sm1/HiZ HiZ",
        "0n1:0 1r2",
        "Me1 Sm1 Sm1",
    );
    check("W-19", "HiZ HiZ HiZ", "0t1 1t2 2t0", "HiZ HiZ HiZ");
    check("W-19", "St1 We0 HiZ", "0t1 1r2 2r0", "St1 St1 Pu1");
    check("W-20", "St1 &HiZ St0 HiZ", "0t1 1t2 1t3", "StX St0 St0 St0");
    check("W-20", "St1 |HiZ St0 HiZ", "0t1 1t2 1t3", "St1 St1 StX St1");
    check(
        "W-21",
        "St0 &HiZ |HiZ St1",
        "0t1 1t2 2t3",
        "St0 St0 St1 St1",
    );
    check(
        "W-21",
        "St1 &HiZ |HiZ St0",
        "0t1 1t2 2t3",
        "StX StX StX StX",
    );
    check("W-22", "St1 HiZ St0 &HiZ", "0t1 1t2 1t3", "StX StX StX St0");
    check("W-22", "StX &HiZ", "0t1", "StX StX");
    check("W-23", "St0 Pu1 Pu0", "0t1 1n2:x", "St0 St0 650");
    check("W-24", "St1 St1 HiZ", "0n2:x 2p1:x", "St1 St1 StH");
    check("W-25", "SuX HiZ", "0t1", "SuX StX");
    check("W-26a", "St1 HiZ!0 HiZ", "0t1 1t2", "StX St0 St0");
    check("W-26b", "St1 HiZ!z Pu0", "0t1 1t2", "St1 HiZ Pu0");
    check("W-26c", "Pu1 HiZ!x HiZ", "0t1 1r2", "StX StX PuX");
    check("W-26d", "HiZ!1 St0", "0t1", "St1 StX");
    check("W-27", "*Me1/HiZ *Me0/HiZ", "0t1", "MeX MeX");
    check("W-27", "*La1/HiZ *Me0/HiZ", "0r1", "La1 MeX");
    check("W-28", "*La1/HiZ 14X", "0t1", "LaX LaX");
    check("W-29", "*Me1/StH *Sm0/HiZ", "0t1", "261 161");
    check("W-32", "Pu1 Pu0 &HiZ", "0t1 1r2", "PuX PuX We0");
    check("W-33", "HiZ!x &HiZ", "0t1", "StX StX");
    check("W-34", "SuX HiZ *La1/HiZ", "0r1 1r2", "SuX PuX LaX");
}

/// W-40: 双方向のパッド (core –tran– pad –rtran– pullup)。
#[test]
fn w40_pad_with_pullup() {
    for (core, want) in [
        ("HiZ", "We1 We1 Pu1"),
        ("St0", "St0 St0 PuX"),
        ("St1", "St1 St1 Pu1"),
    ] {
        check("W-40", &format!("{core} HiZ Pu1"), "0t1 1r2", want);
    }
    let v = run(
        &nodes_of("StL HiZ Pu1"),
        &switches_of("0t1 1r2"),
        false,
        SchedOrder::Fifo,
    );
    assert_eq!(v[0][1].to_logic(), RefLogic::X);
}

/// W-42 (§4.9.4): 値の変わる電源は節点で、参照モデルと一致する (`Su1` の駆動 [V-111]、`force` 0/1/x/z [V-125])。
#[test]
fn w42_supplies_that_change() {
    let sws = "0t1 1t2 1r3 3n4:x";
    for (g, want) in [
        ("SuX", "StX SuX StX PuX"),
        ("Su0!0", "StX St0 St0 Pu0"),
        ("Su0!1", "St1 St1 St1 Pu1"),
        ("Su0!x", "StX StX StX PuX"),
        ("Su0!z", "St1 HiZ HiZ WeH"),
    ] {
        let nodes = format!("St1 {g} HiZ HiZ We1");
        let v = settle_network(&nodes_of(&nodes), &switches_of(sws));
        let v: Vec<String> = v.into_iter().map(format_strength).collect();
        assert_eq!(v[..4].join(" "), want, "{g}");
        check("W-42", &nodes, sws, &v.join(" "));
    }
}

/// 上書きと `release` の後の値 (`release` の次の文で読める。§4.9.6): W-26 (e)、W-30、W-42 の `release` [V-125]。
#[test]
fn values_after_release() {
    for (id, nodes, sws, want) in [
        ("W-26e", "St1 HiZ!0 HiZ", "0t1 1t2", "St1 St1 St1"),
        ("W-30", "*Me0/HiZ!1 *Sm0/HiZ", "0t1", "Me1 Me1"),
        ("W-30 z", "*Me0/HiZ!z *Sm0/HiZ", "0t1", "MeX MeX"),
        ("W-42", "St1 Su0!1 HiZ", "0t1 1t2", "StX Su0 St0"),
    ] {
        for order in ORDERS {
            let v = run(&nodes_of(nodes), &switches_of(sws), false, order);
            assert_eq!(v.len(), 5);
            for v in &v[3..] {
                let v: Vec<String> = v.iter().map(|&v| format_strength(v)).collect();
                assert_eq!(v.join(" "), want, "{id} {order}");
            }
        }
    }
}

/// 境界: 自己ループ、二重の辺 (強い方)、暗黙の pull。
#[test]
fn edge_cases() {
    check("self loop", "St1", "0t0", "St1");
    check("double edge", "St1 HiZ", "0r1 1t0", "St1 St1");
    check("tri1", "Pu1 HiZ", "0r1", "Pu1 We1");
    check("off", "St1 HiZ", "0n1:0", "St1 HiZ");
}

/// CI の Icarus と照合した静的な設計 (`tests/designs/m2a_switch_{supply,rtran_levels,inv_pair}`) を手で組んだもの。
/// 値は、Icarus に流す前に書かれた予想 (M2-T11b-icarus)。
#[test]
fn icarus_checked_designs() {
    // supply (V1〜V7)。
    check("V4", "St0 Su1 HiZ", "0t1 1t2", "StX Su1 St1");
    check("V5", "St1 Su0 HiZ Pu1", "0t1 1t2 2t3", "StX Su0 St0 St0");
    for (k, m, want) in [
        ("0", "1", "St1 Su0 St0"),
        ("1", "1", "StX Su0 St0"),
        ("x", "1", "StX Su0 St0"),
        ("x", "x", "StX Su0 StL"),
        ("1", "x", "StX Su0 StL"),
        ("1", "0", "StX Su0 HiZ"),
    ] {
        check("V6", "St1 Su0 HiZ", &format!("0n1:{k} 1n2:{m}"), want);
    }
    for (sv, want) in [
        ("Su0", "StX Su0 St0"),
        ("Su1", "St1 Su1 St1"),
        ("HiZ", "St1 St1 St1"),
        ("SuX", "StX SuX StX"),
    ] {
        check("V7", &format!("St1 {sv} HiZ"), "0t1 1t2", want);
    }
    // rtran_levels (V1〜V6)。`~` は 0 と 1 を入れ替える所。
    let z5 = "HiZ HiZ HiZ HiZ HiZ";
    for (v, nv) in [("0", "1"), ("1", "0")] {
        let f = |s: &str| s.replace('v', v).replace('n', nv);
        let c = |id: &str, nodes: &str, sws: &str, want: &str| check(id, &f(nodes), sws, &f(want));
        let line = "0r1 1r2 2r3 3r4 4r5";
        let zs = z5.replace("HiZ", "@");
        let at = |s: String| s.replace('@', "HiZ");
        check(
            "levels V1",
            &at(format!("Su{v} {zs}")),
            line,
            &f("Suv Puv Wev Mev Smv Smv"),
        );
        c("levels V2", "Stn Suv HiZ", "0t1 1r2", "StX Suv Puv");
        check(
            "levels V3",
            &at(format!("We{v} We{nv} @ @ @ @")),
            "0r3 1r2 2r3 3r4 4r5",
            &f("Wev Wen Men Mev Smv Smv"),
        );
        check(
            "levels V4",
            &at(format!("We{v} @ @ @ @ We{nv}")),
            line,
            &f("Wev Mev SmX SmX Men Wen"),
        );
        check(
            "levels V5",
            &at(format!("We{v} @ @")),
            "0r1 1r2 2r0",
            &f("Wev Mev Mev"),
        );
        check(
            "levels V6",
            &at(format!("We{v} @ @ @ @")),
            "0r1 1r2 2r3 3r4 4r2",
            &f("Wev Mev Smv Smv Smv"),
        );
    }
    check("levels V6 z", z5, "0r1 1r2 2r3 3r4 4r2", z5);
    // inv_pair (入力 16 通り)。
    for a in ["0", "1", "x", "z"] {
        for b in ["0", "1", "x", "z"] {
            let out = |i| ["St1", "St0", "StX", "StX"]["01xz".find(i).unwrap()];
            check(
                "inv_pair",
                "Su1 Su0 HiZ HiZ",
                &format!("0p2:{a} 1n2:{a} 0p3:{b} 1n3:{b}"),
                &format!("Su1 Su0 {} {}", out(a), out(b)),
            );
        }
    }
}

const W: ResKind = ResKind::Wire;

fn pull() -> DriveStrength {
    ds(Pull, Pull)
}
fn weak() -> DriveStrength {
    ds(Weak, Weak)
}

/// TC28-1/2 (R-2): 制御の変化と、端子の強度だけの変化で解き直す。網の変化で読み手が起きる。
#[test]
fn resolves_again_on_control_and_strength() {
    let mut n = net(&[W, W], &[(IF1, 0, 1, Some(0))], 1);
    n.spec = n.spec.clone().initial().sens(&[(1, EdgeFilter::Any)]);
    let a = drv(&mut n, 0, ST);
    let p = drv(&mut n, 1, pull());
    let q = drv(&mut n, 1, ST);
    let (t, w) = (trace(), trace());
    let prog = vec![
        st1(a, '1'),
        st1(p, '0'),
        st1(q, 'z'),
        st1(2, '0'),
        delay(1),
        show_all(&t, 2),
        st1(2, '1'),
        delay(1),
        show_all(&t, 2),
        st1(2, 'x'),
        delay(1),
        show_all(&t, 2),
        st1(q, '0'), // Pu0 → St0 (b のドライバの 4 値は 0 のまま)
        delay(1),
        show_all(&t, 2),
        st1(2, '0'),
        delay(1),
        show_all(&t, 2),
    ];
    run_ok(&mut sim(&n, vec![prog, watcher(&w, "b", 1, 0, 8)]));
    assert_eq!(
        *t.borrow(),
        [
            "1 St1 Pu0",
            "2 St1 St1",
            "3 St1 56X",
            "4 StX StX",
            "5 St1 St0"
        ]
    );
    assert_eq!(*w.borrow(), ["0 b=0", "1 b=1", "2 b=x", "4 b=0"]);
}

/// 時刻 0 の前の初期化でも網を解く (§4.12 の 3): pullup の値が最初の文で読め、変化事象は無い (V-118)。
#[test]
fn initialized_before_time_zero() {
    let mut n = net(&[ResKind::Tri1, W], &[(TRAN, 0, 1, None)], 0);
    n.spec = n.spec.clone().initial().sens(&[(1, EdgeFilter::Any)]);
    let (t, w) = (trace(), trace());
    run_ok(&mut sim(
        &n,
        vec![vec![show_all(&t, 2)], watcher(&w, "b", 1, 0, 1)],
    ));
    assert_eq!(*t.borrow(), ["0 Pu1 Pu1"]);
    assert!(w.borrow().is_empty());
}

const fn trireg(charge: Strength) -> ResKind {
    ResKind::Trireg { charge }
}

/// W-11 と TC28-4/5 [V-85]: 大きい容量の電荷が勝ち、切り離しても値は残る (強さは自分の容量)。
#[test]
fn charge_sharing() {
    for (kind, together, after) in [
        (IF1, "La1 La1", "La1 Sm1"),
        // rtranif1: La1 → Me1 (Table 28-8) でも Sm0 に勝つ。
        (tif(true, true), "La1 Me1", "La1 Sm1"),
    ] {
        let mut n = net(&[trireg(Large), trireg(Small)], &[(kind, 0, 1, Some(0))], 1);
        let (a, b) = (drv(&mut n, 0, ST), drv(&mut n, 1, ST));
        let t = trace();
        let prog = vec![
            st1(2, '0'),
            st1(a, '1'),
            st1(b, '0'),
            delay(1),
            show_all(&t, 2),
            st1(a, 'z'),
            st1(b, 'z'),
            delay(1),
            show_all(&t, 2),
            st1(2, '1'),
            delay(1),
            show_all(&t, 2),
            st1(2, '0'),
            delay(1),
            show_all(&t, 2),
        ];
        run_ok(&mut sim(&n, vec![prog]));
        assert_eq!(
            *t.borrow(),
            [
                "1 St1 St0".to_string(),
                "2 La1 Sm0".into(),
                format!("3 {together}"),
                format!("4 {after}")
            ]
        );
    }
}

/// 同じ容量で逆の電荷は x。駆動された側は電荷に勝つ (弱い駆動でも。§6.6.4)。間の wire にも電荷が見える。
#[test]
fn charge_conflict_and_driven_side() {
    let me = trireg(Medium);
    let s = [(IF1, 0, 1, Some(0)), (TRAN, 1, 2, None)];
    let mut n = net(&[me, W, trireg(Large)], &s, 1);
    let (a, b) = (drv(&mut n, 0, ST), drv(&mut n, 2, weak()));
    let t = trace();
    let prog = vec![
        st1(3, '0'),
        st1(a, '0'),
        st1(b, '1'),
        delay(1),
        show_all(&t, 3),
        st1(b, 'z'),
        delay(1),
        show_all(&t, 3), // a = St0、wire と t2 は電荷 La1
        st1(3, 'x'),
        delay(1),
        show_all(&t, 3), // St0 か切断
        st1(3, '1'),
        delay(1),
        show_all(&t, 3), // 全部 St0
        st1(a, 'z'),
        delay(1),
        show_all(&t, 3), // 電荷 0: 大きい方の La0
    ];
    run_ok(&mut sim(&n, vec![prog]));
    assert_eq!(
        *t.borrow(),
        [
            "1 St0 We1 We1",
            "2 St0 La1 La1",
            "3 St0 64X 64X",
            "4 St0 St0 St0",
            "5 La0 La0 La0",
        ]
    );

    let mut n = net(&[me, me], &[(IF1, 0, 1, Some(0))], 1);
    let (a, b) = (drv(&mut n, 0, ST), drv(&mut n, 1, ST));
    let t = trace();
    let prog = vec![
        st1(2, '0'),
        st1(a, '0'),
        st1(b, '1'),
        delay(1),
        st1(a, 'z'),
        st1(b, 'z'),
        delay(1),
        st1(2, '1'),
        delay(1),
        show_all(&t, 2),
    ];
    run_ok(&mut sim(&n, vec![prog]));
    assert_eq!(*t.borrow(), ["3 MeX MeX"]);
}

/// 網の中の trireg の減衰 (§28.16.2、V-84): 網の向こうのドライバが切れた時刻から数え、切れる前なら取り消す。
#[test]
fn decay_in_network() {
    let mut n = net(&[W, trireg(Medium)], &[(TRAN, 0, 1, None)], 0);
    n.units[1].decay = Some(50);
    let a = drv(&mut n, 0, ST);
    let t = trace();
    let prog = vec![
        st1(a, '1'),
        delay(10),
        st1(a, 'z'),
        delay(20),
        show_all(&t, 2),
        st1(a, '0'), // 30: 取り消し
        delay(70),
        st1(a, 'z'), // 100
        delay(49),
        show_all(&t, 2),
        delay(2),
        show_all(&t, 2),
    ];
    run_ok(&mut sim(&n, vec![prog]));
    assert_eq!(*t.borrow(), ["30 Me1 Me1", "149 Me0 Me0", "151 MeX MeX"]);
}

/// 網の単位のネットの遅延 (§4.11): 節点ごとに自分の単位の遅延で変わる。
#[test]
fn net_delay_in_network() {
    let mut n = net(&[W, W], &[(TRAN, 0, 1, None)], 0);
    n.units[1].delay = Some(DelaySpec::uniform(5));
    let a = drv(&mut n, 0, ST);
    let t = trace();
    let prog = vec![
        st1(a, '0'),
        delay(10),
        st1(a, '1'),
        delay(4),
        show_all(&t, 2),
        delay(2),
        show_all(&t, 2),
    ];
    run_ok(&mut sim(&n, vec![prog]));
    assert_eq!(*t.borrow(), ["14 St1 St0", "16 St1 St1"]);
}

/// ベクタの単位: ビットごとに別の節点で、ビットの間は混ざらない。
#[test]
fn vector_units_bitwise() {
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L8)
            .sig(SignalKind::Net, L8)
            .initial(),
    );
    for s in 0..2 {
        let k = n.slot(s, if s == 0 { ST } else { pull() });
        let mut u = Unit::new(W, ResMode::Strength, 8, s, 0).taps(&[(k, 0)]);
        u.comp = Some(0);
        n.units.push(u);
    }
    // a[i] –tran– b[7 - i] (i < 4)、a[i] –rtran– b[7 - i] (i ≥ 4)。
    n.comps.push(
        (0..8)
            .map(|i| (if i < 4 { TRAN } else { RTRAN }, i, 8 + 7 - i, None))
            .collect(),
    );
    let (a, b) = (n.slot_sig(0), n.slot_sig(1));
    let t = trace();
    let t2 = t.clone();
    let prog = vec![
        st(a, 0, 8, 0b0101_0011, 0),
        st(b, 0, 8, 0b1111_1111, 0),
        delay(1),
        step(move |cx| {
            for s in 0..2 {
                let v = bin(cx.design(), cx.arena(), s);
                t2.borrow_mut().push(v);
            }
            None
        }),
    ];
    run_ok(&mut sim(&n, vec![prog]));
    // b[7:4] は a[3:0] の逆順 (St が勝つ)、b[3:0] は rtran の Pu と自分の Pu1 (0 とは衝突)。
    assert_eq!(*t.borrow(), ["01010011", "11001x1x"]);
}

/// 自分の節点が制御の、落ち着かない網は `RT0002` で止まる (plan §4.4 の 3)。
#[test]
fn oscillating_network_hits_limit() {
    // a = St1 –tranif0(b)– b (pulldown): b = 0 → オン → b = 1 → オフ → b = 0 …
    let mut n = net(&[W, W], &[(tif(false, false), 0, 1, Some(0))], 1);
    n.comps[0][0].3 = Some(SwitchCtl {
        sig: sid(1),
        elem: None,
        bit: 0,
    });
    let (a, b) = (drv(&mut n, 0, ST), drv(&mut n, 1, pull()));
    // 初期値 x から: a を z にして b = 0 に落ち着かせてから 1 を入れる。
    let prog = vec![st1(a, 'z'), st1(b, '0'), delay(1), st1(a, '1'), delay(1)];
    let mut s = Simulation::new(
        std::sync::Arc::new(n.build()),
        StepBackend { progs: vec![prog] },
        SimOptions {
            max_delta: 1000,
            ..SimOptions::default()
        },
        Box::new(MemorySink::new()),
    );
    let r = s.run();
    let ExitReason::Error(e) = r.reason else {
        panic!("{:?}", r.reason)
    };
    assert_eq!(e.code().0, "RT0002");
}
