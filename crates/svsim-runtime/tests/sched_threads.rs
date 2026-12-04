//! M1-TC52: スレッド・fork・フレーム (IEEE 1800-2023 §9.3.2、plan.md §5.4, §6.2, §6.3、B-1、N-6、N-12、
//! R-7、Q-7)。

mod common;

use common::*;
use svsim_mir::ProcInstId;
use svsim_runtime::*;

/// `spawn` 3 回 → 親の `join_pending` が 3 → 0、最後の子の Done で親が Active の末尾へ。
#[test]
fn join_pending_counts() {
    let spec = Spec::default().initial().child().child().child();
    let progs = vec![
        vec![Op::Fork(vec![1, 2, 3]), Op::T("P"), Op::Done],
        vec![Op::Delay(1), Op::T("K1"), Op::Done],
        vec![Op::Delay(3), Op::T("K2"), Op::Done],
        vec![Op::Delay(2), Op::T("K3"), Op::Done],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run_until(0);
    let p = h.sim.sched().proc_thread(ProcInstId::from_u32(0)).unwrap();
    assert_eq!(h.sim.sched().thread(p).unwrap().join_pending, 3);
    h.sim.run_until(2);
    assert_eq!(h.sim.sched().thread(p).unwrap().join_pending, 1);
    h.sim.run();
    assert_eq!(h.trace(), tr(&[(1, "K1"), (2, "K3"), (3, "K2"), (3, "P")]));
}

/// N-6: 子 0 個の fork (`fork join`) は `Suspend::Join` を返した時点で即座に Active の末尾へ。止まらない。
#[test]
fn zero_child_fork() {
    let spec = Spec::default().initial().initial();
    let progs = vec![
        vec![Op::Fork(vec![]), Op::T("after-fork"), Op::Done],
        vec![Op::T("other"), Op::Done],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run();
    assert_eq!(h.trace(), tr(&[(0, "other"), (0, "after-fork")]));
}

/// N-6: `initial` のスレッドが Halt → `proc_threads` がその枠で `None`。ID は空きに戻り、次の `spawn` が
/// LIFO で再利用する。
#[test]
fn initial_done_frees_id() {
    let spec = Spec::default().initial().initial().child().child();
    let progs = vec![
        vec![Op::TTh("I0"), Op::Done],
        vec![Op::TTh("I1"), Op::Done],
        vec![Op::Delay(1), Op::Fork(vec![3]), Op::Done],
        vec![Op::TTh("K"), Op::Done],
    ];
    // proc2 は ForkChild の種類だが、ここでは proc_insts に入れて「親」として使う。
    let mut spec = spec;
    spec.proc_insts.push(2);
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run_until(0);
    let s = h.sim.sched();
    assert_eq!(s.proc_thread(ProcInstId::from_u32(0)), None);
    assert_eq!(s.proc_thread(ProcInstId::from_u32(1)), None);
    assert_eq!(s.proc_thread(ProcInstId::from_u32(2)), Some(tid(2)));
    assert_eq!(s.free_threads(), &[tid(0), tid(1)]);
    h.sim.run();
    // 最後に返した #1 を再利用する (LIFO)。
    assert_eq!(h.trace(), tr(&[(0, "I0#0"), (0, "I1#1"), (1, "K#1")]));
}

/// N-12/N-6: 解放したフレームは同じ区分で LIFO で再利用され、再利用したフレームの automatic 変数は X、
/// 一時値は 0。
#[test]
fn frame_reuse_is_reinitialized() {
    let spec = Spec::default().initial().child().child();
    let progs = vec![
        vec![Op::Fork(vec![1]), Op::Fork(vec![2]), Op::Done],
        vec![Op::FrameInfo, Op::Scribble, Op::DumpFrame, Op::Done],
        vec![Op::FrameInfo, Op::DumpFrame, Op::Done],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run();
    let t = h.trace();
    // 親のフレームは 0、子は 6 (どちらも 6 ワード)。2 つ目の子は 1 つ目のフレームを再利用する。
    assert_eq!(
        t,
        tr(&[
            (0, "frame=6 env1=0 env2=none refs1=2"),
            (0, "words=[dead, dead, dead, dead]"),
            (0, "frame=6 env1=0 env2=none refs1=2"),
            (0, "words=[ff, ff, 0, 0]"),
        ])
    );
    assert_eq!(h.sim.frames().live_words(), 0);
}

/// 子が親のフレームを参照: `spawn` で親のフレームの refs が 1 増え、子の Done で 1 減る。
/// `env(f, 1)` が親、`env(f, 2)` がさらに外側 (孫から見た親の親)。
#[test]
fn env_chain_and_refs() {
    let spec = Spec::default().initial().child().child();
    let progs = vec![
        vec![Op::FrameInfo, Op::Fork(vec![1]), Op::FrameInfo, Op::Done],
        vec![Op::FrameInfo, Op::Fork(vec![2]), Op::Done],
        vec![Op::FrameInfo, Op::Done],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run();
    assert_eq!(
        h.trace(),
        tr(&[
            (0, "frame=0 env1=none env2=none refs1=0"),
            (0, "frame=6 env1=0 env2=none refs1=2"),
            (0, "frame=12 env1=6 env2=0 refs1=2"),
            (0, "frame=0 env1=none env2=none refs1=0"),
        ])
    );
}

/// 同じ操作の列を 2 回実行 → `FrameRef` の列、`ThreadId` の列、`content_hash` が同じ (決定性)。
#[test]
fn deterministic_ids_and_hashes() {
    let run = || {
        let spec = Spec::default().var(L8).initial().child().child().initial();
        let mut spec = spec;
        spec.proc_insts.retain(|&p| p != 1 && p != 2);
        let progs = vec![
            vec![
                Op::Fork(vec![1, 2]),
                Op::Delay(1),
                Op::Fork(vec![2, 1]),
                Op::Done,
            ],
            vec![
                Op::FrameInfo,
                Op::TTh("K1"),
                Op::Delay(2),
                Op::St(0, 3),
                Op::Done,
            ],
            vec![Op::FrameInfo, Op::TTh("K2"), Op::Scribble, Op::Done],
            vec![Op::Delay(5), Op::Rd(0), Op::Done],
        ];
        let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
        let r = h.sim.run();
        (r, h.trace(), h.sim.content_hashes())
    };
    assert_eq!(run(), run());
}

/// R-7: `--max-frame-words` を超える確保は RT エラー (FrameError → RuntimeError)、終了コード 3。
#[test]
fn frame_limit_error() {
    let spec = Spec::default().initial().child().child();
    let progs = vec![
        vec![Op::Fork(vec![1, 2]), Op::Done],
        vec![Op::Done],
        vec![Op::Done],
    ];
    let mut h = Harness::new(
        &spec,
        progs,
        vec![],
        SimOptions {
            max_frame_words: 12, // 親 6 + 子 6 まで
            ..SimOptions::default()
        },
    );
    let r = h.sim.run();
    assert_eq!(r.exit_code, 3);
    assert!(
        matches!(r.reason, ExitReason::Error(RuntimeError::Frame(_))),
        "{r:?}"
    );
    assert_eq!(h.out.diags()[0].code, codes::RT0004);
}

/// Q-7: `push_call` で深さがちょうど `--max-call-depth` になる → Ok、上限 + 1 → Err。
/// 深さはサブルーチンの活性化の数 (最下段のプロセス本体を数えない)。
#[test]
fn call_depth_boundary() {
    let spec = Spec::default().initial();
    let progs = vec![vec![Op::PushCalls(4), Op::Done]];
    let mut h = Harness::new(
        &spec,
        progs,
        vec![],
        SimOptions {
            max_call_depth: 3,
            ..SimOptions::default()
        },
    );
    h.sim.run();
    assert_eq!(
        h.trace(),
        tr(&[
            (0, "call1:ok"),
            (0, "call2:ok"),
            (0, "call3:ok"),
            (0, "call4:RT0003")
        ])
    );
}
