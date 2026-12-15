//! M2 の MIR (M2-T3a): ネットの表・上書きの位置・新しい命令・`StrengthOf` の検証器と表示。
//!
//! 手で組んだ MIR (`net_base`) は検証を通る基準の設計。規則ごとに 1 か所だけ壊し、期待する種類の誤りが
//! 出ることを確かめる (test-plan M2-TC8 の 1〜10・13・14 と、その他の M2-T3a の規則)。
//!
//! ```text
//! base (mir_builder.rs) の spec0 / inst0 に足すもの:
//!   s7  w     : wire [3:0]           store=Overridable  segs → unit0 (Strength, members [w@0], taps [slot0, slot1])
//!   s8  w$0   : DriverSlot [3:0]     slot0 (Value4, 連続代入 proc3 の駆動の位置)
//!   s9  w$1   : DriverSlot [3:0]     slot1 (Strength, gate0 bufif1 の出力)
//!   s10 en, s11 d : reg (ゲートの入力)
//!   s12 nm    : wire [3:0] nm[0:3]   store=Unit  segs: 要素 2 → unit1 (Res4 strong, taps [slot2])
//!   s13 nm$2  : DriverSlot [3:0]     slot2 (nm の要素 2 の影)
//!   s14 na, s15 nb : wire            unit2/unit3 (Strength、comp0: tranif1 (na, nb, en))
//!   s16 na$0  : DriverSlot           slot3 (Strength、gate1 nmos (na, w[1], en) の出力)
//!   局所番号 17: nm の要素 1 を直接指す駆動の位置 (規則 (5)、`SlotEntry.off` = 要素 1 の先頭)
//!   proc3 assign: store s8 <- c3          proc4 assign: drive s17 <- c3 #(c5)
//!   proc5 override site0: wait sens1; overridewrite site0 <- c3; jump
//!   overrides: site0 Force [s7] body=proc5 sens=sens1、site1 Assign [s1]
//!   proc0 (initial) に force/release/assign/deassign、$display("%v", w)、$strobe("%v", w) (func3)
//! ```

#[path = "mir_builder.rs"]
mod mir_builder;

use mir_builder::*;
use svsim_common::{ArenaLayoutBuilder, Idx, IndexVec, WordOffset};
use svsim_logic::fmt::FmtRadix;
use svsim_logic::strength::{DriveStrength, GateFn, Strength};
use svsim_mir::*;

const L4: VType = VType::int(4, false, true);

fn kinds(d: &MirDesign) -> Vec<VerifyErrorKind> {
    match verify(d) {
        Ok(()) => vec![],
        Err(es) => es.iter().map(|e| e.kind).collect(),
    }
}

#[track_caller]
fn expect(d: &MirDesign, k: VerifyErrorKind) {
    let ks = kinds(d);
    assert!(ks.contains(&k), "expected {k:?}, got {:?}", verify(d).err());
}

#[track_caller]
fn assert_ok(d: &MirDesign) {
    if let Err(es) = verify(d) {
        panic!(
            "{}",
            es.iter()
                .map(|e| e.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

fn sid(i: usize) -> SignalId {
    SignalId::new(i)
}
fn unit(i: usize) -> UnitId {
    UnitId::new(i)
}
fn slot(i: usize) -> DrvSlotId {
    DrvSlotId::new(i)
}
fn site(i: usize) -> OverrideSiteId {
    OverrideSiteId::new(i)
}

/// 基準の設計 (モジュールの doc)。
fn net_base() -> Fx {
    let mut fx = base();
    let d = &mut fx.d;
    let span = d.signals[sid(0)].span;
    let old_len = d.layout.len_words();
    let mut next = old_len;
    let mut alloc = |w: u32| {
        let o = WordOffset(next);
        next += w;
        o
    };

    // ---- 信号 ----
    let arr4 = ArrayLayout::new(vec![(0, 3)], L4.storage_words()).unwrap();
    type S = (
        &'static str,
        SignalKind,
        VType,
        bool,
        StoreKind,
        Option<(NetKind, u32, u32)>,
    );
    let decls: Vec<S> = vec![
        (
            "w",
            SignalKind::Net,
            L4,
            false,
            StoreKind::Overridable,
            Some((NetKind::Wire, 0, 1)),
        ),
        (
            "w$0",
            SignalKind::DriverSlot,
            L4,
            false,
            StoreKind::DriverSlot(slot(0)),
            None,
        ),
        (
            "w$1",
            SignalKind::DriverSlot,
            L4,
            false,
            StoreKind::DriverSlot(slot(1)),
            None,
        ),
        ("en", SignalKind::Var, L1, false, StoreKind::Plain, None),
        ("d", SignalKind::Var, L1, false, StoreKind::Plain, None),
        (
            "nm",
            SignalKind::Net,
            L4,
            true,
            StoreKind::Unit,
            Some((NetKind::Wire, 1, 2)),
        ),
        (
            "nm$2",
            SignalKind::DriverSlot,
            L4,
            false,
            StoreKind::DriverSlot(slot(2)),
            None,
        ),
        (
            "na",
            SignalKind::Net,
            L1,
            false,
            StoreKind::Unit,
            Some((NetKind::Wire, 2, 3)),
        ),
        (
            "nb",
            SignalKind::Net,
            L1,
            false,
            StoreKind::Unit,
            Some((NetKind::Tri, 3, 4)),
        ),
        (
            "na$0",
            SignalKind::DriverSlot,
            L1,
            false,
            StoreKind::DriverSlot(slot(3)),
            None,
        ),
    ];
    for (name, kind, ty, is_arr, store, net) in decls {
        let array = is_arr.then(|| arr4.clone());
        let words = array
            .as_ref()
            .map(|a| a.total_words().unwrap())
            .unwrap_or(ty.storage_words());
        let off = alloc(words);
        d.signals.push(SignalInfo {
            name: fx.names.intern(name),
            inst: InstId::new(0),
            scope: MirScopeId::new(0),
            kind,
            ty,
            storage: Storage { off, array },
            span,
            aliases: vec![],
            drivers: vec![],
            decl: None,
            store,
            net: net.map(|(kind, a, b)| NetSigInfo { kind, segs: a..b }),
        });
    }
    // b (s1) は assign の対象。
    d.signals[sid(1)].store = StoreKind::Overridable;
    // 局所番号: 0..=16 は信号そのもの、17 は nm の要素 1 (駆動の位置)。
    d.inst_slots = d
        .signals
        .iter_enumerated()
        .map(|(i, si)| SlotEntry {
            sig: i,
            off: si.storage.off,
        })
        .collect();
    let nm_off = d.signals[sid(12)].storage.off;
    d.inst_slots.push(SlotEntry {
        sig: sid(12),
        off: arr4.elem_offset_linear(nm_off, 1).unwrap(),
    });
    let n_slots = d.inst_slots.len() as u32;
    d.specs[MirSpecId::new(0)].n_slots = n_slots;
    d.insts[InstId::new(0)].slots = 0..n_slots;

    // ---- ネットの表 ----
    let splane =
        |alloc: &mut dyn FnMut(u32) -> WordOffset, bits: u32| Some(alloc(bits.div_ceil(8)));
    let n = &mut d.nets;
    n.sig_segs = vec![
        SigSeg {
            unit: unit(0),
            elem: None,
            sig_bit_lo: 0,
            unit_bit_lo: 0,
            width: 4,
        },
        SigSeg {
            unit: unit(1),
            elem: Some(2),
            sig_bit_lo: 0,
            unit_bit_lo: 0,
            width: 4,
        },
        SigSeg {
            unit: unit(2),
            elem: None,
            sig_bit_lo: 0,
            unit_bit_lo: 0,
            width: 1,
        },
        SigSeg {
            unit: unit(3),
            elem: None,
            sig_bit_lo: 0,
            unit_bit_lo: 0,
            width: 1,
        },
    ];
    n.members = vec![
        UnitMember {
            sig: sid(7),
            elem: None,
            bit_lo: 0,
        },
        UnitMember {
            sig: sid(12),
            elem: Some(2),
            bit_lo: 0,
        },
        UnitMember {
            sig: sid(14),
            elem: None,
            bit_lo: 0,
        },
        UnitMember {
            sig: sid(15),
            elem: None,
            bit_lo: 0,
        },
    ];
    n.taps = vec![
        UnitTap {
            slot: slot(0),
            slot_bit_lo: 0,
        },
        UnitTap {
            slot: slot(1),
            slot_bit_lo: 0,
        },
        UnitTap {
            slot: slot(2),
            slot_bit_lo: 0,
        },
        UnitTap {
            slot: slot(3),
            slot_bit_lo: 0,
        },
    ];
    let mk_unit = |mode, width, members: std::ops::Range<u32>, taps, so, comp| NetUnit {
        kind: ResKind::Wire,
        mode,
        width,
        members,
        taps,
        strength_off: so,
        delay: None,
        decay: None,
        comp,
        span,
    };
    let so0 = splane(&mut alloc, 4);
    n.units
        .push(mk_unit(ResMode::Strength, 4, 0..1, 0..2, so0, None));
    n.units.push(mk_unit(
        ResMode::Res4 {
            s: Strength::Strong,
        },
        4,
        1..2,
        2..3,
        None,
        None,
    ));
    let so2 = splane(&mut alloc, 1);
    n.units.push(mk_unit(
        ResMode::Strength,
        1,
        2..3,
        3..4,
        so2,
        Some(CompId::new(0)),
    ));
    let so3 = splane(&mut alloc, 1);
    n.units.push(mk_unit(
        ResMode::Strength,
        1,
        3..4,
        4..4,
        so3,
        Some(CompId::new(0)),
    ));
    n.units[unit(0)].delay = Some(DelaySpec {
        rise: 1,
        fall: 2,
        turnoff: Some(3),
    });
    let mk_slot = |sig, target, elem, format, so| DriverSlot {
        sig: SignalId::new(sig),
        target: SignalId::new(target),
        elem,
        format,
        strength: DriveStrength::STRONG,
        strength_off: so,
        driver: None,
        constant: None,
    };
    n.slots.push(mk_slot(8, 7, None, SlotFormat::Value4, None));
    let so_s1 = splane(&mut alloc, 4);
    n.slots
        .push(mk_slot(9, 7, None, SlotFormat::Strength, so_s1));
    n.slots
        .push(mk_slot(13, 12, Some(2), SlotFormat::Value4, None));
    let so_s3 = splane(&mut alloc, 1);
    n.slots
        .push(mk_slot(16, 14, None, SlotFormat::Strength, so_s3));
    let pin = |sig, bit, out, rs| GatePin {
        sig: SignalId::new(sig),
        elem: None,
        bit,
        out,
        reads_strength: rs,
    };
    n.gate_pins = vec![
        pin(7, 0, Some(GateOut::Slot(slot(1))), false),
        pin(11, 0, None, false),
        pin(10, 0, None, false),
        pin(14, 0, Some(GateOut::Slot(slot(3))), false),
        pin(7, 1, None, true),
        pin(10, 0, None, false),
    ];
    n.gates.push(GateInfo {
        kind: GateKind::Bufif {
            inv: false,
            ctl_high: true,
        },
        pins: 0..3,
        strength: DriveStrength::STRONG,
        delay: Some(DelaySpec::uniform(2)),
        inst: InstId::new(0),
        span,
    });
    n.gates.push(GateInfo {
        kind: GateKind::Mos {
            ctl_high: true,
            resistive: false,
        },
        pins: 3..6,
        strength: DriveStrength::STRONG,
        delay: None,
        inst: InstId::new(0),
        span,
    });
    let n_sig = 17;
    let mut gs: IndexVec<SignalId, Vec<GateId>> = (0..n_sig).map(|_| vec![]).collect();
    gs[sid(7)].push(GateId::new(1));
    gs[sid(10)].extend([GateId::new(0), GateId::new(1)]);
    gs[sid(11)].push(GateId::new(0));
    n.gate_sens = CsrTable::from_lists(&gs);
    let mut gss: IndexVec<SignalId, Vec<GateId>> = (0..n_sig).map(|_| vec![]).collect();
    gss[sid(7)].push(GateId::new(1));
    n.gate_strength_sens = CsrTable::from_lists(&gss);
    n.comp_nodes = vec![
        CompNode {
            unit: unit(2),
            bit: 0,
        },
        CompNode {
            unit: unit(3),
            bit: 0,
        },
    ];
    n.switches = vec![SwitchInfo {
        kind: SwitchKind::Tranif {
            ctl_high: true,
            resistive: false,
        },
        a: 0,
        b: 1,
        ctl: Some(SwitchCtl {
            sig: sid(10),
            elem: None,
            bit: 0,
        }),
        inst: InstId::new(0),
        span,
    }];
    n.comps.push(Component {
        nodes: 0..2,
        switches: 0..1,
    });
    let mut cs: IndexVec<SignalId, Vec<CompId>> = (0..n_sig).map(|_| vec![]).collect();
    cs[sid(10)].push(CompId::new(0));
    n.comp_sens = CsrTable::from_lists(&cs);

    let mut lb = ArenaLayoutBuilder::new();
    lb.alloc(next, 1).unwrap();
    d.layout = lb.finish();

    // ---- 定数・書式 ----
    let c3 = d.consts.push_u64(L4, 0b1010);
    let c4 = d.consts.push_u64(VType::INTEGER, 2);
    let c5 = d.consts.push_u64(VType::INTEGER, 3);
    assert_eq!((c3.as_u32(), c4.as_u32(), c5.as_u32()), (3, 4, 5));
    let vfmt =
        || FormatSpec::from_args(&[FmtArg::Literal(b"%v"), FmtArg::Value], FmtRadix::Dec).unwrap();
    d.formats.push(vfmt()); // fmt2
    d.formats.push(vfmt()); // fmt3

    // ---- プロセス ----
    let p3 = body(
        vec![blk(vec![store(8, c(3))], Terminator::WaitStatic)],
        &[],
        &[],
        vec![],
    );
    let p4 = body(
        vec![blk(
            vec![Inst::DriveDelayed {
                dst: SigPlace::whole(s(17)),
                src: c(3),
                delay: [Some(c(5)), None, None],
            }],
            Terminator::WaitStatic,
        )],
        &[],
        &[],
        vec![],
    );
    let p5 = body(
        vec![
            blk(
                vec![],
                Terminator::WaitEvent {
                    sens: SensId::new(1),
                    resume: bb(1),
                },
            ),
            blk(
                vec![Inst::OverrideWrite {
                    site: site(0),
                    src: c(3),
                }],
                Terminator::Jump(bb(0)),
            ),
        ],
        &[],
        &[],
        vec![],
    );
    let mk = |kind, body| Proc {
        kind,
        spec: MirSpecId::new(0),
        scope: MirScopeId::new(0),
        body,
        span,
    };
    let p3 = d.procs.push(mk(
        ProcKind::ContAssign {
            sens: SensId::new(1),
        },
        p3,
    ));
    let p4 = d.procs.push(mk(
        ProcKind::ContAssign {
            sens: SensId::new(1),
        },
        p4,
    ));
    let p5 = d.procs.push(mk(ProcKind::Override { site: site(0) }, p5));
    d.specs[MirSpecId::new(0)].procs.extend([p3, p4, p5]);
    for p in [p3, p4] {
        d.proc_insts.push(ProcInst {
            proc: p,
            inst: InstId::new(0),
        });
    }
    // 静的な感度 (信号が増えたので作り直す): a (s0) → proc1、proc3、proc4 の実体。
    let mut lists: IndexVec<SignalId, Vec<ProcInstId>> = d.signals.iter().map(|_| vec![]).collect();
    lists[sid(0)].extend([ProcInstId::new(0), ProcInstId::new(2), ProcInstId::new(3)]);
    d.static_sens = StaticSensTable::from_lists(&lists);

    // proc0 に force 系と %v。
    let b0 = &mut d.procs[ProcId::new(0)].body;
    b0.strs = b"%v".to_vec();
    b0.sys_args.push(SysArg::Str(StrRange::new(0, 2)));
    b0.sys_args.push(SysArg::StrengthOf {
        place: SigPlace::whole(s(7)),
    });
    b0.blocks[bb(4)].insts.extend([
        Inst::Force {
            site: site(0),
            src: c(3),
        },
        Inst::Release { site: site(0) },
        Inst::ProcAssign {
            site: site(1),
            src: sig(0),
        },
        Inst::Deassign { site: site(1) },
        Inst::SysTask {
            id: SysTaskId::Display,
            fmt: Some(FmtId::new(2)),
            args: SysArgRange::new(1, 2),
        },
        Inst::Strobe {
            func: FuncId::new(3),
        },
    ]);

    // $strobe("%v", w) の合成関数。
    let mut f3 = body(vec![blk(vec![], Terminator::Return)], &[], &[], vec![]);
    f3.strs = b"%v".to_vec();
    let f3 = d.funcs.push(Func {
        kind: FuncKind::SysArgs {
            sys: SysTaskId::Strobe,
            fmt: Some(FmtId::new(3)),
            args: vec![
                SysArgSlot::Str(StrRange::new(0, 2)),
                SysArgSlot::StrengthOf {
                    place: SigPlace::whole(s(7)),
                },
            ],
        },
        spec: MirSpecId::new(0),
        scope: MirScopeId::new(0),
        body: f3,
        lifetime: Lifetime::Automatic,
        params: vec![],
        ret: None,
        span,
    });
    d.specs[MirSpecId::new(0)].funcs.push(f3);

    // ---- 上書きの位置 ----
    let ov = &mut d.specs[MirSpecId::new(0)].overrides;
    ov.push(OverrideSite {
        kind: OverrideKind::Force,
        targets: vec![SigPlace::whole(s(7))],
        args: vec![],
        body: Some(p5),
        sens: Some(SensId::new(1)),
        span,
    });
    ov.push(OverrideSite {
        kind: OverrideKind::Assign,
        targets: vec![SigPlace::whole(s(1))],
        args: vec![],
        body: None,
        sens: None,
        span,
    });
    fx
}

fn unit_mut(d: &mut MirDesign, u: usize) -> &mut NetUnit {
    &mut d.nets.units[unit(u)]
}

// ---------------------------------------------------------------------------------------------
// 正の例
// ---------------------------------------------------------------------------------------------

#[test]
fn net_base_passes() {
    assert_ok(&net_base().d);
}

#[test]
fn m1_design_has_empty_net_table() {
    // M2-T3a の申し送り: M1 の MIR は新しい欄の既定値で、ネットの表は空。
    let fx = base();
    assert!(fx.d.nets.is_empty());
    assert!(
        fx.d.signals
            .iter()
            .all(|s| s.store == StoreKind::Plain && s.net.is_none())
    );
    assert!(fx.d.specs.iter().all(|s| s.overrides.is_empty()));
    assert_ok(&fx.d);
}

#[test]
fn force_on_net_array_element_and_bit_select() {
    // §10.6.2: ネットの定数のビット選択、ネットの配列の定数の要素 (args の定数)。
    let mut fx = net_base();
    fx.d.signals[sid(12)].store = StoreKind::Overridable;
    let o = &mut fx.d.specs[MirSpecId::new(0)].overrides[site(0)];
    o.targets = vec![
        SigPlace {
            slot: s(7),
            sel: Sel {
                elem: None,
                bits: BitSel::Const { lo: 1, width: 2 },
            },
        },
        SigPlace {
            slot: s(12),
            sel: Sel {
                elem: Some(ArgRange::new(0, 1)),
                bits: BitSel::All,
            },
        },
    ];
    o.args = vec![c(4)];
    // 値の幅は 2 + 4 = 6。
    let c6 = fx.d.consts.push_u64(VType::int(6, false, true), 1);
    let b4 = proc_block(&mut fx.d, 0, 4);
    b4.insts[2] = Inst::Force {
        site: site(0),
        src: Operand::Const(c6),
    };
    fx.d.procs[ProcId::new(5)].body.blocks[bb(1)].insts[0] = Inst::OverrideWrite {
        site: site(0),
        src: Operand::Const(c6),
    };
    assert_ok(&fx.d);
    // 幅の違う値は誤り。
    proc_block(&mut fx.d, 0, 4).insts[2] = Inst::Force {
        site: site(0),
        src: c(3),
    };
    expect(&fx.d, VerifyErrorKind::Override);
}

// ---------------------------------------------------------------------------------------------
// TC8 の否定テスト
// ---------------------------------------------------------------------------------------------

#[test]
fn tc8_01_members_range_out_of_table() {
    let mut fx = net_base();
    unit_mut(&mut fx.d, 0).members = 0..9;
    expect(&fx.d, VerifyErrorKind::OutOfRange);
}

#[test]
fn tc8_02_member_bits_exceed_signal() {
    // 幅 4 の単位のメンバが bit_lo 2 → [2, 6) は幅 4 の信号に収まらない。
    let mut fx = net_base();
    fx.d.nets.members[0].bit_lo = 2;
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn tc8_03_member_element_out_of_array() {
    let mut fx = net_base();
    fx.d.nets.members[1].elem = Some(4);
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn tc8_04_tap_slot_missing() {
    let mut fx = net_base();
    fx.d.nets.taps[0].slot = slot(9);
    expect(&fx.d, VerifyErrorKind::OutOfRange);
}

#[test]
fn tc8_05_slot_signal_not_driver_slot() {
    let mut fx = net_base();
    fx.d.signals[sid(8)].kind = SignalKind::Net;
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn tc8_06_driver_position_with_element_select() {
    // 連続代入の本体の Store で、規則 (5) の要素の位置 (s17) に配列の要素の選択。
    let mut fx = net_base();
    fx.d.procs[ProcId::new(3)].body.args.push(c(4));
    fx.d.procs[ProcId::new(3)].body.blocks[bb(0)].insts[0] = Inst::Store {
        dst: SigPlace {
            slot: s(17),
            sel: Sel {
                elem: Some(ArgRange::new(0, 1)),
                bits: BitSel::All,
            },
        },
        src: c(3),
        driver: None,
    };
    expect(&fx.d, VerifyErrorKind::DriverPlace);
    // M1 の形 (規則 (1) の局所番号 + 要素の選択) は M2-T14a まで通す。
    let mut fx = net_base();
    fx.d.procs[ProcId::new(3)].body.args.push(c(4));
    fx.d.procs[ProcId::new(3)].body.blocks[bb(0)].insts[0] = Inst::Store {
        dst: SigPlace {
            slot: s(12),
            sel: Sel {
                elem: Some(ArgRange::new(0, 1)),
                bits: BitSel::All,
            },
        },
        src: c(3),
        driver: None,
    };
    assert_ok(&fx.d);
    // DriveDelayed も同じ。
    let mut fx = net_base();
    fx.d.procs[ProcId::new(4)].body.args.push(c(4));
    fx.d.procs[ProcId::new(4)].body.blocks[bb(0)].insts[0] = Inst::DriveDelayed {
        dst: SigPlace {
            slot: s(12),
            sel: Sel {
                elem: Some(ArgRange::new(0, 1)),
                bits: BitSel::All,
            },
        },
        src: c(3),
        delay: [Some(c(5)), None, None],
    };
    expect(&fx.d, VerifyErrorKind::DriverPlace);
}

#[test]
fn tc8_07_override_write_outside_override_body() {
    let mut fx = net_base();
    proc_block(&mut fx.d, 0, 4).insts.push(Inst::OverrideWrite {
        site: site(0),
        src: c(3),
    });
    expect(&fx.d, VerifyErrorKind::MisplacedOverrideWrite);
    // 別の位置の本体の中も誤り。
    let mut fx = net_base();
    fx.d.procs[ProcId::new(5)].body.blocks[bb(1)].insts[0] = Inst::OverrideWrite {
        site: site(1),
        src: sig(0),
    };
    expect(&fx.d, VerifyErrorKind::MisplacedOverrideWrite);
}

#[test]
fn tc8_08_strength_of_not_at_v() {
    // `%b` の位置の StrengthOf。
    let mut fx = net_base();
    fx.d.formats[FmtId::new(2)] =
        FormatSpec::from_args(&[FmtArg::Literal(b"%b"), FmtArg::Value], FmtRadix::Dec).unwrap();
    expect(&fx.d, VerifyErrorKind::SysArgKind);
    // 合成関数の引数も同じ。
    let mut fx = net_base();
    fx.d.formats[FmtId::new(3)] =
        FormatSpec::from_args(&[FmtArg::Literal(b"%b"), FmtArg::Value], FmtRadix::Dec).unwrap();
    expect(&fx.d, VerifyErrorKind::SysArgKind);
    // システム関数の引数には置けない。
    let mut fx = net_base();
    let b = &mut fx.d.procs[ProcId::new(0)].body;
    b.sys_args.push(SysArg::StrengthOf {
        place: SigPlace::whole(s(7)),
    });
    b.temps.push(TempInfo {
        ty: VType::INTEGER,
        off: b.frame.words,
    });
    b.frame.words += 2;
    let n = b.sys_args.len() as u32;
    let tn = b.temps.len() as u32 - 1;
    proc_block(&mut fx.d, 0, 4).insts.push(Inst::SysFunc {
        id: SysFuncId::Random,
        dst: Place::Temp(t(tn)),
        args: SysArgRange::new(n - 1, 1),
    });
    expect(&fx.d, VerifyErrorKind::SysArgKind);
}

#[test]
fn strength_of_needs_constant_select() {
    let mut fx = net_base();
    let b = &mut fx.d.procs[ProcId::new(0)].body;
    b.sys_args[2] = SysArg::StrengthOf {
        place: SigPlace {
            slot: s(7),
            sel: Sel {
                elem: None,
                bits: BitSel::Dyn { lo: t(0), width: 1 },
            },
        },
    };
    expect(&fx.d, VerifyErrorKind::SysArgKind);
}

#[test]
fn tc8_09_gate_output_pin_without_out() {
    let mut fx = net_base();
    fx.d.nets.gate_pins[0].out = None;
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn tc8_10_override_site_out_of_range() {
    let mut fx = net_base();
    proc_block(&mut fx.d, 0, 4)
        .insts
        .push(Inst::Release { site: site(7) });
    expect(&fx.d, VerifyErrorKind::OutOfRange);
}

#[test]
fn tc8_13_res4_unit_in_switch_network() {
    let mut fx = net_base();
    let u = unit_mut(&mut fx.d, 2);
    u.mode = ResMode::Res4 {
        s: Strength::Strong,
    };
    u.strength_off = None;
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn tc8_14_supply_unit_res4() {
    let mut fx = net_base();
    unit_mut(&mut fx.d, 1).kind = ResKind::Supply1;
    expect(&fx.d, VerifyErrorKind::NetTable);
    // Strength にすれば通る (強度の面を足す)。
    let mut fx = net_base();
    let off = WordOffset(fx.d.signals[sid(0)].storage.off.0);
    let u = unit_mut(&mut fx.d, 1);
    u.kind = ResKind::Supply1;
    u.mode = ResMode::Strength;
    u.strength_off = Some(off);
    assert_ok(&fx.d);
}

// ---------------------------------------------------------------------------------------------
// その他の規則 (M2-T3a)
// ---------------------------------------------------------------------------------------------

#[test]
fn res4_rules() {
    // tri0/tri1 の Res4 は strong 以上 (§3.4)。
    let mut fx = net_base();
    let u = unit_mut(&mut fx.d, 1);
    u.kind = ResKind::Tri0;
    u.mode = ResMode::Res4 { s: Strength::Weak };
    expect(&fx.d, VerifyErrorKind::NetTable);
    // trireg の電荷強度は電荷強度。decay は trireg だけ。
    let mut fx = net_base();
    unit_mut(&mut fx.d, 1).kind = ResKind::Trireg {
        charge: Strength::Strong,
    };
    expect(&fx.d, VerifyErrorKind::NetTable);
    let mut fx = net_base();
    unit_mut(&mut fx.d, 1).decay = Some(5);
    expect(&fx.d, VerifyErrorKind::NetTable);
    let mut fx = net_base();
    let u = unit_mut(&mut fx.d, 1);
    u.kind = ResKind::Trireg {
        charge: Strength::Medium,
    };
    u.decay = Some(5);
    assert_ok(&fx.d);
    // Strength の単位は強度の面を持つ。
    let mut fx = net_base();
    unit_mut(&mut fx.d, 0).strength_off = None;
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn store_kind_consistency() {
    // 単位の範囲を持つ信号が Plain。
    let mut fx = net_base();
    fx.d.signals[sid(12)].store = StoreKind::Plain;
    expect(&fx.d, VerifyErrorKind::NetTable);
    // Unit なのに範囲が無い。
    let mut fx = net_base();
    fx.d.signals[sid(10)].store = StoreKind::Unit;
    expect(&fx.d, VerifyErrorKind::NetTable);
    // 枠の信号の store が別の枠。
    let mut fx = net_base();
    fx.d.signals[sid(8)].store = StoreKind::DriverSlot(slot(1));
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn segs_must_match_members() {
    // 範囲がメンバを覆わない (幅 3)。
    let mut fx = net_base();
    fx.d.nets.sig_segs[0].width = 3;
    expect(&fx.d, VerifyErrorKind::NetTable);
    // 範囲の単位がメンバを持たない。
    let mut fx = net_base();
    fx.d.nets.sig_segs[2].unit = unit(3);
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn tap_must_match_a_member_of_the_slot_target() {
    let mut fx = net_base();
    fx.d.nets.slots[slot(2)].elem = Some(1);
    expect(&fx.d, VerifyErrorKind::NetTable);
    // タップの順。
    let mut fx = net_base();
    fx.d.nets.taps.swap(0, 1);
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn slot_rules() {
    // Strength の形は強度の面が要る。
    let mut fx = net_base();
    fx.d.nets.slots[slot(1)].strength_off = None;
    expect(&fx.d, VerifyErrorKind::NetTable);
    // (highz0, highz1)。
    let mut fx = net_base();
    fx.d.nets.slots[slot(0)].strength = DriveStrength::uniform(Strength::HighZ);
    expect(&fx.d, VerifyErrorKind::NetTable);
    // 枠の型が対象と違う。
    let mut fx = net_base();
    fx.d.nets.slots[slot(0)].target = sid(14);
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn gate_rules() {
    // bufif の出力を Value4 の枠に書けない。
    let mut fx = net_base();
    fx.d.nets.slots[slot(1)].format = SlotFormat::Value4;
    fx.d.nets.slots[slot(1)].strength_off = None;
    expect(&fx.d, VerifyErrorKind::NetTable);
    // bufif の出力を直接書けない。
    let mut fx = net_base();
    fx.d.nets.gate_pins[0].out = Some(GateOut::Direct);
    expect(&fx.d, VerifyErrorKind::NetTable);
    // reads_strength は MOS のデータ入力だけ。
    let mut fx = net_base();
    fx.d.nets.gate_pins[1].reads_strength = true;
    expect(&fx.d, VerifyErrorKind::NetTable);
    let mut fx = net_base();
    fx.d.nets.gate_pins[4].reads_strength = false;
    expect(&fx.d, VerifyErrorKind::NetTable);
    // 端子の数。
    let mut fx = net_base();
    fx.d.nets.gates[GateId::new(0)].kind = GateKind::Cmos { resistive: false };
    expect(&fx.d, VerifyErrorKind::NetTable);
    // 感度の表が端子と合わない。
    let mut fx = net_base();
    fx.d.nets.gate_sens = CsrTable::default();
    expect(&fx.d, VerifyErrorKind::NetTable);
    let mut fx = net_base();
    fx.d.nets.gate_strength_sens = CsrTable::default();
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn and_gate_direct_output() {
    // n 入力ゲートの出力は、単位で管理しないビットなら直接書ける。
    let mut fx = net_base();
    let n = &mut fx.d.nets;
    n.gates[GateId::new(0)].kind = GateKind::Nary(GateFn::And);
    n.gate_pins[0] = GatePin {
        sig: sid(11),
        elem: None,
        bit: 0,
        out: Some(GateOut::Direct),
        reads_strength: false,
    };
    // 入力は d (s11) → en に変える (d は出力になった)。
    n.gate_pins[1].sig = sid(10);
    let mut gs: IndexVec<SignalId, Vec<GateId>> = (0..17).map(|_| vec![]).collect();
    gs[sid(7)].push(GateId::new(1));
    gs[sid(10)].extend([GateId::new(0), GateId::new(1)]);
    n.gate_sens = CsrTable::from_lists(&gs);
    // slot1 は使わなくなったがタップとして残る (定義上は問題ない)。
    assert_ok(&fx.d);
    // 単位のビットへの直接の出力は誤り。
    fx.d.nets.gate_pins[0].sig = sid(7);
    let mut gs: IndexVec<SignalId, Vec<GateId>> = (0..17).map(|_| vec![]).collect();
    gs[sid(7)].push(GateId::new(1));
    gs[sid(10)].extend([GateId::new(0), GateId::new(1)]);
    fx.d.nets.gate_sens = CsrTable::from_lists(&gs);
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn comp_rules() {
    // 網に入った単位の全ビットが節点。
    let mut fx = net_base();
    fx.d.nets.comp_nodes.pop();
    fx.d.nets.comps[CompId::new(0)].nodes = 0..1;
    fx.d.nets.switches[0].b = 0;
    expect(&fx.d, VerifyErrorKind::NetTable);
    // 端子が網の節点の外。
    let mut fx = net_base();
    fx.d.nets.switches[0].b = 5;
    expect(&fx.d, VerifyErrorKind::OutOfRange);
    // tranif の制御が無い。
    let mut fx = net_base();
    fx.d.nets.switches[0].ctl = None;
    expect(&fx.d, VerifyErrorKind::NetTable);
    // tran なら制御は無く、comp_sens も空。
    let mut fx = net_base();
    fx.d.nets.switches[0].kind = SwitchKind::Tran { resistive: true };
    fx.d.nets.switches[0].ctl = None;
    fx.d.nets.comp_sens = CsrTable::default();
    assert_ok(&fx.d);
    // 単位の comp が別の網。
    let mut fx = net_base();
    unit_mut(&mut fx.d, 3).comp = None;
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn override_site_rules() {
    // 対象が Overridable でない。
    let mut fx = net_base();
    fx.d.signals[sid(1)].store = StoreKind::Plain;
    expect(&fx.d, VerifyErrorKind::Override);
    // assign の対象はネットにできない (§10.6.1)。
    let mut fx = net_base();
    fx.d.specs[MirSpecId::new(0)].overrides[site(1)].targets = vec![SigPlace::whole(s(7))];
    expect(&fx.d, VerifyErrorKind::Override);
    // force の対象に変数のビット選択は書けない。
    let mut fx = net_base();
    let o = &mut fx.d.specs[MirSpecId::new(0)].overrides[site(0)];
    o.kind = OverrideKind::Force;
    o.targets = vec![SigPlace {
        slot: s(1),
        sel: Sel {
            elem: None,
            bits: BitSel::Const { lo: 0, width: 4 },
        },
    }];
    expect(&fx.d, VerifyErrorKind::Override);
    // body と sens は両方。
    let mut fx = net_base();
    fx.d.specs[MirSpecId::new(0)].overrides[site(0)].sens = None;
    expect(&fx.d, VerifyErrorKind::Override);
    // 命令と位置の種類。
    let mut fx = net_base();
    proc_block(&mut fx.d, 0, 4).insts[2] = Inst::Force {
        site: site(1),
        src: sig(0),
    };
    expect(&fx.d, VerifyErrorKind::Override);
    // Override の本体を時刻 0 に起動しない。
    let mut fx = net_base();
    fx.d.proc_insts.push(ProcInst {
        proc: ProcId::new(5),
        inst: InstId::new(0),
    });
    expect(&fx.d, VerifyErrorKind::Override);
    // 位置から指されない Override の本体。
    let mut fx = net_base();
    fx.d.specs[MirSpecId::new(0)].overrides[site(0)].body = None;
    fx.d.specs[MirSpecId::new(0)].overrides[site(0)].sens = None;
    expect(&fx.d, VerifyErrorKind::Override);
}

#[test]
fn drive_delayed_rules() {
    // 連続代入の本体の外。
    let mut fx = net_base();
    proc_block(&mut fx.d, 0, 4).insts.push(Inst::DriveDelayed {
        dst: SigPlace::whole(s(0)),
        src: sig(1),
        delay: [Some(c(5)), None, None],
    });
    expect(&fx.d, VerifyErrorKind::DriverPlace);
    // 遅延の形 (rise が無い、fall が無いのに turnoff)。
    let mut fx = net_base();
    if let Inst::DriveDelayed { delay, .. } =
        &mut fx.d.procs[ProcId::new(4)].body.blocks[bb(0)].insts[0]
    {
        *delay = [Some(c(5)), None, Some(c(5))];
    }
    expect(&fx.d, VerifyErrorKind::DriverPlace);
    // 型の不一致。
    let mut fx = net_base();
    if let Inst::DriveDelayed { src, .. } =
        &mut fx.d.procs[ProcId::new(4)].body.blocks[bb(0)].insts[0]
    {
        *src = c(0);
    }
    expect(&fx.d, VerifyErrorKind::TypeMismatch);
}

#[test]
fn driver_position_element_slot() {
    // 駆動の位置の SlotEntry.off は配列の要素の先頭。要素の途中は誤り。
    let mut fx = net_base();
    fx.d.inst_slots[17].off.0 += 1;
    expect(&fx.d, VerifyErrorKind::Structure);
    // ドライバの枠の信号を initial から書くのは誤り。
    let mut fx = net_base();
    proc_block(&mut fx.d, 0, 4).insts.push(store(8, c(3)));
    expect(&fx.d, VerifyErrorKind::DriverPlace);
}

// ---------------------------------------------------------------------------------------------
// 表示
// ---------------------------------------------------------------------------------------------

#[test]
fn print_net_tables_and_new_insts() {
    let fx = net_base();
    let s = print_design(&fx.d, Some(&fx.names));
    for line in [
        "  override0 Force targets=[s7] body=proc5 sens=sens1",
        "  override1 Assign targets=[s1] body=- sens=-",
        "sig7 w Net logic[4] @",
        "store=overridable net=wire segs=0..1",
        "sig8 w$0 DriverSlot logic[4] @",
        " store=slot0",
        "unit0 wire strength width=4 members=[sig7@0] taps=[slot0@0, slot1@0] splane=@",
        " delay=#(1, 2, 3)",
        "unit1 wire res4(St) width=4 members=[sig12[#2]@0] taps=[slot2@0]",
        "unit2 wire strength width=1 members=[sig14@0] taps=[slot3@0] splane=@",
        " comp0",
        "slot0 sig8 -> sig7 value4 (St0,St1)",
        "slot2 sig13 -> sig12[#2] value4 (St0,St1)",
        "seg sig12[#2] [0 +: 4] = unit1[0 +: 4]",
        "gate0 bufif1 (St0,St1) #(2, 2) inst0 pins=[sig7[0] out=slot1, sig11[0], sig10[0]]",
        "gate1 nmos (St0,St1) inst0 pins=[sig14[0] out=slot3, sig7[1] strength, sig10[0]]",
        "comp0 nodes=[unit2.0, unit3.0] switches=[tranif1 n0 n1 ctl=sig10[0] inst0]",
        "gate_sens sig10 [gate0, gate1]",
        "gate_strength_sens sig7 [gate1]",
        "comp_sens sig10 [comp0]",
        "proc4 assign sens1 spec0 scope0",
        "    drive s17 <- c3 #(c5)",
        "proc5 override site0 spec0 scope0",
        "    overridewrite site0 <- c3",
        "    force site0 <- c3",
        "    release site0",
        "    passign site1 <- s0",
        "    deassign site1",
        "    systask $display fmt2 (\"%v\", strength s7)",
        "func3 sysargs $strobe fmt=fmt3 [\"%v\", strength s7] Automatic spec0 scope0",
    ] {
        assert!(s.contains(line), "missing {line:?} in\n{s}");
    }
    // 決定的。
    assert_eq!(s, print_design(&net_base().d, Some(&net_base().names)));
}

#[test]
fn print_m1_design_unchanged_by_net_fields() {
    // M1 の設計の表示に M2 の行・欄が出ない (T14a のゴールドの前提)。
    let fx = base();
    let s = print_design(&fx.d, Some(&fx.names));
    for word in [
        " store=", " net=", "\nunit", "\nslot", "\ngate", "\ncomp", "override", "\nseg ",
    ] {
        assert!(!s.contains(word), "unexpected {word:?} in\n{s}");
    }
}
