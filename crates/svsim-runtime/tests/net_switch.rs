//! スイッチ網 (IEEE 1800-2023 §28.8、§28.13、§28.14、§6.6.4 (記憶)。plan M2 §4.9)。
//! test-plan M2-TC28 と §7.2 の固定の網 W-1〜W-12。乱数の網の差分は `net_switch_diff.rs`。

mod net_common;

use net_common::*;
use svsim_logic::strength::Strength::{self, *};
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

type Drv = (u32, DriveStrength, char);

/// ドライバの値と制御の値を与えて、落ち着いた後の全節点の `%v` を求める。
fn settle(
    kinds: &[ResKind],
    sws: &[(SwitchKind, u32, u32, Option<usize>)],
    drivers: &[Drv],
    ctls: &str,
) -> String {
    let mut out = None;
    for order in [
        SchedOrder::Fifo,
        SchedOrder::Reverse,
        SchedOrder::Shuffle { seed: 3 },
    ] {
        let mut n = net(kinds, sws, ctls.len());
        let mut prog = vec![];
        for &(node, s, v) in drivers {
            prog.push(st1(drv(&mut n, node, s), v));
        }
        for (i, c) in ctls.chars().enumerate() {
            prog.push(st1(kinds.len() + i, c));
        }
        let t = trace();
        prog.extend([delay(1), show_all(&t, kinds.len())]);
        run_ok(&mut sim_with(&n, vec![prog], order));
        let s = t.borrow()[0].strip_prefix("1 ").unwrap().to_string();
        assert_eq!(*out.get_or_insert_with(|| s.clone()), s, "{order}");
    }
    out.unwrap()
}

const W: ResKind = ResKind::Wire;

fn pull() -> DriveStrength {
    ds(Pull, Pull)
}
fn weak() -> DriveStrength {
    ds(Weak, Weak)
}

/// test-plan §7.2 の W-1〜W-10、W-12 [V-81、V-86、V-87]。
#[test]
fn fixed_networks() {
    let w = |n: usize| vec![W; n];
    assert_eq!(
        settle(
            &w(5),
            &[
                (TRAN, 0, 1, None),
                (RTRAN, 1, 2, None),
                (RTRAN, 2, 3, None),
                (RTRAN, 3, 4, None)
            ],
            &[(0, ST, '1')],
            ""
        ),
        "St1 St1 Pu1 We1 Me1",
        "W-1"
    );
    assert_eq!(
        settle(
            &[ResKind::Supply1, W, W],
            &[(TRAN, 0, 1, None), (RTRAN, 1, 2, None)],
            &[],
            ""
        ),
        "Su1 St1 Pu1",
        "W-2"
    );
    for (c, want) in [
        ("0", "St1 Pu0"),
        ("1", "St1 St1"),
        ("x", "St1 56X"),
        ("z", "St1 56X"),
    ] {
        let s = [(IF1, 0, 1, Some(0))];
        let d = [(0, ST, '1'), (1, pull(), '0')];
        assert_eq!(settle(&w(2), &s, &d, c), want, "W-3 ctl={c}");
    }
    let d = [(0, ST, '0'), (2, ST, '1')];
    let s = [(TRAN, 0, 1, None), (TRAN, 1, 2, None)];
    assert_eq!(settle(&w(3), &s, &d, ""), "StX StX StX", "W-4");
    let s = [(RTRAN, 0, 1, None), (TRAN, 1, 2, None)];
    assert_eq!(settle(&w(3), &s, &d, ""), "St0 St1 St1", "W-5");
    let s = [(tif(false, false), 0, 1, Some(0))];
    let d = [(0, weak(), '0'), (1, pull(), '1')];
    assert_eq!(settle(&w(2), &s, &d, "x"), "35X Pu1", "W-6");
    let s = [(tif(true, true), 0, 1, Some(0))];
    let d = [(0, ds(Supply, Supply), '1')];
    assert_eq!(settle(&w(2), &s, &d, "x"), "Su1 PuH", "W-7");
    let s = [
        (RTRAN, 0, 1, None),
        (RTRAN, 1, 3, None),
        (TRAN, 0, 2, None),
        (RTRAN, 2, 3, None),
    ];
    let d = [(0, ST, '1')];
    assert_eq!(settle(&w(4), &s, &d, ""), "St1 Pu1 St1 Pu1", "W-8");
    let s = [(IF1, 0, 1, Some(0)), (IF1, 1, 2, Some(1))];
    let d = [(0, ST, '1'), (2, weak(), '0')];
    assert_eq!(settle(&w(3), &s, &d, "xx"), "St1 36X 36X", "W-9");
    // StL = (strong0, highz1) の x (bufif1 のデータ 0・制御 x と同じ値)。
    let d = [(0, ds(Strong, HighZ), 'x'), (1, pull(), '1')];
    assert_eq!(
        settle(&w(2), &[(TRAN, 0, 1, None)], &d, ""),
        "65X 65X",
        "W-10"
    );
    let d = [(0, ST, '0'), (1, pull(), '1')];
    assert_eq!(
        settle(&w(2), &[(RTRAN, 0, 1, None)], &d, ""),
        "St0 PuX",
        "W-12"
    );
}

/// 境界: 自己ループ、源なし、tri0/tri1 の暗黙のドライバ、wand/wor の節点、二重の辺 (強い方)。
#[test]
fn edge_cases() {
    let d = [(0, ST, '1')];
    assert_eq!(settle(&[W], &[(TRAN, 0, 0, None)], &d, ""), "St1");
    assert_eq!(settle(&[W, W], &[(TRAN, 0, 1, None)], &[], ""), "HiZ HiZ");
    assert_eq!(settle(&[W, W], &[(IF1, 0, 1, Some(0))], &d, "0"), "St1 HiZ");
    assert_eq!(
        settle(&[ResKind::Tri1, W], &[(RTRAN, 0, 1, None)], &[], ""),
        "Pu1 We1"
    );
    let s = [(TRAN, 0, 1, None), (TRAN, 1, 2, None), (TRAN, 2, 3, None)];
    let d = [(0, ST, '0'), (3, ST, '1')];
    assert_eq!(
        settle(&[W, ResKind::Wand, ResKind::Wor, W], &s, &d, ""),
        "StX St0 St1 StX"
    );
    let s = [(RTRAN, 0, 1, None), (TRAN, 1, 0, None)];
    assert_eq!(settle(&[W, W], &s, &[(0, ST, '1')], ""), "St1 St1");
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
