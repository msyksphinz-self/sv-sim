//! ネットの核の単体テストのうち、`ActiveItem` の列と crate 内の API を見るもの (plan M2 §4.4。
//! test-plan M2-TC23-2、TC24 の単体、TC27-6/8、TC29-4)。ゲート・網の中身 (M2-T11) に依らない。

use svsim_common::Idx;
use svsim_logic::strength::SVal;
use svsim_logic::strength::Strength::*;
use svsim_mir::*;

use super::net_common::*;
use super::*;
use crate::net::delay::{PendingKey, schedule_gate};
use crate::sched::ActiveItem;
use crate::{SchedOrder, Simulation, ThreadId};

fn gate(i: usize) -> ActiveItem {
    ActiveItem::Gate(GateId::new(i))
}
fn comp(i: usize) -> ActiveItem {
    ActiveItem::Comp(CompId::new(i))
}
fn active(s: &Simulation<StepBackend>) -> Vec<ActiveItem> {
    s.sched().active().collect()
}

fn out(sig: u32, slot: u32) -> GatePin {
    GatePin {
        sig: sid(sig as usize),
        elem: None,
        bit: 0,
        out: Some(GateOut::Slot(DrvSlotId::new(slot as usize))),
        reads_strength: false,
    }
}
fn input(sig: usize, reads_strength: bool) -> GatePin {
    GatePin {
        sig: sid(sig),
        elem: None,
        bit: 0,
        out: None,
        reads_strength,
    }
}

/// n = 信号 0 (`Strength`: プロセスの枠 `a` (pull)、強度の枠 `b`)、信号 1 = rnmos の出力、
/// 信号 2/3 = `and` の入力と、網 0 のスイッチの制御 (信号 3)、信号 4/5 = 網の節点。
/// プロセス: 0 = 連続代入 (n に静的な感度)、1 = initial、2 = initial。
fn design() -> Nets {
    let mut spec = Spec::default();
    for _ in 0..6 {
        spec = spec.sig(SignalKind::Net, L1);
    }
    let mut n = Nets::new(
        spec.sens(&[(0, EdgeFilter::Any), (3, EdgeFilter::Any)])
            .proc(ProcKind::ContAssign {
                sens: SensId::new(0),
            })
            .initial()
            .initial(),
    );
    n.spec.static_sens = vec![(0, 0), (3, 0)];
    let s = ResMode::Strength;
    let a = n.slot(0, ds(Pull, Pull));
    let b = n.slot_with(0, SlotFormat::Strength, ST);
    let o1 = n.slot_with(1, SlotFormat::Strength, ST);
    let o2 = n.slot(1, ST);
    let p = n.slot_with(4, SlotFormat::Strength, ST);
    n.units
        .push(Unit::new(ResKind::Wire, s, 1, 0, 0).taps(&[(a, 0), (b, 0)]));
    n.units
        .push(Unit::new(ResKind::Wire, s, 1, 1, 0).taps(&[(o1, 0), (o2, 0)]));
    let mut u = Unit::new(ResKind::Wire, s, 1, 4, 0).taps(&[(p, 0)]);
    u.comp = Some(0);
    n.units.push(u);
    let mut u = Unit::new(ResKind::Wire, s, 1, 5, 0);
    u.comp = Some(0);
    n.units.push(u);
    // ゲート 0: and (4 値の入力 3, 2)。ゲート 1: rnmos (データ = n)。
    n.gates.push((
        GateKind::Nary(svsim_logic::strength::GateFn::And),
        vec![out(1, o2), input(3, false), input(2, false)],
        None,
    ));
    n.gates.push((
        GateKind::Mos {
            ctl_high: true,
            resistive: true,
        },
        vec![out(1, o1), input(0, true), input(3, false)],
        None,
    ));
    n.comps.push(vec![(
        SwitchKind::Tranif {
            ctl_high: true,
            resistive: false,
        },
        0,
        1,
        Some(SwitchCtl {
            sig: sid(3),
            elem: None,
            bit: 0,
        }),
    )]);
    n
}

fn ready() -> Simulation<StepBackend> {
    let mut s = sim(&design(), vec![vec![], vec![], vec![]]);
    s.test_init();
    s
}

/// 時刻 0 の順 (§4.4 の 6): 連続代入 → 全ゲート → 全網 → initial。
#[test]
fn time_zero_order() {
    let mut s = ready();
    assert!(active(&s).is_empty());
    s.test_cx().sched.begin_slot(0);
    let th = |i| ActiveItem::Thread {
        th: ThreadId::new(i),
        generation: 0,
    };
    assert_eq!(active(&s), [th(0), gate(0), gate(1), comp(0), th(1), th(2)]);
    // 取り出しの規則は要素の種類によらない (TC30-3)。
    let pops = |order| {
        let mut s = sim_with(&design(), vec![vec![], vec![], vec![]], order);
        s.test_init();
        let cx = s.test_cx();
        cx.sched.begin_slot(0);
        std::iter::from_fn(|| cx.sched.pop_active()).collect::<Vec<_>>()
    };
    let fifo = pops(SchedOrder::Fifo);
    assert_eq!(fifo, active(&s));
    let mut rev = pops(SchedOrder::Reverse);
    rev.reverse();
    assert_eq!(rev, fifo);
    let sh = pops(SchedOrder::Shuffle { seed: 5 });
    assert_eq!(sh, pops(SchedOrder::Shuffle { seed: 5 }));
    assert_ne!(sh, fifo);
    assert_eq!(sh.len(), fifo.len());
}

/// 1 回の書き込みで起きるものの順 (§4.4 の 5): 静的な感度 → ゲート → 網 → 動的な待ち合わせ。同じ要素は
/// 1 個だけ (TC27-8)。
#[test]
fn wake_order_and_no_duplicates() {
    let mut s = ready();
    let mut cx = s.test_cx();
    let waiter = ThreadId::new(2);
    cx.sched.register_wait(waiter, sid(3), EdgeFilter::Any);
    put(&mut cx, 3, 0, 1, 1, 0);
    put(&mut cx, 3, 0, 1, 0, 0);
    put(&mut cx, 2, 0, 1, 0, 0);
    let items = active(&s);
    assert_eq!(items[1..4], [gate(0), gate(1), comp(0)]);
    assert!(matches!(items[0], ActiveItem::Thread { th, .. } if th == ThreadId::new(0)));
    assert!(matches!(items[4], ActiveItem::Thread { th, .. } if th == waiter));
    assert_eq!(items.len(), 5);
    // 誰も見ていない信号では何も起きない。
    let mut cx = s.test_cx();
    assert!(!cx.sched.has_watchers(sid(5)));
    put(&mut cx, 5, 0, 1, 1, 0);
    assert_eq!(active(&s).len(), 5);
}

/// TC24 の単体版 (R-2、Q-2 暫定 V-116): 強度の面だけが変わったら、強度を読むゲートだけを起こす。
#[test]
fn strength_only_change() {
    let mut s = ready();
    let a = design().slot_sig(0);
    let mut cx = s.test_cx();
    drive_slot_strength(&mut cx, DrvSlotId::new(1), 0, SVal::HIZ).unwrap();
    put(&mut cx, a, 0, 1, 1, 0);
    assert_eq!(cx.strength_of(sid(0), None, 0), SVal::PU1);
    while cx.sched.pop_active().is_some() {}
    let waiter = ThreadId::new(2);
    cx.sched.register_wait(waiter, sid(0), EdgeFilter::Any);

    // Pu1 → St1: 4 値は 1 のまま。
    drive_slot_strength(&mut cx, DrvSlotId::new(1), 0, SVal::ST1).unwrap();
    assert_eq!(cx.strength_of(sid(0), None, 0), SVal::ST1);
    assert_eq!(cx.sched.active().collect::<Vec<_>>(), [gate(1)]);
    // 同じ値の書き込みは何も起こさない。
    while cx.sched.pop_active().is_some() {}
    drive_slot_strength(&mut cx, DrvSlotId::new(1), 0, SVal::ST1).unwrap();
    assert_eq!(cx.sched.active().len(), 0);
    // 4 値が変われば全部起きる。
    drive_slot_strength(&mut cx, DrvSlotId::new(1), 0, SVal::ST0).unwrap();
    assert_eq!(cx.sched.active().len(), 3);
}

/// trireg の駆動 → 保持 (St1 → Me1) は強度だけの変化で、強度を読むゲートだけを起こす (§4.7、R-2)。
#[test]
fn trireg_hold_notifies_strength_gates() {
    let mut n = design();
    n.units[0].kind = ResKind::Trireg { charge: Medium };
    let a = n.slot_sig(0);
    let mut s = sim(&n, vec![vec![], vec![], vec![]]);
    s.test_init();
    let mut cx = s.test_cx();
    drive_slot_strength(&mut cx, DrvSlotId::new(1), 0, SVal::HIZ).unwrap();
    put(&mut cx, a, 0, 1, 1, 0);
    while cx.sched.pop_active().is_some() {}
    put(&mut cx, a, 0, 1, 0, 1);
    assert_eq!(pv(cx.strength_of(sid(0), None, 0)), "Me1");
    assert_eq!(cx.sched.active().collect::<Vec<_>>(), [gate(1)]);
}

/// 網の単位の枠が変わったら、その場で解かずに `Comp` を 1 個だけ入れる (強度だけの変化でも。R-2)。
#[test]
fn comp_is_scheduled_not_solved() {
    let mut s = ready();
    let mut cx = s.test_cx();
    let k = DrvSlotId::new(4);
    drive_slot_strength(&mut cx, k, 0, SVal::PU1).unwrap();
    drive_slot_strength(&mut cx, k, 0, SVal::ST0).unwrap();
    assert_eq!(cx.sched.active().collect::<Vec<_>>(), [comp(0)]);
    while cx.sched.pop_active().is_some() {}
    drive_slot_strength(&mut cx, k, 0, SVal::PU0).unwrap();
    assert_eq!(cx.sched.active().collect::<Vec<_>>(), [comp(0)]);
    // 初期化で解いた値 (枠の初期値 X。§4.12 の 3) のまま。
    assert_eq!(cx.strength_of(sid(4), None, 0), SVal::STX);
}

/// ゲートと網も「Active 領域の中の再実行の上限」に数える (§4.4 の 3)。遅延の事象は数えない。
#[test]
fn rerun_limit_counts_gates_and_comps() {
    let mut s = ready();
    let cx = s.test_cx();
    for item in [gate(0), comp(0)] {
        for _ in 0..3 {
            assert_eq!(cx.sched.note_run(item, 2), Ok(()));
        }
        assert!(cx.sched.note_run(item, 2).is_err());
        assert_eq!(cx.sched.note_run(gate(1), 2), Ok(()));
    }
}

/// ゲートの遅延の予約 (§28.16): Table 28-9 の選択と慣性。値は強度付き。
#[test]
fn gate_delay_schedule() {
    let mut s = ready();
    let mut cx = s.test_cx();
    let g = GateId::new(1);
    let spec = DelaySpec {
        rise: 2,
        fall: 3,
        turnoff: Some(0),
    };
    let time = |cx: &RtCtx<'_>| {
        cx.sched
            .pending()
            .get(PendingKey::Gate(g))
            .and_then(|p| p.time)
    };
    assert!(!schedule_gate(&mut cx, g, &spec, SVal::PU1, SVal::HIZ));
    assert_eq!(time(&cx), Some(2));
    cx.sched.now = 1;
    // 予約中と同じ → 動かさない。強度が違えば別の値。
    assert!(!schedule_gate(&mut cx, g, &spec, SVal::PU1, SVal::HIZ));
    assert_eq!(time(&cx), Some(2));
    assert!(!schedule_gate(&mut cx, g, &spec, SVal::ST1, SVal::HIZ));
    assert_eq!(time(&cx), Some(3));
    assert!(!schedule_gate(&mut cx, g, &spec, SVal::ST0, SVal::HIZ));
    assert_eq!(time(&cx), Some(4));
    // 今の出力と同じ → 取り消すだけ。遅延 0 (turnoff) → その場で反映。
    assert!(!schedule_gate(&mut cx, g, &spec, SVal::HIZ, SVal::HIZ));
    assert_eq!(time(&cx), None);
    assert!(schedule_gate(&mut cx, g, &spec, SVal::HIZ, SVal::ST1));
    assert_eq!(cx.sched.pending().live(), 0);
    // 取り消した要素だけのスロットは飛ばす (残るのは時刻 0 のスロット)。
    assert_eq!(cx.sched.next_slot_time(), Some(0));
    cx.sched.begin_slot(0);
    assert_eq!(cx.sched.next_slot_time(), None);
}

/// TC23-2 (R-7): 枠のビット 5 だけを書いたら、解いて書くのはビット 5 だけ。メンバのほかのビットを、解くと
/// 変わるはずの値に細工しておき、変わらないことを確かめる。
#[test]
fn only_written_bits_are_resolved() {
    for mode in [ResMode::Res4 { s: Strong }, ResMode::Strength] {
        let ty = VType::int(1024, false, true);
        let mut n = Nets::new(Spec::default().sig(SignalKind::Net, ty).initial());
        let (a, b) = (n.slot(0, ST), n.slot(0, ST));
        n.units
            .push(Unit::new(ResKind::Wire, mode, 1024, 0, 0).taps(&[(a, 0), (b, 0)]));
        let mut s = sim(&n, vec![vec![]]);
        s.test_init();
        let mut cx = s.test_cx();
        let off = cx.design.signals[sid(0)].storage.off;
        assert!(cx.arena.slice(off, 32).iter().all(|&w| w == u64::MAX));
        cx.arena.slice_mut(off, 32).fill(0x5555_5555_5555_5555);
        let sa = n.slot_sig(a);
        put(&mut cx, sa, 5, 1, 0, 1); // z → b の x が残る
        put(&mut cx, n.slot_sig(b), 5, 1, 1, 0);
        put(&mut cx, sa, 100, 1, 0, 1);
        put(&mut cx, n.slot_sig(b), 100, 1, 0, 0);
        let w = cx.arena.slice(off, 32);
        for (i, &x) in w.iter().enumerate() {
            let want = match i {
                0 => 0x5555_5555_5555_5575,              // ビット 5 の aval = 1
                1 => 0x5555_5555_5555_5555 & !(1 << 36), // ビット 100
                16 => 0x5555_5555_5555_5555 & !(1 << 5),
                17 => 0x5555_5555_5555_5555 & !(1 << 36),
                _ => 0x5555_5555_5555_5555,
            };
            assert_eq!(x, want, "{mode:?} word {i}");
        }
    }
}

/// ネットの `release` 用の書き直し (T12 への部品)。強度の面・`Res4` の枠から元の値に戻る。
#[test]
fn refresh_restores_driver_value() {
    for mode in [ResMode::Res4 { s: Strong }, ResMode::Strength] {
        let mut n = Nets::new(Spec::default().sig(SignalKind::Net, L8).initial());
        let a = n.slot(0, ST);
        n.units
            .push(Unit::new(ResKind::Wire, mode, 6, 0, 2).taps(&[(a, 2)]));
        let mut s = sim(&n, vec![vec![]]);
        s.test_init();
        let mut cx = s.test_cx();
        put(&mut cx, n.slot_sig(a), 2, 6, 0b10_1101, 0);
        let p = ResolvedPlace::whole(cx.design, sid(0));
        cx.write_signal(p, ValueRef::new(L8, &[0, 0]));
        resolve::refresh_signal_range(&mut cx, sid(0), None, 0, 6, &mut vec![]).unwrap();
        assert_eq!(bin(cx.design, cx.arena, 0), "00110100");
    }
}

/// 強度の枠の 4 値の語と強度の面を別々に比べる: (highz0, strong1) の枠に 4 値の 0 を書くと面は HiZ、語は 0。続けて
/// HiZ を書くと、面が同じでも語は z になる。
#[test]
fn strength_slot_word_follows_the_plane() {
    let mut n = Nets::new(Spec::default().sig(SignalKind::Net, L1).initial());
    let k = n.slot_with(0, SlotFormat::Strength, ds(HighZ, Strong));
    n.units
        .push(Unit::new(ResKind::Wire, ResMode::Strength, 1, 0, 0).taps(&[(k, 0)]));
    let mut s = sim(&n, vec![vec![]]);
    s.test_init();
    let mut cx = s.test_cx();
    let sig = n.slot_sig(k);
    put(&mut cx, sig, 0, 1, 0, 0);
    assert_eq!(cx.strength_of(sid(sig), None, 0), SVal::HIZ);
    for v in [SVal::HIZ, SVal::ST1, SVal::ST1, SVal::STX, SVal::HIZ] {
        drive_slot_strength(&mut cx, DrvSlotId::new(0), 0, v).unwrap();
        assert_eq!(read_logic(&cx, sid(sig), None, 0), v.to_logic());
        assert_eq!(cx.strength_of(sid(sig), None, 0), v);
        assert_eq!(cx.strength_of(sid(0), None, 0), v);
    }
}

/// 同じ信号のビットが 1 つの単位に 2 回入る (n[3:0] と n[7:4] が同じ単位): 両方にまたがる書き込みは 1 回で解く。
/// 別々に解くと、1100 → 0011 の途中の 0000 で fall の遅延 0 が選ばれ、0000 が見えてしまう。
#[test]
fn a_unit_seen_twice_is_resolved_once() {
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L8)
            .initial()
            .initial()
            .sens(&[(0, EdgeFilter::Any)]),
    );
    let k = n.slot(0, ST);
    let mut u = Unit::new(ResKind::Wire, ResMode::Strength, 4, 0, 0).taps(&[(k, 0), (k, 4)]);
    u.members.push((0, None, 4));
    u.delay = Some(DelaySpec {
        rise: 5,
        fall: 0,
        turnoff: None,
    });
    n.units.push(u);
    let sig = n.slot_sig(k);
    let t = trace();
    let prog = vec![
        // n[5:2] だけが駆動する: 単位のビット 3、2 = n[3:2]、ビット 1、0 = n[5:4]。
        st(sig, 0, 8, 0b0000_1100, 0b1100_0011),
        delay(20),
        st(sig, 2, 4, 0b1100, 0),
    ];
    run_ok(&mut sim(&n, vec![prog, watcher(&t, "n", 0, 0, 9)]));
    assert_eq!(*t.borrow(), ["5 n=11001100", "25 n=00110011"]);
}

/// ネットの `release` (R-2): 上書きの値 (強度 strong) と解決の値の 4 値が同じでも、強度を読むゲートを起こす。
/// `@` は起こさない。網の単位は書かずに範囲を返し、[`resolve::release_unit_bits`] がその場で網を解く (plan §4.9.6)。
#[test]
fn refresh_wakes_strength_readers_and_networks() {
    let mut s = ready();
    let mut cx = s.test_cx();
    // 網の節点 (信号 4) を駆動する。網はまだ解かれていない。
    drive_slot_strength(&mut cx, DrvSlotId::new(4), 0, SVal::PU1).unwrap();
    assert_eq!(cx.sched.pop_active(), Some(comp(0)));
    cx.sched
        .register_wait(ThreadId::new(2), sid(4), EdgeFilter::Any);
    let mut freed = vec![];
    resolve::refresh_signal_range(&mut cx, sid(4), None, 0, 1, &mut freed).unwrap();
    assert_eq!(freed, [(UnitId::new(2), 0, 1)]);
    assert_eq!(cx.sched.active().len(), 0);
    assert_eq!(cx.strength_of(sid(4), None, 0), SVal::STX); // 初期値のまま
    resolve::release_unit_bits(&mut cx, freed).unwrap();
    assert_eq!(cx.strength_of(sid(4), None, 0), SVal::PU1);
    // 解いた値の変化は普通の変化 (待っているスレッドが起きる)。
    let woken = cx.sched.thread_item(ThreadId::new(2));
    assert_eq!(cx.sched.active().collect::<Vec<_>>(), [woken]);
    cx.sched.pop_active();
    // 信号 0 を強度付きで読むゲート。
    resolve::refresh_signal_range(&mut cx, sid(0), None, 0, 1, &mut vec![]).unwrap();
    assert_eq!(cx.sched.active().collect::<Vec<_>>(), [gate(1)]);
}

// ---------------------------------------------------------------------------------------------
// ビット単位の感度 (M2-T11c)
// ---------------------------------------------------------------------------------------------

/// xorshift。
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % u64::from(n)) as u32
    }
}

/// 読む位置 (信号、要素、ビット)。
type At = (usize, Option<u64>, u32);

const GATES: usize = 40;
const COMPS: usize = 20;
/// 配列 (70 ビット × 3)、その格納の残り、ベクタ、スカラ。
const WIDTHS: [u32; 4] = [70, 512, 130, 1];

/// 乱数の位置を読む `and` ゲート [`GATES`] 個と、`tranif1` 1 個ずつの網 [`COMPS`] 個。
fn readers_design(r: &mut Rng) -> Nets {
    let any = |r: &mut Rng| -> At {
        match r.below(7) {
            0..3 => (0, Some(u64::from(r.below(3))), r.below(70)),
            3..6 => (2, None, r.below(130)),
            _ => (3, None, 0),
        }
    };
    let logic = |w| VType::int(w, false, true);
    let spec = Spec::default()
        .var(logic(WIDTHS[0]))
        .var(VType::int(WIDTHS[1], false, false))
        .var(logic(WIDTHS[2]))
        .var(L1)
        .sig(SignalKind::Net, logic(GATES as u32))
        .sig(SignalKind::Net, logic(2 * COMPS as u32));
    let mut n = Nets::new(spec);
    n.arrays.push((0, 3));
    for g in 0..GATES as u32 {
        let pin = |(sig, elem, bit): At, out| GatePin {
            sig: sid(sig),
            elem,
            bit,
            out,
            reads_strength: false,
        };
        let mut pins = vec![pin((4, None, g), Some(GateOut::Direct))];
        pins.extend((0..1 + r.below(4)).map(|_| pin(any(r), None)));
        let and = GateKind::Nary(svsim_logic::strength::GateFn::And);
        n.gates.push((and, pins, None));
    }
    for c in 0..COMPS as u32 {
        for i in 0..2 {
            let mut u = Unit::new(ResKind::Wire, ResMode::Strength, 1, 5, 2 * c + i);
            u.comp = Some(c);
            n.units.push(u);
        }
        let (sig, elem, bit) = any(r);
        let sig = sid(sig);
        let kind = SwitchKind::Tranif {
            ctl_high: true,
            resistive: false,
        };
        n.comps
            .push(vec![(kind, 0, 1, Some(SwitchCtl { sig, elem, bit }))]);
    }
    n
}

/// 1 回の書き込みで起きるのは、実際に変わったビットを読むゲート (`GateId` 順)、網 (`CompId` 順) のちょうど全部
/// (端子と制御を全部調べた答えと比べる)。書く範囲は 1 ビット・一部・全体、信号はベクタ・配列の要素・スカラ。
#[test]
fn a_store_wakes_the_readers_of_the_changed_bits() {
    let mut r = Rng(0x1234_5678_9abc_def1);
    let (mut one, mut many) = (0, 0);
    for _ in 0..30 {
        let nets = readers_design(&mut r);
        let mut s = sim(&nets, vec![]);
        s.test_init();
        let d = nets.build();
        let mut cx = s.test_cx();
        for _ in 0..300 {
            let (sig, elem) =
                [(0, Some(u64::from(r.below(3)))), (2, None), (3, None)][r.below(3) as usize];
            let fw = WIDTHS[sig];
            let (lo, w) = match r.below(3) {
                0 => (r.below(fw), 1),
                1 => {
                    let lo = r.below(fw);
                    (lo, 1 + r.below(fw - lo))
                }
                _ => (0, fw),
            };
            let bits = |cx: &RtCtx<'_>| -> Vec<Logic> {
                (0..fw).map(|b| read_logic(cx, sid(sig), elem, b)).collect()
            };
            let before = bits(&cx);
            // 1/2 で少しだけ、1/2 で全部のビットを乱数で変える。
            let few = r.below(2) == 0;
            let nw = words_for(w);
            let mut words = vec![0u64; 2 * nw];
            for i in 0..w {
                let old = before[(lo + i) as usize];
                let keep = few && r.below(w.min(40)) != 0;
                let v = if keep {
                    old
                } else {
                    [Logic::L0, Logic::L1, Logic::X, Logic::Z][r.below(4) as usize]
                };
                let l = L64::filled(v, 1);
                words[(i / 64) as usize] |= l.a << (i % 64);
                words[nw + (i / 64) as usize] |= l.b << (i % 64);
            }
            let dst = bit_place(&d, sid(sig), elem, lo, w).unwrap();
            cx.store(dst, ValueRef::new(VType::int(w, false, true), &words))
                .unwrap();
            let after = bits(&cx);
            let hit =
                |p: At| p.0 == sig && p.1 == elem && before[p.2 as usize] != after[p.2 as usize];
            let mut want: Vec<ActiveItem> = Vec::new();
            for (g, (_, pins, _)) in nets.gates.iter().enumerate() {
                if pins[1..]
                    .iter()
                    .any(|p| hit((p.sig.index(), p.elem, p.bit)))
                {
                    want.push(gate(g));
                }
            }
            for (c, sw) in nets.comps.iter().enumerate() {
                let ctl = sw[0].3.unwrap();
                if hit((ctl.sig.index(), ctl.elem, ctl.bit)) {
                    want.push(comp(c));
                }
            }
            let got: Vec<_> = std::iter::from_fn(|| cx.sched.pop_active()).collect();
            assert_eq!(got, want, "sig{sig} {elem:?} [{lo} +: {w}]");
            one += u32::from(want.len() == 1);
            many += u32::from(want.len() > 3);
        }
    }
    assert!(one > 300 && many > 300, "{one} {many}");
}

/// 強度の面だけの変化 (R-2) も、変わったビットを強度付きで読むゲートだけを起こす。
#[test]
fn a_strength_change_wakes_the_readers_of_the_bit() {
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L4)
            .sig(SignalKind::Net, L4)
            .var(L1),
    );
    let k = n.slot_with(0, SlotFormat::Strength, ST);
    n.units
        .push(Unit::new(ResKind::Wire, ResMode::Strength, 4, 0, 0).taps(&[(k, 0)]));
    for b in 0..4 {
        let o = n.slot_with(1, SlotFormat::Strength, ST);
        n.slots[o as usize].bits = Some((b, b + 1));
        n.units
            .push(Unit::new(ResKind::Wire, ResMode::Strength, 1, 1, b).taps(&[(o, b)]));
        let kind = GateKind::Mos {
            ctl_high: true,
            resistive: false,
        };
        // ゲートの番号とビットの順を逆にする。
        let mut pins = vec![out(1, o), input(0, true), input(2, false)];
        pins[0].bit = b;
        pins[1].bit = 3 - b;
        n.gates.push((kind, pins, None));
    }
    let mut s = sim(&n, vec![]);
    s.test_init();
    let mut cx = s.test_cx();
    let k = DrvSlotId::new(k as usize);
    let mut drive = |b, v| {
        drive_slot_strength(&mut cx, k, b, v).unwrap();
        std::iter::from_fn(|| cx.sched.pop_active()).collect::<Vec<_>>()
    };
    assert_eq!(drive(1, SVal::ST1), [gate(2)]); // 4 値の変化
    assert_eq!(drive(1, SVal::PU1), [gate(2)]); // 強度だけ
    assert_eq!(drive(1, SVal::PU1).len(), 0);
    assert_eq!(drive(3, SVal::PU0), [gate(0)]);
}

/// 起こすゲートの数は、ベクタの読み手の数に依らない (TC79 の常時の版。時間は `svsim-cli` の `perf`)。
#[test]
fn one_bit_wakes_one_reader_in_a_wide_vector() {
    for n_bits in [512, 2048] {
        let ty = VType::int(n_bits, false, true);
        let mut n = Nets::new(Spec::default().var(ty).sig(SignalKind::Net, ty));
        for b in 0..n_bits {
            let mut y = input(1, false);
            (y.bit, y.out) = (b, Some(GateOut::Direct));
            let mut x = input(0, false);
            x.bit = b;
            n.gates
                .push((GateKind::Buf { inv: true }, vec![y, x], None));
        }
        let mut s = sim(&n, vec![]);
        s.test_init();
        let mut cx = s.test_cx();
        for b in [0, 63, 64, n_bits - 1] {
            put(&mut cx, 0, b, 1, 1, 0);
            let woken: Vec<_> = std::iter::from_fn(|| cx.sched.pop_active()).collect();
            assert_eq!(woken, [gate(b as usize)]);
        }
    }
}

/// 静的な感度をビットの範囲で引く (§10.3.2、plan §4.4、M2-T11d): 変わったビットを読む実体だけを、全体を読む実体と
/// 合わせて `ProcInstId` 順に起こす。起きた要素の数を数えるので、計測しなくても二次の費用に戻ったことが分かる。
#[test]
fn static_sensitivity_wakes_only_the_readers_of_changed_bits() {
    const N: usize = 1000;
    let v = VType::int(N as u32, false, true);
    let mut spec = Spec::default()
        .sig(SignalKind::Var, v)
        .sig(SignalKind::Var, L8)
        .sens(&[(0, EdgeFilter::Any), (1, EdgeFilter::Any)]);
    for _ in 0..N {
        spec = spec.proc(ProcKind::ContAssign {
            sens: SensId::new(0),
        });
    }
    spec = spec.initial();
    let mut d = Nets::new(spec).build();
    // 実体 i は v[i] だけを読む。例外は、3 = v 全体、7 = v[900:0]、11 = v[2] と v[500]、20.. = 信号 1 のビット。
    let mut parts = Vec::new();
    for i in 0..N {
        let p = ProcInstId::new(i);
        let r = |lo: u64, hi: u64| (sid(0), p, lo..hi);
        match i {
            3 => {}
            7 => parts.push(r(0, 901)),
            11 => parts.extend([r(2, 3), r(500, 501)]),
            _ => parts.push(r(i as u64, i as u64 + 1)),
        }
        if (20..24).contains(&i) {
            parts.push((sid(1), p, i as u64 - 20..i as u64 - 18));
        }
    }
    d.static_sens =
        StaticSensTable::from_entries(d.signals.len(), vec![(sid(0), ProcInstId::new(3))], parts);
    let mut s = Simulation::new(
        std::sync::Arc::new(d),
        StepBackend {
            progs: vec![vec![]; N + 1],
        },
        crate::SimOptions::default(),
        Box::new(crate::MemorySink::new()),
    );
    s.test_init();
    let mut cx = s.test_cx();
    let mut woken = |f: &dyn Fn(&mut RtCtx<'_>)| {
        f(&mut cx);
        std::iter::from_fn(|| cx.sched.pop_active())
            .map(|i| match i {
                ActiveItem::Thread { th, .. } => th.index(),
                i => panic!("{i:?}"),
            })
            .collect::<Vec<_>>()
    };
    let all = VType::int(N as u32, false, true).storage_words() as usize;
    let whole = |a: u64| {
        move |cx: &mut RtCtx<'_>| {
            let mut w = vec![0; all];
            w[0] = a;
            let p = ResolvedPlace::whole(cx.design, sid(0));
            cx.store(p, ValueRef::new(v, &w)).unwrap();
        }
    };
    assert_eq!(woken(&whole(0)).len(), N); // X → 0
    assert_eq!(woken(&whole(0)).len(), 0);
    assert_eq!(woken(&|cx| put(cx, 0, 100, 1, 1, 0)), [3, 7, 100]);
    assert_eq!(woken(&|cx| put(cx, 0, 100, 1, 1, 0)).len(), 0);
    // 範囲の書き込みでも、変わったビットだけ。値の全体の書き込みも同じ。
    assert_eq!(
        woken(&|cx| put(cx, 0, 490, 20, 1 << 10, 0)),
        [3, 7, 11, 500]
    );
    assert_eq!(woken(&|cx| put(cx, 0, 950, 1, 0, 1)), [3, 950]); // 0 → z
    assert_eq!(woken(&whole(0b10_0100)), [2, 3, 5, 7, 11, 100, 500, 950]);
    // 1 ワードに収まる信号。
    assert_eq!(woken(&|cx| put(cx, 1, 0, 8, 0, 0)), [20, 21, 22, 23]);
    assert_eq!(woken(&|cx| put(cx, 1, 0, 8, 0b1000_0100, 0)), [21, 22]);
    assert_eq!(woken(&|cx| put(cx, 1, 0, 1, 0, 1)), [20]);
    assert_eq!(woken(&|cx| put(cx, 1, 5, 3, 0, 0)).len(), 0);
}
