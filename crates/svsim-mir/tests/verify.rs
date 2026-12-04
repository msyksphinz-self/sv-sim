//! MIR の検証器の否定テスト (plan.md §5.7、N-13、test-plan M1-TC68 の 2)。
//!
//! 基準の設計 (`mir_builder::base`) は検証を通る。規則ごとに 1 か所だけ壊し、期待する種類の誤りが出ることを確かめる。

#[path = "mir_builder.rs"]
mod mir_builder;

use mir_builder::*;
use svsim_common::Idx;
use svsim_mir::*;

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

#[test]
fn base_design_passes() {
    let fx = base();
    if let Err(es) = verify(&fx.d) {
        panic!(
            "{}",
            es.iter()
                .map(|e| e.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

// ---- 型と幅 ----

#[test]
fn store_width_mismatch() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 0).insts[1] = store(1, c(1)); // 1 ビット → 8 ビット
    expect(&fx.d, VerifyErrorKind::TypeMismatch);
}

#[test]
fn op_operand_width_mismatch() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 0).insts[0] = Inst::Op {
        dst: Place::Temp(t(0)),
        op: MirOp::Add,
        args: SmallArgs::Two([sig(0), c(1)]),
        ty: L8,
    };
    expect(&fx.d, VerifyErrorKind::TypeMismatch);
}

#[test]
fn op_result_type_differs_from_dst() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 0).insts[0] = Inst::Op {
        dst: Place::Temp(t(0)),
        op: MirOp::Eq,
        args: SmallArgs::Two([sig(0), c(0)]),
        ty: L1,
    };
    expect(&fx.d, VerifyErrorKind::TypeMismatch);
}

#[test]
fn four_state_into_two_state_result() {
    let mut fx = base();
    let b = &mut fx.d.procs[ProcId::new(0)].body;
    b.temps[t(0)].ty = VType::int(8, false, false);
    b.blocks[bb(0)].insts[0] = Inst::Op {
        dst: Place::Temp(t(0)),
        op: MirOp::Add,
        args: SmallArgs::Two([sig(0), c(0)]),
        ty: VType::int(8, false, false),
    };
    expect(&fx.d, VerifyErrorKind::TypeMismatch);
}

#[test]
fn branch_condition_must_be_one_bit() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).term = Terminator::Branch {
        cond: sig(0),
        then_: bb(0),
        else_: bb(0),
        unknown: None,
    };
    expect(&fx.d, VerifyErrorKind::TypeMismatch);
}

#[test]
fn trigger_of_non_event() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4)
        .insts
        .push(Inst::Trigger { ev: s(0) });
    expect(&fx.d, VerifyErrorKind::TypeMismatch);
    // event なら通る。
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4)
        .insts
        .push(Inst::Trigger { ev: s(2) });
    assert_eq!(kinds(&fx.d), vec![]);
}

#[test]
fn element_select_rules() {
    // 配列でない信号の要素選択。
    let mut fx = base();
    fx.d.procs[ProcId::new(0)].body.args.push(c(0));
    proc_block(&mut fx.d, 0, 4).insts.push(Inst::Store {
        dst: SigPlace {
            slot: s(0),
            sel: Sel {
                elem: Some(ArgRange::new(2, 1)),
                bits: BitSel::All,
            },
        },
        src: c(0),
        driver: None,
    });
    expect(&fx.d, VerifyErrorKind::TypeMismatch);
    // 配列全体を値として使う。
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).insts.push(store(1, sig(4)));
    expect(&fx.d, VerifyErrorKind::TypeMismatch);
    // 要素の選択とビット選択は通る: m[c0][3 +: 1] = clk
    let mut fx = base();
    fx.d.procs[ProcId::new(0)].body.args.push(c(0));
    proc_block(&mut fx.d, 0, 4).insts.push(Inst::Store {
        dst: SigPlace {
            slot: s(4),
            sel: Sel {
                elem: Some(ArgRange::new(2, 1)),
                bits: BitSel::Const { lo: 3, width: 1 },
            },
        },
        src: sig(5),
        driver: None,
    });
    assert_eq!(kinds(&fx.d), vec![]);
}

// ---- 範囲 ----

#[test]
fn block_out_of_range() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).term = Terminator::Jump(bb(99));
    expect(&fx.d, VerifyErrorKind::OutOfRange);
}

#[test]
fn temp_out_of_range() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 0).insts[1] = store(1, tmp(99));
    expect(&fx.d, VerifyErrorKind::OutOfRange);
}

#[test]
fn slot_out_of_range() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 0).insts[1] = store(99, tmp(0));
    expect(&fx.d, VerifyErrorKind::OutOfRange);
}

#[test]
fn auto_out_of_range() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 0).insts[1] = store(1, auto(0, 99));
    expect(&fx.d, VerifyErrorKind::OutOfRange);
}

#[test]
fn sens_and_arg_range_out_of_range() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 1).term = Terminator::WaitEvent {
        sens: SensId::new(99),
        resume: bb(2),
    };
    expect(&fx.d, VerifyErrorKind::OutOfRange);
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: SysTaskId::Display,
        fmt: Some(FmtId::new(0)),
        args: ArgRange::new(1, 5),
    };
    expect(&fx.d, VerifyErrorKind::OutOfRange);
}

#[test]
fn empty_sens_is_not_an_error() {
    // N-2: sens が空の WaitEvent は mirgen の警告で、検証器のエラーではない。
    let mut fx = base();
    let e = fx.d.sens.push(SensList::default());
    proc_block(&mut fx.d, 0, 1).term = Terminator::WaitEvent {
        sens: e,
        resume: bb(2),
    };
    assert_eq!(kinds(&fx.d), vec![]);
}

// ---- 表 ----

#[test]
fn inst_slots_length_mismatch() {
    let mut fx = base();
    fx.d.insts[InstId::new(0)].slots = 0..3;
    expect(&fx.d, VerifyErrorKind::Structure);
}

#[test]
fn slot_entry_offset_copy_mismatch() {
    let mut fx = base();
    fx.d.inst_slots[0].off = svsim_common::WordOffset(999);
    expect(&fx.d, VerifyErrorKind::Structure);
}

#[test]
fn fork_child_in_proc_insts() {
    let mut fx = base();
    fx.d.proc_insts.push(ProcInst {
        proc: ProcId::new(2),
        inst: InstId::new(0),
    });
    expect(&fx.d, VerifyErrorKind::Structure);
}

// ---- 中断点 (§5.2) ----

#[test]
fn delay_in_function_body() {
    let mut fx = base();
    func_block(&mut fx.d, 0, 0).term = Terminator::Delay {
        amount: c(2),
        resume: bb(0),
    };
    expect(&fx.d, VerifyErrorKind::SuspendInFunction);
}

#[test]
fn wait_and_fork_in_sysargs_body() {
    let mut fx = base();
    func_block(&mut fx.d, 2, 0).term = Terminator::WaitEvent {
        sens: SensId::new(0),
        resume: bb(0),
    };
    expect(&fx.d, VerifyErrorKind::SuspendInFunction);
    let mut fx = base();
    func_block(&mut fx.d, 0, 0).term = Terminator::Fork {
        children: vec![],
        join: bb(0),
    };
    expect(&fx.d, VerifyErrorKind::SuspendInFunction);
}

#[test]
fn task_call_in_function_body() {
    let mut fx = base();
    fx.d.funcs[FuncId::new(0)].body.args.push(sig(3));
    func_block(&mut fx.d, 0, 0).term = Terminator::Call {
        func: FuncId::new(1),
        target: CallTarget::Same,
        args: ArgRange::new(0, 1),
        ret: None,
        outs: vec![],
        next: bb(0),
    };
    expect(&fx.d, VerifyErrorKind::SuspendInFunction);
}

// ---- SysArgs の禁止事項 (B-2) ----

#[test]
fn sysargs_store_to_non_subr_static() {
    let mut fx = base();
    func_block(&mut fx.d, 2, 0).insts.push(store(1, tmp(0)));
    expect(&fx.d, VerifyErrorKind::SysArgsSideEffect);
    // Place::Sig への Op の書き込みも同じ。
    let mut fx = base();
    func_block(&mut fx.d, 2, 0).insts.push(Inst::Op {
        dst: Place::Sig(SigPlace::whole(s(1))),
        op: MirOp::Copy,
        args: SmallArgs::One([tmp(0)]),
        ty: L8,
    });
    expect(&fx.d, VerifyErrorKind::SysArgsSideEffect);
    // SubrStatic への書き込みは許す。
    let mut fx = base();
    func_block(&mut fx.d, 2, 0).insts.push(store(3, tmp(0)));
    assert_eq!(kinds(&fx.d), vec![]);
}

#[test]
fn sysargs_nba_trigger_strobe_monitor() {
    let cases = [
        Inst::ScheduleNba {
            dst: SigPlace::whole(s(3)),
            src: tmp(0),
            delay: None,
        },
        Inst::Trigger { ev: s(2) },
        Inst::Strobe {
            func: FuncId::new(2),
        },
        Inst::Monitor {
            func: FuncId::new(2),
        },
    ];
    for inst in cases {
        let mut fx = base();
        func_block(&mut fx.d, 2, 0).insts.push(inst.clone());
        expect(&fx.d, VerifyErrorKind::SysArgsSideEffect);
    }
}

// ---- AutoPlace.up ----

#[test]
fn auto_up_exceeds_env_depth() {
    // proc0 (initial) は env を持たない。
    let mut fx = base();
    proc_block(&mut fx.d, 0, 0).insts[1] = store(1, auto(1, 0));
    expect(&fx.d, VerifyErrorKind::AutoUpTooDeep);
    // fork の子 (env の段数 1) で up = 2。
    let mut fx = base();
    proc_block(&mut fx.d, 2, 0).insts[0] = Inst::Op {
        dst: Place::Temp(t(0)),
        op: MirOp::Copy,
        args: SmallArgs::One([auto(2, 0)]),
        ty: L8,
    };
    expect(&fx.d, VerifyErrorKind::AutoUpTooDeep);
}

// ---- Call ----

#[test]
fn call_arity_mismatch() {
    let mut fx = base();
    if let Terminator::Call { args, .. } = &mut proc_block(&mut fx.d, 0, 3).term {
        *args = ArgRange::new(0, 2);
    }
    expect(&fx.d, VerifyErrorKind::CallArity);
    // 戻り値の無い関数 (タスク) の戻り値を受ける。
    let mut fx = base();
    fx.d.procs[ProcId::new(0)].body.args.push(c(0));
    proc_block(&mut fx.d, 0, 3).term = Terminator::Call {
        func: FuncId::new(1),
        target: CallTarget::Same,
        args: ArgRange::new(2, 1),
        ret: Some(Place::Temp(t(1))),
        outs: vec![],
        next: bb(4),
    };
    expect(&fx.d, VerifyErrorKind::CallArity);
}

#[test]
fn call_arg_type_mismatch() {
    let mut fx = base();
    fx.d.procs[ProcId::new(0)].body.args[0] = c(1); // 1 ビットを 8 ビットの引数へ
    expect(&fx.d, VerifyErrorKind::CallArgType);
    // 書き戻しの番号が input の引数。
    let mut fx = base();
    fx.d.procs[ProcId::new(0)].body.args.push(c(0));
    proc_block(&mut fx.d, 0, 3).term = Terminator::Call {
        func: FuncId::new(1),
        target: CallTarget::Same,
        args: ArgRange::new(2, 1),
        ret: None,
        outs: vec![(0, Place::Temp(t(1)))],
        next: bb(4),
    };
    expect(&fx.d, VerifyErrorKind::CallArgType);
}

#[test]
fn task_call_with_output_passes() {
    let mut fx = base();
    fx.d.procs[ProcId::new(0)].body.args.push(c(0));
    proc_block(&mut fx.d, 0, 3).term = Terminator::Call {
        func: FuncId::new(1),
        target: CallTarget::Same,
        args: ArgRange::new(2, 1),
        ret: None,
        outs: vec![(1, Place::Sig(SigPlace::whole(s(1))))],
        next: bb(4),
    };
    assert_eq!(kinds(&fx.d), vec![]);
}

// ---- 終端命令の置き場所 (N-13) ----

#[test]
fn wait_static_in_initial() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).term = Terminator::WaitStatic;
    expect(&fx.d, VerifyErrorKind::MisplacedWaitStatic);
}

#[test]
fn return_in_proc() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).term = Terminator::Return;
    expect(&fx.d, VerifyErrorKind::MisplacedReturn);
}

#[test]
fn halt_in_func() {
    let mut fx = base();
    func_block(&mut fx.d, 1, 1).term = Terminator::Halt;
    expect(&fx.d, VerifyErrorKind::MisplacedHalt);
}

#[test]
fn fork_child_not_fork_child() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 2).term = Terminator::Fork {
        children: vec![ProcId::new(1)],
        join: bb(3),
    };
    expect(&fx.d, VerifyErrorKind::ForkChildNotChild);
}

#[test]
fn fork_child_wrong_parent() {
    let mut fx = base();
    fx.d.procs[ProcId::new(2)].kind = ProcKind::ForkChild {
        parent: CodeRef::Func(FuncId::new(1)),
    };
    expect(&fx.d, VerifyErrorKind::ForkChildWrongParent);
}

// ---- システムタスク ----

#[test]
fn strobe_task_lowered_as_systask() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: SysTaskId::Strobe,
        fmt: Some(FmtId::new(0)),
        args: ArgRange::new(1, 1),
    };
    expect(&fx.d, VerifyErrorKind::StrobeTarget);
}

#[test]
fn strobe_of_non_sysargs_func() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).insts[1] = Inst::Strobe {
        func: FuncId::new(0),
    };
    expect(&fx.d, VerifyErrorKind::StrobeTarget);
    // $strobe の合成関数を Monitor で使う。
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).insts[1] = Inst::Monitor {
        func: FuncId::new(2),
    };
    expect(&fx.d, VerifyErrorKind::StrobeTarget);
}

#[test]
fn systask_arg_count_and_format() {
    // 書式の引数の数 (1) と呼び出しの引数の数 (2) が違う。
    let mut fx = base();
    fx.d.procs[ProcId::new(0)].body.args.push(sig(1));
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: SysTaskId::Display,
        fmt: Some(FmtId::new(0)),
        args: ArgRange::new(1, 2),
    };
    expect(&fx.d, VerifyErrorKind::SysCallArgs);
    // $finish に引数 2 個。
    let mut fx = base();
    fx.d.procs[ProcId::new(0)].body.args.push(sig(1));
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: SysTaskId::Finish,
        fmt: None,
        args: ArgRange::new(1, 2),
    };
    expect(&fx.d, VerifyErrorKind::SysCallArgs);
    // $display に書式が無い。
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: SysTaskId::Display,
        fmt: None,
        args: ArgRange::new(1, 1),
    };
    expect(&fx.d, VerifyErrorKind::SysCallArgs);
}

#[test]
fn sysfunc_result_type() {
    // $time は 64 ビット。8 ビットの一時値には入らない。
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).insts.push(Inst::SysFunc {
        id: SysFuncId::Time,
        dst: Place::Temp(t(0)),
        args: ArgRange::EMPTY,
    });
    expect(&fx.d, VerifyErrorKind::TypeMismatch);
}

#[test]
fn errors_are_deterministic_and_located() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).term = Terminator::Return;
    func_block(&mut fx.d, 1, 1).term = Terminator::Halt;
    let a = verify(&fx.d).unwrap_err();
    let b = verify(&fx.d).unwrap_err();
    assert_eq!(a, b);
    assert_eq!(a[0].code, Some(CodeRef::Proc(ProcId::new(0))));
    assert_eq!(a[0].block, Some(bb(4)));
    assert_eq!(a[0].index, Some(2)); // 終端命令 = insts.len()
    assert!(
        a[0].to_string()
            .starts_with("proc0 bb4[2]: MisplacedReturn")
    );
    let _ = ProcId::new(0).index();
}
