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

/// 種類が `k` で説明が `msg` を含む誤りが出る。
#[track_caller]
fn expect_msg(d: &MirDesign, k: VerifyErrorKind, msg: &str) {
    let es = verify(d).err().unwrap_or_default();
    assert!(
        es.iter().any(|e| e.kind == k && e.detail.contains(msg)),
        "expected {k:?} {msg:?}, got {es:#?}"
    );
}

/// 感度の表 (`(信号, 位置, 読み手)` の組から)。
fn sens<V: Copy + Ord + Idx>(n_sigs: usize, v: &[(usize, u64, usize)]) -> BitSensTable<V> {
    let v = v.iter().map(|&(s, at, x)| (sid(s), at, V::new(x)));
    BitSensTable::from_entries(n_sigs, v.collect())
}

/// アリーナを `words` ワード広げ、足した所の先頭を返す。
fn grow(d: &mut MirDesign, words: u32) -> WordOffset {
    let old = d.layout.len_words();
    let mut lb = ArenaLayoutBuilder::new();
    lb.alloc(old + words, 1).unwrap();
    d.layout = lb.finish();
    WordOffset(old)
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
            unit_bit_lo: 0,
            width: 4,
        },
        UnitTap {
            slot: slot(1),
            slot_bit_lo: 0,
            unit_bit_lo: 0,
            width: 4,
        },
        UnitTap {
            slot: slot(2),
            slot_bit_lo: 0,
            unit_bit_lo: 0,
            width: 4,
        },
        UnitTap {
            slot: slot(3),
            slot_bit_lo: 0,
            unit_bit_lo: 0,
            width: 1,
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
        bit_lo: 0,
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
    n.gate_sens = sens(n_sig, &[(7, 1, 1), (10, 0, 0), (10, 0, 1), (11, 0, 0)]);
    n.gate_strength_sens = sens(n_sig, &[(7, 1, 1)]);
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
        a: SwitchTerm::Node(0),
        b: SwitchTerm::Node(1),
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
    n.comp_sens = sens(n_sig, &[(10, 0, 0)]);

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
    // M1 の形 (規則 (1) の局所番号 + 要素の選択) は、単位の無い要素 (1) でも誤り (M2-T14a)。
    let mut fx = net_base();
    fx.d.procs[ProcId::new(3)].body.args.push(c(1));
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
    expect(&fx.d, VerifyErrorKind::DriverPlace);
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
    let off = grow(&mut fx.d, 1);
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
    // v1.3: trireg は Res4 の条件を満たしても Strength (§4.7)。
    expect_msg(&fx.d, VerifyErrorKind::NetTable, "trireg must be Strength");
    let off = grow(&mut fx.d, 1);
    let u = unit_mut(&mut fx.d, 1);
    u.mode = ResMode::Strength;
    u.strength_off = Some(off);
    assert_ok(&fx.d);
    // Strength の単位は強度の面を持つ。
    let mut fx = net_base();
    unit_mut(&mut fx.d, 0).strength_off = None;
    expect(&fx.d, VerifyErrorKind::NetTable);
}

/// plan v1.6: 遅延のある単位は、tri0/tri1 か force の対象なら Strength。
#[test]
fn delayed_res4_unit_rules() {
    let delay = |rise| {
        Some(DelaySpec {
            rise,
            fall: 0,
            turnoff: None,
        })
    };
    // unit1 は Res4 (メンバ s12)。遅延だけなら通る。
    let mut fx = net_base();
    unit_mut(&mut fx.d, 1).delay = delay(3);
    assert_ok(&fx.d);
    for tri in [false, true] {
        let make = |delay: Option<DelaySpec>| {
            let mut fx = net_base();
            unit_mut(&mut fx.d, 1).delay = delay;
            if tri {
                unit_mut(&mut fx.d, 1).kind = ResKind::Tri1;
            } else {
                fx.d.signals[sid(12)].store = StoreKind::Overridable;
            }
            fx
        };
        // 遅延なしと、全部 0 の遅延 (遅延なしと同じ。§4.11) は通る。
        assert_ok(&make(None).d);
        assert_ok(&make(delay(0)).d);
        let mut fx = make(delay(3));
        let msg = if tri {
            "delayed tri0/tri1 must be Strength"
        } else {
            "delayed unit with an Overridable member must be Strength"
        };
        expect_msg(&fx.d, VerifyErrorKind::NetTable, msg);
        // Strength にすれば通る。
        let off = grow(&mut fx.d, 1);
        let u = unit_mut(&mut fx.d, 1);
        u.mode = ResMode::Strength;
        u.strength_off = Some(off);
        assert_ok(&fx.d);
    }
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
    fx.d.nets.gate_sens = BitSensTable::default();
    expect(&fx.d, VerifyErrorKind::NetTable);
    let mut fx = net_base();
    fx.d.nets.gate_strength_sens = BitSensTable::default();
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
    n.gate_sens = sens(17, &[(7, 1, 1), (10, 0, 0), (10, 0, 1)]);
    // slot1 は使わなくなったがタップとして残る (定義上は問題ない)。
    assert_ok(&fx.d);
    // 単位のビットへの直接の出力は誤り。
    fx.d.nets.gate_pins[0].sig = sid(7);
    fx.d.nets.gate_sens = sens(17, &[(7, 1, 1), (10, 0, 0), (10, 0, 1)]);
    expect(&fx.d, VerifyErrorKind::NetTable);
}

#[test]
fn comp_rules() {
    // 網に入った単位の全ビットが節点。
    let mut fx = net_base();
    fx.d.nets.comp_nodes.pop();
    fx.d.nets.comps[CompId::new(0)].nodes = 0..1;
    fx.d.nets.switches[0].b = SwitchTerm::Node(0);
    expect(&fx.d, VerifyErrorKind::NetTable);
    // 端子が網の節点の外。
    let mut fx = net_base();
    fx.d.nets.switches[0].b = SwitchTerm::Node(5);
    expect(&fx.d, VerifyErrorKind::OutOfRange);
    // tranif の制御が無い。
    let mut fx = net_base();
    fx.d.nets.switches[0].ctl = None;
    expect(&fx.d, VerifyErrorKind::NetTable);
    // tran なら制御は無く、comp_sens も空。
    let mut fx = net_base();
    fx.d.nets.switches[0].kind = SwitchKind::Tran { resistive: true };
    fx.d.nets.switches[0].ctl = None;
    fx.d.nets.comp_sens = BitSensTable::default();
    assert_ok(&fx.d);
    // 単位の comp が別の網。
    let mut fx = net_base();
    unit_mut(&mut fx.d, 3).comp = None;
    expect(&fx.d, VerifyErrorKind::NetTable);
}

/// 基準の設計の unit1 (`nm` の要素 2) を電源 `kind` にし、スイッチの端子 a をその電源にする。
fn rail_base(kind: ResKind) -> Fx {
    let mut fx = net_base();
    let off = grow(&mut fx.d, 1);
    let u = unit_mut(&mut fx.d, 1);
    u.kind = kind;
    u.mode = ResMode::Strength;
    u.strength_off = Some(off);
    fx.d.nets.switches[0].a = SwitchTerm::Rail {
        unit: unit(1),
        bit: 3,
    };
    fx
}

/// plan §4.9.4 の検証器の (1)〜(4) と表示。
#[test]
fn rail_terminals() {
    use VerifyErrorKind::{NetTable as N, OutOfRange as R};
    for kind in [ResKind::Supply0, ResKind::Supply1] {
        let fx = rail_base(kind);
        assert_ok(&fx.d);
        let s = print_design(&fx.d, Some(&fx.names));
        let line = "switches=[tranif1 rail(unit1.3) n1 ctl=sig10[0] inst0]";
        assert!(s.contains(line), "{s}");
    }
    let rail = |u, bit| SwitchTerm::Rail { unit: unit(u), bit };
    let with = |kind, t| {
        let mut fx = rail_base(kind);
        fx.d.nets.switches[0].a = t;
        fx.d
    };
    // (1) 範囲と種別。
    expect_msg(&with(ResKind::Supply0, rail(99, 0)), R, "unit out of range");
    expect_msg(
        &with(ResKind::Supply0, rail(1, 4)),
        N,
        "bit outside the unit",
    );
    expect_msg(&with(ResKind::Wire, rail(1, 0)), N, "not a supply net");
    let mut d = rail_base(ResKind::Supply0).d;
    let u = unit_mut(&mut d, 1);
    u.mode = ResMode::Res4 {
        s: Strength::Strong,
    };
    u.strength_off = None;
    expect_msg(&d, N, "rail unit1: not Strength");
    // (1)(4) 網に入った電源は節点で指す (`comp: None` でない)。
    let mut d = rail_base(ResKind::Supply0).d;
    unit_mut(&mut d, 2).kind = ResKind::Supply0;
    d.nets.switches[0].a = rail(2, 0);
    expect_msg(&d, N, "the unit is in a switch network");
    // (4) 節点の無い網に入ったことになっている電源。
    let mut d = rail_base(ResKind::Supply0).d;
    unit_mut(&mut d, 1).comp = Some(CompId::new(0));
    expect_msg(&d, N, "all bits must be");
    // (a) 反対の側だけが supply の駆動は不可、同じ側なら可。
    let su = |s0, s1| DriveStrength::new(s0, s1);
    use Strength::{Strong, Supply};
    for (kind, s, ok) in [
        (ResKind::Supply0, su(Supply, Strong), true),
        (ResKind::Supply0, su(Strong, Supply), false),
        (ResKind::Supply1, su(Strong, Supply), true),
        (ResKind::Supply1, su(Supply, Strong), false),
    ] {
        let mut d = rail_base(kind).d;
        d.nets.slots[slot(2)].strength = s;
        if ok {
            assert_ok(&d);
        } else {
            expect_msg(&d, N, "opposite value has supply strength");
        }
    }
    // ゲートの出力の枠はゲートの強度と同じなので、枠の強度だけを見れば足りる (`gate_slot_strength`)。
    // (b) force の対象になりうる電源。
    let mut d = rail_base(ResKind::Supply0).d;
    d.signals[sid(12)].store = StoreKind::Overridable;
    expect_msg(&d, N, "can be forced");
    // (3) 両端とも電源。
    let mut d = rail_base(ResKind::Supply0).d;
    d.nets.switches[0].b = rail(1, 0);
    expect_msg(&d, N, "both terminals are rails");
}

/// ゲートが書く枠の強度はゲートの強度と同じ (枠の形によらない)。MOS は規約で `(strong0, strong1)` (§28.7、§28.13)。
#[test]
fn gate_slot_strength() {
    use VerifyErrorKind::NetTable as N;
    let su = DriveStrength::uniform(Strength::Supply);
    let set = |gate: Option<usize>, sl: Option<usize>| {
        let mut d = net_base().d;
        if let Some(g) = gate {
            d.nets.gates[GateId::new(g)].strength = su;
        }
        if let Some(k) = sl {
            d.nets.slots[slot(k)].strength = su;
        }
        d
    };
    // ゲート 0 は bufif1 (枠 1)、ゲート 1 は nmos (枠 3)。
    assert_ok(&set(Some(0), Some(1)));
    let differs = "Strength slot strength differs from the gate";
    expect_msg(&set(Some(0), None), N, differs);
    expect_msg(&set(None, Some(1)), N, differs);
    expect_msg(&set(None, Some(3)), N, differs);
    let mos = "nmos strength must be (strong0, strong1)";
    expect_msg(&set(Some(1), Some(3)), N, mos);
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
// M2-T3a-fix の規則
// ---------------------------------------------------------------------------------------------

use VerifyErrorKind::{DriverPlace, NetTable as NetTab, Override as Ovr};

/// 連続代入 proc`p` の本体の命令を置き換える。
fn set_insts(d: &mut MirDesign, p: u32, insts: Vec<Inst>) {
    proc_block(d, p, 0).insts = insts;
}

/// ビット `[lo, lo + width)` の場所。
fn bits(slot: u32, lo: i64, width: u32) -> SigPlace {
    SigPlace {
        slot: s(slot),
        sel: Sel {
            elem: None,
            bits: BitSel::Const { lo, width },
        },
    }
}

/// 幅 `w` の値 `v` を `dst` に書く。
fn store_v(d: &mut MirDesign, dst: SigPlace, w: u32, v: u64) -> Inst {
    let k = d.consts.push_u64(VType::int(w, false, true), v);
    Inst::Store {
        dst,
        src: Operand::Const(k),
        driver: None,
    }
}

/// spec0 のインスタンスを 2 個にし (信号は共有。inst1 にプロセスの実体は無い)、局所番号 18 を足す: inst0 では
/// `a`、inst1 では `b` の実体。
fn two_insts(d: &mut MirDesign, a: SlotEntry, b: SlotEntry) {
    let old = d.inst_slots.clone();
    let n = old.len() as u32;
    assert_eq!(n, 18);
    d.inst_slots.push(a);
    d.inst_slots.extend(old);
    d.inst_slots.push(b);
    d.specs[MirSpecId::new(0)].n_slots = n + 1;
    d.insts[InstId::new(0)].slots = 0..n + 1;
    let mut i1 = d.insts[InstId::new(0)].clone();
    i1.slots = n + 1..2 * (n + 1);
    d.insts.push(i1);
}

/// [`two_insts`] の後で、proc4 が直接書く s17 (nm の要素 1) を要素 0 に向ける (proc3 が要素 1 に直接書けるように)。
fn move_s17_away(d: &mut MirDesign) {
    for i in [17, 19 + 17] {
        d.inst_slots[i].off.0 -= L4.storage_words();
    }
}

#[test]
fn direct_write_to_unit_bits() {
    // §4.1: 単位のビットを書くのは解決だけ。Store、DriveDelayed のどれも誤り。
    let msg = "overlap unit-managed bits";
    let mut fx = net_base();
    set_insts(&mut fx.d, 3, vec![store(7, c(3))]);
    expect_msg(&fx.d, DriverPlace, msg);
    // 規則 (5) の位置 (s17) を単位の要素 2 に向ける。
    let mut fx = net_base();
    fx.d.inst_slots[17].off.0 += L4.storage_words();
    expect_msg(&fx.d, DriverPlace, msg);
    // ビット範囲ごと: 要素 2 の [0, 2) だけが単位。
    let run = |lo: i64, width: u32| {
        let mut fx = net_base();
        unit_mut(&mut fx.d, 1).width = 2;
        fx.d.nets.taps[2].width = 2;
        fx.d.nets.sig_segs[1].width = 2;
        fx.d.inst_slots[17].off.0 += L4.storage_words();
        let dst = bits(17, lo, width);
        set_insts(&mut fx.d, 4, vec![]); // 同じ位置に全幅で書く別の代入
        let i = store_v(&mut fx.d, dst, width, 0);
        set_insts(&mut fx.d, 3, vec![i]);
        fx.d
    };
    assert_ok(&run(2, 2));
    // 範囲外 (書きは無視。§11.5.1) にはみ出しても、単位のビットに掛からなければよい。
    assert_ok(&run(3, 4));
    assert_ok(&run(-2, 2));
    expect_msg(&run(1, 2), DriverPlace, msg);
    expect_msg(&run(-1, 2), DriverPlace, msg);
    // 手続きからの書き込みも同じ (Store、NBA、Op の結果)。
    for k in 0..3 {
        let mut fx = net_base();
        let dst = SigPlace::whole(s(7));
        let i = match k {
            0 => store(7, c(3)),
            1 => Inst::ScheduleNba {
                dst,
                src: c(3),
                delay: None,
            },
            _ => Inst::Op {
                dst: Place::Sig(dst),
                op: MirOp::Copy,
                args: SmallArgs::One([c(3)]),
                ty: L4,
            },
        };
        proc_block(&mut fx.d, 0, 4).insts.push(i);
        expect_msg(&fx.d, DriverPlace, msg);
    }
}

#[test]
fn direct_write_checked_in_every_instance() {
    // 同じ駆動の位置が、片方のインスタンスだけで単位のビット (nm の要素 2) を直接指す。並びに依存しない。
    for swap in [false, true] {
        let mut fx = net_base();
        let ok = fx.d.inst_slots[17];
        let mut bad = ok;
        bad.off.0 += L4.storage_words();
        let (a, b) = if swap { (bad, ok) } else { (ok, bad) };
        two_insts(&mut fx.d, a, b);
        set_insts(&mut fx.d, 3, vec![store(18, c(3))]);
        expect_msg(&fx.d, DriverPlace, "overlap unit-managed bits");
        // 片方が直接 (要素 1)、片方が枠なら正しい (§4.3)。
        let mut fx = net_base();
        let sl = fx.d.inst_slots[8];
        let (a, b) = if swap { (sl, ok) } else { (ok, sl) };
        two_insts(&mut fx.d, a, b);
        move_s17_away(&mut fx.d);
        set_insts(&mut fx.d, 3, vec![store(18, c(3))]);
        assert_ok(&fx.d);
    }
}

#[test]
fn driver_slot_used_only_as_drive_destination() {
    // 局所番号 18 は一方のインスタンスで nm の要素 1、もう一方で枠。どちらが先でも同じ誤りになる。
    type Break = fn(&mut MirDesign);
    let cases: [(&str, VerifyErrorKind, Break); 8] = [
        ("written outside", DriverPlace, |d| {
            proc_block(d, 0, 4).insts.push(store(18, c(3)));
        }),
        ("written outside", DriverPlace, |d| {
            proc_block(d, 0, 4).insts.push(Inst::ScheduleNba {
                dst: SigPlace::whole(s(18)),
                src: c(3),
                delay: None,
            });
        }),
        ("written outside", DriverPlace, |d| {
            proc_block(d, 0, 4).insts.push(Inst::Op {
                dst: Place::Sig(SigPlace::whole(s(18))),
                op: MirOp::Copy,
                args: SmallArgs::One([c(3)]),
                ty: L4,
            });
        }),
        // 連続代入の中でも読めない (読む側は規則 (1) の局所番号)。
        ("used as an operand", DriverPlace, |d| {
            set_insts(d, 3, vec![store(18, sig(18))]);
        }),
        ("used as a sensitivity item", DriverPlace, |d| {
            d.sens[SensId::new(0)].items[0].slot = s(18);
        }),
        ("StrengthOf driver slot", DriverPlace, |d| {
            d.procs[ProcId::new(0)].body.sys_args[2] = SysArg::StrengthOf {
                place: SigPlace::whole(s(18)),
            };
        }),
        ("signal reference s18 is a driver slot", DriverPlace, |d| {
            let b = &mut d.procs[ProcId::new(0)].body;
            b.sys_args.push(SysArg::Sig(SigRef {
                inst: InstTarget::Same,
                slot: s(18),
            }));
            let n = b.sys_args.len() as u32;
            proc_block(d, 0, 4).insts.push(Inst::SysTask {
                id: SysTaskId::DumpVars,
                fmt: None,
                args: SysArgRange::new(n - 1, 1),
            });
        }),
        ("has an element select", DriverPlace, |d| {
            d.procs[ProcId::new(4)].body.args.push(c(1));
            let mut dst = SigPlace::whole(s(18));
            dst.sel.elem = Some(ArgRange::new(0, 1));
            let i = store_v(d, dst, 4, 0);
            set_insts(d, 4, vec![i]);
        }),
    ];
    for swap in [false, true] {
        for (msg, kind, f) in &cases {
            let mut fx = net_base();
            let (net, sl) = (fx.d.inst_slots[17], fx.d.inst_slots[8]);
            let (a, b) = if swap { (sl, net) } else { (net, sl) };
            two_insts(&mut fx.d, a, b);
            move_s17_away(&mut fx.d);
            set_insts(&mut fx.d, 3, vec![store(18, c(3))]);
            assert_ok(&fx.d);
            f(&mut fx.d);
            expect_msg(&fx.d, *kind, msg);
        }
    }
    // 上書きの対象 (もう一方は正しい対象の w)。
    for swap in [false, true] {
        let mut fx = net_base();
        let (net, sl) = (fx.d.inst_slots[7], fx.d.inst_slots[8]);
        let (a, b) = if swap { (sl, net) } else { (net, sl) };
        two_insts(&mut fx.d, a, b);
        assert_ok(&fx.d);
        fx.d.specs[MirSpecId::new(0)].overrides[site(0)].targets = vec![SigPlace::whole(s(18))];
        expect_msg(&fx.d, Ovr, "is not a valid Force target");
    }
    // 表の側: 枠の信号に静的な感度、ゲートの入力、スイッチの制御。
    let mut fx = net_base();
    let mut l: IndexVec<SignalId, Vec<ProcInstId>> = fx.d.signals.iter().map(|_| vec![]).collect();
    l[sid(8)].push(ProcInstId::new(0));
    fx.d.static_sens = StaticSensTable::from_lists(&l);
    expect_msg(&fx.d, NetTab, "static sensitivity");
    let mut fx = net_base();
    fx.d.nets.gate_pins[1].sig = sid(8);
    expect_msg(&fx.d, NetTab, "connected to a driver slot");
    let mut fx = net_base();
    fx.d.nets.switches[0].ctl.as_mut().unwrap().sig = sid(8);
    expect_msg(&fx.d, NetTab, "control is a driver slot");
}

#[test]
fn res4_taps_are_value4_with_the_unit_strength() {
    // §3.4: Res4 {s} の全ドライバは Value4 で (s, s)。
    let msg = "but Res4 needs Value4";
    let mut fx = net_base();
    let off = grow(&mut fx.d, 1);
    let sl = &mut fx.d.nets.slots[slot(2)];
    sl.format = SlotFormat::Strength;
    sl.strength_off = Some(off);
    expect_msg(&fx.d, NetTab, msg);
    for st in [
        DriveStrength::uniform(Strength::Weak),
        DriveStrength::new(Strength::Strong, Strength::HighZ),
    ] {
        let mut fx = net_base();
        fx.d.nets.slots[slot(2)].strength = st;
        expect_msg(&fx.d, NetTab, msg);
    }
    // 単位の s も合わせれば正しい。
    let mut fx = net_base();
    fx.d.nets.slots[slot(2)].strength = DriveStrength::uniform(Strength::Pull);
    unit_mut(&mut fx.d, 1).mode = ResMode::Res4 { s: Strength::Pull };
    assert_ok(&fx.d);
}

#[test]
fn slot_format_matches_the_writer() {
    // 本体の Store は 4 値しか書かないので、Strength の枠に書けない。
    let mut fx = net_base();
    set_insts(&mut fx.d, 3, vec![store(9, c(3))]);
    expect_msg(&fx.d, DriverPlace, "needs Value4");
    // n 入力ゲート・buf/not も Value4 (§4.1)。
    let mut fx = net_base();
    fx.d.nets.gates[GateId::new(0)].kind = GateKind::Nary(GateFn::And);
    expect_msg(&fx.d, NetTab, "and output needs a Value4 slot");
    fx.d.nets.slots[slot(1)].format = SlotFormat::Value4;
    fx.d.nets.slots[slot(1)].strength_off = None;
    assert_ok(&fx.d);
}

#[test]
fn slots_are_tapped_and_written_bits_covered() {
    // どの単位のタップにもならない枠。
    let mut fx = net_base();
    unit_mut(&mut fx.d, 0).taps = 1..2;
    expect_msg(&fx.d, NetTab, "slot0: tapped by no unit");
    // w の [0, 2) だけを単位にする。上書きの対象も [0, 2) に合わせる。
    let narrow = || {
        let mut fx = net_base();
        unit_mut(&mut fx.d, 0).width = 2;
        fx.d.nets.taps[0].width = 2;
        fx.d.nets.taps[1].width = 2;
        fx.d.nets.sig_segs[0].width = 2;
        let k = fx.d.consts.push_u64(VType::int(2, false, true), 1);
        fx.d.specs[MirSpecId::new(0)].overrides[site(0)].targets = vec![bits(7, 0, 2)];
        let src = Operand::Const(k);
        proc_block(&mut fx.d, 0, 4).insts[2] = Inst::Force { site: site(0), src };
        proc_block(&mut fx.d, 5, 1).insts[0] = Inst::OverrideWrite { site: site(0), src };
        let i = store_v(&mut fx.d, bits(8, 0, 2), 2, 1);
        set_insts(&mut fx.d, 3, vec![i]);
        fx.d
    };
    assert_ok(&narrow());
    // プロセスがタップの外のビットも書く。
    let mut d = narrow();
    set_insts(&mut d, 3, vec![store(8, c(3))]);
    expect_msg(&d, DriverPlace, "not all tapped");
    // ゲートの出力がタップの外。
    let mut d = narrow();
    d.nets.gate_pins[0].bit = 2;
    expect_msg(&d, NetTab, "bit 2 is not a tapped bit of slot1");
}

#[test]
fn one_writer_per_slot_bit() {
    let msg = "one writer per bit";
    // 2 つの連続代入が同じ枠に書く (Store と DriveDelayed)。
    let mut fx = net_base();
    set_insts(&mut fx.d, 4, vec![store(8, c(3))]);
    expect_msg(&fx.d, NetTab, msg);
    let mut fx = net_base();
    set_insts(
        &mut fx.d,
        4,
        vec![Inst::DriveDelayed {
            dst: SigPlace::whole(s(8)),
            src: c(3),
            delay: [Some(c(5)), None, None],
        }],
    );
    expect_msg(&fx.d, NetTab, msg);
    // 同じ本体が 2 個のインスタンスで動き、同じ枠に書く。
    let mut fx = net_base();
    let e = fx.d.inst_slots[8];
    two_insts(&mut fx.d, e, e);
    assert_ok(&fx.d);
    fx.d.proc_insts.push(ProcInst {
        proc: ProcId::new(3),
        inst: InstId::new(1),
    });
    expect_msg(&fx.d, NetTab, msg);
    // 書くビットが重ならなければよい。重なれば誤り。
    for (lo, ok) in [(2, true), (1, false)] {
        let mut fx = net_base();
        let a = store_v(&mut fx.d, bits(8, 0, 2), 2, 1);
        let b = store_v(&mut fx.d, bits(8, lo, 2), 2, 1);
        set_insts(&mut fx.d, 3, vec![a]);
        proc_block(&mut fx.d, 4, 0).insts.push(b);
        if ok {
            assert_ok(&fx.d);
        } else {
            expect_msg(&fx.d, NetTab, msg);
        }
    }
    // 同じ駆動の位置の複数の Store (分岐ごと等) は書き手 1 つ。
    let mut fx = net_base();
    let a = store_v(&mut fx.d, bits(8, 1, 2), 2, 1);
    set_insts(&mut fx.d, 3, vec![store(8, c(3)), a, store(8, c(3))]);
    assert_ok(&fx.d);
    // ゲートの出力どうし (buf の 2 出力が同じ枠のビット)、ゲートとプロセス。
    let two_out = |bit1: u32| {
        let mut fx = net_base();
        let n = &mut fx.d.nets;
        n.gates[GateId::new(0)].kind = GateKind::Buf { inv: false };
        n.slots[slot(1)].format = SlotFormat::Value4;
        n.slots[slot(1)].strength_off = None;
        n.gate_pins[1] = GatePin {
            bit: bit1,
            ..n.gate_pins[0]
        };
        n.gate_sens = sens(17, &[(7, 1, 1), (10, 0, 0), (10, 0, 1)]);
        fx.d
    };
    assert_ok(&two_out(3));
    expect_msg(&two_out(0), NetTab, msg);
    let mut d = two_out(3);
    set_insts(&mut d, 3, vec![store(9, c(3))]);
    expect_msg(&d, NetTab, msg);
}

#[test]
fn constant_slot_has_no_writer() {
    // §4.6: 定数のドライバの枠に書くものは無い。
    let mut fx = net_base();
    fx.d.nets.slots[slot(0)].constant = Some(ConstRef::new(3));
    expect_msg(&fx.d, DriverPlace, "constant slot0");
    let mut fx = net_base();
    fx.d.nets.slots[slot(1)].constant = Some(ConstRef::new(3));
    expect_msg(&fx.d, NetTab, "constant slot1");
    // 書き手の無い枠なら定数にできる。
    let mut fx = net_base();
    fx.d.nets.slots[slot(2)].constant = Some(ConstRef::new(3));
    assert_ok(&fx.d);
}

#[test]
fn force_target_net_bits_are_unit_managed() {
    let msg = "not all unit-managed";
    // 単位の無い要素 (nm の 1) への force (§4.2 の 6)。
    let force_elem = |elem: u32| {
        let mut fx = net_base();
        fx.d.signals[sid(12)].store = StoreKind::Overridable;
        let o = &mut fx.d.specs[MirSpecId::new(0)].overrides[site(0)];
        let mut t = SigPlace::whole(s(12));
        t.sel.elem = Some(ArgRange::new(0, 1));
        o.targets = vec![t];
        o.args = vec![c(elem)];
        fx.d
    };
    assert_ok(&force_elem(4)); // 要素 2
    expect_msg(&force_elem(1), Ovr, msg); // 要素 1
    // 一部のビットだけが単位。
    let mut fx = net_base();
    unit_mut(&mut fx.d, 0).width = 3;
    fx.d.nets.sig_segs[0].width = 3;
    expect_msg(&fx.d, Ovr, msg);
    // 片方のインスタンスだけで単位が無い (並びに依存しない)。
    for swap in [false, true] {
        let mut fx = net_base();
        let off = grow(&mut fx.d, 2);
        let mut w2 = fx.d.signals[sid(7)].clone();
        w2.storage.off = off;
        w2.net = None;
        let good = fx.d.inst_slots[7];
        let bad = SlotEntry {
            sig: fx.d.signals.push(w2),
            off,
        };
        for t in [&mut fx.d.nets.gate_sens, &mut fx.d.nets.gate_strength_sens] {
            t.starts.push(t.items.len() as u32);
        }
        let n = fx.d.nets.comp_sens.items.len() as u32;
        fx.d.nets.comp_sens.starts.push(n);
        let n = fx.d.static_sens.procs.len() as u32;
        fx.d.static_sens.starts.push(n);
        let (a, b) = if swap { (bad, good) } else { (good, bad) };
        two_insts(&mut fx.d, a, b);
        assert_ok(&fx.d);
        fx.d.specs[MirSpecId::new(0)].overrides[site(0)].targets = vec![SigPlace::whole(s(18))];
        expect_msg(&fx.d, Ovr, msg);
    }
}

/// V-90: runtime は `force` を単位の全メンバに広げるので、別名の信号も Overridable でなければならない。
#[test]
fn force_target_aliases_are_overridable() {
    // unit0 (w = s7 の 4 ビット) に、s7 と同じ形の信号を 2 つ目のメンバとして足す。
    let mut fx = net_base();
    let off = grow(&mut fx.d, 2);
    let mut w2 = fx.d.signals[sid(7)].clone();
    w2.storage.off = off;
    let segs = fx.d.nets.sig_segs.len() as u32;
    let seg = fx.d.nets.sig_segs[0];
    fx.d.nets.sig_segs.push(seg);
    w2.net.as_mut().unwrap().segs = segs..segs + 1;
    let alias = fx.d.signals.push(w2);
    for t in [&mut fx.d.nets.gate_sens, &mut fx.d.nets.gate_strength_sens] {
        t.starts.push(t.items.len() as u32);
    }
    let n = fx.d.nets.comp_sens.items.len() as u32;
    fx.d.nets.comp_sens.starts.push(n);
    let n = fx.d.static_sens.procs.len() as u32;
    fx.d.static_sens.starts.push(n);
    let m = &mut fx.d.nets.members;
    m.insert(
        1,
        UnitMember {
            sig: alias,
            elem: None,
            bit_lo: 0,
        },
    );
    for (i, u) in fx.d.nets.units.iter_mut().enumerate() {
        u.members.start += u32::from(i > 0);
        u.members.end += 1;
    }
    assert_ok(&fx.d);
    fx.d.signals[alias].store = StoreKind::Unit;
    expect_msg(&fx.d, Ovr, "is not Overridable");
    // `force` の対象でなければ混ざっていてよい。
    fx.d.specs[MirSpecId::new(0)].overrides[site(0)].kind = OverrideKind::Assign;
    let errs = verify(&fx.d).unwrap_err();
    assert!(!format!("{errs:?}").contains("shares unit"));
}

#[test]
fn force_target_variable_rules() {
    // §5.1: 手続きだけが書く変数は単位なしで force できる。
    let force_en = || {
        let mut fx = net_base();
        fx.d.signals[sid(10)].store = StoreKind::Overridable;
        fx.d.specs[MirSpecId::new(0)].overrides[site(0)].targets = vec![SigPlace::whole(s(10))];
        proc_block(&mut fx.d, 0, 4).insts[2] = Inst::Force {
            site: site(0),
            src: c(1),
        };
        proc_block(&mut fx.d, 5, 1).insts[0] = Inst::OverrideWrite {
            site: site(0),
            src: c(1),
        };
        proc_block(&mut fx.d, 0, 4).insts.push(store(10, c(1)));
        fx.d
    };
    assert_ok(&force_en());
    // 連続代入・ゲートが直接書く変数は誤り (release で戻す値が枠に残らない)。
    let mut d = force_en();
    set_insts(&mut d, 3, vec![store(10, c(1))]);
    expect_msg(&d, DriverPlace, "force/release target");
    let mut d = force_en();
    let n = &mut d.nets;
    n.gates[GateId::new(0)].kind = GateKind::Nary(GateFn::And);
    n.gate_pins[0].sig = sid(10);
    n.gate_pins[0].out = Some(GateOut::Direct);
    expect_msg(&d, NetTab, "force/release target");
    // 連続のドライバを持つ変数は、ネットと同じく単位と枠で管理する (m-21)。
    let mut fx = net_base();
    fx.d.signals[sid(7)].kind = SignalKind::Var;
    assert_ok(&fx.d);
}

#[test]
fn strength_planes_do_not_overlap() {
    let msg = "strength plane overlap";
    let p0 = |d: &MirDesign| d.nets.units[unit(0)].strength_off;
    // 単位どうし、単位と枠、面と信号の格納 (配列の途中も)。
    let mut fx = net_base();
    let o = p0(&fx.d);
    unit_mut(&mut fx.d, 2).strength_off = o;
    expect_msg(&fx.d, NetTab, msg);
    let mut fx = net_base();
    fx.d.nets.slots[slot(1)].strength_off = p0(&fx.d);
    expect_msg(&fx.d, NetTab, msg);
    for (k, plus) in [(0, 0), (12, 5), (16, 1)] {
        let mut fx = net_base();
        let o = WordOffset(fx.d.signals[sid(k)].storage.off.0 + plus);
        unit_mut(&mut fx.d, 2).strength_off = Some(o);
        expect_msg(&fx.d, NetTab, msg);
    }
}

#[test]
fn drive_strength_is_not_a_charge_strength() {
    // §28.11: small/medium/large は trireg の電荷だけ。
    let me = DriveStrength::uniform(Strength::Medium);
    let msg = "is not a drive strength";
    let mut fx = net_base();
    fx.d.nets.slots[slot(0)].strength = me;
    expect_msg(&fx.d, NetTab, msg);
    let mut fx = net_base();
    fx.d.nets.gates[GateId::new(0)].strength =
        DriveStrength::new(Strength::Strong, Strength::Small);
    expect_msg(&fx.d, NetTab, msg);
    let mut fx = net_base();
    let u = unit_mut(&mut fx.d, 1);
    u.taps = 3..3;
    u.mode = ResMode::Res4 { s: Strength::Large };
    expect_msg(&fx.d, NetTab, "Res4 with strength Large");
}

#[test]
fn sens_starts_begin_at_zero() {
    let mut fx = net_base();
    let t = &mut fx.d.nets.gate_sens;
    // 先頭に使われない組を 1 個足し、範囲を全部ずらす (どの信号の列も正しいまま)。
    t.items.insert(0, GateId::new(0));
    t.at.insert(0, 0);
    t.starts.iter_mut().for_each(|x| *x += 1);
    expect_msg(&fx.d, NetTab, "malformed starts");
}

/// M2-T11c: 感度の表は (信号, ビット) ごとに端子・制御と一致する。欠け (起きない読み手 = 黙って誤った結果)、余分、
/// ビット違い、並び順のどれも誤り。3 つの表の全部の組について確かめる。
#[test]
fn bit_sensitivity_matches_the_pins() {
    let differs = "differs from the pins/switches";
    let good = net_base().d;
    let gates = good.nets.gate_sens.items.len();
    assert_eq!(gates, 4);
    // 組 1 つの欠け。
    let drop_one = |t: &mut Vec<u32>, i: usize| {
        t.iter_mut()
            .filter(|x| **x as usize > i)
            .for_each(|x| *x -= 1);
    };
    for i in 0..gates {
        let mut d = good.clone();
        let t = &mut d.nets.gate_sens;
        t.items.remove(i);
        t.at.remove(i);
        drop_one(&mut t.starts, i);
        expect_msg(
            &d,
            NetTab,
            &format!("gate_sens: list of signal{}", [7, 10, 10, 11][i]),
        );
    }
    for i in 0..gates {
        // ビット違い (隣のビットの変化で起きる)。
        let mut d = good.clone();
        d.nets.gate_sens.at[i] ^= 1;
        expect_msg(&d, NetTab, differs);
    }
    let mut d = good.clone();
    d.nets.gate_strength_sens.at[0] = 0;
    expect_msg(&d, NetTab, "gate_strength_sens: list of signal7 differs");
    let mut d = good.clone();
    d.nets.comp_sens.at[0] = 1;
    expect_msg(&d, NetTab, "comp_sens: list of signal10 differs");
    let mut d = good.clone();
    d.nets.comp_sens = BitSensTable::default();
    expect_msg(&d, NetTab, "comp_sens: list of signal10 differs");
    // 余分な組。
    let mut d = good.clone();
    let extra = [(7, 1, 1), (7, 2, 1), (10, 0, 0), (10, 0, 1), (11, 0, 0)];
    d.nets.gate_sens = sens(17, &extra);
    expect_msg(&d, NetTab, differs);
    // 並び順。
    let mut d = good.clone();
    d.nets.gate_sens.items.swap(1, 2);
    expect_msg(&d, NetTab, "list of signal10 not sorted");
    // `at` と `items` の長さ。
    let mut d = good.clone();
    d.nets.gate_sens.at.pop();
    expect_msg(&d, NetTab, "bit positions do not match");
    // 範囲外のゲート。
    let mut d = good;
    d.nets.gate_sens.items[0] = GateId::new(9);
    expect_msg(
        &d,
        VerifyErrorKind::OutOfRange,
        "gate_sens: item out of range",
    );
}

/// 配列のネットの要素の位置は `要素 << 32 | ビット`。
#[test]
fn bit_sensitivity_of_array_elements() {
    let mut fx = net_base();
    let n = &mut fx.d.nets;
    // gate0 のデータ入力を `nm[#2][3]` にする (s12、要素の幅 4)。
    n.gate_pins[1].sig = sid(12);
    n.gate_pins[1].elem = Some(2);
    n.gate_pins[1].bit = 3;
    n.gate_sens = sens(
        17,
        &[
            (7, 1, 1),
            (10, 0, 0),
            (10, 0, 1),
            (12, net::sens_pos(Some(2), 3), 0),
        ],
    );
    assert_ok(&fx.d);
    let s = print_design(&fx.d, Some(&fx.names));
    assert!(s.contains("gate_sens sig12[#2][3] [gate0]"), "{s}");
    fx.d.nets.gate_sens.at[3] = 3;
    expect_msg(&fx.d, NetTab, "list of signal12 differs");
}

#[test]
fn override_body_waits_on_the_site_sensitivity() {
    let msg = "does not wait on";
    let wait = |d: &mut MirDesign, sens: usize| {
        proc_block(d, 5, 0).term = Terminator::WaitEvent {
            sens: SensId::new(sens),
            resume: bb(1),
        };
    };
    let mut fx = net_base();
    wait(&mut fx.d, 0);
    expect_msg(&fx.d, Ovr, msg);
    // 待たない本体。
    let mut fx = net_base();
    proc_block(&mut fx.d, 5, 0).term = Terminator::Jump(bb(1));
    expect_msg(&fx.d, Ovr, msg);
    // 番号が違っても中身が同じならよい。
    let mut fx = net_base();
    let l = fx.d.sens[SensId::new(1)].clone();
    let n = fx.d.sens.push(l);
    wait(&mut fx.d, n.index());
    assert_ok(&fx.d);
}

/// 要素 `n` 個のネットの配列の全要素を単位で管理し、要素ごとに枠 1 個と buf のドライバを付けた設計。さらに
/// 1 個の信号の `n` ビットを、`n` 個のメンバを持つ幅 1 の単位 1 個にする (静的な別名が 1 点に集まる形)。
fn big_design(n: u32) -> MirDesign {
    let mut d = net_base().d;
    let span = d.signals[sid(0)].span;
    let arr = ArrayLayout::new(vec![(0, i64::from(n) - 1)], L4.storage_words()).unwrap();
    let wide = VType::int(n, false, true);
    let base = grow(&mut d, arr.total_words().unwrap());
    let mut big = d.signals[sid(12)].clone();
    big.storage = Storage {
        off: base,
        array: Some(arr),
    };
    let s0 = d.nets.sig_segs.len() as u32;
    big.net = Some(NetSigInfo {
        kind: NetKind::Wire,
        segs: s0..s0 + n,
    });
    let mut star = big.clone();
    star.ty = wide;
    star.storage = Storage {
        off: grow(&mut d, wide.storage_words()),
        array: None,
    };
    star.net.as_mut().unwrap().segs = s0 + n..s0 + 2 * n;
    let big = d.signals.push(big);
    let star = d.signals.push(star);
    let slots = grow(&mut d, n * L4.storage_words());
    let mk = |members, taps, width| NetUnit {
        kind: ResKind::Wire,
        mode: ResMode::Res4 {
            s: Strength::Strong,
        },
        width,
        members,
        taps,
        strength_off: None,
        delay: None,
        decay: None,
        comp: None,
        span,
    };
    let mut gs: Vec<GateId> = vec![];
    for e in 0..n {
        let nt = &mut d.nets;
        let k = nt.slots.next_index();
        let mut si = d.signals[sid(8)].clone();
        si.storage.off.0 = slots.0 + e * L4.storage_words();
        si.store = StoreKind::DriverSlot(k);
        nt.slots.push(DriverSlot {
            sig: d.signals.push(si),
            target: big,
            elem: Some(u64::from(e)),
            bit_lo: 0,
            format: SlotFormat::Value4,
            strength: DriveStrength::STRONG,
            strength_off: None,
            driver: None,
            constant: None,
        });
        let (m, t, p) = (
            nt.members.len() as u32,
            nt.taps.len() as u32,
            nt.gate_pins.len() as u32,
        );
        nt.members.push(UnitMember {
            sig: big,
            elem: Some(u64::from(e)),
            bit_lo: 0,
        });
        nt.taps.push(UnitTap {
            slot: k,
            slot_bit_lo: 0,
            unit_bit_lo: 0,
            width: 4,
        });
        let u = nt.units.push(mk(m..m + 1, t..t + 1, 4));
        nt.sig_segs.push(SigSeg {
            unit: u,
            elem: Some(u64::from(e)),
            sig_bit_lo: 0,
            unit_bit_lo: 0,
            width: 4,
        });
        let pin = |sig, elem, out| GatePin {
            sig,
            elem,
            bit: 0,
            out,
            reads_strength: false,
        };
        nt.gate_pins
            .push(pin(big, Some(u64::from(e)), Some(GateOut::Slot(k))));
        nt.gate_pins.push(pin(sid(10), None, None));
        gs.push(nt.gates.push(GateInfo {
            kind: GateKind::Buf { inv: false },
            pins: p..p + 2,
            strength: DriveStrength::STRONG,
            delay: None,
            inst: InstId::new(0),
            span,
        }));
    }
    let nt = &mut d.nets;
    let (m, t) = (nt.members.len() as u32, nt.taps.len() as u32);
    let u = nt.units.push(mk(m..m + n, t..t, 1));
    for b in 0..n {
        nt.members.push(UnitMember {
            sig: star,
            elem: None,
            bit_lo: b,
        });
        nt.sig_segs.push(SigSeg {
            unit: u,
            elem: None,
            sig_bit_lo: b,
            unit_bit_lo: 0,
            width: 1,
        });
    }
    // 感度の表を信号の数に合わせて作り直す。
    let ns = d.signals.len();
    let mut l = vec![(7, 1, 1), (10, 0, 0), (10, 0, 1)];
    l.push((11, 0, 0));
    l.extend(gs.iter().map(|g| (10, 0, g.index())));
    nt.gate_sens = sens(ns, &l);
    nt.gate_strength_sens = sens(ns, &[(7, 1, 1)]);
    nt.comp_sens = sens(ns, &[(10, 0, 0)]);
    let l: IndexVec<SignalId, Vec<ProcInstId>> = (0..ns)
        .map(|i| d.static_sens.get(sid(i)).to_vec())
        .collect();
    d.static_sens = StaticSensTable::from_lists(&l);
    d
}

#[test]
fn verify_time_is_not_quadratic() {
    // 要素数の 2 乗の時間 (4 万要素で 16 億回の比較) にならない。上限は遅いマシンでも通る大きさにしてある。
    for n in [10_000, 40_000] {
        let d = big_design(n);
        let t = std::time::Instant::now();
        assert_ok(&d);
        let dt = t.elapsed();
        println!("verify n={n}: {dt:?}");
        assert!(dt.as_secs() < 5, "n={n}: {dt:?}");
    }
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
        "gate_sens sig10[0] [gate0, gate1]",
        "gate_strength_sens sig7[1] [gate1]",
        "comp_sens sig10[0] [comp0]",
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

// ---------------------------------------------------------------------------------------------
// M2-T14a-slot: 駆動するビットの幅の枠と DrivePart
// ---------------------------------------------------------------------------------------------

const L2: VType = VType::int(2, false, true);

/// 2 ビットの値を `slot` (駆動の位置 `p`) に書く命令。
fn part(d: &mut MirDesign, slot: u32, p: usize, width: u32) -> Inst {
    let k = d.consts.push_u64(VType::int(width, false, true), 1);
    Inst::DrivePart {
        slot: s(slot),
        pos: DrivePosId::new(p),
        width,
        src: Operand::Const(k),
        delay: None,
    }
}

/// `net_base` の枠 0 を w[2:1] だけの 2 ビットにし、proc3 が `DrivePart` で書く。
fn part_base() -> Fx {
    let mut fx = net_base();
    let d = &mut fx.d;
    d.signals[sid(8)].ty = L2;
    d.nets.slots[slot(0)].bit_lo = 1;
    d.nets.taps[0].unit_bit_lo = 1;
    d.nets.taps[0].width = 2;
    let i = part(d, 8, 0, 2);
    set_insts(d, 3, vec![i]);
    d.nets.drives.push_inst([0]);
    fx
}

/// §10.3、M2 plan §4.3: 枠は駆動するビットだけ。位置は表から引き、枠の全体を書く。
#[test]
fn narrow_slot_and_drive_part() {
    assert_ok(&part_base().d);
    let fx = part_base();
    let out = print_design(&fx.d, Some(&fx.names));
    for line in [
        "drivepart s8[p0 +: 2] <- ",
        "slot0 sig8 -> sig7[1 +: 2] value4",
        "drives=[0]",
    ] {
        assert!(out.contains(line), "missing {line:?} in\n{out}");
    }
    let bad = |f: &dyn Fn(&mut MirDesign), k: VerifyErrorKind, msg: &str| {
        let mut fx = part_base();
        f(&mut fx.d);
        expect_msg(&fx.d, k, msg);
    };
    // 枠の外、枠の一部。
    bad(
        &|d| d.nets.drives.bit_lo[0] = 1,
        DriverPlace,
        "outside signal8",
    );
    bad(
        &|d| {
            let i = part(d, 8, 0, 1);
            set_insts(d, 3, vec![i]);
        },
        DriverPlace,
        "not the whole driver slot",
    );
    // 表に無い位置、インスタンスの数の違う表。
    bad(
        &|d| {
            let i = part(d, 8, 1, 2);
            set_insts(d, 3, vec![i]);
        },
        VerifyErrorKind::OutOfRange,
        "no bit position p1",
    );
    bad(&|d| d.nets.drives.push_inst([0]), NetTab, "drives");
    // 枠が対象の外にはみ出す、タップが枠・単位の外、対象のビットとずれる。
    bad(&|d| d.nets.slots[slot(0)].bit_lo = 3, NetTab, "slot0");
    bad(&|d| d.nets.taps[0].width = 3, NetTab, "tap 0");
    bad(&|d| d.nets.taps[0].unit_bit_lo = 3, NetTab, "tap 0");
    bad(&|d| d.nets.taps[0].unit_bit_lo = 0, NetTab, "tap 0");
    bad(&|d| d.nets.taps[0].width = 0, NetTab, "tap 0");
    // 手続きの本体、幅 0、値の幅の違い。
    bad(
        &|d| {
            let i = part(d, 8, 0, 2);
            proc_block(d, 0, 4).insts.push(i);
        },
        DriverPlace,
        "DrivePart outside a continuous assignment",
    );
    bad(
        &|d| {
            let mut i = part(d, 8, 0, 2);
            if let Inst::DrivePart { src, .. } = &mut i {
                *src = c(3);
            }
            set_insts(d, 3, vec![i]);
        },
        VerifyErrorKind::TypeMismatch,
        "DrivePart",
    );
    // 遅延は [r, t] の形にできない (§10.3.3)。
    bad(
        &|d| {
            let mut i = part(d, 8, 0, 2);
            if let Inst::DrivePart { delay, .. } = &mut i {
                *delay = Some([Some(c(5)), None, Some(c(5))]);
            }
            set_insts(d, 3, vec![i]);
        },
        DriverPlace,
        "delay must be",
    );
    // 狭い枠に対象の座標の定数選択では書けない。同じ局所番号の、ほかの命令からの使用も誤り。
    bad(
        &|d| {
            let i = store_v(d, bits(8, 1, 1), 1, 1);
            set_insts(d, 3, vec![i]);
        },
        DriverPlace,
        "s8",
    );
    bad(
        &|d| {
            let i = store_v(d, SigPlace::whole(s(8)), 2, 1);
            set_insts(d, 4, vec![i]);
        },
        DriverPlace,
        "s8",
    );
    // 書き手は 1 ビットに 1 つ。
    bad(
        &|d| {
            let i = part(d, 8, 0, 2);
            set_insts(d, 4, vec![i]);
        },
        NetTab,
        "one writer per bit",
    );
}

/// 直接の `DrivePart`: 対象の中にあり、単位の管理するビットに掛からないこと。インスタンスごとに調べる。
#[test]
fn direct_drive_part() {
    // s17 = nm の要素。要素 2 の [0, 2) だけが単位。
    let run = |elem2: bool, lo: u32| {
        let mut fx = net_base();
        let d = &mut fx.d;
        unit_mut(d, 1).width = 2;
        d.nets.sig_segs[1].width = 2;
        d.nets.taps[2].width = 2;
        d.signals[sid(13)].ty = L2;
        if elem2 {
            d.inst_slots[17].off.0 += L4.storage_words();
        }
        let i = part(d, 17, 0, 2);
        set_insts(d, 4, vec![i]);
        d.nets.drives.push_inst([lo]);
        fx.d
    };
    for lo in 0..=2 {
        assert_ok(&run(false, lo));
    }
    assert_ok(&run(true, 2));
    expect_msg(&run(true, 1), DriverPlace, "overlap unit-managed bits");
    expect_msg(&run(false, 3), DriverPlace, "outside signal12");
    // 同じ本体の 2 つのインスタンスが、枠 (2 ビット) と直接 (4 ビットの中の別の位置) に書く。
    let two = |lo1: u32| {
        let mut fx = part_base();
        let d = &mut fx.d;
        let (a, b) = (d.inst_slots[8], d.inst_slots[17]);
        two_insts(d, a, b);
        let i = part(d, 18, 0, 2);
        set_insts(d, 3, vec![i]);
        move_s17_away(d);
        d.nets.drives.push_inst([lo1]);
        d.proc_insts.push(ProcInst {
            proc: ProcId::new(3),
            inst: InstId::new(1),
        });
        fx.d
    };
    assert_ok(&two(2));
    expect_msg(&two(3), DriverPlace, "in inst1");
}

/// 連続の駆動が直接書くビットの書き手は 1 つで、`DrivePart` の位置 1 つを使う命令は 1 個だけ (M2-T14a-slot の
/// レビュー)。直接書く位置のずれは、ほかの書き手のビットに掛かれば見つかる。
#[test]
fn direct_writers_are_disjoint() {
    // proc3 と proc4 が nm の要素 1 (4 ビット) に 2 ビットずつ直接書く。
    let run = |lo3: u32, lo4: u32, p4: usize| {
        let mut fx = net_base();
        let d = &mut fx.d;
        for (p, pos) in [(3, 0), (4, p4)] {
            let i = part(d, 17, pos, 2);
            set_insts(d, p, vec![i]);
        }
        d.nets.drives.push_inst([lo3, lo4]);
        fx.d
    };
    assert_ok(&run(0, 2, 1));
    assert_ok(&run(2, 0, 1));
    expect_msg(&run(0, 1, 1), NetTab, "signal12[1] bit 1: written by both");
    expect_msg(&run(2, 2, 1), NetTab, "signal12[1] bit 2: written by both");
    expect_msg(&run(0, 0, 0), DriverPlace, "bit position p0 is used twice");
    // `Store` どうし。同じ駆動の位置が 2 回書くのは書き手 1 つ (分岐ごとの `Store`)。
    let store2 = |b: SigPlace| {
        let mut fx = net_base();
        let i = store_v(&mut fx.d, bits(17, 0, 2), 2, 0);
        set_insts(&mut fx.d, 3, vec![i]);
        let i = store_v(&mut fx.d, b, 2, 0);
        set_insts(&mut fx.d, 4, vec![i.clone(), i]);
        fx.d
    };
    assert_ok(&store2(bits(17, 2, 2)));
    expect_msg(&store2(bits(17, 1, 2)), NetTab, "one writer per bit");
}

/// 連続の駆動の位置の要素は `SlotEntry.off` だけで決める (規則 (5))。要素の選択を持つ書き込みは誤り。
#[test]
fn continuous_store_has_no_element_select() {
    let mut fx = net_base();
    let mut dst = SigPlace::whole(s(12));
    dst.sel.elem = Some(ArgRange::new(0, 1));
    let p4 = &mut fx.d.procs[ProcId::new(4)].body;
    p4.args.push(c(4));
    set_insts(
        &mut fx.d,
        4,
        vec![Inst::Store {
            dst,
            src: c(3),
            driver: None,
        }],
    );
    expect_msg(&fx.d, DriverPlace, "element select");
}

/// ゲートの出力の 1 ビットの枠 (T14b): 端子は対象のビット、枠は 1 ビット。
#[test]
fn gate_output_in_a_one_bit_slot() {
    let run = |lo: u32, pin: u32| {
        let mut fx = net_base();
        let d = &mut fx.d;
        d.signals[sid(9)].ty = L1;
        d.nets.slots[slot(1)].bit_lo = lo;
        let t = &mut d.nets.taps[1];
        (t.unit_bit_lo, t.width) = (lo, 1);
        d.nets.gate_pins[0].bit = pin;
        fx.d
    };
    assert_ok(&run(0, 0));
    assert_ok(&run(3, 3));
    expect(&run(3, 0), NetTab);
    expect(&run(0, 3), NetTab);
}
