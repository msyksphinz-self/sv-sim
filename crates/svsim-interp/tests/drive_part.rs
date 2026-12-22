//! 部分選択の連続の駆動 (`Inst::DrivePart`) と、駆動するビットの幅の枠 (IEEE 1800-2023 §10.3、§10.3.3。
//! plan M2 §4.3 の規則 (5)、M2-T14a-slot)。
//!
//! 1 つの特殊化の N 個のインスタンスが、1 本の N×W ビットのバスを分けて駆動する形 (generate の段を 1 つの
//! 特殊化にまとめる M2-T17 の形) を手で MIR にする。偶数番は直接、奇数番は多重ドライバの単位の枠に書く。

mod exec_common;

use std::sync::Arc;

use exec_common::*;
use svsim_common::{Idx, IndexVec};
use svsim_interp::exec::Interp;
use svsim_logic::strength::{DriveStrength, Strength};
use svsim_mir::*;
use svsim_runtime::*;

const W: u32 = 4;
const L4: VType = VType::int(W, false, true);

/// `n` 段。段 `i` (特殊化 1 のインスタンス) は `assign [#delay] bus[4i+3:4i] = d;` で、`d` は段ごとの変数。
/// (設計、バス、段ごとの `d`) を返す。
fn stages(n: usize, delay: Option<u64>) -> (MirDesign, SignalId, Vec<SignalId>) {
    let mut b = DesignB::new();
    let bus = b.sig_kind(SignalKind::Net, VType::int(n as u32 * W, false, true));
    let (mut ds, mut outs) = (vec![], vec![]);
    for i in 0..n {
        let k = b.new_spec();
        b.in_spec(k);
        let d = b.sig(L4);
        let o = b.sig(L4);
        assert_eq!((d.index(), o.index()), (0, 1));
        ds.push(b.global_sig(k, d));
        outs.push(b.global_sig(k, o));
        if i > 0 {
            b.shared_specs.push((k, 1));
            continue;
        }
        let sens = b.sens(&[(0, EdgeFilter::Any)]);
        let mut p = BodyB::new();
        p.term(BlockId::new(0), Terminator::WaitStatic);
        b.proc(ProcKind::ContAssign { sens }, p);
    }
    // `build` が検証器を通すので、枠・表・`DrivePart` は後から入れる。
    let mut m = b.build();
    let amount = delay.map(|t| Operand::Const(m.consts.push_u64(VType::int(32, false, true), t)));
    m.procs[ProcId::new(0)].body.blocks[BlockId::new(0)]
        .insts
        .push(Inst::DrivePart {
            slot: LocalSigId::new(1),
            pos: DrivePosId::new(0),
            width: W,
            src: Operand::Sig(SigPlace::whole(LocalSigId::new(0))),
            delay: amount.map(|a| [Some(a), None, None]),
        });
    let bus = SignalId::new(bus.index());
    let mut lists: IndexVec<SignalId, Vec<ProcInstId>> = m.signals.iter().map(|_| vec![]).collect();
    for (pi, p) in m.proc_insts.iter_enumerated() {
        lists[ds[p.inst.index() - 1]].push(pi);
    }
    m.static_sens = StaticSensTable::from_lists(&lists);

    let span = m.signals[bus].span;
    let mut t = NetTable::default();
    t.drives.push_inst([]); // 特殊化 0 (最上位)
    for (i, &o) in outs.iter().enumerate() {
        let lo = i as u32 * W;
        if i % 2 == 0 {
            // 直接: 駆動の位置はバスを指し、ビットの位置は表。
            let at = m.insts[InstId::new(i + 1)].slots.start as usize + 1;
            m.inst_slots[at] = SlotEntry {
                sig: bus,
                off: m.signals[bus].storage.off,
            };
            t.drives.push_inst([lo]);
            continue;
        }
        t.drives.push_inst([0]);
        let u = t.units.len() as u32;
        m.signals[o].kind = SignalKind::DriverSlot;
        m.signals[o].store = StoreKind::DriverSlot(DrvSlotId::from_u32(u));
        t.slots.push(DriverSlot {
            sig: o,
            target: bus,
            elem: None,
            bit_lo: lo,
            format: SlotFormat::Value4,
            strength: DriveStrength::STRONG,
            strength_off: None,
            driver: None,
            constant: None,
        });
        t.taps.push(UnitTap {
            slot: DrvSlotId::from_u32(u),
            slot_bit_lo: 0,
            unit_bit_lo: 0,
            width: W,
        });
        t.members.push(UnitMember {
            sig: bus,
            elem: None,
            bit_lo: lo,
        });
        t.sig_segs.push(SigSeg {
            unit: UnitId::from_u32(u),
            elem: None,
            sig_bit_lo: lo,
            unit_bit_lo: 0,
            width: W,
        });
        t.units.push(NetUnit {
            kind: ResKind::Wire,
            mode: ResMode::Res4 {
                s: Strength::Strong,
            },
            width: W,
            members: u..u + 1,
            taps: u..u + 1,
            strength_off: None,
            delay: None,
            decay: None,
            comp: None,
            span,
        });
    }
    m.signals[bus].store = StoreKind::Unit;
    m.signals[bus].net = Some(NetSigInfo {
        kind: NetKind::Wire,
        segs: 0..t.sig_segs.len() as u32,
    });
    m.nets = t;
    // 段の入力の初期値 (宣言の初期化。§6.8)。
    for (i, &d) in ds.iter().enumerate() {
        let value = m.consts.push_u64(L4, i as u64 % 16);
        m.init.push(InitAction::Const {
            sig: d,
            elem: None,
            value,
        });
    }
    (m, bus, ds)
}

/// バスの段 `i` の値 (aval, bval)。
fn nibble(s: &Simulation<Interp>, bus: SignalId, i: usize) -> (u64, u64) {
    let info = &s.design().signals[bus];
    let nw = info.ty.width().unwrap().div_ceil(64) as usize;
    let w = s.arena().slice(info.storage.off, info.ty.storage_words());
    let (k, sh) = (i / 16, i % 16 * 4);
    (w[k] >> sh & 15, w[nw + k] >> sh & 15)
}

fn sim(m: MirDesign) -> Simulation<Interp> {
    verify(&m).unwrap_or_else(|e| panic!("{e:#?}"));
    Simulation::new(
        Arc::new(m),
        Interp::new(),
        SimOptions::default(),
        Box::new(MemorySink::new()),
    )
}

#[test]
fn stages_of_one_specialization_share_a_bus() {
    for delay in [None, Some(3)] {
        let n = 40;
        let (m, bus, _) = stages(n, delay);
        let mut s = sim(m);
        if let Some(t) = delay {
            assert!(s.run_until(t - 1).is_paused());
            assert!((0..n).all(|i| nibble(&s, bus, i) == (15, 15)));
        }
        assert_eq!(s.run().reason, ExitReason::NoEvents);
        for i in 0..n {
            assert_eq!(nibble(&s, bus, i), (i as u64 % 16, 0), "{delay:?} {i}");
        }
    }
}

/// N×W ビットのバスの N 段は、格納も表も O(N) (枠をバスの全幅にすると O(N²))。
#[test]
fn storage_is_linear_in_the_number_of_stages() {
    let words = |n| u64::from(stages(n, None).0.layout.len_words());
    let (a, b) = (words(100), words(800));
    assert!(b <= 8 * a + 64, "{a} -> {b} words");
    let (m, ..) = stages(800, None);
    assert_eq!(m.nets.drives.bit_lo.len(), 800);
    assert_eq!((m.nets.taps.len(), m.nets.slots.len()), (400, 400));
    let slot_words: usize = m
        .nets
        .slots
        .iter()
        .map(|k| m.signals[k.sig].ty.storage_words() as usize)
        .sum();
    assert_eq!(slot_words, 400 * L4.storage_words() as usize);
}
