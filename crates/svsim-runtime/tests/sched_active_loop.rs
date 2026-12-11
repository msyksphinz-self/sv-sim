//! M1-T28: Active 領域の中で互いに起こし合う 0 遅延のループの上限 (IEEE 1800-2023 §4.4.2.2, §4.5、
//! plan.md §6.3「Active 領域の中の再実行」、N-14、Q-7)。
//!
//! 2 つの `always @*` が共有するループ変数を書き合うと、どちらも Active 領域の中で相手を起こし続け、
//! Inactive・NBA を経ないのでデルタ (N-14) が増えない。スレッドごとの再実行の回数を `--max-delta` で
//! 打ち切り、RT0002 (終了コード 3) にする。

mod common;

use common::*;
use svsim_mir::EdgeFilter;
use svsim_runtime::*;

fn any(s: u32) -> (u32, EdgeFilter) {
    (s, EdgeFilter::Any)
}

/// `always @* for (i = 0; i < 4; i = i + 1) ...;` 相当: 共有の `i` (s0) に 0..4 を書いてから `@(i)`。
fn shared_loop_var() -> Vec<Op> {
    vec![
        Op::St(0, 0),
        Op::St(0, 1),
        Op::St(0, 2),
        Op::St(0, 3),
        Op::St(0, 4),
        Op::Wait(0),
        Op::Goto(0),
    ]
}

fn shared_loop_harness(order: SchedOrder, max_delta: u64) -> Harness {
    let spec = Spec::default().var(L8).initial().initial().sens(&[any(0)]);
    Harness::new(
        &spec,
        vec![shared_loop_var(), shared_loop_var()],
        vec![],
        SimOptions {
            sched_order: order,
            max_delta,
            ..SimOptions::default()
        },
    )
}

/// 最小の再現 (ivtest br1000 の形): 2 つのプロセスが同じ変数を書き合う → RT0002、終了コード 3。
/// どの取り出し方 (§6.5 規則 7) でも同じ時刻・同じ上限で止まる (決定的)。
#[test]
fn t28_two_processes_waking_each_other_stop_with_rt0002() {
    for order in [
        SchedOrder::Fifo,
        SchedOrder::Reverse,
        SchedOrder::Shuffle { seed: 7 },
    ] {
        let mut h = shared_loop_harness(order, 1000);
        let r = h.sim.run();
        assert_eq!(r.exit_code, 3, "{order}");
        assert_eq!(r.time, 0, "{order}");
        assert_eq!(
            r.reason,
            ExitReason::Error(RuntimeError::ActiveLimit {
                time: 0,
                limit: 1000
            }),
            "{order}"
        );
        // デルタは増えていない (Active 領域を出ない)。
        assert_eq!(h.sim.sched().delta(), 0, "{order}");
        let d = h.out.diags();
        assert_eq!(d.len(), 1, "{order}");
        assert_eq!(d[0].code, codes::RT0002);
        assert!(d[0].message.contains("time 0"), "{}", d[0].message);
        assert!(
            d[0].message.contains("--max-delta 1000"),
            "{}",
            d[0].message
        );
    }
}

/// 既定の上限 (10^6) でも止まる (燃料ではなく RT0002)。
#[test]
fn t28_default_limit_stops() {
    let mut h = shared_loop_harness(SchedOrder::Fifo, SimOptions::default().max_delta);
    let r = h.sim.run();
    assert_eq!(r.exit_code, 3);
    assert_eq!(
        r.reason,
        ExitReason::Error(RuntimeError::ActiveLimit {
            time: 0,
            limit: 1_000_000
        })
    );
    assert_eq!(
        RuntimeError::ActiveLimit { time: 0, limit: 1 }.code(),
        codes::RT0002
    );
}

/// 有限の起こし合い: T1 は k 回書いて待ち、k + 1 回目の実行で終わる (再実行 k 回)。T2 は k 回実行する
/// (再実行 k - 1 回)。全部が時刻 0 の 1 つの Active 領域の区切りの中。
fn ping_pong(k: u64, max_delta: u64) -> Harness {
    let spec = Spec::default().var(L8).initial().initial().sens(&[any(0)]);
    let mut t1 = Vec::new();
    let mut t2 = Vec::new();
    for i in 0..k {
        t1.push(Op::St(0, 2 * i + 1));
        t1.push(Op::Wait(0));
        t2.push(Op::St(0, 2 * i + 2));
        t2.push(Op::Wait(0));
    }
    t1.push(Op::T("done"));
    t1.push(Op::Done);
    t2.push(Op::T("t2-end"));
    t2.push(Op::Done);
    Harness::new(
        &spec,
        vec![t1, t2],
        vec![],
        SimOptions {
            max_delta,
            ..SimOptions::default()
        },
    )
}

/// Q-7 と同じ境界: 再実行の回数が上限ちょうどなら通り、1 つ少ない上限では RT0002。
#[test]
fn t28_rerun_limit_boundary() {
    let k = 50;
    let mut ok = ping_pong(k, k);
    let r = ok.sim.run();
    assert_eq!(r.reason, ExitReason::NoEvents);
    assert_eq!(r.exit_code, 0);
    assert_eq!(ok.trace(), tr(&[(0, "done")]));
    assert_eq!(ok.val(0), (2 * k).to_string());

    let mut ng = ping_pong(k, k - 1);
    let r = ng.sim.run();
    assert_eq!(r.exit_code, 3);
    assert_eq!(
        r.reason,
        ExitReason::Error(RuntimeError::ActiveLimit {
            time: 0,
            limit: k - 1
        })
    );
    assert!(ng.trace().is_empty());
    assert_eq!(ng.out.diags()[0].code, codes::RT0002);
}

/// 再実行の回数はデルタ (Inactive → Active) ごとに 0 に戻る: fork-join で親が 1 つの区切りの中で
/// k 回再実行され (§9.3.2、子が終わるたびに Active の末尾へ)、`#0` を挟んでもう k 回。上限 k で通る。
#[test]
fn t28_rerun_count_resets_per_delta() {
    let k = 20u64;
    let spec = Spec::default().initial().child();
    let mut parent = Vec::new();
    for _ in 0..k {
        parent.push(Op::Fork(vec![1]));
    }
    parent.push(Op::Delay(0));
    for _ in 0..k {
        parent.push(Op::Fork(vec![1]));
    }
    parent.push(Op::T("done"));
    parent.push(Op::Done);
    let progs = || vec![parent.clone(), vec![Op::Done]];
    let opts = |max_delta| SimOptions {
        max_delta,
        ..SimOptions::default()
    };
    let mut ok = Harness::new(&spec, progs(), vec![], opts(k));
    let r = ok.sim.run();
    assert_eq!(r.reason, ExitReason::NoEvents);
    assert_eq!(ok.trace(), tr(&[(0, "done")]));
    assert_eq!(ok.sim.sched().delta(), 1);

    let mut ng = Harness::new(&spec, progs(), vec![], opts(k - 1));
    let r = ng.sim.run();
    assert_eq!(
        r.reason,
        ExitReason::Error(RuntimeError::ActiveLimit {
            time: 0,
            limit: k - 1
        })
    );
    // 最初の区切りで止まる (`#0` の前)。
    assert_eq!(ng.sim.sched().delta(), 0);
}

/// 再実行の回数は時刻が進むと 0 に戻る。別々のスレッドが 1 回ずつ走るだけなら上限 0 でも通る。
#[test]
fn t28_distinct_threads_and_time_slots_do_not_count() {
    let spec = Spec::default().initial().initial().initial();
    let progs = vec![
        vec![
            Op::T("a"),
            Op::Delay(1),
            Op::T("a1"),
            Op::Delay(1),
            Op::Done,
        ],
        vec![Op::T("b"), Op::Delay(1), Op::T("b1"), Op::Done],
        vec![Op::T("c"), Op::Done],
    ];
    let mut h = Harness::new(
        &spec,
        progs,
        vec![],
        SimOptions {
            max_delta: 0,
            ..SimOptions::default()
        },
    );
    let r = h.sim.run();
    assert_eq!(r.reason, ExitReason::NoEvents);
    assert_eq!(
        h.trace(),
        tr(&[(0, "a"), (0, "b"), (0, "c"), (1, "a1"), (1, "b1")])
    );
}
