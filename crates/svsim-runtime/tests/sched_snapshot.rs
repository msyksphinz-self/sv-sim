//! スナップショット → 復元 → 再実行で同じ出力と同じ `content_hash` (plan.md §6.2, §6.3、B-9 の土台、
//! TC64 と同じ考え方)。状態はすべて `WordArena` + `FrameArena` + `SchedState` にある。

mod common;

use common::*;
use svsim_mir::{EdgeFilter, SysTaskId};
use svsim_runtime::*;

/// fork の子が生きている時刻、未来のスロットの NBA、`$monitor`、`$strobe`、待ち合わせを含む設計。
fn mk(order: SchedOrder) -> Harness {
    let spec = Spec::default()
        .var(L8)
        .var(L8)
        .initial()
        .child()
        .child()
        .initial()
        .sens(&[(0, EdgeFilter::Any), (1, EdgeFilter::Any)])
        .func(FSpec::SysArgs {
            sys: SysTaskId::Monitor,
            args: vec![(L8, true), (L8, true)],
        })
        .func(FSpec::SysArgs {
            sys: SysTaskId::Strobe,
            args: vec![(L8, true)],
        });
    let mut spec = spec;
    spec.proc_insts.retain(|&p| p == 0 || p == 3);
    let progs = vec![
        // 親: monitor、fork (子 2 つ)、join の後に a を書いて終わる。
        vec![
            Op::Monitor(0),
            Op::Fork(vec![1, 2]),
            Op::TTh("joined"),
            Op::St(0, 100),
            Op::Strobe(1),
            Op::Done,
        ],
        // 子 1: 遅延と NBA (代入内遅延) を繰り返す。
        vec![
            Op::FrameInfo,
            Op::Delay(3),
            Op::Nba(0, 1, 4),
            Op::Delay(5),
            Op::Nba(0, 2, 0),
            Op::Scribble,
            Op::Delay(2),
            Op::TTh("K1"),
            Op::Done,
        ],
        // 子 2: 待ち合わせ。
        vec![
            Op::Wait(0),
            Op::TTh("K2a"),
            Op::Wait(0),
            Op::TTh("K2b"),
            Op::Done,
        ],
        // 別の initial: b を書き続ける。
        vec![
            Op::Delay(2),
            Op::St(1, 1),
            Op::Delay(4),
            Op::St(1, 2),
            Op::Delay(4),
            Op::St(1, 3),
            Op::Done,
        ],
    ];
    let fprogs = vec![
        vec![FOp::Copy { temp: 0, sig: 0 }, FOp::Copy { temp: 1, sig: 1 }],
        vec![FOp::Copy { temp: 0, sig: 0 }],
    ];
    Harness::with_order(&spec, progs, fprogs, order)
}

#[test]
fn snapshot_restore_rerun() {
    for order in [
        SchedOrder::Fifo,
        SchedOrder::Reverse,
        SchedOrder::Shuffle { seed: 7 },
    ] {
        // 基準: 最後まで 1 回で実行する。
        let mut full = mk(order);
        let r_full = full.sim.run();
        let hashes_full = full.sim.content_hashes();

        // 途中 (子が生きている時刻 6) で止めてスナップショット。
        let mut a = mk(order);
        let r = a.sim.run_until(6);
        assert!(r.is_paused());
        assert!(a.sim.sched().live_threads() >= 3, "{order}");
        let snap = a.sim.snapshot();
        assert_eq!(snap.content_hashes(), a.sim.content_hashes());
        assert_eq!(snap.time(), 6);
        let (out_before, trace_before) = (a.out.stdout_string(), a.trace().len());
        let r1 = a.sim.run();
        assert_eq!(r1, r_full, "{order}");
        assert_eq!(a.out.stdout_string(), full.out.stdout_string(), "{order}");
        assert_eq!(a.trace(), full.trace(), "{order}");
        assert_eq!(a.sim.content_hashes(), hashes_full, "{order}");
        let o1_tail = a.out.stdout_string()[out_before.len()..].to_string();
        let t1_tail = a.trace()[trace_before..].to_vec();
        assert!(o1_tail.lines().count() >= 3, "{order}: {o1_tail:?}");
        assert!(t1_tail.len() >= 2, "{order}: {t1_tail:?}");

        // 別の Simulation に復元して再実行 → 同じ続き。2 回やっても同じ。
        for _ in 0..2 {
            let mut b = mk(order);
            b.sim.restore(&snap);
            assert_eq!(b.sim.content_hashes(), snap.content_hashes());
            assert_eq!(b.sim.now(), 6);
            let r2 = b.sim.run();
            assert_eq!(r2, r1, "{order}");
            assert_eq!(b.out.stdout_string(), o1_tail, "{order}");
            assert_eq!(b.trace(), t1_tail, "{order}");
            assert_eq!(b.sim.content_hashes(), hashes_full, "{order}");
        }

        // 同じ Simulation を巻き戻しても同じ。
        a.out.clear();
        a.trace.borrow_mut().clear();
        a.sim.restore(&snap);
        a.sim.run();
        assert_eq!(a.out.stdout_string(), o1_tail);
        assert_eq!(a.trace(), t1_tail);
    }
}

/// 開始前 (初期化前) のスナップショットからも再実行できる。
#[test]
fn snapshot_before_start() {
    let mut a = mk(SchedOrder::Fifo);
    let snap = a.sim.snapshot();
    a.sim.run();
    let mut b = mk(SchedOrder::Fifo);
    b.sim.restore(&snap);
    b.sim.run();
    assert_eq!(a.out.stdout_string(), b.out.stdout_string());
    assert_eq!(a.sim.content_hashes(), b.sim.content_hashes());
}

/// 状態は `Clone` で複製できる (添字とワード列だけ)。
#[test]
fn sched_state_is_clone_and_eq() {
    let mut a = mk(SchedOrder::Fifo);
    a.sim.run_until(3);
    let s1: SchedState = a.sim.sched().clone();
    assert_eq!(&s1, a.sim.sched());
    let f1: FrameArena = a.sim.frames().clone();
    assert_eq!(&f1, a.sim.frames());
}
