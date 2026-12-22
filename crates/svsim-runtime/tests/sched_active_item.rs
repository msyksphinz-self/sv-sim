//! スレッドの強制終了と切り離したスレッド (plan M2 §4.4 の 3、§5.2、§5.3、m-11、M2-T12。
//! test-plan M2-TC30-1)。`RtCtx::kill_thread`/`spawn_detached` を通して確かめる。

mod net_common;

use net_common::*;
use svsim_common::Idx;
use svsim_mir::*;
use svsim_runtime::*;

const ORDERS: [SchedOrder; 4] = [
    SchedOrder::Fifo,
    SchedOrder::Reverse,
    SchedOrder::Shuffle { seed: 5 },
    SchedOrder::Shuffle { seed: 6 },
];

fn child(parent: usize) -> ProcKind {
    ProcKind::ForkChild {
        parent: CodeRef::Proc(ProcId::new(parent)),
    }
}

/// プロセス 2 (fork の子の形の本体) を切り離して起動する。
fn spawn2(cx: &mut RtCtx<'_>) -> ThreadId {
    cx.spawn_detached(InstId::new(0), ProcId::new(2), &[])
        .unwrap()
}

/// スレッド 0 (T) を強制終了し、その枠を新しいスレッドに再利用させる。
fn kill_and_reuse() -> Step {
    step(|cx| {
        let t = ThreadId::new(0);
        cx.kill_thread(t).unwrap();
        assert_eq!(spawn2(cx), t, "the slot must be reused");
        None
    })
}

/// T (スレッド 0) を終えるときの T の居場所ごとに、T が二度と走らず、新しいスレッドが自分の予定どおりに
/// 1 回ずつ走ることを確かめる (TC30-1)。
#[test]
fn killed_thread_items_do_not_run_the_new_thread() {
    // 信号 0: T を起こす。信号 1: killer を起こす。
    let nets = || {
        Nets::new(
            Spec::default()
                .var(L1)
                .var(L1)
                .initial()
                .initial()
                .proc(child(0))
                .sens(&[(0, EdgeFilter::Any)])
                .sens(&[(1, EdgeFilter::Any)]),
        )
    };
    let run = |place: &str, order| {
        let t = trace();
        // (T の本体, killer の本体)
        let (body, killer) = match place {
            // killer の書き込みで T が Active に入った直後。
            "active" => (
                vec![wait(0), log(&t, "T")],
                vec![delay(4), st1(0, '1'), kill_and_reuse()],
            ),
            // T が `#0` で Inactive にいる。
            "inactive" => (
                vec![delay(4), st1(1, '1'), delay(0), log(&t, "T")],
                vec![wait(1), kill_and_reuse()],
            ),
            // T が時刻 10 のスロットにいる。
            "future" => (
                vec![delay(10), log(&t, "T")],
                vec![delay(4), kill_and_reuse()],
            ),
            // T が待ち合わせに登録されている: NBA の反映 (信号 0) で起きない。
            "nba" => (
                vec![wait(0), log(&t, "T")],
                vec![
                    delay(4),
                    step(|cx| {
                        let p = ResolvedPlace::whole(cx.design(), sid(0));
                        cx.schedule_nba(p, ValueRef::new(L1, &[1, 0]), 0).unwrap();
                        None
                    }),
                    kill_and_reuse(),
                ],
            ),
            _ => unreachable!(),
        };
        let new = vec![log(&t, "new"), delay(3), log(&t, "end")];
        let mut s = sim_with(&nets(), vec![body, killer, new], order);
        let r = run_ok(&mut s);
        assert_eq!(*t.borrow(), ["4 new", "7 end"], "{place} {order}");
        // 古い要素だけが残ったスロット (時刻 10) は終わりの時刻を延ばさない。
        assert_eq!(r.time, 7, "{place} {order}");
        assert_eq!(s.sched().live_threads(), 0);
        assert_eq!(s.frames().live_words(), 0);
    };
    for order in ORDERS {
        for place in ["active", "inactive", "future", "nba"] {
            run(place, order);
        }
    }
}

/// plan §5.2 (m-10 (b)、[要VCS確認 V-96]): 予約済みの NBA は、予約したスレッドを終えても反映される。
#[test]
fn nba_of_a_killed_thread_is_applied() {
    let n = Nets::new(Spec::default().var(L1).var(L1).initial().initial());
    for order in ORDERS {
        let nba = |sig, d| {
            step(move |cx| {
                let p = ResolvedPlace::whole(cx.design(), sid(sig));
                cx.schedule_nba(p, ValueRef::new(L1, &[1, 0]), d).unwrap();
                None
            })
        };
        let body = vec![nba(0, 0), nba(1, 5), st1(1, '0'), delay(20)];
        let killer = vec![
            delay(1),
            step(|cx| {
                cx.kill_thread(ThreadId::new(0)).unwrap();
                None
            }),
        ];
        let mut s = sim_with(&n, vec![body, killer], order);
        assert_eq!(run_ok(&mut s).time, 5);
        for sig in [0, 1] {
            assert_eq!(bin(s.design(), s.arena(), sig), "1", "{order}");
        }
    }
}

/// fork の木: 0 = 親 (子 2, 3)、2 = 子 (孫 4 と、切り離した 5)、1 = killer。
fn fork_tree(t: &Trace, victim: u32, order: SchedOrder) -> Simulation<StepBackend> {
    let n = Nets::new(
        Spec::default()
            .var(L1)
            .initial()
            .initial()
            .proc(child(0))
            .proc(child(0))
            .proc(child(2))
            .proc(child(0)),
    );
    let fork = |kids: &'static [usize]| {
        step(move |cx| {
            let th = cx.current();
            let f = cx.top(th).frame;
            for &k in kids {
                cx.spawn(th, ProcId::new(k), InstId::new(0), f).unwrap();
            }
            Some(Suspend::Join)
        })
    };
    let spawn5 = step(|cx| {
        cx.spawn_detached(InstId::new(0), ProcId::new(5), &[])
            .unwrap();
        None
    });
    // 本体が `victim` のスレッドを探して終える (ID は実行順で変わる)。
    let kill = step(move |cx| {
        let th = (0..8).map(ThreadId::new).find(|&th| {
            cx.is_alive(th) && cx.top(th).code == CodeRef::Proc(ProcId::new(victim as usize))
        });
        let th = th.expect("victim is alive");
        cx.kill_thread(th).unwrap();
        assert!(!cx.is_alive(th));
        cx.kill_thread(th).unwrap(); // 生きていなければ何もしない
        None
    });
    let progs = vec![
        vec![fork(&[2, 3]), log(t, "parent")],
        vec![delay(3), kill],
        vec![spawn5, fork(&[4]), log(t, "c2")],
        vec![delay(5), log(t, "c3")],
        vec![delay(4), log(t, "g4")],
        vec![delay(6), log(t, "d5")],
    ];
    sim_with(&n, progs, order)
}

/// plan §5.2: fork の子孫も終える。親の `join_pending` を減らす。切り離したスレッドは残る。
#[test]
fn kill_fork_trees() {
    let cases: [(u32, &[&str]); 4] = [
        // 親を終える → 子 2・3 と孫 4 も終わる。切り離した 5 は残る。
        (0, &["6 d5"]),
        // 子 2 を終える → 孫 4 も終わり、親は子 3 だけを待つ。
        (2, &["5 c3", "5 parent", "6 d5"]),
        // 孫を終える → 子 2 はその場 (時刻 3) で続きを実行する。
        (4, &["3 c2", "5 c3", "5 parent", "6 d5"]),
        // 切り離したスレッドだけを終える。
        (5, &["4 g4", "4 c2", "5 c3", "5 parent"]),
    ];
    for order in ORDERS {
        for (victim, want) in cases {
            let t = trace();
            let mut s = fork_tree(&t, victim, order);
            run_ok(&mut s);
            assert_eq!(*t.borrow(), want, "victim {victim} {order}");
            assert_eq!(s.sched().live_threads(), 0);
            assert_eq!(s.frames().live_words(), 0);
        }
    }
}

/// 実行中のスレッドが自分 (か自分の親) を終える: 印だけが付き、`Suspend::Done` で終わる。
#[test]
fn kill_the_running_thread() {
    for order in ORDERS {
        for kill_parent in [false, true] {
            let t = trace();
            let n = Nets::new(Spec::default().var(L1).initial().proc(child(0)));
            let fork = step(|cx| {
                let th = cx.current();
                let f = cx.top(th).frame;
                cx.spawn(th, ProcId::new(1), InstId::new(0), f).unwrap();
                Some(Suspend::Join)
            });
            let kill = step(move |cx| {
                let me = cx.current();
                assert!(!cx.current_killed());
                let target = if kill_parent { ThreadId::new(0) } else { me };
                cx.kill_thread(target).unwrap();
                assert!(cx.current_killed());
                assert!(cx.is_alive(me));
                assert_eq!(cx.is_alive(ThreadId::new(0)), !kill_parent);
                Some(Suspend::Done)
            });
            let progs = vec![
                vec![fork, log(&t, "parent")],
                vec![delay(2), kill, log(&t, "child")],
            ];
            let mut s = sim_with(&n, progs, order);
            run_ok(&mut s);
            let want: &[&str] = if kill_parent { &[] } else { &["2 parent"] };
            assert_eq!(*t.borrow(), want, "{order}");
            assert_eq!(s.sched().live_threads(), 0);
            assert_eq!(s.frames().live_words(), 0);
        }
    }
}

/// §9.4.5、plan §5.3: 引数を子の automatic 変数に写す。残りは初期値 (X)。合わなければ `RT0030`。
#[test]
fn spawn_detached_arguments() {
    let t = trace();
    let n = Nets::new(Spec::default().var(L1).initial().proc(child(0)));
    let t2 = t.clone();
    let show = step(move |cx| {
        let th = cx.current();
        let f = cx.top(th).frame;
        let a = &cx.design().procs[ProcId::new(1)].body.autos[AutoId::new(0)];
        let w = cx.frames().words(f, a.off, 2).to_vec();
        t2.borrow_mut().push(format!("{w:x?}"));
        None
    });
    let spawn = step(|cx| {
        let mut go = |v: &[ValueRef<'_>]| cx.spawn_detached(InstId::new(0), ProcId::new(1), v);
        let b8 = VType::int(8, false, false);
        go(&[ValueRef::new(L8, &[0xa5, 0x0f])]).unwrap();
        go(&[ValueRef::new(b8, &[0x3c])]).unwrap();
        go(&[]).unwrap();
        for bad in [
            &[ValueRef::new(L4, &[1, 0])][..],
            &[ValueRef::new(VType::Real, &[0])],
            &[ValueRef::new(L8, &[1, 0]); 2],
        ] {
            assert_eq!(go(bad).unwrap_err().code().0, "RT0030");
        }
        None
    });
    let mut s = sim(&n, vec![vec![spawn], vec![show]]);
    run_ok(&mut s);
    assert_eq!(*t.borrow(), ["[a5, f]", "[3c, 0]", "[ff, ff]"]);
    assert_eq!(s.sched().live_threads(), 0);
}
