//! 本体の MIR の形のテスト (M1-T14c、test-plan TC46 の「MIR の期待」、TC68 (B-13)、N-2、N-20)。

mod design_util;

use design_util::*;
use svsim_mir::{CodeRef, FuncKind, Inst, MirDesign, MirOp, ProcKind, SysArgSlot, Terminator};

fn module(body: &str) -> String {
    format!("`timescale 1ns/1ns\nmodule top;\n{body}\nendmodule\n")
}

/// `initial` の本体 (最初の initial)。
fn first_initial(d: &MirDesign) -> &svsim_mir::Body {
    &d.procs
        .iter()
        .find(|p| p.kind == ProcKind::Initial)
        .expect("initial")
        .body
}

fn branches(b: &svsim_mir::Body) -> Vec<Option<svsim_mir::BlockId>> {
    b.blocks
        .iter()
        .filter_map(|blk| match &blk.term {
            Terminator::Branch { unknown, .. } => Some(*unknown),
            _ => None,
        })
        .collect()
}

fn has_op(b: &svsim_mir::Body, op: MirOp) -> bool {
    b.blocks
        .iter()
        .flat_map(|blk| &blk.insts)
        .any(|i| matches!(i, Inst::Op { op: o, .. } if *o == op))
}

/// TC46: 副作用の無い `?:` は分岐せず選択の演算。関数を含む枝は `Branch { unknown: Some }` (R-8)。
#[test]
fn tc46_cond_shapes() {
    let g = gen_full(&module("reg c; reg [3:0] a, b, y; initial y = c ? a : b;"));
    g.assert_verified();
    let b = first_initial(g.d());
    assert!(branches(b).is_empty());
    assert!(has_op(b, MirOp::Cond));

    let g = gen_full(&module(
        "reg c; reg [3:0] a, b, y;
         function [3:0] f(input [3:0] x); f = x; endfunction
         initial y = c ? f(a) : b;",
    ));
    g.assert_verified();
    let b = first_initial(g.d());
    assert!(branches(b).iter().any(|u| u.is_some()), "{b:?}");
    assert!(has_op(b, MirOp::Cond)); // X のときの合成

    // N-3: 副作用のあるシステム関数も同じ。
    let g = gen_full(&module(
        "reg c; integer s; reg [31:0] y; initial y = c ? $random(s) : 0;",
    ));
    g.assert_verified();
    assert!(branches(first_initial(g.d())).iter().any(|u| u.is_some()));
}

/// TC46: `&&`/`||` は右に副作用があるときだけ分岐 (R-8)。`if` は `unknown: None` (§12.4)。
#[test]
fn tc46_logical_and_if_shapes() {
    let g = gen_full(&module("reg p, q, y; initial y = p && q;"));
    let b = first_initial(g.d());
    assert!(branches(b).is_empty());
    assert!(has_op(b, MirOp::LogAnd));

    let g = gen_full(&module(
        "reg p, q, y; function f(input x); f = x; endfunction initial y = p || f(q);",
    ));
    g.assert_verified();
    let b = first_initial(g.d());
    assert!(branches(b).iter().any(|u| u.is_some()));

    let g = gen_full(&module("reg c; initial if (c) $display(\"t\");"));
    let b = first_initial(g.d());
    assert_eq!(branches(b), vec![None]);
}

/// 関数呼び出しは終端命令 `Call` で、ブロックを分ける (R-7)。
#[test]
fn call_splits_block() {
    let g = gen_full(&module(
        "integer r; function integer f(input integer x); f = x + 1; endfunction
         initial r = f(1) + f(2);",
    ));
    g.assert_verified();
    let b = first_initial(g.d());
    let calls = b
        .blocks
        .iter()
        .filter(|blk| matches!(blk.term, Terminator::Call { .. }))
        .count();
    assert_eq!(calls, 2);
}

/// B-2: `@(...)` の形 1 は `WaitEvent` 1 つ、形 2 は `EdgeMatch` のループ。
#[test]
fn event_forms() {
    let g = gen_full(&module(
        "reg clk, rst; reg [3:0] a; integer i;
         initial @(posedge clk or negedge rst) $display(\"1\");
         initial @(posedge a[i]) $display(\"2\");",
    ));
    g.assert_verified();
    let d = g.d();
    let inits: Vec<_> = d
        .procs
        .iter()
        .filter(|p| p.kind == ProcKind::Initial)
        .collect();
    let waits = |b: &svsim_mir::Body| {
        b.blocks
            .iter()
            .filter_map(|blk| match blk.term {
                Terminator::WaitEvent { sens, .. } => Some(sens),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let w0 = waits(&inits[0].body);
    assert_eq!(w0.len(), 1);
    assert_eq!(d.sens[w0[0]].items.len(), 2);
    assert!(!has_op(
        &inits[0].body,
        MirOp::EdgeMatch(svsim_mir::EdgeFilter::Pos)
    ));
    let w1 = waits(&inits[1].body);
    assert_eq!(w1.len(), 1);
    // a と i の両方を待つ (添字の式の信号を含む)。
    assert_eq!(d.sens[w1[0]].items.len(), 2);
    assert!(has_op(
        &inits[1].body,
        MirOp::EdgeMatch(svsim_mir::EdgeFilter::Pos)
    ));
}

/// R-27: `@*` は左辺の添字の信号を含み、左辺の信号そのものは含まない。
#[test]
fn implicit_sens_includes_lhs_index() {
    let g = gen_full(&module(
        "reg [3:0] o; reg [1:0] sel; reg d; always @* begin o = 4'b0; o[sel] = d; end",
    ));
    g.assert_verified();
    let d = g.d();
    let b = &d
        .procs
        .iter()
        .find(|p| p.kind == ProcKind::Always)
        .unwrap()
        .body;
    let Terminator::WaitEvent { sens, .. } = b.blocks[b.entry].term else {
        panic!("{:?}", b.blocks[b.entry].term)
    };
    let mut got: Vec<_> = d.sens[sens].items.iter().map(|i| i.slot).collect();
    got.sort();
    let mut want = vec![g.slot("top", "sel"), g.slot("top", "d")];
    want.sort();
    assert_eq!(got, want);
}

/// N-2: 待つ信号の無い `wait (0)` は警告 `EL0404` (検証器のエラーではない)。
#[test]
fn empty_sens_warns() {
    let mut g = gen_src(&module("initial begin wait (0) $display(\"never\"); end"));
    let ds = g.gen_bodies().unwrap();
    assert!(
        ds.iter().any(|d| d.code.map(|c| c.0) == Some("EL0404")),
        "{}",
        g.dump()
    );
    g.assert_verified();
}

/// N-20: `$monitor` の `$time`/`$realtime` の引数は比較しない。合成関数は `fmt: Some`。
#[test]
fn monitor_compare_flags() {
    let g = gen_full(&module(
        "reg a; initial $monitor(\"%0t %0t %b %s\", $time, $realtime, a, \"x\");",
    ));
    g.assert_verified();
    let d = g.d();
    let f = d
        .funcs
        .iter()
        .find(|f| matches!(f.kind, FuncKind::SysArgs { .. }))
        .expect("SysArgs");
    let FuncKind::SysArgs { fmt, args, .. } = &f.kind else {
        unreachable!()
    };
    assert!(fmt.is_some());
    let flags: Vec<Option<bool>> = args
        .iter()
        .map(|a| match a {
            SysArgSlot::Val { compare, .. } => Some(*compare),
            _ => None,
        })
        .collect();
    assert_eq!(
        flags,
        vec![None, Some(false), Some(false), Some(true), None]
    );
    assert!(matches!(args[4], SysArgSlot::Str(_)));
    let b = first_initial(d);
    assert!(
        b.blocks
            .iter()
            .flat_map(|x| &x.insts)
            .any(|i| matches!(i, Inst::Monitor { .. }))
    );
}

/// fork の子は `ForkChild { parent }` の新しいプロセスで、`proc_insts` に入らない (§9.3.2、N-13)。
#[test]
fn fork_children() {
    let g = gen_full(&module(
        "reg a, b; initial begin fork a = 1; begin #1 b = 1; fork #1 a = 0; join end join end",
    ));
    g.assert_verified();
    let d = g.d();
    let kids: Vec<_> = d
        .procs
        .iter_enumerated()
        .filter(|(_, p)| matches!(p.kind, ProcKind::ForkChild { .. }))
        .collect();
    assert_eq!(kids.len(), 3);
    for (pid, _) in &kids {
        assert!(d.proc_insts.iter().all(|pi| pi.proc != *pid));
        assert!(d.specs[d.procs[*pid].spec].procs.contains(pid));
    }
    // 入れ子の fork の子の親は外側の子。
    let ProcKind::ForkChild { parent } = kids[2].1.kind else {
        unreachable!()
    };
    assert_eq!(parent, CodeRef::Proc(kids[1].0));
}

/// 文字列リテラルは `Body::strs` (エスケープ処理済み) と `SysArg::Str` (M1-T23)。
#[test]
fn string_literal_args() {
    let g = gen_full(&module("initial $display(\"a\\tb%s\", \"q\\n\");"));
    g.assert_verified();
    let b = first_initial(g.d());
    assert_eq!(b.strs, b"a\tb%sq\n".to_vec());
    assert!(
        b.sys_args
            .iter()
            .all(|a| matches!(a, svsim_mir::SysArg::Str(_)))
    );
}

/// 書式の誤り (sema の警告) でも MIR は検証器を通る。
#[test]
fn bad_format_still_verifies() {
    let mut g = gen_src(&module(
        "reg a; initial begin $display(\"%d %d\", a); $display(\"%q\"); end",
    ));
    assert!(g.gen_bodies().is_some());
    g.assert_verified();
}

/// 書式が変数の `$sformat` は `fmt: None` (M1-T23)。
#[test]
fn sformat_runtime_format() {
    let g = gen_full(&module(
        "reg [8*8:1] f, o; initial begin f = \"%0d\"; $sformat(o, f, 5); end",
    ));
    g.assert_verified();
    let b = first_initial(g.d());
    assert!(b.blocks.iter().flat_map(|x| &x.insts).any(|i| matches!(
        i,
        Inst::SysTask {
            id: svsim_mir::SysTaskId::SFormat,
            fmt: None,
            ..
        }
    )));
}

/// automatic の関数: 引数・戻り値は `AutoId(i)`/`AutoId(n)` (T14b の約束)、局所変数はその後ろ。
#[test]
fn automatic_layout() {
    let g = gen_full(&module(
        "function automatic integer f(input integer a, input [3:0] b);
           integer t; reg [7:0] m [0:3];
           begin t = a; m[b] = 1; f = t + m[b]; end
         endfunction
         initial $display(\"%0d\", f(1, 2));",
    ));
    g.assert_verified();
    let d = g.d();
    let f = d
        .funcs
        .iter()
        .find(|f| f.lifetime == svsim_mir::Lifetime::Automatic)
        .unwrap();
    assert_eq!(f.body.autos.len(), 5);
    assert!(f.body.autos[svsim_mir::AutoId::from_u32(4)].array.is_some());
}

// ---- M1-T14c-fix ----

/// §12.5: 副作用のある項目は 1 腕の `Switch` の連鎖。副作用が無ければ `Switch` 1 個。
#[test]
fn fix_case_shapes() {
    let switches = |b: &svsim_mir::Body| -> Vec<usize> {
        b.blocks
            .iter()
            .filter_map(|x| match &x.term {
                Terminator::Switch { arms, .. } => Some(arms.len()),
                _ => None,
            })
            .collect()
    };
    let g = gen_full(&module(
        "reg [1:0] s; initial case (s) 0: $display(\"a\"); 1, 2: $display(\"b\"); default: ; endcase",
    ));
    g.assert_verified();
    assert_eq!(switches(first_initial(g.d())), vec![2]);
    let g = gen_full(&module(
        "integer cnt; function integer f(input integer x); begin cnt = cnt + 1; f = x; end endfunction
         initial case (1) f(1): $display(\"a\"); f(2), f(3): $display(\"b\"); endcase",
    ));
    g.assert_verified();
    assert_eq!(switches(first_initial(g.d())), vec![1, 1, 1]);
}

/// m-1: 名前付きイベントと形 2 の項目の混在は `UN0407`。
#[test]
fn fix_event_mixed_with_expression_is_unsupported() {
    let mut g = gen_src(&module(
        "event e; reg [3:0] v; initial @(e or v[1]) $display(\"x\");",
    ));
    let ds = g.gen_bodies().unwrap();
    assert!(
        ds.iter().any(|d| d.code.map(|c| c.0) == Some("UN0407")),
        "{}",
        g.dump()
    );
}

/// m-4: 添字に副作用の無い NBA は右辺を一時値に写さない (`q <= d` は `ScheduleNba` 1 個だけ)。
#[test]
fn fix_nba_no_extra_copy() {
    let g = gen_full(&module("reg clk, d, q; always @(posedge clk) q <= d;"));
    g.assert_verified();
    let b = &g
        .d()
        .procs
        .iter()
        .find(|p| p.kind == ProcKind::Always)
        .unwrap()
        .body;
    let insts: Vec<_> = b.blocks.iter().flat_map(|x| &x.insts).collect();
    assert_eq!(insts.len(), 1, "{insts:?}");
    assert!(matches!(
        insts[0],
        Inst::ScheduleNba {
            src: svsim_mir::Operand::Sig(_),
            ..
        }
    ));
}

/// m-5: フレームが `u32` ワードを溢れたら `EL0403` (panic しない)。
#[test]
fn fix_frame_overflow() {
    let mut g = gen_src(&module(
        "function automatic integer f(input integer x);
           reg [7:0] m [0:2147483647]; reg [7:0] m2 [0:2147483647];
           begin m[0] = x; f = m[0]; end
         endfunction
         initial $display(\"%0d\", f(1));",
    ));
    if g.gen_.is_none() {
        // インスタンス側で止まった (引数の配置の溢れ)。それも EL04xx であること。
        assert!(g.dump().contains("EL04"), "{}", g.dump());
        return;
    }
    let ds = g.gen_bodies().unwrap();
    assert!(
        ds.iter().any(|d| d.code.map(|c| c.0) == Some("EL0403")),
        "{}",
        g.dump()
    );
}

/// §11.7: システムタスクの引数のオペランドの型は、式の符号を持つ (実行系はここから符号を取る)。
#[test]
fn systask_argument_type_has_the_sign_of_the_expression_11_7() {
    let g = gen_full(&module(
        "reg [7:0] u; reg signed [7:0] s;
         initial $display(\"%0d %0d %0d %0d\", $signed(u), $unsigned(s), u, s);",
    ));
    g.assert_verified();
    let (out, _) = run_design(&g, &[]);
    assert_eq!(out, "x x x x\n");
    let g = gen_full(&module(
        "reg [7:0] u; reg signed [7:0] s;
         initial begin u = 8'hfe; s = 8'hfe;
         $display(\"%0d %0d %0d %0d\", $signed(u), $unsigned(s), u, s); end",
    ));
    let (out, _) = run_design(&g, &[]);
    assert_eq!(out, "-2 254 254 -2\n");
}

/// §23.3.3: ポートの信号は親の宣言の型になることがあるが、子の中の式の符号は子の宣言で決まる。
#[test]
fn collapsed_port_keeps_its_own_sign_23_3_3() {
    let g = gen_full(
        "`timescale 1ns/1ns
         module c(input signed [3:0] a); initial #1 $display(\"%0d\", a); endmodule
         module top; wire [3:0] u; assign u = 4'he; c i(u); initial #2 $display(\"%0d\", u);
         endmodule",
    );
    g.assert_verified();
    assert_eq!(run_design(&g, &[]).0, "-2\n14\n");
}
