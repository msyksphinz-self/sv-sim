//! ゲートの評価 (IEEE 1800-2023 §28.3〜§28.7、§28.9、§28.16 (記憶)。plan M2 §4.10、§4.11。test-plan M2-TC27、
//! TC24 の runtime 版、TC29-3)。真理値は参照モデル (svsim-logic-ref) と比べる。
//!
//! 起こす順 (TC27-6) と二重に入れない旗 (TC27-8) の `ActiveItem` の列は `src/net/tests.rs` にある。

mod net_common;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use net_common::*;
use svsim_common::Idx;
use svsim_logic::strength::Strength::*;
use svsim_logic::strength::{GateFn, SVal};
use svsim_logic_ref::strength as r;
use svsim_logic_ref::value::RefLogic;
use svsim_mir::*;
use svsim_runtime::*;

const VALS: [(char, RefLogic); 4] = [
    ('0', RefLogic::Zero),
    ('1', RefLogic::One),
    ('x', RefLogic::X),
    ('z', RefLogic::Z),
];

fn pin(sig: usize, out: Option<GateOut>, reads_strength: bool) -> GatePin {
    GatePin {
        sig: sid(sig),
        elem: None,
        bit: 0,
        out,
        reads_strength,
    }
}
fn input(sig: usize) -> GatePin {
    pin(sig, None, false)
}
fn data(sig: usize) -> GatePin {
    pin(sig, None, true)
}
fn direct(sig: usize) -> GatePin {
    pin(sig, Some(GateOut::Direct), false)
}
fn slot(sig: usize, k: u32) -> GatePin {
    pin(sig, Some(GateOut::Slot(DrvSlotId::from_u32(k))), false)
}

/// ゲート (と出力の枠) の駆動強度を `s` にした設計 (`net_common` は strong だけ)。検証器を通す。
fn with_strength(n: &Nets, s: DriveStrength) -> MirDesign {
    let mut d = n.build();
    for g in d.nets.gates.iter_mut() {
        g.strength = s;
        // 4 値の枠の強度はゲートの駆動強度と同じ (検証器)。
        for p in &d.nets.gate_pins[g.pins.start as usize..g.pins.end as usize] {
            if let Some(GateOut::Slot(k)) = p.out {
                d.nets.slots[k].strength = s;
            }
        }
    }
    verify(&d).expect("valid MIR");
    d
}

fn sim_of(d: MirDesign, prog: Vec<Step>, max_delta: u64) -> Simulation<StepBackend> {
    Simulation::new(
        Arc::new(d),
        StepBackend { progs: vec![prog] },
        SimOptions {
            max_delta,
            ..SimOptions::default()
        },
        Box::new(MemorySink::new()),
    )
}

/// 信号 0 を出力とする 1 ドライバの強度の単位を足し、枠の番号を返す。
fn out_unit(n: &mut Nets, format: SlotFormat, s: DriveStrength) -> u32 {
    let k = n.slot_with(0, format, s);
    n.units
        .push(Unit::new(ResKind::Wire, ResMode::Strength, 1, 0, 0).taps(&[(k, 0)]));
    k
}

/// 入力 (信号 1..) の全組み合わせで、出力 (信号 0) の `%v` を参照 `want` と比べる。
fn sweep(d: MirDesign, inputs: usize, what: &str, want: impl Fn(&[RefLogic]) -> r::RefSVal) {
    let t = trace();
    let combos: Vec<Vec<usize>> = (0..4usize.pow(inputs as u32))
        .map(|c| (0..inputs).map(|i| c >> (2 * i) & 3).collect())
        .collect();
    let mut prog = vec![];
    for c in &combos {
        for (i, &v) in c.iter().enumerate() {
            prog.push(st1(1 + i, VALS[v].0));
        }
        prog.extend([delay(1), show(&t, 0)]);
    }
    run_ok(&mut sim_of(d, prog, 1000));
    let t = t.borrow();
    assert_eq!(t.len(), combos.len());
    for (got, c) in t.iter().zip(&combos) {
        let l: Vec<RefLogic> = c.iter().map(|&v| VALS[v].1).collect();
        let v = want(&l);
        let c4 = VALS.iter().find(|x| x.1 == v.to_logic()).unwrap().0;
        let got = got.split_once(' ').unwrap().1;
        assert_eq!(
            got,
            format!("{c4}/{}", r::format_strength(v)),
            "{what} {l:?}"
        );
    }
}

fn vars(n: usize) -> Spec {
    (0..n)
        .fold(Spec::default().sig(SignalKind::Net, L1), |s, _| s.var(L1))
        .initial()
}

const PULL: DriveStrength = DriveStrength::uniform(Pull);
const NARY: [(GateFn, r::RefGateFn); 6] = [
    (GateFn::And, r::RefGateFn::And),
    (GateFn::Nand, r::RefGateFn::Nand),
    (GateFn::Or, r::RefGateFn::Or),
    (GateFn::Nor, r::RefGateFn::Nor),
    (GateFn::Xor, r::RefGateFn::Xor),
    (GateFn::Xnor, r::RefGateFn::Xnor),
];

/// TC27-1/2/3: n 入力ゲートと buf/not (Table 28-3、28-4)。直接の出力と、強度付きの枠の出力。
#[test]
fn logic_gates_all_inputs() {
    use r::RefStrength as R;
    let nary = |f, g| (GateKind::Nary(f), Some(g), 3);
    let mut kinds: Vec<_> = NARY.iter().map(|&(f, g)| nary(f, g)).collect();
    kinds.push((GateKind::Buf { inv: false }, None, 1));
    kinds.push((GateKind::Buf { inv: true }, None, 1));
    for (kind, f, inputs) in kinds {
        for slotted in [false, true] {
            let mut n = Nets::new(vars(inputs));
            let (s, s0, s1) = if slotted {
                (ds(Weak, Pull), R::Weak, R::Pull)
            } else {
                (ST, R::Strong, R::Strong)
            };
            let o = if slotted {
                slot(0, out_unit(&mut n, SlotFormat::Value4, ST))
            } else {
                direct(0)
            };
            let mut pins = vec![o];
            pins.extend((1..=inputs).map(input));
            n.gates.push((kind, pins, None));
            sweep(with_strength(&n, s), inputs, kind.name(), |l| {
                let v = match f {
                    Some(f) => r::gate_nary(f, l),
                    None => r::gate_buf(kind == GateKind::Buf { inv: true }, l[0]),
                };
                r::from_logic(v, s0, s1)
            });
        }
    }
}

/// TC27-1: bufif/notif (Table 28-5) と MOS/cmos (Table 28-6、§28.9)。制御 x/z は HiZ までの範囲。
#[test]
fn three_state_gates_all_inputs() {
    use r::RefStrength as R;
    for a in [false, true] {
        for b in [false, true] {
            let run = |kind, inputs: usize, s, want: &dyn Fn(&[RefLogic]) -> r::RefSVal| {
                let mut n = Nets::new(vars(inputs));
                let k = out_unit(&mut n, SlotFormat::Strength, ST);
                let mut pins = vec![slot(0, k)];
                pins.extend((1..=inputs).map(input));
                pins[1].reads_strength = !matches!(kind, GateKind::Bufif { .. });
                n.gates.push((kind, pins, None));
                sweep(with_strength(&n, s), inputs, kind.name(), want);
            };
            let kind = GateKind::Bufif {
                inv: a,
                ctl_high: b,
            };
            run(kind, 2, PULL, &|l| {
                r::gate_bufif(a, b, l[0], l[1], R::Pull, R::Pull)
            });
            // 変数のデータは「4 値 + strong」。
            let st = |l| r::from_logic(l, R::Strong, R::Strong);
            let kind = GateKind::Mos {
                ctl_high: a,
                resistive: b,
            };
            run(kind, 2, ST, &|l| r::gate_mos(a, b, st(l[0]), l[1]));
            if a {
                run(GateKind::Cmos { resistive: b }, 3, ST, &|l| {
                    r::gate_cmos(b, st(l[0]), l[1], l[2])
                });
            }
        }
    }
}

/// TC27-4: MOS のデータの強度の出所。`Res4 { weak }` → We、強度の単位 → 強度の面 (supply は strong に下がる。
/// §28.13)、rnmos は 1 段下がる (Table 28-8)。
#[test]
fn mos_data_strength_sources() {
    let run = |mode: ResMode, s: DriveStrength, resistive: bool| {
        let mut n = Nets::new(
            Spec::default()
                .sig(SignalKind::Net, L1)
                .sig(SignalKind::Net, L1)
                .var(L1)
                .initial(),
        );
        let k = out_unit(&mut n, SlotFormat::Strength, ST);
        let d = n.slot(1, s);
        n.units
            .push(Unit::new(ResKind::Wire, mode, 1, 1, 0).taps(&[(d, 0)]));
        let kind = GateKind::Mos {
            ctl_high: true,
            resistive,
        };
        n.gates
            .push((kind, vec![slot(0, k), data(1), input(2)], None));
        let t = trace();
        let prog = vec![st1(n.slot_sig(d), '1'), st1(2, '1'), delay(1), show(&t, 0)];
        run_ok(&mut sim(&n, vec![prog]));
        let t = t.borrow();
        t[0].clone()
    };
    let u = DriveStrength::uniform;
    assert_eq!(run(ResMode::Res4 { s: Weak }, u(Weak), false), "1 1/We1");
    assert_eq!(run(ResMode::Res4 { s: Weak }, u(Weak), true), "1 1/Me1");
    assert_eq!(run(ResMode::Strength, u(Supply), false), "1 1/St1");
    assert_eq!(run(ResMode::Strength, u(Supply), true), "1 1/Pu1");
    assert_eq!(run(ResMode::Strength, u(Pull), true), "1 1/We1");
}

/// TC24 の runtime 版 (R-2、Q-2 暫定 V-116): n が Pu1 → St1 と強度だけ変わると rnmos が再評価され、
/// `@(n)` は起きない。
#[test]
fn strength_only_change_reevaluates_mos() {
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L1) // n
            .sig(SignalKind::Net, L1) // out2
            .var(L1) // en
            .var(L1) // 1'b1
            .initial()
            .initial()
            .sens(&[(0, EdgeFilter::Any)]),
    );
    let up = n.slot(0, PULL);
    n.slots[up as usize].constant = Some((1, 0));
    let b = n.slot_with(0, SlotFormat::Strength, ST);
    let m = n.slot_with(1, SlotFormat::Strength, ST);
    let we = n.slot(1, ds(Weak, Weak));
    let s = ResMode::Strength;
    n.units
        .push(Unit::new(ResKind::Wire, s, 1, 0, 0).taps(&[(up, 0), (b, 0)]));
    n.units
        .push(Unit::new(ResKind::Wire, s, 1, 1, 0).taps(&[(m, 0), (we, 0)]));
    n.gates.push((
        GateKind::Bufif {
            inv: false,
            ctl_high: true,
        },
        vec![slot(0, b), input(3), input(2)],
        None,
    ));
    n.gates.push((
        GateKind::Mos {
            ctl_high: true,
            resistive: true,
        },
        vec![slot(1, m), data(0), input(3)],
        None,
    ));
    let (t, w) = (trace(), trace());
    let prog = vec![
        st1(3, '1'),
        st1(2, '0'),
        st1(n.slot_sig(we), '0'),
        delay(1),
        show(&t, 0),
        show(&t, 1),
        st1(2, '1'),
        delay(1),
        show(&t, 0),
        show(&t, 1),
        st1(2, '0'),
        delay(1),
        show(&t, 1),
    ];
    run_ok(&mut sim(&n, vec![prog, watcher(&w, "n", 0, 0, 8)]));
    assert_eq!(
        *t.borrow(),
        ["1 1/Pu1", "1 x/WeX", "2 1/St1", "2 1/Pu1", "3 x/WeX"]
    );
    // 時刻 0 の評価の間の変化だけ (Q-10)。
    assert!(w.borrow().iter().all(|e| e.starts_with("0 ")), "{w:?}");
}

/// TC27-5: 入力が式のゲートは、隠れたネットを連続代入で駆動して読む。
#[test]
fn hidden_net_input() {
    // y = and(a & b, c)。0 = y、1 = a、2 = b、3 = c、4 = 隠れたネット。
    let mut n = Nets::new(
        vars(3)
            .sig(SignalKind::Hidden, L1)
            .sens(&[(1, EdgeFilter::Any), (2, EdgeFilter::Any)])
            .proc(ProcKind::ContAssign {
                sens: SensId::new(0),
            }),
    );
    n.spec.static_sens = vec![(1, 1), (2, 1)];
    n.gates.push((
        GateKind::Nary(GateFn::And),
        vec![direct(0), input(4), input(3)],
        None,
    ));
    let t = trace();
    let mut prog = vec![];
    for c in 0..8 {
        for i in 0..3 {
            prog.push(st(1 + i, 0, 1, c >> i & 1, 0));
        }
        prog.extend([delay(1), show(&t, 0)]);
    }
    let and = step(|cx| {
        let v = |cx: &RtCtx<'_>, s| u64::from(bin(cx.design(), cx.arena(), s) == "1");
        let x = v(cx, 1) & v(cx, 2);
        put(cx, 4, 0, 1, x, 0);
        Some(Suspend::WaitStatic)
    });
    run_ok(&mut sim(&n, vec![prog, vec![and; 100]]));
    let got: String = t.borrow().iter().map(|s| s.as_bytes()[2] as char).collect();
    assert_eq!(got, "00000001");
}

/// ベクタのビットの端子、出力が複数の buf (片方は枠)、入力が多い n 入力ゲート (ヒープを使う側)。
#[test]
fn bit_pins_multiple_outputs_many_inputs() {
    let l20 = VType::int(20, false, true);
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L8)
            .sig(SignalKind::Net, L1)
            .var(l20)
            .initial(),
    );
    let k = n.slot(1, ST);
    n.units
        .push(Unit::new(ResKind::Wire, ResMode::Strength, 1, 1, 0).taps(&[(k, 0)]));
    let bit = |mut p: GatePin, b| {
        p.bit = b;
        p
    };
    n.gates.push((
        GateKind::Buf { inv: true },
        vec![bit(direct(0), 3), slot(1, k), bit(input(2), 19)],
        None,
    ));
    for (o, f) in [(5, GateFn::Xor), (6, GateFn::And)] {
        let mut pins = vec![bit(direct(0), o)];
        pins.extend((0..20).map(|b| bit(input(2), b)));
        n.gates.push((GateKind::Nary(f), pins, None));
    }
    let t = trace();
    let mut prog = vec![];
    for v in [0xf_ffffu64, 0x7_ffff, 0x8_0000] {
        prog.extend([st(2, 0, 20, v, 0), delay(1), show(&t, 0), show(&t, 1)]);
    }
    run_ok(&mut sim(&n, vec![prog]));
    let v: Vec<String> = t
        .borrow()
        .iter()
        .map(|s| s[2..].split('/').next().unwrap().to_string())
        .collect();
    let x = |s: &str| s.to_string();
    // ドライバの無いビットは初期値のまま。
    let mask = |s: &str| format!("{}{}{}", &s[1..2], &s[2..3], &s[4..5]);
    assert_eq!(
        [
            mask(&v[0]),
            x(&v[1]),
            mask(&v[2]),
            x(&v[3]),
            mask(&v[4]),
            x(&v[5])
        ],
        ["100", "0", "011", "1", "010", "0"]
    );
}

/// TC29-3 (V-102): 入力が変わらないゲートも時刻 0 に 1 回評価される。
#[test]
fn evaluated_at_time_zero() {
    let mut n = Nets::new(vars(1));
    n.gates
        .push((GateKind::Buf { inv: true }, vec![direct(0), input(1)], None));
    let t = trace();
    // 変数の初期値 x のまま 1 回、その後は値を書く。
    let prog = vec![delay(1), show(&t, 0), st1(1, '0'), delay(1), show(&t, 0)];
    run_ok(&mut sim(&n, vec![prog]));
    assert_eq!(*t.borrow(), ["1 x/StX", "2 1/St1"]);
}

/// 出力の変化の時刻を記録する。
fn delayed_gate(
    kind: GateKind,
    spec: DelaySpec,
    slotted: bool,
    events: &[(u64, char)],
) -> Vec<String> {
    let mut n = Nets::new(vars(2).initial().sens(&[(0, EdgeFilter::Any)]));
    let o = if slotted {
        slot(0, out_unit(&mut n, SlotFormat::Strength, ST))
    } else {
        direct(0)
    };
    let mut pins = vec![o, input(1)];
    if slotted {
        pins.push(input(2));
    }
    n.gates.push((kind, pins, Some(spec)));
    let t = trace();
    let mut prog = vec![st1(2, '1')];
    let mut now = 0;
    for &(at, v) in events {
        if at > now {
            prog.push(delay(at - now));
        }
        now = at;
        prog.push(st1(if slotted { 2 } else { 1 }, v));
        if slotted && at == 0 {
            prog.push(st1(1, '1'));
        }
    }
    run_ok(&mut sim(&n, vec![prog, watcher(&t, "y", 0, 0, 20)]));
    let t = t.borrow();
    t.clone()
}

/// §28.16、Table 28-9、plan §4.11: rise/fall/turnoff の選択と慣性 (短いパルスは消える)。
#[test]
fn gate_delays() {
    let d = |rise, fall, turnoff| DelaySpec {
        rise,
        fall,
        turnoff,
    };
    let ev = [(0, '0'), (20, '1'), (40, '0'), (42, '1'), (60, '0')];
    let buf = GateKind::Buf { inv: false };
    assert_eq!(
        delayed_gate(buf, d(5, 7, None), false, &ev),
        ["7 y=0", "25 y=1", "67 y=0"]
    );
    // 遅延 0 は遅延なしと同じ (m-9 (a)): 40 の変化も見える。
    assert_eq!(
        delayed_gate(buf, d(0, 0, None), false, &ev),
        ["0 y=0", "20 y=1", "40 y=0", "42 y=1", "60 y=0"]
    );
    // 選ばれた遅延だけが 0 (fall): その場で反映する。
    assert_eq!(
        delayed_gate(buf, d(5, 0, None), false, &ev),
        ["0 y=0", "25 y=1", "40 y=0", "47 y=1", "60 y=0"]
    );
    // bufif1 (データ 1) の制御: 1 → rise、0 → turnoff、x → 最小。
    let bufif1 = GateKind::Bufif {
        inv: false,
        ctl_high: true,
    };
    assert_eq!(
        delayed_gate(
            bufif1,
            d(5, 7, Some(9)),
            true,
            &[(0, '1'), (20, '0'), (40, '1'), (60, 'x')]
        ),
        ["5 y=1", "29 y=z", "45 y=1", "65 y=x"]
    );
}

/// TC27-7: 0 遅延の発振は `RT0002` (終了コード 3)、遅延があれば時間が進むので掛からない。
///
/// `not g(n, n)` だけの輪は x のまま発振しない (Table 28-4: x の否定は x) ので、`nand` で輪を開けて 1 に
/// してから閉じる。
#[test]
fn zero_delay_oscillation() {
    let ring = |delay_spec| {
        let mut n = Nets::new(vars(1));
        n.gates.push((
            GateKind::Nary(GateFn::Nand),
            vec![direct(0), input(1), input(0)],
            delay_spec,
        ));
        n
    };
    let prog = |t: &Trace| {
        vec![
            st1(1, '0'),
            delay(10),
            show(t, 0),
            st1(1, '1'),
            delay(10),
            show(t, 0),
        ]
    };
    let t = trace();
    let mut s = sim_of(ring(None).build(), prog(&t), 1000);
    let r = s.run();
    let ExitReason::Error(e) = &r.reason else {
        panic!("{:?}", r.reason)
    };
    assert_eq!(e.code().0, "RT0002");
    assert_eq!(*t.borrow(), ["10 1/St1"]);

    let mut s = sim_of(ring(Some(DelaySpec::uniform(1))).build(), prog(&t), 5);
    let r = s.run_until(30);
    assert!(!matches!(r.reason, ExitReason::Error(_)), "{:?}", r.reason);
    assert_eq!(s.now(), 30);

    // x の輪は落ち着く。
    let mut n = Nets::new(vars(0));
    n.gates
        .push((GateKind::Buf { inv: true }, vec![direct(0), input(0)], None));
    let t = trace();
    run_ok(&mut sim(&n, vec![vec![delay(1), show(&t, 0)]]));
    assert_eq!(*t.borrow(), ["1 x/StX"]);
}

/// TC27-8: 同じ時刻に入力が 2 回変わっても、出力は最後の入力で 1 回だけ変わる。
#[test]
fn one_evaluation_per_activation() {
    let mut n = Nets::new(vars(2).initial().sens(&[(0, EdgeFilter::Any)]));
    n.gates.push((
        GateKind::Nary(GateFn::Xor),
        vec![direct(0), input(1), input(2)],
        None,
    ));
    let t: Rc<RefCell<Vec<String>>> = trace();
    let prog = vec![
        st1(1, '0'),
        st1(2, '0'),
        delay(5),
        st1(1, '1'), // xor = 1 になるはずの途中の値は見えない
        st1(2, '1'),
        delay(5),
        st1(1, '0'),
    ];
    run_ok(&mut sim(&n, vec![prog, watcher(&t, "y", 0, 0, 9)]));
    assert_eq!(*t.borrow(), ["0 y=0", "10 y=1"]);
}

/// M2-T14a-slot: ベクタのネットの 1 ビットに出すゲート (§28.3.6 の配列のインスタンスなど) の枠は 1 ビット。端子は対象の
/// ビット (5)、枠・単位・強度の面の中ではビット 0 と 1。論理ゲート (4 値の枠) と bufif (強度の枠)、遅延の有無、
/// ドライバの遅延の途中の値 (§28.16) も同じ。
#[test]
fn gate_output_in_a_one_bit_slot_of_a_vector() {
    let l8 = VType::int(8, false, true);
    for (format, delay_t) in [
        (SlotFormat::Value4, None),
        (SlotFormat::Value4, Some(3)),
        (SlotFormat::Strength, None),
        (SlotFormat::Strength, Some(3)),
    ] {
        let spec = Spec::default().sig(SignalKind::Net, l8).var(L1).var(L1);
        let mut n = Nets::new(spec.initial());
        let g = n.slot_with(0, format, ST);
        n.slots[g as usize].bits = Some((5, 6));
        let v = n.slot(0, ST);
        // 単位は w[6:4]: ゲートはその中のビット 1 だけに寄与する (部分のタップ)。
        n.slots[v as usize].bits = Some((4, 7));
        n.units
            .push(Unit::new(ResKind::Wire, ResMode::Strength, 3, 0, 4).taps(&[(g, 4), (v, 4)]));
        let out = GatePin {
            bit: 5,
            ..slot(0, g)
        };
        let kind = match format {
            SlotFormat::Value4 => GateKind::Nary(GateFn::And),
            SlotFormat::Strength => GateKind::Bufif {
                inv: false,
                ctl_high: true,
            },
        };
        let d = delay_t.map(DelaySpec::uniform);
        n.gates.push((kind, vec![out, input(1), input(2)], d));
        assert_eq!(n.build().signals[sid(n.slot_sig(g))].ty.width(), Some(1));
        let t = trace();
        let t2 = t.clone();
        let see = move || {
            let t = t2.clone();
            step(move |cx| {
                let s = bin(cx.design(), cx.arena(), 0);
                let v = cx.strength_of(sid(0), None, 5);
                t.borrow_mut().push(format!("{} {s} {v:?}", cx.now()));
                None
            })
        };
        let prog = vec![
            st(n.slot_sig(v), 0, 3, 0b000, 0b111), // 4 値の z
            st1(1, '1'),
            st1(2, '1'),
            delay(10),
            see(),
            st(n.slot_sig(v), 0, 3, 0b101, 0b010), // 両隣は 1、ビット 5 は z
            st1(1, '0'),
            delay(2),
            see(),
            delay(8),
            see(),
        ];
        run_ok(&mut sim_of(with_strength(&n, ST), prog, 1000));
        let (st0, st1) = (format!("{:?}", SVal::ST0), format!("{:?}", SVal::ST1));
        let mid = match delay_t {
            None => format!("12 z101zzzz {st0}"),
            Some(_) => format!("12 z111zzzz {st1}"),
        };
        let want = [
            format!("10 zz1zzzzz {st1}"),
            mid,
            format!("20 z101zzzz {st0}"),
        ];
        // 直接の書き手も単位も無いビット (7 と [3:0]) は `net_common` の初期値のまま。
        let got: Vec<String> = t.borrow().iter().map(|l| l.replace('x', "z")).collect();
        assert_eq!(got, want, "{format:?} {delay_t:?}");
    }
}
