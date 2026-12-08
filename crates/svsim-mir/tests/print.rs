//! MIR のテキスト表示 (決定的であること)。

#[path = "mir_builder.rs"]
mod mir_builder;

use mir_builder::*;
use svsim_common::Idx;
use svsim_mir::*;

#[test]
fn print_is_deterministic() {
    let a = print_design(&base().d, Some(&base().names));
    let b = print_design(&base().d, Some(&base().names));
    assert_eq!(a, b);
    // 名前なしでも決定的。
    assert_eq!(print_design(&base().d, None), print_design(&base().d, None));
}

#[test]
fn print_contains_expected_lines() {
    let fx = base();
    let s = print_design(&fx.d, Some(&fx.names));
    for line in [
        "design precision=1ps",
        "spec0 top slots=7 refs=0 timescale=1ns/1ps root=scope0",
        "sig4 m Var logic[8] array[0:3] @",
        "c0 logic[8] = 'b00000101",
        "fmt0 radix=Dec [arg0]",
        "sens0 [Pos s5]",
        "procinst0 = proc1 inst0",
        "proc0 initial spec0 scope0",
        "    t0 = add logic[8] s0, c0",
        "    store s1 <- t0",
        "    delay c2 resume bb1",
        "    wait sens0 resume bb2",
        "    fork [proc2] join bb3",
        "    t1 = call func0 (t0) outs [] next bb4",
        "    systask $display fmt0 (s0)",
        "    strobe func2",
        "    halt",
        "proc2 forkchild parent=proc0 spec0 scope0",
        "    t0 = copy logic[8] a0^1",
        "func0 function Static spec0 scope1",
        "  param0 Input x: logic[8] Static(LocalSigId(3))",
        "    s6 = copy logic[8] s3",
        "func2 sysargs $strobe fmt=fmt1 [t0] Automatic spec0 scope0",
        "    waitstatic",
    ] {
        assert!(s.contains(line), "missing {line:?} in\n{s}");
    }
}

#[test]
fn print_selects() {
    let mut fx = base();
    fx.d.procs[ProcId::new(0)].body.args.push(c(0));
    proc_block(&mut fx.d, 0, 4).insts.push(Inst::Store {
        dst: SigPlace {
            slot: s(4),
            sel: Sel {
                elem: Some(ArgRange::new(2, 1)),
                bits: BitSel::Const { lo: 3, width: 2 },
            },
        },
        src: c(0),
        driver: None,
    });
    let s = print_design(&fx.d, Some(&fx.names));
    assert!(s.contains("store s4[c0][3 +: 2] <- c0"), "{s}");
}

#[test]
fn print_sys_args() {
    // M1-T23: 文字列・スコープ・空・書き戻し・メモリの引数の表示。
    let mut fx = base();
    let body = &mut fx.d.procs[ProcId::new(0)].body;
    body.strs = b"m.hex".to_vec();
    body.sys_args = vec![
        SysArg::Str(StrRange::new(0, 5)),
        SysArg::Mem(s(4)),
        SysArg::Out(Place::Sig(SigPlace::whole(s(1)))),
        SysArg::Empty,
        SysArg::Scope(ScopeRef::same(MirScopeId::new(0))),
    ];
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: SysTaskId::ReadMemH,
        fmt: None,
        args: SysArgRange::new(0, 2),
    };
    proc_block(&mut fx.d, 0, 4).insts.push(Inst::SysTask {
        id: SysTaskId::SWrite,
        fmt: None,
        args: SysArgRange::new(2, 3),
    });
    let s = print_design(&fx.d, Some(&fx.names));
    assert!(s.contains("systask $readmemh (\"m.hex\", mem s4)"), "{s}");
    assert!(
        s.contains("systask $swrite (out s1, <empty>, scope0)"),
        "{s}"
    );
}

#[test]
fn print_scope_signal_refs_and_decls() {
    // M1-T24: スコープ・信号の参照 (他のインスタンスは r<番号>.)、宣言の情報、別名。
    let mut fx = base();
    let body = &mut fx.d.procs[ProcId::new(0)].body;
    body.sys_args = vec![
        SysArg::Val(c(2)),
        SysArg::Scope(ScopeRef {
            inst: InstTarget::Hier(InstRefId::from_u32(1)),
            scope: MirScopeId::new(3),
        }),
        SysArg::Sig(SigRef::same(s(5))),
        SysArg::Sig(SigRef {
            inst: InstTarget::Hier(InstRefId::from_u32(0)),
            slot: s(2),
        }),
    ];
    proc_block(&mut fx.d, 0, 4).insts[0] = Inst::SysTask {
        id: SysTaskId::DumpVars,
        fmt: None,
        args: SysArgRange::new(0, 4),
    };
    let a = &mut fx.d.signals[SignalId::new(0)];
    a.decl = Some(VarDecl {
        var_type: VcdVarType::Reg,
        range: Some((7, 0)),
    });
    let nm = a.name;
    a.aliases.push(SignalAlias {
        inst: InstId::new(0),
        name: nm,
        decl: Some(VarDecl {
            var_type: VcdVarType::Wire,
            range: Some((0, 7)),
        }),
    });
    let s = print_design(&fx.d, Some(&fx.names));
    assert!(
        s.contains("systask $dumpvars (c2, r1.scope3, sig s5, sig r0.s2)"),
        "{s}"
    );
    assert!(s.contains("decl=reg[7:0] alias=inst0.a:wire[0:7]"), "{s}");
}
