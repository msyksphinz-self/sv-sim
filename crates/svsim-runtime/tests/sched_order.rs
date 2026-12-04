//! M1-TC50: 実行順の規則と逆順モード・shuffle モード (plan.md §6.5 規則 1〜7、R-21、N-4、Q-11。
//! IEEE 1800-2023 §4.7 は同じ領域の中の順序を規定しない)。

mod common;

use common::*;
use svsim_common::Idx;
use svsim_mir::{EdgeFilter, ProcKind, SensId};
use svsim_runtime::*;

fn any(s: u32) -> (u32, EdgeFilter) {
    (s, EdgeFilter::Any)
}

fn cont(sens: u32) -> ProcKind {
    ProcKind::ContAssign {
        sens: SensId::new(sens as usize),
    }
}

/// 時刻 0: 連続代入 C1, C2 と initial I1, I2 (`proc_insts` の順) (規則 1)。
#[test]
fn time0_order() {
    let spec = Spec::default()
        .var(L8)
        .sens(&[any(0)])
        .proc(cont(0))
        .proc(cont(0))
        .initial()
        .initial();
    let progs = || {
        vec![
            vec![Op::T("C1"), Op::WaitStatic],
            vec![Op::T("C2"), Op::WaitStatic],
            vec![Op::T("I1"), Op::Done],
            vec![Op::T("I2"), Op::Done],
        ]
    };
    let mut f = Harness::with_order(&spec, progs(), vec![], SchedOrder::Fifo);
    f.sim.run();
    assert_eq!(f.trace(), tr(&[(0, "C1"), (0, "C2"), (0, "I1"), (0, "I2")]));
    let mut r = Harness::with_order(&spec, progs(), vec![], SchedOrder::Reverse);
    r.sim.run();
    assert_eq!(r.trace(), tr(&[(0, "I2"), (0, "I1"), (0, "C2"), (0, "C1")]));
}

/// 規則 2 (R-21) と N-4: 1 回の書き込みで静的な感度 C と動的な待ち W1, W2 (この順に登録) が起きる。
/// fifo は C, W1, W2、reverse は W2, W1, C。
#[test]
fn one_write_static_then_dynamic() {
    // s0 = a。C は a に静的な感度 (ProcInstId 0)。
    let mut spec = Spec::default()
        .var(L8)
        .sens(&[any(0)])
        .proc(cont(0))
        .initial()
        .initial()
        .initial();
    spec.static_sens.push((0, 0));
    let progs = || {
        vec![
            vec![Op::T("C"), Op::WaitStatic],
            vec![Op::Wait(0), Op::T("W1"), Op::Done],
            vec![Op::Delay(1), Op::Wait(0), Op::T("W2"), Op::Done],
            vec![Op::Delay(2), Op::St(0, 1), Op::Delay(1), Op::Done],
        ]
    };
    let mut f = Harness::with_order(&spec, progs(), vec![], SchedOrder::Fifo);
    f.sim.run();
    assert_eq!(f.trace_at("2 "), tr(&[(2, "C"), (2, "W1"), (2, "W2")]));
    let mut r = Harness::with_order(&spec, progs(), vec![], SchedOrder::Reverse);
    r.sim.run();
    assert_eq!(r.trace_at("2 "), tr(&[(2, "W2"), (2, "W1"), (2, "C")]));
}

/// 規則 3・7: Inactive から移したスレッドは、fifo では Delay 0 した順、reverse ではその逆の順で再開する。
#[test]
fn inactive_resume_order() {
    let spec = Spec::default().initial().initial().initial();
    let progs = || {
        ["A", "B", "C"]
            .iter()
            .map(|n| {
                let n1: &'static str = Box::leak(format!("{n}1").into_boxed_str());
                let n2: &'static str = Box::leak(format!("{n}2").into_boxed_str());
                vec![Op::T(n1), Op::Delay(0), Op::T(n2), Op::Done]
            })
            .collect::<Vec<_>>()
    };
    let mut f = Harness::with_order(&spec, progs(), vec![], SchedOrder::Fifo);
    f.sim.run();
    assert_eq!(
        f.trace(),
        tr(&[
            (0, "A1"),
            (0, "B1"),
            (0, "C1"),
            (0, "A2"),
            (0, "B2"),
            (0, "C2")
        ])
    );
    let mut r = Harness::with_order(&spec, progs(), vec![], SchedOrder::Reverse);
    r.sim.run();
    // 時刻 0 に C, B, A の順で Delay 0 → Inactive [C, B, A] → 取り出しは末尾から A, B, C。
    assert_eq!(
        r.trace(),
        tr(&[
            (0, "C1"),
            (0, "B1"),
            (0, "A1"),
            (0, "A2"),
            (0, "B2"),
            (0, "C2")
        ])
    );
}

/// 規則 6: fork の子 K1, K2, K3。親は全員の Done の後。
#[test]
fn fork_children_order() {
    let spec = Spec::default().initial().child().child().child();
    let progs = || {
        vec![
            vec![Op::Fork(vec![1, 2, 3]), Op::T("P"), Op::Done],
            vec![Op::T("K1"), Op::Done],
            vec![Op::T("K2"), Op::Done],
            vec![Op::T("K3"), Op::Done],
        ]
    };
    let mut f = Harness::with_order(&spec, progs(), vec![], SchedOrder::Fifo);
    f.sim.run();
    assert_eq!(f.trace(), tr(&[(0, "K1"), (0, "K2"), (0, "K3"), (0, "P")]));
    let mut r = Harness::with_order(&spec, progs(), vec![], SchedOrder::Reverse);
    r.sim.run();
    assert_eq!(r.trace(), tr(&[(0, "K3"), (0, "K2"), (0, "K1"), (0, "P")]));
}

/// 規則 2 (`queued`): 既に Active にある静的な感度のスレッドは二重に入らない。
#[test]
fn static_thread_not_queued_twice() {
    for order in [SchedOrder::Fifo, SchedOrder::Reverse] {
        let mut spec = Spec::default()
            .var(L8)
            .sens(&[any(0)])
            .proc(cont(0))
            .initial();
        spec.static_sens.push((0, 0));
        let progs = vec![
            vec![Op::T("C"), Op::WaitStatic],
            vec![
                Op::Delay(1),
                Op::St(0, 1),
                Op::St(0, 2),
                Op::St(0, 3),
                Op::Done,
            ],
        ];
        let mut h = Harness::with_order(&spec, progs, vec![], order);
        h.sim.run();
        assert_eq!(h.trace(), tr(&[(0, "C"), (1, "C")]), "{order}");
    }
}

/// 規則 3・7: 同じ時刻の未来のスロットに入れた順で再開する (reverse は逆)。
#[test]
fn future_slot_order() {
    let spec = Spec::default().initial().initial();
    let progs = || {
        vec![
            vec![Op::T("A1"), Op::Delay(5), Op::T("A2"), Op::Done],
            vec![Op::T("B1"), Op::Delay(5), Op::T("B2"), Op::Done],
        ]
    };
    let mut f = Harness::with_order(&spec, progs(), vec![], SchedOrder::Fifo);
    f.sim.run();
    assert_eq!(f.trace(), tr(&[(0, "A1"), (0, "B1"), (5, "A2"), (5, "B2")]));
    let mut r = Harness::with_order(&spec, progs(), vec![], SchedOrder::Reverse);
    r.sim.run();
    // 予約は B, A の順 → 取り出しは末尾から A, B (予約した順の逆)。
    assert_eq!(r.trace(), tr(&[(0, "B1"), (0, "A1"), (5, "A2"), (5, "B2")]));
}

/// 8 スレッドが 1 回の書き込みで起きる設計。時刻 1 のトレースを返す。
fn eight_waiters(order: SchedOrder) -> (Vec<String>, Vec<String>) {
    let mut spec = Spec::default().var(L8).sens(&[any(0)]);
    let mut progs = Vec::new();
    let names = ["W0", "W1", "W2", "W3", "W4", "W5", "W6", "W7"];
    for n in names {
        spec = spec.initial();
        progs.push(vec![Op::Wait(0), Op::T(n), Op::Done]);
    }
    spec = spec.initial();
    progs.push(vec![Op::Delay(1), Op::St(0, 1), Op::Done]);
    let mut h = Harness::with_order(&spec, progs, vec![], order);
    h.sim.run();
    (h.trace_at("1 "), h.trace())
}

/// Q-11 shuffle: 同じ seed で 2 回 → 同じ順 (決定的)。各 seed の順は順列。seed 1〜16 の少なくとも 1 つで
/// fifo と違う。
#[test]
fn shuffle_deterministic_and_permutes() {
    let (fifo, _) = eight_waiters(SchedOrder::Fifo);
    let mut sorted_fifo = fifo.clone();
    sorted_fifo.sort();
    let mut differs = Vec::new();
    for seed in 1..=16u64 {
        let (a, full_a) = eight_waiters(SchedOrder::Shuffle { seed });
        let (_, full_b) = eight_waiters(SchedOrder::Shuffle { seed });
        assert_eq!(full_a, full_b, "seed {seed}");
        let mut s = a.clone();
        s.sort();
        assert_eq!(s, sorted_fifo, "seed {seed} is not a permutation");
        if a != fifo {
            differs.push(seed);
        }
    }
    assert!(!differs.is_empty());
    // 固定した seed の結果 (この実装の乱数で fifo と違う seed)。
    assert!(differs.contains(&1), "{differs:?}");
    // 大きな seed も受ける。
    let (a, _) = eight_waiters(SchedOrder::Shuffle { seed: u64::MAX });
    assert_eq!(a.len(), 8);
}

/// Q-11: shuffle でも NBA の反映順と begin-end の中の順は fifo と同じ (§4.6)。
#[test]
fn shuffle_keeps_nba_order() {
    for seed in [1u64, 2, 3, 0xdead_beef] {
        let spec = Spec::default()
            .var(L8)
            .var(L8)
            .initial()
            .initial()
            .initial()
            .sens(&[any(1)]);
        let progs = vec![
            vec![
                Op::Nba(0, 1, 0),
                Op::Nba(0, 2, 0),
                Op::Nba(1, 5, 0),
                Op::Done,
            ],
            vec![Op::T("x1"), Op::T("x2"), Op::T("x3"), Op::Done],
            vec![Op::Wait(0), Op::Rd(0), Op::Done],
        ];
        let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Shuffle { seed });
        h.sim.run();
        assert_eq!(h.val(0), "2");
        assert_eq!(h.val(1), "5");
        let xs: Vec<String> = h.trace().into_iter().filter(|s| s.contains(" x")).collect();
        assert_eq!(xs, tr(&[(0, "x1"), (0, "x2"), (0, "x3")]));
        assert_eq!(h.trace_at("0 r0"), tr(&[(0, "r0=2")]));
    }
}

/// Q-11: 乱数の状態はスナップショットに含まれ、復元後の順は復元前の続きと同じ。
#[test]
fn shuffle_state_in_snapshot() {
    let mk = || {
        let mut spec = Spec::default().var(L8).sens(&[any(0)]);
        let mut progs = Vec::new();
        let names = ["W0", "W1", "W2", "W3", "W4", "W5"];
        for n in names {
            spec = spec.initial();
            progs.push(vec![Op::Wait(0), Op::T(n), Op::Goto(0)]);
        }
        spec = spec.initial();
        let mut w = Vec::new();
        for t in 1..=10 {
            w.push(Op::Delay(1));
            w.push(Op::St(0, t));
        }
        w.push(Op::Done);
        progs.push(w);
        Harness::with_order(&spec, progs, vec![], SchedOrder::Shuffle { seed: 42 })
    };
    let mut a = mk();
    a.sim.run_until(4);
    let snap = a.sim.snapshot();
    let before = a.trace().len();
    a.sim.run();
    let tail: Vec<String> = a.trace()[before..].to_vec();
    let mut b = mk();
    b.sim.restore(&snap);
    b.sim.run();
    assert_eq!(b.trace(), tail);
    assert!(!tail.is_empty());
}
