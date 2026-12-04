//! M1-TC53: Postponed 領域 — `$strobe`・`$monitor`・書き込みの禁止 (IEEE 1800-2023 §4.4.2.9, §21.2.2,
//! §21.2.3、plan.md §6.2, §6.4、N-7、N-20)。
//!
//! 表示の書式は T16 が実装するので、ここでは**表示の行数と run_func の呼び出し順**だけを見る。

mod common;

use common::*;
use svsim_mir::{EdgeFilter, SignalKind, SysTaskId};
use svsim_runtime::*;

fn strobe_fn() -> FSpec {
    FSpec::SysArgs {
        sys: SysTaskId::Strobe,
        args: vec![(L8, true)],
    }
}

fn monitor_fn(args: Vec<(svsim_mir::VType, bool)>) -> FSpec {
    FSpec::SysArgs {
        sys: SysTaskId::Monitor,
        args,
    }
}

fn lines(h: &Harness) -> usize {
    h.out.stdout_string().lines().count()
}

/// 同じ時刻に `$strobe` を 2 回 (S1, S2) → Postponed で S1, S2 の順。値は Postponed の時点の値 (§21.2.2)。
#[test]
fn strobe_order_and_value() {
    let spec = Spec::default()
        .var(L8)
        .initial()
        .func(strobe_fn())
        .func(strobe_fn());
    let progs = vec![vec![
        Op::St(0, 1),
        Op::Strobe(0),
        Op::St(0, 2),
        Op::Strobe(1),
        Op::Done,
    ]];
    let fprogs = vec![
        vec![FOp::T("S1"), FOp::Rd(0), FOp::Copy { temp: 0, sig: 0 }],
        vec![FOp::T("S2"), FOp::Rd(0), FOp::Copy { temp: 0, sig: 0 }],
    ];
    let mut h = Harness::with_order(&spec, progs, fprogs, SchedOrder::Reverse);
    h.sim.run();
    assert_eq!(
        h.trace(),
        tr(&[(0, "S1"), (0, "r0=2"), (0, "S2"), (0, "r0=2")])
    );
    assert_eq!(h.out.stdout_string(), "2\n2\n"); // 仮の書式 (T16 で変わる)
}

/// `$monitor` を時刻 0 に呼ぶ → 時刻 0 の Postponed で必ず 1 回表示。同じスロットで引数が 3 回変わっても
/// 表示は 1 回 [V-28]。変わらない時刻は表示しない。
#[test]
fn monitor_first_and_once_per_slot() {
    let spec = Spec::default()
        .var(L8)
        .initial()
        .func(monitor_fn(vec![(L8, true)]));
    let progs = vec![vec![
        Op::Monitor(0),
        Op::Delay(1),
        Op::St(0, 1),
        Op::St(0, 2),
        Op::St(0, 3),
        Op::Delay(1),
        Op::T("t2"),
        Op::Delay(1),
        Op::St(0, 4),
        Op::Done,
    ]];
    let fprogs = vec![vec![FOp::Copy { temp: 0, sig: 0 }]];
    let mut h = Harness::with_order(&spec, progs, fprogs, SchedOrder::Fifo);
    h.sim.run();
    assert_eq!(h.out.stdout_string(), "x\n3\n4\n");
}

/// N-20: `compare = false` の引数 (`$time` 等) だけが変わっても表示しない。
#[test]
fn monitor_ignores_non_compare_args() {
    let spec = Spec::default()
        .var(L8)
        .initial()
        .func(monitor_fn(vec![(L8, false), (L8, true)]));
    let progs = vec![vec![
        Op::St(0, 7),
        Op::Monitor(0),
        Op::Delay(1),
        Op::T("t1"),
        Op::Delay(1),
        Op::T("t2"),
        Op::Delay(1),
        Op::St(0, 8),
        Op::Done,
    ]];
    let fprogs = vec![vec![FOp::Now { temp: 0 }, FOp::Copy { temp: 1, sig: 0 }]];
    let mut h = Harness::with_order(&spec, progs, fprogs, SchedOrder::Fifo);
    h.sim.run();
    assert_eq!(h.out.stdout_string(), "0 7\n3 8\n");
}

/// `$monitoroff` の後の変化は表示しない。`$monitoron` で、値が変わっていなくても 1 回表示 [V-28]。
#[test]
fn monitor_on_off() {
    let spec = Spec::default()
        .var(L8)
        .initial()
        .func(monitor_fn(vec![(L8, true)]));
    let progs = vec![vec![
        Op::St(0, 1),
        Op::Monitor(0),
        Op::Delay(1),
        Op::Sys(SysTaskId::MonitorOff),
        Op::St(0, 2),
        Op::Delay(1),
        Op::St(0, 3),
        Op::Delay(1),
        Op::Sys(SysTaskId::MonitorOn),
        Op::Delay(1),
        Op::T("t4"),
        Op::Done,
    ]];
    let fprogs = vec![vec![FOp::Copy { temp: 0, sig: 0 }]];
    let mut h = Harness::with_order(&spec, progs, fprogs, SchedOrder::Fifo);
    h.sim.run();
    // t0: 1 (最初)、t1・t2: off、t3: on で 1 回 (値 3)、t4: 変化なし。
    assert_eq!(h.out.stdout_string(), "1\n3\n");
}

/// `$monitor` を 2 回呼ぶ → 後の呼び出しで置き換わる (前の引数の変化では表示しない)。
#[test]
fn monitor_replaced() {
    let spec = Spec::default()
        .var(L8)
        .var(L8)
        .initial()
        .func(monitor_fn(vec![(L8, true)]))
        .func(monitor_fn(vec![(L8, true)]));
    let progs = vec![vec![
        Op::St(0, 1),
        Op::St(1, 5),
        Op::Monitor(0),
        Op::Delay(1),
        Op::Monitor(1),
        Op::Delay(1),
        Op::St(0, 2),
        Op::Delay(1),
        Op::St(1, 6),
        Op::Done,
    ]];
    let fprogs = vec![
        vec![FOp::T("M0"), FOp::Copy { temp: 0, sig: 0 }],
        vec![FOp::T("M1"), FOp::Copy { temp: 0, sig: 1 }],
    ];
    let mut h = Harness::with_order(&spec, progs, fprogs, SchedOrder::Fifo);
    h.sim.run();
    assert_eq!(h.out.stdout_string(), "1\n5\n6\n");
    assert_eq!(h.trace(), tr(&[(0, "M0"), (1, "M1"), (2, "M1"), (3, "M1")]));
}

/// N-7: Postponed で合成関数から呼んだ利用者関数が信号に書く → RT エラー、値は書かれない。
/// `SubrStatic` への書き込みは書かれ、待ち合わせは起きない。NBA・イベントの起動は RT エラー。
#[test]
fn postponed_side_effects() {
    let spec = Spec::default()
        .var(L8)
        .sig(SignalKind::SubrStatic, L8)
        .sig(SignalKind::Event, svsim_mir::VType::Event)
        .initial()
        .initial()
        .sens(&[(1, EdgeFilter::Any)])
        .func(FSpec::SysArgs {
            sys: SysTaskId::Strobe,
            args: vec![],
        });
    let progs = vec![
        vec![
            Op::St(0, 1),
            Op::Strobe(0),
            Op::Delay(1),
            Op::T("t1"),
            Op::Done,
        ],
        vec![Op::Wait(0), Op::T("woke"), Op::Done],
    ];
    let fprogs = vec![vec![
        FOp::Mode,
        FOp::St(0, 9),
        FOp::St(1, 4),
        FOp::Nba(0, 9),
        FOp::Trig(2),
    ]];
    let mut h = Harness::with_order(&spec, progs, fprogs, SchedOrder::Fifo);
    let r = h.sim.run();
    assert_eq!(r.reason, ExitReason::NoEvents);
    assert_eq!(
        h.trace(),
        tr(&[
            (0, "mode=Postponed"),
            (0, "store:RT0005"),
            (0, "store:ok"),
            (0, "nba:RT0006"),
            (0, "trigger:RT0007"),
            (1, "t1"),
        ])
    );
    assert_eq!(h.val(0), "1");
    assert_eq!(h.val(1), "4");
    assert_eq!(h.val(2), "0");
}

/// N-7、V-22: Postponed の合成関数の中の `$finish` → `FuncOutcome::Finish`。残りの Postponed
/// (後の `$strobe`、`$monitor`) を実行せずに終える。
#[test]
fn postponed_finish_stops_rest() {
    let spec = Spec::default()
        .var(L8)
        .initial()
        .func(strobe_fn())
        .func(strobe_fn())
        .func(monitor_fn(vec![(L8, true)]));
    let progs = vec![vec![
        Op::Monitor(2),
        Op::Delay(2),
        Op::Strobe(0),
        Op::Strobe(1),
        Op::Delay(1),
        Op::T("never"),
    ]];
    let fprogs = vec![
        vec![FOp::T("S0"), FOp::Finish],
        vec![FOp::T("S1")],
        vec![FOp::T("M")],
    ];
    let mut h = Harness::with_order(&spec, progs, fprogs, SchedOrder::Fifo);
    let r = h.sim.run();
    assert_eq!(r.reason, ExitReason::Finish { verbosity: 1 });
    assert_eq!(r.time, 2);
    assert_eq!(h.trace(), tr(&[(0, "M"), (2, "S0")]));
    assert_eq!(lines(&h), 1);
    // フレームは返してある。
    assert_eq!(h.sim.frames().live_words(), 6);
}

/// `$stop` も同じ (§20.2)。
#[test]
fn postponed_stop() {
    let spec = Spec::default().initial().func(FSpec::SysArgs {
        sys: SysTaskId::Strobe,
        args: vec![],
    });
    let progs = vec![vec![Op::Delay(4), Op::Strobe(0), Op::Done]];
    let fprogs = vec![vec![FOp::Stop]];
    let mut h = Harness::with_order(&spec, progs, fprogs, SchedOrder::Fifo);
    let r = h.sim.run();
    assert_eq!((r.reason, r.time, r.exit_code), (ExitReason::Stop, 4, 0));
}
