//! M1-TC51: 待ち合わせ・エッジ・世代 (IEEE 1800-2023 §9.4.2、plan.md §6.3、R-2、N-1)。

mod common;

use common::*;
use svsim_mir::EdgeFilter;
use svsim_runtime::*;

/// 1 ビットの値 (aval, bval)。
const V0: (u64, u64) = (0, 0);
const V1: (u64, u64) = (1, 0);
const VX: (u64, u64) = (1, 1);
const VZ: (u64, u64) = (0, 1);

/// `old` → `new` の書き込みで、`edge` の待ちが起きるか。
fn wakes(ty: svsim_mir::VType, edge: EdgeFilter, old: (u64, u64), new: (u64, u64)) -> bool {
    let spec = Spec::default()
        .var(ty)
        .initial()
        .initial()
        .sens(&[(0, edge)]);
    let progs = vec![
        vec![
            Op::StRaw(0, old.0, old.1),
            Op::Delay(2),
            Op::StRaw(0, new.0, new.1),
            Op::Done,
        ],
        vec![Op::Delay(1), Op::Wait(0), Op::T("woke"), Op::Done],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run();
    h.trace() == tr(&[(2, "woke")])
}

/// §9.4.2 の表: posedge は 0→1/x/z と x/z→1 [V-12]。
#[test]
fn posedge_1bit() {
    let yes = [(V0, V1), (V0, VX), (V0, VZ), (VX, V1), (VZ, V1)];
    let no = [(V1, V0), (VX, VZ), (VZ, VX), (V1, V1)];
    for (o, n) in yes {
        assert!(wakes(L1, EdgeFilter::Pos, o, n), "{o:?} -> {n:?}");
    }
    for (o, n) in no {
        assert!(!wakes(L1, EdgeFilter::Pos, o, n), "{o:?} -> {n:?}");
    }
}

/// §9.4.2 の表: negedge は 1→0/x/z と x/z→0。
#[test]
fn negedge_1bit() {
    let yes = [(V1, V0), (V1, VX), (V1, VZ), (VX, V0), (VZ, V0)];
    let no = [(V0, V1), (VX, VZ), (V0, V0), (VX, V1)];
    for (o, n) in yes {
        assert!(wakes(L1, EdgeFilter::Neg, o, n), "{o:?} -> {n:?}");
    }
    for (o, n) in no {
        assert!(!wakes(L1, EdgeFilter::Neg, o, n), "{o:?} -> {n:?}");
    }
}

/// §9.4.2: 多ビットの信号のエッジは LSB の遷移で判定する。
#[test]
fn posedge_multibit_lsb() {
    assert!(wakes(L4, EdgeFilter::Pos, (0b0010, 0), (0b0011, 0)));
    assert!(!wakes(L4, EdgeFilter::Pos, (0b0001, 0), (0b1001, 0)));
    // Any は LSB 以外の変化でも起きる。
    assert!(wakes(L4, EdgeFilter::Any, (0b0001, 0), (0b1001, 0)));
}

/// Any の待ち (`@(a)`) で同じ値を書いても起きない。
#[test]
fn any_same_value() {
    assert!(!wakes(L4, EdgeFilter::Any, (5, 0), (5, 0)));
    assert!(!wakes(L4, EdgeFilter::Any, (5, 2), (5, 2)));
    assert!(wakes(L4, EdgeFilter::Any, (5, 0), (5, 2)));
}

/// `@(a or b)` のスレッドが `a` で起きる → 世代が 1 増え、`b` の登録は無効。続けて `b` が変わっても起きない。
#[test]
fn or_wait_invalidates_other_registration() {
    let spec = Spec::default()
        .var(L8)
        .var(L8)
        .initial()
        .initial()
        .sens(&[(0, EdgeFilter::Any), (1, EdgeFilter::Any)]);
    let progs = vec![
        vec![Op::Wait(0), Op::T("woke"), Op::Delay(10), Op::Done],
        vec![
            Op::Delay(1),
            Op::St(0, 1),
            Op::Delay(1),
            Op::St(1, 1),
            Op::Done,
        ],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run_until(0);
    let th = h
        .sim
        .sched()
        .proc_thread(svsim_mir::ProcInstId::from_u32(0))
        .unwrap();
    let g0 = h.sim.sched().generation(th);
    assert_eq!(h.sim.sched().waits(sid(1)).live(), 1);
    h.sim.run_until(1);
    assert_eq!(h.sim.sched().generation(th), g0 + 1);
    assert_eq!(h.sim.sched().waits(sid(1)).live(), 0);
    assert_eq!(h.sim.sched().waits(sid(1)).dead(), 1);
    h.sim.run();
    assert_eq!(h.trace(), tr(&[(1, "woke")]));
}

/// N-1: fork の子 T が `@(a or b)` で待ち、`a` で起きて Done → 次の fork の子が同じ ID を再利用して `@(c)`
/// で待つ → `b` が変わっても新しいスレッドは起きない。その後 `c` が変わると起きる。
#[test]
fn n1_reused_id_not_woken_by_stale_registration() {
    // s0 = a, s1 = b, s2 = c。proc0 = 親、proc1 = K1、proc2 = K2、proc3 = 書き手。
    let spec = Spec::default()
        .var(L8)
        .var(L8)
        .var(L8)
        .initial()
        .child()
        .child()
        .initial()
        .sens(&[(0, EdgeFilter::Any), (1, EdgeFilter::Any)])
        .sens(&[(2, EdgeFilter::Any)]);
    let progs = vec![
        vec![Op::Fork(vec![1]), Op::Fork(vec![2]), Op::Done],
        vec![Op::TTh("K1wait"), Op::Wait(0), Op::TTh("K1woke"), Op::Done],
        vec![Op::TTh("K2wait"), Op::Wait(1), Op::TTh("K2woke"), Op::Done],
        vec![
            Op::Delay(1),
            Op::St(0, 1),
            Op::Delay(1),
            Op::St(1, 1),
            Op::Delay(1),
            Op::St(2, 1),
            Op::Done,
        ],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run();
    let t = h.trace();
    // 親 = #0、書き手 = #1、K1 = #2。K1 の ID を K2 が再利用する。
    assert_eq!(
        t,
        tr(&[
            (0, "K1wait#2"),
            (1, "K1woke#2"),
            (1, "K2wait#2"),
            (3, "K2woke#2")
        ])
    );
}

/// R-2: `always @(a or b)` で `a` だけが 10^5 回変化しても、`b` のリストの長さは常に
/// `2 × 有効数 + 8` 以下。詰め直しの後も登録順が保たれる。
#[test]
fn r2_wait_list_bounded() {
    let n: u64 = 100_000;
    let spec = Spec::default()
        .var(L8)
        .var(L8)
        .initial()
        .initial()
        .initial()
        .sens(&[(0, EdgeFilter::Any), (1, EdgeFilter::Any)]);
    let mut w = Vec::with_capacity(2 * n as usize + 1);
    for i in 0..n {
        w.push(Op::Delay(1));
        w.push(Op::St(0, i % 2));
    }
    w.push(Op::Done);
    let progs = vec![
        vec![Op::Wait(0), Op::Goto(0)],
        vec![Op::Wait(0), Op::Goto(0)],
        w,
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    let w1 = tid(0);
    let w2 = tid(1);
    let mut max_len = 0;
    let mut t = 0;
    while t <= n {
        let r = h.sim.run_until(t);
        let wl = h.sim.sched().waits(sid(1));
        max_len = max_len.max(wl.len());
        assert!(wl.len() <= 2 * wl.live() + 8, "t={t} len={}", wl.len());
        assert!(wl.len() <= 12, "t={t} len={}", wl.len());
        // 有効な登録は W1, W2 の順。
        let live: Vec<ThreadId> = wl
            .entries()
            .iter()
            .filter(|e| h.sim.sched().generation(e.th) == e.generation)
            .map(|e| e.th)
            .collect();
        if t > 0 {
            assert_eq!(live, vec![w1, w2], "t={t}");
        }
        if !r.is_paused() {
            break;
        }
        t += if t < 200 { 1 } else { 997 };
    }
    // 無効な登録は溜まる (2 → 6) が、詰め直しで 2·10^5 件まで伸びない。
    assert!(max_len >= 4, "max {max_len}");
}

/// 世代は `u64` で、ID の枠ごとに単調増加 (スレッドの Done でも増える。N-1)。
#[test]
fn generation_bumps_on_done() {
    let spec = Spec::default().initial();
    let mut h = Harness::with_order(
        &spec,
        vec![vec![Op::Delay(1), Op::Done]],
        vec![],
        SchedOrder::Fifo,
    );
    h.sim.run_until(0);
    let g: u64 = h.sim.sched().generation(tid(0));
    h.sim.run();
    assert_eq!(h.sim.sched().generation(tid(0)), g + 1);
}

/// §15.5: 名前付きイベントの起動で待っているスレッドが起きる。
#[test]
fn event_trigger_wakes() {
    let spec = Spec::default()
        .sig(svsim_mir::SignalKind::Event, svsim_mir::VType::Event)
        .initial()
        .initial()
        .sens(&[(0, EdgeFilter::Any)]);
    let progs = vec![
        vec![Op::Wait(0), Op::T("woke"), Op::Done],
        vec![Op::Delay(3), Op::Trig(0), Op::Done],
    ];
    let mut h = Harness::with_order(&spec, progs, vec![], SchedOrder::Fifo);
    h.sim.run();
    assert_eq!(h.trace(), tr(&[(3, "woke")]));
}
