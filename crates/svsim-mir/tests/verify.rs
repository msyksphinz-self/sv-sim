//! MIR の検証器の否定テスト (plan.md §5.7、N-13、test-plan M1-TC68 の 2)。
//!
//! 基準の設計 (`mir_builder::base`) は検証を通る。規則ごとに 1 か所だけ壊し、期待する種類の誤りが出ることを確かめる。

#[path = "mir_builder.rs"]
mod mir_builder;

use mir_builder::*;
use svsim_common::{Idx, IndexVec};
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
        args: SysArgRange::new(0, 5),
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
        args: SysArgRange::new(0, 1),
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
    fx.d.procs[ProcId::new(0)]
        .body
        .sys_args
        .push(SysArg::Val(sig(1)));
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: SysTaskId::Display,
        fmt: Some(FmtId::new(0)),
        args: SysArgRange::new(0, 2),
    };
    expect(&fx.d, VerifyErrorKind::SysCallArgs);
    // $finish に引数 2 個。
    let mut fx = base();
    fx.d.procs[ProcId::new(0)]
        .body
        .sys_args
        .push(SysArg::Val(sig(1)));
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: SysTaskId::Finish,
        fmt: None,
        args: SysArgRange::new(0, 2),
    };
    expect(&fx.d, VerifyErrorKind::SysCallArgs);
    // $display に書式が無い (M1-T23: 表示系は必ず FormatSpec)。
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: SysTaskId::Display,
        fmt: None,
        args: SysArgRange::new(0, 1),
    };
    expect(&fx.d, VerifyErrorKind::SysCallArgs);
    // 書式の無い $display も同じ (引数 0 個でも書式は要る)。
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: SysTaskId::Write,
        fmt: None,
        args: SysArgRange::EMPTY,
    };
    expect(&fx.d, VerifyErrorKind::SysCallArgs);
    // $strobe の合成関数に書式が無い。
    let mut fx = base();
    if let FuncKind::SysArgs { fmt, .. } = &mut fx.d.funcs[FuncId::new(2)].kind {
        *fmt = None;
    }
    expect(&fx.d, VerifyErrorKind::SysCallArgs);
}

#[test]
fn sysfunc_result_type() {
    // $time は 64 ビット。8 ビットの一時値には入らない。
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).insts.push(Inst::SysFunc {
        id: SysFuncId::Time,
        dst: Place::Temp(t(0)),
        args: SysArgRange::EMPTY,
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

// ---- システムタスク・関数の引数の種類 (M1-T23) ----

/// proc0 の bb4 の `$display` を `sys` (書式 `fmt`、引数 `args`) に置き換える。
fn with_sys_task(sys: SysTaskId, fmt: Option<u32>, args: Vec<SysArg>, strs: &[u8]) -> Fx {
    let mut fx = base();
    let body = &mut fx.d.procs[ProcId::new(0)].body;
    let n = args.len() as u32;
    body.sys_args = args;
    body.strs = strs.to_vec();
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: sys,
        fmt: fmt.map(FmtId::from_u32),
        args: SysArgRange::new(0, n),
    };
    fx
}

fn out_sig(i: u32) -> SysArg {
    SysArg::Out(Place::Sig(SigPlace::whole(s(i))))
}

#[test]
fn swrite_output_argument() {
    // §21.3.3: $swrite(b, a) — 出力先は SysArg::Out。
    let fx = with_sys_task(
        SysTaskId::SWrite,
        Some(0),
        vec![out_sig(1), SysArg::Val(sig(0))],
        b"",
    );
    assert_eq!(kinds(&fx.d), vec![]);
    // 出力先が値になっている。
    let fx = with_sys_task(
        SysTaskId::SWrite,
        Some(0),
        vec![SysArg::Val(sig(1)), SysArg::Val(sig(0))],
        b"",
    );
    expect(&fx.d, VerifyErrorKind::SysArgKind);
    // 書き戻しでない位置に Out。
    let fx = with_sys_task(SysTaskId::Display, Some(0), vec![out_sig(0)], b"");
    expect(&fx.d, VerifyErrorKind::SysArgKind);
    // SysArgs の本体の Out は信号の書き込み (B-2)。
    let mut fx = base();
    fx.d.funcs[FuncId::new(2)].body.sys_args = vec![out_sig(1)];
    func_block(&mut fx.d, 2, 0).insts.push(Inst::SysFunc {
        id: SysFuncId::Random,
        dst: Place::Temp(t(0)),
        args: SysArgRange::new(0, 1),
    });
    expect(&fx.d, VerifyErrorKind::SysArgsSideEffect);
}

#[test]
fn readmem_memory_argument() {
    // §21.4: $readmemh("m.hex", m) — m は unpacked 配列の信号。
    let file = SysArg::Str(StrRange::new(0, 5));
    let fx = with_sys_task(
        SysTaskId::ReadMemH,
        None,
        vec![file, SysArg::Mem(s(4))],
        b"m.hex",
    );
    assert_eq!(kinds(&fx.d), vec![]);
    // 配列でない信号。
    let fx = with_sys_task(
        SysTaskId::ReadMemH,
        None,
        vec![file, SysArg::Mem(s(0))],
        b"m.hex",
    );
    expect(&fx.d, VerifyErrorKind::SysArgKind);
    // メモリの位置に値 (配列全体)。
    let fx = with_sys_task(
        SysTaskId::ReadMemB,
        None,
        vec![file, SysArg::Val(sig(4))],
        b"m.hex",
    );
    expect(&fx.d, VerifyErrorKind::SysArgKind);
    // メモリでない位置に Mem。
    let fx = with_sys_task(
        SysTaskId::ReadMemH,
        None,
        vec![SysArg::Mem(s(4)), SysArg::Mem(s(4))],
        b"",
    );
    expect(&fx.d, VerifyErrorKind::SysArgKind);
    // 文字列の範囲が Body::strs の外。
    let fx = with_sys_task(
        SysTaskId::ReadMemH,
        None,
        vec![SysArg::Str(StrRange::new(3, 9)), SysArg::Mem(s(4))],
        b"m.hex",
    );
    expect(&fx.d, VerifyErrorKind::OutOfRange);
}

#[test]
fn scope_string_and_empty_positions() {
    // $printtimescale(top) はスコープ。
    let fx = with_sys_task(
        SysTaskId::PrintTimescale,
        None,
        vec![SysArg::Scope(ScopeRef::same(MirScopeId::new(0)))],
        b"",
    );
    assert_eq!(kinds(&fx.d), vec![]);
    // 範囲外のスコープ。
    let fx = with_sys_task(
        SysTaskId::PrintTimescale,
        None,
        vec![SysArg::Scope(ScopeRef::same(MirScopeId::new(9)))],
        b"",
    );
    expect(&fx.d, VerifyErrorKind::OutOfRange);
    // $finish の引数にスコープ・文字列・空は置けない。
    for a in [
        SysArg::Scope(ScopeRef::same(MirScopeId::new(0))),
        SysArg::Str(StrRange::new(0, 1)),
        SysArg::Empty,
    ] {
        let fx = with_sys_task(SysTaskId::Finish, None, vec![a], b"x");
        expect(&fx.d, VerifyErrorKind::SysArgKind);
    }
    // 書式付きの引数には文字列・スコープ・空を置ける ($display("%s", "x", , top))。
    let mut fx = with_sys_task(
        SysTaskId::Display,
        Some(2),
        vec![
            SysArg::Str(StrRange::new(0, 2)),
            SysArg::Str(StrRange::new(2, 1)),
            SysArg::Empty,
            SysArg::Scope(ScopeRef::same(MirScopeId::new(0))),
        ],
        b"%sx",
    );
    fx.d.formats.push(
        FormatSpec::from_args(
            &[
                FmtArg::Literal(b"%s"),
                FmtArg::Literal(b"x"),
                FmtArg::Empty,
                FmtArg::Value,
            ],
            svsim_logic::fmt::FmtRadix::Dec,
        )
        .unwrap(),
    );
    assert_eq!(kinds(&fx.d), vec![]);
    // 配列全体の値は $dumpvars の信号の位置でも置けない (信号は SysArg::Sig。M1-T24)。
    let fx = with_sys_task(
        SysTaskId::DumpVars,
        None,
        vec![SysArg::Val(c(2)), SysArg::Val(sig(4))],
        b"",
    );
    expect(&fx.d, VerifyErrorKind::SysArgKind);
    let fx = with_sys_task(
        SysTaskId::DumpVars,
        None,
        vec![SysArg::Val(c(2)), SysArg::Sig(SigRef::same(s(4)))],
        b"",
    );
    assert_eq!(kinds(&fx.d), vec![]);
}

/// 子のインスタンス (特殊化 1、信号 1 個 `x`、スコープ 2 と名前付きブロックのスコープ 3) を足し、
/// 特殊化 0 から `InstRefId(0)` で指す。
fn with_child(fx: &mut Fx) {
    let d = &mut fx.d;
    let sp1 = MirSpecId::new(1);
    let root = d.scopes.push(ScopeInfo {
        spec: sp1,
        parent: None,
        name: None,
        kind: ScopeKind::Module,
    });
    d.scopes.push(ScopeInfo {
        spec: sp1,
        parent: Some(root),
        name: None,
        kind: ScopeKind::Block,
    });
    let name = d.specs[MirSpecId::new(0)].name;
    d.specs.push(SpecInfo {
        name,
        n_slots: 1,
        n_refs: 0,
        procs: vec![],
        funcs: vec![],
        timescale: d.specs[MirSpecId::new(0)].timescale,
        root_scope: root,
        overrides: IndexVec::new(),
    });
    let start = d.inst_slots.len() as u32;
    // 子の局所番号 0 は親の信号 0 (ポートコラプス相当)。
    d.inst_slots.push(d.inst_slots[0]);
    let child = d.insts.push(InstInfo {
        spec: sp1,
        parent: Some(InstId::new(0)),
        hier_name: name,
        slots: start..start + 1,
        refs: 0..0,
    });
    d.specs[MirSpecId::new(0)].n_refs = 1;
    d.insts[InstId::new(0)].refs = 0..1;
    d.inst_refs = vec![child];
    // 子の局所番号 0 は親の信号 0 の別名 (子での名前。信号の参照の可視性の検査に要る)。
    let nm = d.signals[SignalId::new(0)].name;
    d.signals[SignalId::new(0)].aliases.push(SignalAlias {
        inst: child,
        name: nm,
        decl: None,
    });
}

fn rref(i: u32) -> InstTarget {
    InstTarget::Hier(InstRefId::from_u32(i))
}

/// M1-T24: スコープ・信号の引数 (§21.7.1.2、§20.4.1) の参照の検査。
#[test]
fn scope_and_signal_references() {
    let dv = |args: Vec<SysArg>, child: bool| {
        let mut a = vec![SysArg::Val(c(2))];
        a.extend(args);
        let mut fx = with_sys_task(SysTaskId::DumpVars, None, a, b"");
        if child {
            with_child(&mut fx);
        }
        fx
    };
    let scope = |inst: InstTarget, sc: usize| {
        SysArg::Scope(ScopeRef {
            inst,
            scope: MirScopeId::new(sc),
        })
    };
    let sigr = |inst: InstTarget, sl: u32| SysArg::Sig(SigRef { inst, slot: s(sl) });
    // 子のスコープ・信号を参照で指す。
    let fx = dv(
        vec![
            scope(rref(0), 2),
            scope(rref(0), 3),
            sigr(rref(0), 0),
            scope(InstTarget::Same, 0),
            sigr(InstTarget::Same, 5),
        ],
        true,
    );
    assert_eq!(kinds(&fx.d), vec![]);
    // 自分の特殊化のスコープを子の参照で指す (相手の特殊化のスコープでない)。
    expect(
        &dv(vec![scope(rref(0), 0)], true).d,
        VerifyErrorKind::Structure,
    );
    // 子のスコープを自分のインスタンスとして指す。
    expect(
        &dv(vec![scope(InstTarget::Same, 2)], true).d,
        VerifyErrorKind::Structure,
    );
    // 参照の番号が n_refs の外。
    expect(
        &dv(vec![scope(rref(1), 2)], true).d,
        VerifyErrorKind::OutOfRange,
    );
    expect(
        &dv(vec![sigr(rref(0), 0)], false).d,
        VerifyErrorKind::OutOfRange,
    );
    // 子の特殊化の n_slots (1) の外。
    expect(
        &dv(vec![sigr(rref(0), 1)], true).d,
        VerifyErrorKind::OutOfRange,
    );
    expect(
        &dv(vec![sigr(InstTarget::Same, 99)], false).d,
        VerifyErrorKind::OutOfRange,
    );
    // 参照の位置に値・文字列・空は置けない。
    for a in [
        SysArg::Val(sig(0)),
        SysArg::Str(StrRange::new(0, 0)),
        SysArg::Empty,
    ] {
        expect(&dv(vec![a], false).d, VerifyErrorKind::SysArgKind);
    }
    // 信号の参照は参照の位置だけ ($display、$finish には置けない)。
    let fx = with_sys_task(
        SysTaskId::Finish,
        None,
        vec![SysArg::Sig(SigRef::same(s(0)))],
        b"",
    );
    expect(&fx.d, VerifyErrorKind::SysArgKind);
    // $printtimescale の引数も参照 (§20.4.1)。
    let fx = with_sys_task(
        SysTaskId::PrintTimescale,
        None,
        vec![SysArg::Val(sig(0))],
        b"",
    );
    expect(&fx.d, VerifyErrorKind::SysArgKind);
    // no-op のタスク ($fsdbDumpvars) は何でも置ける。
    let fx = with_sys_task(
        SysTaskId::FsdbDumpvars,
        None,
        vec![SysArg::Val(sig(4)), SysArg::Sig(SigRef::same(s(0)))],
        b"",
    );
    assert_eq!(kinds(&fx.d), vec![]);
    // 合成関数のスコープも参照付き。
    let mut fx = base();
    with_child(&mut fx);
    if let FuncKind::SysArgs { args, .. } = &mut fx.d.funcs[FuncId::new(2)].kind {
        args[0] = SysArgSlot::Scope(ScopeRef {
            inst: rref(0),
            scope: MirScopeId::new(2),
        });
    }
    let ok = kinds(&fx.d);
    if let FuncKind::SysArgs { args, .. } = &mut fx.d.funcs[FuncId::new(2)].kind {
        args[0] = SysArgSlot::Scope(ScopeRef::same(MirScopeId::new(2)));
    }
    assert!(!ok.contains(&VerifyErrorKind::Structure), "{ok:?}");
    expect(&fx.d, VerifyErrorKind::Structure);
}

/// M1-T24 レビュー m-1: `$printtimescale` (§20.4.1) の引数はスコープだけ (信号の参照は置けない)。
#[test]
fn printtimescale_takes_only_a_scope() {
    let fx = with_sys_task(
        SysTaskId::PrintTimescale,
        None,
        vec![SysArg::Sig(SigRef::same(s(0)))],
        b"",
    );
    expect(&fx.d, VerifyErrorKind::SysArgKind);
}

/// M1-T24 レビュー M-1: 信号の参照の解決先は、相手のインスタンスで名前を持つ信号 (宣言か別名)。
#[test]
fn signal_reference_must_be_visible_in_target() {
    let arg = vec![
        SysArg::Val(c(2)),
        SysArg::Sig(SigRef {
            inst: rref(0),
            slot: s(0),
        }),
    ];
    let mut fx = with_sys_task(SysTaskId::DumpVars, None, arg.clone(), b"");
    with_child(&mut fx);
    assert_eq!(kinds(&fx.d), vec![]);
    // 別名を消すと、子から見て名前の無い信号 (親の信号 0) を指すことになる。
    let mut fx = with_sys_task(SysTaskId::DumpVars, None, arg, b"");
    with_child(&mut fx);
    fx.d.signals[SignalId::new(0)].aliases.clear();
    expect(&fx.d, VerifyErrorKind::Structure);
    // 自分のインスタンスの信号 (宣言したインスタンス) は見える。
    let fx = with_sys_task(
        SysTaskId::DumpVars,
        None,
        vec![SysArg::Val(c(2)), SysArg::Sig(SigRef::same(s(5)))],
        b"",
    );
    assert_eq!(kinds(&fx.d), vec![]);
}

/// M1-T24 レビュー m-2: 同じ特殊化の 2 つのインスタンスで、同じ参照 r が別の特殊化のインスタンスを
/// 指すのはエラー (本体は特殊化ごとに 1 つなので、相手の特殊化は決まっていなければならない)。
#[test]
fn inst_ref_targets_must_share_a_spec() {
    let scope_arg = |sc: usize| {
        vec![
            SysArg::Val(c(2)),
            SysArg::Scope(ScopeRef {
                inst: rref(0),
                scope: MirScopeId::new(sc),
            }),
        ]
    };
    let mut fx = with_sys_task(SysTaskId::DumpVars, None, scope_arg(2), b"");
    with_child(&mut fx);
    assert_eq!(kinds(&fx.d), vec![]);
    // 特殊化 2 (インスタンス 2) と、r0 がそれを指す特殊化 0 の 2 つ目のインスタンス (インスタンス 3)。
    let d = &mut fx.d;
    let sp2 = MirSpecId::new(2);
    let root2 = d.scopes.push(ScopeInfo {
        spec: sp2,
        parent: None,
        name: None,
        kind: ScopeKind::Module,
    });
    let mut spec2 = d.specs[MirSpecId::new(1)].clone();
    spec2.root_scope = root2;
    d.specs.push(spec2);
    let child1 = InstId::new(1);
    let mut i2 = d.insts[child1].clone();
    i2.spec = sp2;
    let i2 = d.insts.push(i2);
    let mut i3 = d.insts[InstId::new(0)].clone();
    i3.refs = 1..2;
    d.insts.push(i3);
    d.inst_refs.push(i2);
    let ks = kinds(&fx.d);
    assert!(ks.contains(&VerifyErrorKind::Structure), "{ks:?}");
    // 2 つ目のインスタンスも特殊化 1 のインスタンスを指せば通る。
    fx.d.inst_refs[1] = child1;
    // (インスタンス 2 は特殊化 2 のまま残るが、どこからも指されない)
    assert_eq!(kinds(&fx.d), vec![]);
}

/// M1-T24: 宣言の情報 (§21.7.2.1) が型と合うこと。
#[test]
fn decl_info_matches_type() {
    let decl = |t: VcdVarType, r: Option<(i64, i64)>| VarDecl {
        var_type: t,
        range: r,
    };
    // a は 8 ビット。
    let mut fx = base();
    fx.d.signals[SignalId::new(0)].decl = Some(decl(VcdVarType::Reg, Some((7, 0))));
    fx.d.signals[SignalId::new(2)].decl = Some(decl(VcdVarType::Event, None));
    fx.d.signals[SignalId::new(1)].decl = Some(decl(VcdVarType::Wire, Some((0, 7))));
    assert_eq!(kinds(&fx.d), vec![]);
    for (sg, dc) in [
        (0, decl(VcdVarType::Reg, Some((8, 0)))),
        (0, decl(VcdVarType::Event, None)),
        (0, decl(VcdVarType::Real, None)),
        (2, decl(VcdVarType::Reg, None)),
    ] {
        let mut fx = base();
        fx.d.signals[SignalId::new(sg)].decl = Some(dc);
        expect(&fx.d, VerifyErrorKind::Structure);
    }
    // 別名の宣言とインスタンス。
    let mut fx = base();
    let nm = fx.d.signals[SignalId::new(0)].name;
    fx.d.signals[SignalId::new(0)].aliases.push(SignalAlias {
        inst: InstId::new(0),
        name: nm,
        decl: Some(decl(VcdVarType::Wire, Some((3, 0)))),
    });
    expect(&fx.d, VerifyErrorKind::Structure);
    let mut fx = base();
    fx.d.signals[SignalId::new(0)].aliases.push(SignalAlias {
        inst: InstId::new(5),
        name: nm,
        decl: None,
    });
    expect(&fx.d, VerifyErrorKind::OutOfRange);
}

#[test]
fn sformat_runtime_format() {
    // §21.3.3: 書式が変数の $sformat は fmt: None (実行時に解析する)。
    let fx = with_sys_task(
        SysTaskId::SFormat,
        None,
        vec![out_sig(1), SysArg::Val(sig(0))],
        b"",
    );
    assert_eq!(kinds(&fx.d), vec![]);
    // 書式が変数なのに FormatSpec を持つ。
    let fx = with_sys_task(
        SysTaskId::SFormat,
        Some(0),
        vec![out_sig(1), SysArg::Val(sig(0))],
        b"",
    );
    expect(&fx.d, VerifyErrorKind::SysCallArgs);
    // 書式が文字列リテラルなのに FormatSpec が無い。
    let fx = with_sys_task(
        SysTaskId::SFormat,
        None,
        vec![out_sig(1), SysArg::Str(StrRange::new(0, 1))],
        b"x",
    );
    expect(&fx.d, VerifyErrorKind::SysCallArgs);
}

#[test]
fn sys_arg_range_out_of_body() {
    let mut fx = base();
    proc_block(&mut fx.d, 0, 4).insts.push(Inst::SysFunc {
        id: SysFuncId::Time,
        dst: Place::Temp(t(0)),
        args: SysArgRange::new(5, 1),
    });
    expect(&fx.d, VerifyErrorKind::OutOfRange);
    // SysArgs の文字列・スコープの範囲。
    let mut fx = base();
    if let FuncKind::SysArgs { args, .. } = &mut fx.d.funcs[FuncId::new(2)].kind {
        args[0] = SysArgSlot::Str(StrRange::new(0, 3));
    }
    expect(&fx.d, VerifyErrorKind::OutOfRange);
    let mut fx = base();
    if let FuncKind::SysArgs { args, .. } = &mut fx.d.funcs[FuncId::new(2)].kind {
        args[0] = SysArgSlot::Scope(ScopeRef::same(MirScopeId::new(7)));
    }
    expect(&fx.d, VerifyErrorKind::OutOfRange);
}
