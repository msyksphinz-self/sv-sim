//! M1-TC48 (領域の順序、IEEE 1800-2023 §4.4, §4.5)、M1-TC49 (NBA、§4.6, §9.4.5, §10.4.2)、
//! M1-TC54 (`$finish`/`$stop`、§20.2)、M1-TC55 (デルタ・燃料、N-14)、初期化 (§5.5、R-26)。

mod common;

use common::*;
use svsim_mir::{EdgeFilter, FuncId, InitAction, InstId, SysTaskId};
use svsim_runtime::*;

fn any(s: u32) -> (u32, EdgeFilter) {
    (s, EdgeFilter::Any)
}

/// TC48 行 1: Active → Inactive → NBA → (起きたスレッド) → Postponed (§4.5)。
#[test]
fn tc48_region_order() {
    // s0 = a, s1 = b。T1: a=1; b<=1; #0; read b。T2: @(b) read b。strobe は Postponed で b を読む。
    let spec = Spec::default()
        .var(L8)
        .var(L8)
        .initial()
        .initial()
        .sens(&[any(1)])
        .func(FSpec::SysArgs {
            sys: SysTaskId::Strobe,
            args: vec![],
        });
    let progs = vec![
        vec![
            Op::T("T1a"),
            Op::St(0, 1),
            Op::Nba(1, 1, 0),
            Op::Strobe(0),
            Op::Delay(0),
            Op::Rd(1),
            Op::Done,
        ],
        vec![Op::T("T2wait"), Op::Wait(0), Op::Rd(1), Op::Done],
    ];
    let fprogs = vec![vec![FOp::T("postponed"), FOp::Rd(1)]];
    let mut h = Harness::with_order(&spec, progs, fprogs, SchedOrder::Fifo);
    let r = h.sim.run();
    assert_eq!(r.reason, ExitReason::NoEvents);
    assert_eq!(r.exit_code, 0);
    assert_eq!(
        h.trace(),
        tr(&[
            (0, "T1a"),
            (0, "T2wait"),
            (0, "r1=x"), // Inactive の T1: NBA はまだ反映されていない
            (0, "r1=1"), // NBA の反映で T2 が起きる
            (0, "postponed"),
            (0, "r1=1"),
        ])
    );
}

/// TC48 行 2 (R-14): `Delay { ticks: 0 }` は Inactive。Active の残りが先に全部走る。
#[test]
fn tc48_delay0_goes_to_inactive() {
    let spec = Spec::default().initial().initial();
    let progs = vec![
        vec![Op::T("A1"), Op::Delay(0), Op::T("A2"), Op::Done],
        vec![Op::T("B"), Op::Done],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run();
    assert_eq!(h.trace(), tr(&[(0, "A1"), (0, "B"), (0, "A2")]));
}

/// TC48 行 3: NBA の反映で起きたスレッドが NBA を予約 → 同じ時刻で再び NBA の段。
#[test]
fn tc48_nba_chain_same_time() {
    let spec = Spec::default()
        .var(L8)
        .var(L8)
        .initial()
        .initial()
        .initial()
        .sens(&[any(0)])
        .sens(&[any(1)]);
    let progs = vec![
        vec![Op::Nba(0, 1, 0), Op::Done],
        vec![Op::Wait(0), Op::T("W1"), Op::Nba(1, 7, 0), Op::Done],
        vec![Op::Wait(1), Op::T("W2"), Op::Rd(1), Op::Done],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    let r = h.sim.run();
    assert_eq!(r.time, 0);
    assert_eq!(h.trace(), tr(&[(0, "W1"), (0, "W2"), (0, "r1=7")]));
    // NBA の反映が 2 回 = デルタ 2 回 (N-14)。
    assert_eq!(h.sim.sched().delta(), 2);
}

/// TC48 行 4: Postponed はスロットごとに 1 回、Active/Inactive/NBA が空になってから。
#[test]
fn tc48_postponed_once_per_slot() {
    let spec = Spec::default()
        .var(L8)
        .initial()
        .func(FSpec::SysArgs {
            sys: SysTaskId::Strobe,
            args: vec![],
        })
        .func(FSpec::SysArgs {
            sys: SysTaskId::Strobe,
            args: vec![],
        });
    let progs = vec![vec![
        Op::Strobe(0),
        Op::Delay(0),
        Op::Strobe(1),
        Op::Nba(0, 3, 0),
        Op::T("end"),
        Op::Delay(1),
        Op::T("t1"),
        Op::Done,
    ]];
    let fprogs = vec![vec![FOp::T("S0"), FOp::Rd(0)], vec![FOp::T("S1")]];
    let mut h = Harness::with_order(&spec, progs, fprogs, SchedOrder::Fifo);
    h.sim.run();
    assert_eq!(
        h.trace(),
        tr(&[(0, "end"), (0, "S0"), (0, "r0=3"), (0, "S1"), (1, "t1")])
    );
    // 表示は 2 行 (仮の書式。行数だけを見る)。
    assert_eq!(h.out.stdout_string().lines().count(), 2);
}

/// TC49 行 1: 同じスレッドが同じ時刻に `b <= 1; b <= 2;` → 最終値 2 (§4.6)。
#[test]
fn tc49_same_thread_nba_order() {
    for order in [
        SchedOrder::Fifo,
        SchedOrder::Reverse,
        SchedOrder::Shuffle { seed: 3 },
    ] {
        let spec = Spec::default().var(L8).initial();
        let progs = vec![vec![Op::Nba(0, 1, 0), Op::Nba(0, 2, 0), Op::Done]];
        let mut h = Harness::with_order(&spec, progs, vec![], order);
        h.sim.run();
        assert_eq!(h.val(0), "2", "{order}");
    }
}

/// TC49 行 2・3: 別々の信号への NBA は予約順に全部反映してから、起きたスレッドを実行する (一括)。
/// 逆順モードでは起きたスレッドの実行順だけが逆。
#[test]
fn tc49_nba_batch_then_wake() {
    let spec = Spec::default()
        .var(L8)
        .var(L8)
        .initial()
        .initial()
        .initial()
        .sens(&[any(0)])
        .sens(&[any(1)]);
    // W1 (@a) と W2 (@b) は時刻 0 に登録、書き手は時刻 1 に a<=1; b<=1。
    let progs = || {
        vec![
            vec![Op::Wait(0), Op::T("W1"), Op::Rd(1), Op::Done],
            vec![Op::Delay(0), Op::Wait(1), Op::T("W2"), Op::Rd(0), Op::Done],
            vec![Op::Delay(1), Op::Nba(0, 1, 0), Op::Nba(1, 1, 0), Op::Done],
        ]
    };
    let mut f = Harness::with_order(&spec, progs(), vec![], SchedOrder::Fifo);
    f.sim.run();
    assert_eq!(
        f.trace(),
        tr(&[(1, "W1"), (1, "r1=1"), (1, "W2"), (1, "r0=1")])
    );
    let mut r = Harness::with_order(&spec, progs(), vec![], SchedOrder::Reverse);
    r.sim.run();
    assert_eq!(
        r.trace(),
        tr(&[(1, "W2"), (1, "r0=1"), (1, "W1"), (1, "r1=1")])
    );
    assert_eq!((f.val(0), f.val(1)), (r.val(0), r.val(1)));
}

/// TC49 行 4: `a <= #5 b` は時刻 +5 のスロットの NBA 領域で反映。値は予約時の値 (§9.4.5)。
#[test]
fn tc49_intra_assignment_delay() {
    let spec = Spec::default()
        .var(L8)
        .var(L8)
        .initial()
        .initial()
        .sens(&[any(0)]);
    let progs = vec![
        vec![
            Op::Delay(1),
            Op::Nba(0, 9, 5),
            Op::Delay(5),
            Op::T("same-slot-active"),
            Op::Rd(0),
            Op::Done,
        ],
        vec![Op::Wait(0), Op::T("woke"), Op::Rd(0), Op::Done],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run();
    assert_eq!(
        h.trace(),
        tr(&[
            (6, "same-slot-active"),
            (6, "r0=x"), // Active が先、NBA は後
            (6, "woke"),
            (6, "r0=9"),
        ])
    );
}

/// TC49 行 5 (N-14): 遅延 u64::MAX の NBA を時刻 1 で予約 → 予約されない。RT 警告 1 回。正常終了。
#[test]
fn tc49_nba_time_overflow() {
    let spec = Spec::default().var(L8).initial();
    let progs = vec![vec![
        Op::Delay(1),
        Op::Nba(0, 1, u64::MAX),
        Op::Delay(u64::MAX), // 溢れる遅延: このスレッドは起きない
        Op::T("never"),
    ]];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    let r = h.sim.run();
    assert_eq!(r.reason, ExitReason::NoEvents);
    assert_eq!(r.exit_code, 0);
    assert!(h.trace().is_empty());
    let d = h.out.diags();
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].code, codes::RT0008);
    assert_eq!(d[0].time, 1);
    assert_eq!(h.val(0), "x");
}

/// TC49 行 6: 同じ値を NBA で書く → 変化なしなので待ち合わせは起きない。
#[test]
fn tc49_same_value_no_wake() {
    let spec = Spec::default().var(L8).initial().initial().sens(&[any(0)]);
    let progs = vec![
        vec![Op::St(0, 1), Op::Wait(0), Op::T("woke"), Op::Done],
        vec![Op::Delay(1), Op::Nba(0, 1, 0), Op::T("wrote"), Op::Done],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run();
    assert_eq!(h.trace(), tr(&[(1, "wrote")]));
    // 待ちのスレッドは残っている。
    assert_eq!(h.sim.sched().live_threads(), 1);
}

/// TC54 (1): 時刻 10 で `$strobe` を予約してから `$finish` → strobe は表示されない [V-22]。
/// (2): `$finish` の後の Active の残りも実行しない。
#[test]
fn tc54_finish_skips_rest_and_postponed() {
    let spec = Spec::default().initial().initial().func(FSpec::SysArgs {
        sys: SysTaskId::Strobe,
        args: vec![],
    });
    let progs = vec![
        vec![Op::Delay(10), Op::Strobe(0), Op::Finish],
        vec![Op::Delay(10), Op::T("other")],
    ];
    let fprogs = vec![vec![FOp::T("strobe")]];
    let mut h = Harness::with_order(&spec, progs, fprogs, SchedOrder::Fifo);
    let r = h.sim.run();
    assert_eq!(r.reason, ExitReason::Finish { verbosity: 1 });
    assert_eq!(r.time, 10);
    assert_eq!(r.exit_code, 0);
    assert!(h.trace().is_empty());
    assert_eq!(h.out.stdout_string(), "");
    // 終わった後の run は同じ結果を返す。
    assert_eq!(h.sim.run(), r);
}

/// TC54 (3): `$stop` → 終了コード 0 [V-24]。(4): 事象が無くなって終わる → 0。
#[test]
fn tc54_stop_and_no_events() {
    let spec = Spec::default().initial();
    let mut h = Harness::with_order(
        &spec,
        vec![vec![Op::Delay(3), Op::Sys(SysTaskId::Stop)]],
        vec![],
        SchedOrder::Fifo,
    );
    let r = h.sim.run();
    assert_eq!((r.reason, r.time, r.exit_code), (ExitReason::Stop, 3, 0));
    let mut h = Harness::with_order(
        &spec,
        vec![vec![Op::Delay(4), Op::Done]],
        vec![],
        SchedOrder::Fifo,
    );
    let r = h.sim.run();
    assert_eq!(
        (r.reason, r.time, r.exit_code),
        (ExitReason::NoEvents, 4, 0)
    );
}

/// `$finish` をシステムタスクとして呼んだ場合 (§20.2)。
#[test]
fn finish_via_sys_task() {
    let spec = Spec::default().initial();
    let mut h = Harness::with_order(
        &spec,
        vec![vec![
            Op::Delay(2),
            Op::Sys(SysTaskId::Finish),
            Op::T("after"),
        ]],
        vec![],
        SchedOrder::Fifo,
    );
    let r = h.sim.run();
    assert_eq!(r.reason, ExitReason::Finish { verbosity: 1 });
    assert_eq!(r.time, 2);
    assert!(h.trace().is_empty());
}

/// NBA → Active を `n` 回繰り返すプロセス。
fn nba_chain(n: u64) -> Vec<Op> {
    let mut v = Vec::new();
    for i in 0..n {
        v.push(Op::Nba(0, i + 1, 0));
        v.push(Op::Wait(0));
    }
    v.push(Op::T("done"));
    v.push(Op::Done);
    v
}

fn delta_harness(n: u64, max_delta: u64) -> Harness {
    let spec = Spec::default().var(L8).initial().sens(&[any(0)]);
    Harness::new(
        &spec,
        vec![nba_chain(n)],
        vec![],
        SimOptions {
            max_delta,
            ..SimOptions::default()
        },
    )
}

/// TC55 行 1・2 (Q-7): 上限ちょうど N は通る、N-1 では RT エラー・終了コード 3。
#[test]
fn tc55_delta_limit_boundary() {
    let n = 50;
    let mut ok = delta_harness(n, n);
    let r = ok.sim.run();
    assert_eq!(r.reason, ExitReason::NoEvents);
    assert_eq!(ok.trace(), tr(&[(0, "done")]));
    let mut ng = delta_harness(n, n - 1);
    let r = ng.sim.run();
    assert_eq!(r.exit_code, 3);
    assert_eq!(
        r.reason,
        ExitReason::Error(RuntimeError::DeltaLimit {
            time: 0,
            limit: n - 1
        })
    );
    let d = ng.out.diags();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].code, codes::RT0002);
    assert!(d[0].message.contains("time 0"), "{}", d[0].message);
}

/// TC55 行 3: `always @(a) a <= ~a;` 相当の 0 遅延の発振は既定の上限で止まる。
#[test]
fn tc55_nba_oscillation_stops() {
    let spec = Spec::default().var(L8).initial().initial().sens(&[any(0)]);
    // W: @(a) a <= (交互の値); goto 0。書き手: 時刻 5 で a = 1。
    let progs = vec![
        vec![
            Op::Wait(0),
            Op::Nba(0, 2, 0),
            Op::Wait(0),
            Op::Nba(0, 1, 0),
            Op::Goto(0),
        ],
        vec![Op::Delay(5), Op::St(0, 1), Op::Done],
    ];
    let mut h = Harness::new(&spec, progs, vec![], SimOptions::default());
    let r = h.sim.run();
    assert_eq!(r.exit_code, 3);
    assert_eq!(
        r.reason,
        ExitReason::Error(RuntimeError::DeltaLimit {
            time: 5,
            limit: 1_000_000
        })
    );
}

/// TC55 行 4: `always #0 x = ~x;` (Inactive の繰り返し) もデルタに数える。
#[test]
fn tc55_inactive_loop_counts() {
    let spec = Spec::default().var(L8).initial();
    let progs = vec![vec![Op::Delay(0), Op::Goto(0)]];
    let mut h = Harness::new(
        &spec,
        progs,
        vec![],
        SimOptions {
            max_delta: 100,
            ..SimOptions::default()
        },
    );
    let r = h.sim.run();
    assert_eq!(
        r.reason,
        ExitReason::Error(RuntimeError::DeltaLimit {
            time: 0,
            limit: 100
        })
    );
}

/// TC55 行 5: 時刻が進むとデルタの数は 0 に戻る (時刻ごとに N 回までは何時刻でも続く)。
#[test]
fn tc55_delta_resets_per_time() {
    let k = 20u64;
    let spec = Spec::default().initial();
    let mut prog = Vec::new();
    for _ in 0..5 {
        for _ in 0..k {
            prog.push(Op::Delay(0));
        }
        prog.push(Op::Delay(1));
    }
    prog.push(Op::T("done"));
    prog.push(Op::Done);
    let mut h = Harness::new(
        &spec,
        vec![prog],
        vec![],
        SimOptions {
            max_delta: k,
            ..SimOptions::default()
        },
    );
    let r = h.sim.run();
    assert_eq!(r.reason, ExitReason::NoEvents);
    assert_eq!(h.trace(), tr(&[(5, "done")]));
}

/// TC55 行 6: 燃料が尽きる → RT エラー・終了コード 3。同じ燃料なら同じ時刻・同じ位置で止まる。
#[test]
fn tc55_fuel() {
    let run = || {
        let spec = Spec::default().initial();
        let progs = vec![vec![Op::Fuel(10), Op::T("step"), Op::Delay(1), Op::Goto(0)]];
        let mut h = Harness::new(
            &spec,
            progs,
            vec![],
            SimOptions {
                fuel: 35,
                ..SimOptions::default()
            },
        );
        let r = h.sim.run();
        (r, h.trace())
    };
    let (r1, t1) = run();
    let (r2, t2) = run();
    assert_eq!(r1.reason, ExitReason::Error(RuntimeError::Fuel));
    assert_eq!(r1.exit_code, 3);
    assert_eq!(r1.time, 3);
    assert_eq!(t1.len(), 3);
    assert_eq!((r1, t1), (r2, t2));
}

/// §5.5 (R-26): 初期化子 (`InitAction::Run`) は初期化モードで実行され、変化事象を起こさない。
/// `Const` は値を書く。
#[test]
fn init_actions_run_before_processes() {
    let mut spec = Spec::default()
        .var(L8)
        .var(L8)
        .sig(svsim_mir::SignalKind::Event, svsim_mir::VType::Event)
        .initial()
        .func(FSpec::Function);
    spec.extra_init.push(InitAction::Run {
        func: FuncId::from_u32(0),
        inst: InstId::from_u32(0),
    });
    let progs = vec![vec![Op::Rd(0), Op::Rd(1), Op::Done]];
    let fprogs = vec![vec![FOp::Mode, FOp::St(0, 5), FOp::Nba(1, 6), FOp::Trig(2)]];
    let mut h = Harness::new(&spec, progs, fprogs, SimOptions::default());
    h.sim.run();
    assert_eq!(
        h.trace(),
        tr(&[
            (0, "mode=Init"),
            (0, "store:ok"),
            (0, "nba:ok"),
            (0, "trigger:ok"),
            (0, "r0=5"),
            (0, "r1=x"), // 初期化子の NBA は時刻 0 の NBA 領域で反映
        ])
    );
    assert_eq!(h.val(1), "6");
}
