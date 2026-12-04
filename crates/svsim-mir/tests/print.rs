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
