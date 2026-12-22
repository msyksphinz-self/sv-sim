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

// ---------------------------------------------------------------------------------------------
// 期限と再評価が同じ時刻 (test-plan の境界値の表「パルス = 遅延ちょうど」: 通る。マネージャ決定 2026-12-22)
// ---------------------------------------------------------------------------------------------

const ORDERS: [SchedOrder; 4] = [
    SchedOrder::Fifo,
    SchedOrder::Reverse,
    SchedOrder::Shuffle { seed: 1 },
    SchedOrder::Shuffle { seed: 2 },
];

/// 全部の取り出し順で、信号 0 の変化の列が `want` になること。
fn in_any_order(what: &str, n: &Nets, prog: &[Step], want: &[&str]) {
    for order in ORDERS {
        let t = trace();
        let w = watcher(&t, "w", 0, 0, 20);
        run_ok(&mut sim_with(n, vec![prog.to_vec(), w], order));
        assert_eq!(*t.borrow(), want, "{what} {order}");
    }
}

/// `wire #nd w;` (`nd` が 0 なら遅延なし) に枠 `drivers` 個。枠の信号の番号も返す。
fn delayed_net(nd: u64, drivers: usize) -> (Nets, Vec<usize>) {
    let mut n = Nets::new(net1());
    let ks: Vec<u32> = (0..drivers).map(|_| n.slot(0, ST)).collect();
    let taps: Vec<_> = ks.iter().map(|&k| (k, 0)).collect();
    let mut u = Unit::new(ResKind::Wire, ResMode::Strength, 1, 0, 0).taps(&taps);
    u.delay = (nd > 0).then(|| DelaySpec::uniform(nd));
    n.units.push(u);
    let sigs = ks.iter().map(|&k| n.slot_sig(k)).collect();
    (n, sigs)
}

/// 連続代入の遅延・ネットの遅延・その和で、幅が遅延とちょうど同じパルスは通り、1 短いパルスは消える
/// (§10.3.3、[要VCS確認 V-99])。
#[test]
fn pulse_as_wide_as_the_delay_passes() {
    // `assign #4 w = a;`
    let pulse = |sig: usize, ad: u64, width: u64| {
        let e = |v| dd(sig, 1, v, 0, &[ad]);
        vec![e(0), delay(100), e(1), delay(width), e(0)]
    };
    let direct = Nets::new(net1());
    in_any_order(
        "assign",
        &direct,
        &pulse(0, 4, 4),
        &["4 w=0", "104 w=1", "108 w=0"],
    );
    in_any_order("assign", &direct, &pulse(0, 4, 3), &["4 w=0"]);
    // `wire #4 w; assign w = a;` (遅延 0 の代入 = その場で枠に書く)
    let (n, s) = delayed_net(4, 1);
    in_any_order(
        "net",
        &n,
        &pulse(s[0], 0, 4),
        &["4 w=0", "104 w=1", "108 w=0"],
    );
    in_any_order("net", &n, &pulse(s[0], 0, 3), &["4 w=0"]);
    // `wire #nd w; assign #ad w = a;` で幅 = 長い方の遅延。
    for (nd, ad) in [(2, 5), (5, 2), (3, 3)] {
        let (n, s) = delayed_net(nd, 1);
        let wide = nd.max(ad);
        let at = |t: u64, v: u64| format!("{} w={v}", t + nd + ad);
        let want = [at(0, 0), at(100, 1), at(100 + wide, 0)];
        let want = want.each_ref().map(|s| s.as_str());
        in_any_order(
            &format!("net #{nd} assign #{ad}"),
            &n,
            &pulse(s[0], ad, wide),
            &want,
        );
    }
}

/// 周期 = 遅延 × 2 のクロック (`always #5 clk = ~clk; assign #5 q = clk;`)。
#[test]
fn clock_through_an_equal_delay() {
    let mut p = vec![dd(0, 1, 0, 0, &[5])];
    for i in 1..5 {
        p.extend([delay(5), dd(0, 1, i & 1, 0, &[5])]);
    }
    in_any_order(
        "clk",
        &Nets::new(net1()),
        &p,
        &["5 w=0", "10 w=1", "15 w=0", "20 w=1", "25 w=0"],
    );
}

/// 2 つのドライバ: 片方の代入の期限が、もう片方の作ったネットの予約の期限と同じ時刻。
/// `wire #2 w; assign #5 w = a; assign #5 w = b;` で a が 100 に 0 → 1、b が 102 に z → 0。
#[test]
fn two_drivers_expire_together() {
    let (n, s) = delayed_net(2, 2);
    let (a, b) = (s[0], s[1]);
    let p = vec![
        st1(a, '0'),
        st1(b, 'z'),
        delay(100),
        dd(a, 1, 1, 0, &[5]),
        delay(2),
        dd(b, 1, 0, 0, &[5]),
    ];
    // 105 に w = 1 を 107 に予約、107 に b = 0 で x を 109 に予約。
    in_any_order("two", &n, &p, &["2 w=0", "107 w=1", "109 w=x"]);
}

/// `buf #4` に幅 4 と 3 のパルス (§28.16)。出力は直接とドライバの枠 (MOS は強度の枠) の両方。
#[test]
fn gate_pulse_as_wide_as_the_delay() {
    let pin = |sig, out| GatePin {
        sig: sid(sig),
        elem: None,
        bit: 0,
        out,
        reads_strength: false,
    };
    for (kind, slot) in [
        (GateKind::Buf { inv: false }, None),
        (GateKind::Buf { inv: false }, Some(SlotFormat::Value4)),
        (
            GateKind::Mos {
                ctl_high: true,
                resistive: false,
            },
            Some(SlotFormat::Strength),
        ),
    ] {
        // 信号 1 = 入力、信号 2 = MOS の制御 (常に 1)。
        let mut n = Nets::new(
            Spec::default()
                .sig(SignalKind::Net, L1)
                .var(L1)
                .var(L1)
                .initial()
                .initial()
                .sens(&[(0, EdgeFilter::Any)]),
        );
        let out = match slot {
            None => GateOut::Direct,
            Some(f) => {
                let k = n.slot_with(0, f, ST);
                n.units
                    .push(Unit::new(ResKind::Wire, ResMode::Strength, 1, 0, 0).taps(&[(k, 0)]));
                GateOut::Slot(DrvSlotId::from_u32(k))
            }
        };
        let mut pins = vec![pin(0, Some(out)), pin(1, None)];
        if matches!(kind, GateKind::Mos { .. }) {
            pins[1].reads_strength = true;
            pins.push(pin(2, None));
        }
        n.gates.push((kind, pins, Some(DelaySpec::uniform(4))));
        for (width, want) in [
            (4, &["4 w=0", "104 w=1", "108 w=0"][..]),
            (3, &["4 w=0"][..]),
        ] {
            let p = vec![
                st1(2, '1'),
                st1(1, '0'),
                delay(100),
                st1(1, '1'),
                delay(width),
                st1(1, '0'),
            ];
            in_any_order(&format!("{kind:?} {slot:?} {width}"), &n, &p, want);
        }
    }
}

/// スイッチ網の節点のネットの遅延 (§4.9、§4.11) と、減衰の期限ちょうどの駆動 (§4.7)。
#[test]
fn switch_network_and_decay_boundaries() {
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L1)
            .sig(SignalKind::Net, L1)
            .initial()
            .initial()
            .sens(&[(0, EdgeFilter::Any)]),
    );
    let k = n.slot(1, ST);
    let mut w = Unit::new(ResKind::Wire, ResMode::Strength, 1, 0, 0);
    w.delay = Some(DelaySpec::uniform(4));
    let a = Unit::new(ResKind::Wire, ResMode::Strength, 1, 1, 0).taps(&[(k, 0)]);
    for mut u in [w, a] {
        u.comp = Some(0);
        n.units.push(u);
    }
    n.comps
        .push(vec![(SwitchKind::Tran { resistive: false }, 0, 1, None)]);
    let s = n.slot_sig(k);
    let p = vec![st1(s, '0'), delay(100), st1(s, '1'), delay(4), st1(s, '0')];
    in_any_order("tran", &n, &p, &["4 w=0", "104 w=1", "108 w=0"]);

    // 電荷 0 の trireg が期限ちょうどに StL で駆動される: 先に減衰して x になるので 62X (減衰の前なら 620)。
    for (hold, want) in [(49, "60 0/620"), (50, "61 x/62X")] {
        for order in ORDERS {
            let mut n = Nets::new(net1());
            let (k, l) = (n.slot(0, ST), n.slot(0, ds(Strong, HighZ)));
            let trireg = ResKind::Trireg { charge: Medium };
            let mut u = Unit::new(trireg, ResMode::Strength, 1, 0, 0).taps(&[(k, 0), (l, 0)]);
            u.decay = Some(50);
            n.units.push(u);
            let (k, l) = (n.slot_sig(k), n.slot_sig(l));
            let t = trace();
            let p = vec![
                st1(l, 'z'),
                st1(k, '0'),
                delay(10),
                st1(k, 'z'), // 60 に減衰
                delay(hold),
                st1(l, 'x'),
                delay(1),
                show(&t, 0),
            ];
            run_ok(&mut sim_with(&n, vec![p, vec![]], order));
            assert_eq!(*t.borrow(), [want], "{order}");
        }
    }
}

/// 取り消した予約は溜まらない: `assign #1000000 w = a;` の a が毎刻み変わっても、未来のスロットの数は有効な予約の
/// 数に見合う。同じ時刻に多くの予約がある場合も同じ。
#[test]
fn cancelled_events_do_not_accumulate() {
    let mut p = vec![st1(0, '0')];
    for i in 0..5_000u64 {
        p.extend([dd(0, 1, i & 1, 0, &[1_000_000]), delay(1)]);
    }
    for order in ORDERS {
        let mut s = sim_with(&Nets::new(net1()), vec![p.clone(), vec![]], order);
        for t in [10, 2_501, 4_999] {
            assert!(s.run_until(t).is_paused());
            assert!(s.sched().pending().live() <= 1);
            // 予約と、プロセスの再開。
            assert!(s.sched().future_times().count() <= 2, "{order} {t}");
            let snap = s.snapshot();
            let mut o = sim_with(&Nets::new(net1()), vec![p.clone(), vec![]], order);
            o.restore(&snap);
            assert_eq!(o.sched(), s.sched());
            assert_eq!(run_ok(&mut o).time, 1_004_999, "{order}");
        }
        assert_eq!(run_ok(&mut s).time, 1_004_999);
        assert_eq!(bin(s.design(), s.arena(), 0), "1");
    }
}
