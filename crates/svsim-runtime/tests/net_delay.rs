//! 遅延: 選び方・慣性・遅延 0・ネットの遅延 (IEEE 1800-2023 §10.3.3、§28.16、Table 28-9 (記憶)。
//! plan M2 §4.11、§5.4、R-1、m-9。test-plan M2-TC25)。

mod net_common;

use net_common::*;
use svsim_logic::Logic;
use svsim_logic::strength::Strength::*;
use svsim_mir::*;
use svsim_runtime::*;

fn spec3(rise: u64, fall: u64, turnoff: Option<u64>) -> DelaySpec {
    DelaySpec {
        rise,
        fall,
        turnoff,
    }
}

/// TC25-1 (Table 28-9、V-101)。
#[test]
fn scalar_selection() {
    let sel = |d: DelaySpec| {
        [Logic::L0, Logic::L1, Logic::Z, Logic::X].map(|v| select_delay_scalar(&d, v))
    };
    assert_eq!(sel(spec3(2, 3, Some(4))), [3, 2, 4, 2]);
    assert_eq!(sel(spec3(2, 3, None)), [3, 2, 2, 2]);
    assert_eq!(sel(spec3(7, 6, Some(1))), [6, 7, 1, 1]);
    assert_eq!(sel(DelaySpec::uniform(5)), [5; 4]);
}

/// TC25-2 (§10.3.3、V-99)。
#[test]
fn vector_selection() {
    let d = spec3(2, 3, Some(4));
    let sel = |o: [u64; 2], n: [u64; 2]| {
        select_delay_vector(&d, ValueRef::new(L4, &o), ValueRef::new(L4, &n))
    };
    assert_eq!(sel([1, 0], [0, 0]), 3);
    assert_eq!(sel([0, 0], [1, 0]), 2);
    assert_eq!(sel([1, 0], [0, 0xf]), 4);
    assert_eq!(sel([0, 0], [0b101, 0b100]), 2);
    assert_eq!(sel([0, 0xf], [0, 0]), 3);
    assert_eq!(sel([0xf, 0xf], [0, 0]), 3);
    // 一部だけ z は rise。
    assert_eq!(sel([1, 0], [0, 0x7]), 2);
}

/// 遅延付きの駆動のステップ (幅 `w` ≤ 64 の全体)。
fn dd(sig: usize, w: u32, a: u64, b: u64, delays: &[u64]) -> Step {
    let ds = delays.to_vec();
    step(move |cx| {
        let p = ResolvedPlace {
            width: w,
            ..ResolvedPlace::whole(cx.design(), sid(sig))
        };
        cx.drive_delayed(p, ValueRef::new(VType::int(w, false, true), &[a, b]), &ds)
            .unwrap();
        None
    })
}

fn net1() -> Spec {
    Spec::default()
        .sig(SignalKind::Net, L1)
        .initial()
        .initial()
        .sens(&[(0, EdgeFilter::Any)])
}

/// TC25-3: 慣性 (V-99、V-115)。`assign #5 y = a | b;` 相当の評価の列。
#[test]
fn inertial() {
    let t = trace();
    let e = |v| dd(0, 1, v, 0, &[5]);
    let prog = vec![
        e(0),
        delay(20),
        e(1),
        delay(2),
        e(1), // 予約中と同じ → 25 のまま
        delay(18),
        e(0), // 40: 45 に 0
        delay(2),
        e(1), // 42: 取り消し、今の出力と同じ → 予約しない
        step(|cx| {
            assert_eq!(cx.now(), 42);
            None
        }),
        delay(18),
        e(0), // 60
        delay(10),
        e(1), // 70
    ];
    let mut s = sim(&Nets::new(net1()), vec![prog, watcher(&t, "y", 0, 0, 9)]);
    let r = run_ok(&mut s);
    assert_eq!(*t.borrow(), ["5 y=0", "25 y=1", "65 y=0", "75 y=1"]);
    assert_eq!(r.time, 75);
    assert_eq!(s.sched().pending().live(), 0);
}

/// TC25-6: 取り消した予約だけのスロットは実行せず、終わりの時刻を延ばさない。
#[test]
fn cancelled_event_does_not_extend_time() {
    let mut s = sim(
        &Nets::new(net1()),
        vec![
            vec![
                st1(0, '0'),
                dd(0, 1, 1, 0, &[100]),
                delay(1),
                dd(0, 1, 0, 0, &[100]),
            ],
            vec![],
        ],
    );
    assert_eq!(run_ok(&mut s).time, 1);
    assert_eq!(bin(s.design(), s.arena(), 0), "0");
}

/// TC25-4 (m-9): 遅延 0 は遅延なしと同じで、予約の表に入らない。値で選ばれた遅延だけが 0 のときも
/// その場で反映する。
#[test]
fn zero_delay() {
    let t = trace();
    let prog = vec![
        dd(0, 1, 1, 0, &[0]),
        show(&t, 0),
        dd(0, 1, 0, 0, &[0, 0, 0]),
        show(&t, 0),
        step(|cx| {
            assert_eq!(cx.mode(), CtxMode::Normal);
            None
        }),
        // #(0, 5): 1 はすぐ、0 は 5 後。
        dd(0, 1, 1, 0, &[0, 5]),
        show(&t, 0),
        dd(0, 1, 0, 0, &[0, 5]),
        show(&t, 0),
        delay(5),
        delay(1),
        show(&t, 0),
    ];
    let mut s = sim(&Nets::new(net1()), vec![prog, vec![]]);
    run_ok(&mut s);
    assert_eq!(
        *t.borrow(),
        ["0 1/St1", "0 0/St0", "0 1/St1", "0 1/St1", "6 0/St0"]
    );
}

/// 同じネットの別々の部分代入は、別々に予約する。ベクタの葉は §10.3.3 の規則。
#[test]
fn part_drivers_are_independent() {
    let n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L8)
            .initial()
            .initial()
            .sens(&[(0, EdgeFilter::Any)]),
    );
    let t = trace();
    let part = |lo: u32, v: u64, b: u64| {
        step(move |cx| {
            let p = ResolvedPlace {
                bit_lo: lo,
                width: 4,
                ..ResolvedPlace::whole(cx.design(), sid(0))
            };
            cx.drive_delayed(p, ValueRef::new(L4, &[v, b]), &[2, 3, 4])
                .unwrap();
            None
        })
    };
    let prog = vec![
        part(0, 5, 0),
        part(4, 0, 0),
        delay(10),
        part(0, 0, 0xf),
        part(4, 9, 0),
    ];
    run_ok(&mut sim(&n, vec![prog, watcher(&t, "n", 0, 0, 9)]));
    assert_eq!(
        *t.borrow(),
        [
            "2 n=xxxx0101",
            "3 n=00000101",
            "12 n=10010101",
            "14 n=1001zzzz"
        ]
    );
}

/// TC25-5 (V-100): `wire #3 w; assign #2 w = a;` は 2 + 3 = 5。`Res4` と `Strength` の両方。
#[test]
fn net_delay_adds_up() {
    for mode in [ResMode::Res4 { s: Strong }, ResMode::Strength] {
        let mut n = Nets::new(net1());
        let k = n.slot(0, ST);
        let mut u = Unit::new(ResKind::Wire, mode, 1, 0, 0).taps(&[(k, 0)]);
        u.delay = Some(DelaySpec::uniform(3));
        n.units.push(u);
        let t = trace();
        let ss = n.slot_sig(k);
        let prog = vec![
            dd(ss, 1, 0, 0, &[2]),
            delay(10),
            dd(ss, 1, 1, 0, &[2]),
            // ネットの遅延より短いパルスは消える (慣性)。
            delay(20),
            st1(ss, '0'),
            delay(2),
            st1(ss, '1'),
            delay(20),
        ];
        run_ok(&mut sim(&n, vec![prog, watcher(&t, "w", 0, 0, 9)]));
        assert_eq!(*t.borrow(), ["5 w=0", "15 w=1"], "{mode:?}");
    }
}

/// ベクタのネットの遅延: 単位の予約は 1 つで、書いた範囲以外は最後に評価した値を使う。強度だけの変化も
/// 遅延する。
#[test]
fn vector_net_delay() {
    for mode in [ResMode::Res4 { s: Strong }, ResMode::Strength] {
        let mut n = Nets::new(
            Spec::default()
                .sig(SignalKind::Net, L4)
                .initial()
                .initial()
                .sens(&[(0, EdgeFilter::Any)]),
        );
        let k = n.slot(0, ST);
        let mut u = Unit::new(ResKind::Wire, mode, 4, 0, 0).taps(&[(k, 0)]);
        u.delay = Some(spec3(2, 5, None));
        n.units.push(u);
        let t = trace();
        let ss = n.slot_sig(k);
        let prog = vec![
            st(ss, 0, 4, 0b1111, 0),
            delay(10),
            st(ss, 0, 1, 0, 0), // 12 に 1110
            delay(1),
            st(ss, 3, 1, 0, 0), // 値が変わったので 13 に 0110
            delay(10),
            st(ss, 0, 4, 0, 0), // 全部 0 → fall で 26
        ];
        run_ok(&mut sim(&n, vec![prog, watcher(&t, "w", 0, 0, 9)]));
        assert_eq!(
            *t.borrow(),
            ["2 w=1111", "13 w=0110", "26 w=0000"],
            "{mode:?}"
        );
    }
}

/// 時刻が溢れる遅延は起きず、警告を 1 回出す (N-14)。
#[test]
fn overflow_never_happens() {
    let mut s = sim(
        &Nets::new(net1()),
        vec![vec![st1(0, '0'), dd(0, 1, 1, 0, &[u64::MAX])], vec![]],
    );
    assert_eq!(run_ok(&mut s).time, 0);
    assert_eq!(bin(s.design(), s.arena(), 0), "0");
}

/// 2 値の変数への遅延付きの連続代入 (§6.11.2: X/Z は 0)。今の値 0 と同じなので予約しない。
#[test]
fn two_state_target() {
    let n = Nets::new(Spec::default().var(VType::int(1, false, false)).initial());
    let mut s = sim(&n, vec![vec![dd(0, 1, 1, 1, &[5])]]);
    assert_eq!(run_ok(&mut s).time, 0);
}
