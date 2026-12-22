//! 遅延の予約・減衰の予約が残る時刻のスナップショット → 復元 → 再実行 (plan M2 §10.2 DET-2、m-17。
//! test-plan M2-TC5 の単体、TC52 の 1 と 3)。

mod net_common;

use net_common::*;
use svsim_logic::strength::Strength::*;
use svsim_mir::*;
use svsim_runtime::*;

/// 遅延付きのドライバ 2 個のネット (ネットの遅延 3) と、減衰 50 の trireg。
fn mk(t: &Trace, order: SchedOrder, last: u64) -> Simulation<StepBackend> {
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L4)
            .sig(SignalKind::Net, L1)
            .initial()
            .initial()
            .initial()
            .sens(&[(0, EdgeFilter::Any)])
            .sens(&[(1, EdgeFilter::Any)]),
    );
    let (a, b, c) = (n.slot(0, ST), n.slot(0, ST), n.slot(1, ST));
    let mut u = Unit::new(ResKind::Wire, ResMode::Strength, 4, 0, 0).taps(&[(a, 0), (b, 0)]);
    u.delay = Some(DelaySpec::uniform(3));
    n.units.push(u);
    let mut u = Unit::new(
        ResKind::Trireg { charge: Large },
        ResMode::Strength,
        1,
        1,
        0,
    )
    .taps(&[(c, 0)]);
    u.decay = Some(50);
    n.units.push(u);
    let (a, b, c) = (n.slot_sig(a), n.slot_sig(b), n.slot_sig(c));
    let dd = move |sig: usize, v: u64, z: u64, d: u64| {
        step(move |cx| {
            let p = ResolvedPlace::whole(cx.design(), sid(sig));
            cx.drive_delayed(p, ValueRef::new(L4, &[v, z]), &[d])
                .unwrap();
            None
        })
    };
    let prog = vec![
        dd(a, 5, 0, 4),
        dd(b, 0, 0xf, 2),
        st1(c, '1'),
        delay(100),
        st1(c, 'z'), // 150 に減衰
        delay(18),
        st(b, 0, 4, 0, 0xc),
        dd(a, last, 0, 7), // 118 → 125 → 128
        delay(60),
        st1(c, '0'),
        dd(b, 0xf, 0, 1),
    ];
    let w0 = watcher(t, "n", 0, 0, 12);
    let w1 = watcher(t, "t", 1, 1, 12);
    sim_with(&n, vec![prog, w0, w1], order)
}

#[test]
fn snapshot_with_pending_updates() {
    for order in [
        SchedOrder::Fifo,
        SchedOrder::Reverse,
        SchedOrder::Shuffle { seed: 3 },
    ] {
        let t0 = trace();
        let mut full = mk(&t0, order, 9);
        let r_full = run_ok(&mut full);

        // 時刻 120: 連続代入 (125)・ネット (121)・減衰 (150) の予約が残っている。
        let t1 = trace();
        let mut s = mk(&t1, order, 9);
        assert!(s.run_until(120).is_paused());
        assert_eq!(s.sched().pending().live(), 3, "{order}");
        let snap = s.snapshot();
        assert_eq!(snap.content_hashes(), s.content_hashes());
        let cut = t1.borrow().len();
        assert_eq!(run_ok(&mut s), r_full);
        assert_eq!(*t1.borrow(), *t0.borrow(), "{order}");
        assert_eq!(s.content_hashes(), full.content_hashes());

        for _ in 0..2 {
            let t2 = trace();
            let mut s2 = mk(&t2, order, 9);
            s2.restore(&snap);
            assert_eq!(s2.sched(), snap.sched());
            assert_eq!(s2.content_hashes(), snap.content_hashes());
            assert_eq!(run_ok(&mut s2), r_full);
            assert_eq!(*t2.borrow(), t0.borrow()[cut..], "{order}");
            assert_eq!(s2.content_hashes(), full.content_hashes());
        }
        assert!(
            cut >= 1 && t0.borrow().len() >= cut + 3,
            "{:?}",
            t0.borrow()
        );
    }
}

/// TC5 の追加の検査: 予約の値だけが違う 2 つの状態は、アリーナとフレームが同じでもハッシュが違う。
#[test]
fn content_hash_sees_pending_values() {
    let run = |last| {
        let mut s = mk(&trace(), SchedOrder::Fifo, last);
        s.run_until(118);
        s.content_hashes()
    };
    let (p, q) = (run(9), run(10));
    assert_eq!((p.arena, p.frames), (q.arena, q.frames));
    assert_ne!(p.sched, q.sched);
    assert_eq!(run(9), p);
}
