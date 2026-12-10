//! 階層名の解決 (IEEE 1800-2023 §23.6、§23.8。M1 は下向きだけ。plan.md §4.5、test-plan TC44)。

mod common;

use common::*;
use svsim_elab::{HierTarget, SiteKey, SiteKind};
use svsim_sema::hir::{ExprKind, StmtKind};
use svsim_sema::typeck::TExprKind;

const SUB: &str = "module sub;\n\
  reg [7:0] r;\n\
  wire [3:0] w;\n\
  event ev;\n\
  reg [7:0] mem [0:3];\n\
  parameter P = 5;\n\
  task t(input [7:0] v, output [7:0] o); begin r = v; o = v; end endtask\n\
  function [7:0] f(input [7:0] v); f = v + 1; endfunction\n\
  task automatic at(input x); reg y; y = x; endtask\n\
  initial begin : blk reg q; q = 0; end\n\
endmodule\n\
module dut; sub u_sub(); reg [15:0] cnt; endmodule\n";

/// 名前 `name` の宣言・関数を持つ `HierTarget` か。
fn sig_name(e: &Elab, t: HierTarget) -> String {
    match t {
        HierTarget::Signal { inst, decl } => format!(
            "{}.{}",
            e.d().insts[inst].hier_name,
            e.s(e.module_of(inst).decls[decl].name)
        ),
        HierTarget::Subr { inst, subr } => format!(
            "{}.{}()",
            e.d().insts[inst].hier_name,
            e.s(e.module_of(inst).subrs[subr].name)
        ),
        HierTarget::Scope { inst, scope } => format!(
            "{}{}",
            e.d().insts[inst].hier_name,
            scope.map_or(String::new(), |s| format!(
                "/{}",
                e.module_of(inst).scopes[s].name.map_or("?", |n| e.s(n))
            ))
        ),
        HierTarget::Error => "error".to_owned(),
    }
}

/// トップ `top` の階層参照の解決先を、位置の順に文字列で。
fn top_refs(e: &Elab) -> Vec<(SiteKind, String)> {
    let d = e.d();
    let top = d.tops[0];
    let sp = d.spec_of(top);
    sp.hier_sites
        .iter()
        .zip(&d.insts[top].hier_refs)
        .map(|(s, t)| (s.kind, sig_name(e, *t)))
        .collect()
}

/// §23.6: 下向きの参照の読み書き、タスク・関数の呼び出し、イベントの起動、メモリ。
#[test]
fn downward_refs_resolve() {
    let e = elab(&format!(
        "{SUB}module top; dut d(); reg [7:0] x;\n\
         initial begin\n\
           x = d.u_sub.r;\n\
           d.u_sub.r = 8'h12;\n\
           d.cnt = 1;\n\
           d.u_sub.t(x, x);\n\
           x = d.u_sub.f(x);\n\
           -> d.u_sub.ev;\n\
           x = d.u_sub.mem[1];\n\
           $readmemh(\"f.hex\", d.u_sub.mem);\n\
           x = top.d.u_sub.r;\n\
         end\n\
         endmodule\n"
    ));
    e.assert_clean();
    let refs = top_refs(&e);
    let names: Vec<&str> = refs.iter().map(|(_, s)| s.as_str()).collect();
    assert_eq!(
        names,
        [
            "top.d.u_sub.r",
            "top.d.u_sub.r",
            "top.d.cnt",
            "top.d.u_sub.f()",
            "top.d.u_sub.ev",
            "top.d.u_sub.mem",
            "top.d.u_sub.mem",
            "top.d.u_sub.r",
            "top.d.u_sub.t()",
        ]
    );
    let kinds: Vec<SiteKind> = refs.iter().map(|(k, _)| *k).collect();
    assert_eq!(kinds[3], SiteKind::Call);
    assert_eq!(kinds[6], SiteKind::Memory);
    assert_eq!(kinds[8], SiteKind::TaskCall);
}

/// 型検査は階層名の先の型を使う (§23.6、R-23: 段階 2 は木とパラメータの確定後)。
#[test]
fn hier_types_reach_typeck() {
    let e = elab(
        "module sub #(parameter W = 4) (); reg [W-1:0] r; endmodule\n\
         module top; sub #(12) u(); reg [15:0] x; initial x = u.r; endmodule\n",
    );
    let d = e.assert_clean();
    let top = e.inst("top");
    let m = e.module_of(top);
    let sp = d.spec_of(top);
    let (eid, _) = m
        .exprs
        .iter_enumerated()
        .find(|(_, x)| matches!(x.kind, ExprKind::HierName(_)))
        .unwrap();
    // `x = u.r` の右辺の木の葉に Hier(eid) があり、型は 12 ビット。
    let hier_node = sp
        .typed
        .texprs
        .iter()
        .find(|t| t.kind == TExprKind::Hier(eid))
        .expect("Hier node");
    assert_eq!(hier_node.ty.width(), Some(12));
    assert!(matches!(
        d.hier_target(top, SiteKey::Expr(eid)),
        Some(HierTarget::Signal { .. })
    ));
}

/// 同じ特殊化の別のインスタンスは、それぞれ自分の下を指す (`hier_refs` はインスタンスごと)。
#[test]
fn refs_are_per_instance() {
    let e = elab(
        "module leaf; reg r; endmodule\n\
         module mid; leaf l(); initial l.r = 1; endmodule\n\
         module top; mid a(); mid b(); endmodule\n",
    );
    let d = e.assert_clean();
    let a = e.inst("top.a");
    let b = e.inst("top.b");
    assert_eq!(d.insts[a].spec, d.insts[b].spec);
    assert_eq!(sig_name(&e, d.insts[a].hier_refs[0]), "top.a.l.r");
    assert_eq!(sig_name(&e, d.insts[b].hier_refs[0]), "top.b.l.r");
}

/// §21.7.1.2、§20.4.1: システムタスクのスコープ・信号の引数 (M1-T24 からの申し送り)。
#[test]
fn scope_and_signal_args() {
    let e = elab(&format!(
        "{SUB}module top; dut d();\n\
         initial begin : tb_blk\n\
           $dumpvars(1, top);\n\
           $dumpvars(1, d);\n\
           $dumpvars(1, d.u_sub);\n\
           $dumpvars(1, d.u_sub.blk);\n\
           $dumpvars(1, d.u_sub.t);\n\
           $dumpvars(1, d.u_sub.r);\n\
           $dumpvars(1, top.d.cnt);\n\
           $printtimescale(d.u_sub);\n\
           $dumpvars(1, tb_blk);\n\
         end\n\
         endmodule\n"
    ));
    e.assert_clean();
    let names: Vec<String> = top_refs(&e).into_iter().map(|x| x.1).collect();
    assert_eq!(
        names,
        [
            "top",
            "top.d",
            "top.d.u_sub",
            "top.d.u_sub/blk",
            "top.d.u_sub/t",
            "top.d.u_sub.r",
            "top.d.cnt",
            "top.d.u_sub",
            "top/tb_blk",
        ]
    );
    let kinds: Vec<SiteKind> = top_refs(&e).into_iter().map(|x| x.0).collect();
    assert_eq!(kinds[7], SiteKind::ScopeArg { scope_only: true });
    assert_eq!(kinds[0], SiteKind::ScopeArg { scope_only: false });
}

/// §20.4.1: `$printtimescale` の引数に信号は `EL0009`。
#[test]
fn printtimescale_signal_is_el0009() {
    let e = elab(&format!(
        "{SUB}module top; dut d(); initial $printtimescale(d.cnt); endmodule\n"
    ));
    e.assert_has("EL0009");
}

/// §23.6: 無い名前は `EL0008`、種類の違いは `EL0009`。
#[test]
fn not_found_and_wrong_kind() {
    let e = elab(&format!(
        "{SUB}module top; dut d(); reg x; initial x = d.nosuch; endmodule\n"
    ));
    e.assert_has("EL0008");
    assert!(e.design.is_none());
    assert!(!e.codes().contains(&"SM0114"), "{}", e.dump());
    let e = elab(&format!(
        "{SUB}module top; dut d(); reg x; initial x = d.u_sub.r.q; endmodule\n"
    ));
    e.assert_has("EL0008");
    let e = elab(&format!(
        "{SUB}module top; dut d(); reg x; initial x = d.u_sub; endmodule\n"
    ));
    e.assert_has("EL0009");
    let e = elab(&format!(
        "{SUB}module top; dut d(); reg x; initial x = d.u_sub.r(1); endmodule\n"
    ));
    e.assert_has("EL0009");
    assert!(!e.codes().contains(&"SM0114"), "{}", e.dump());
}

/// §23.8: 上向きの参照・別のトップから始まる参照は M1 では `UN0301` (M2)。判定は 1 つ目の名前が
/// 自分・祖先のインスタンスのモジュール名か、トップのモジュール名のときだけ (m-4)。
#[test]
fn upward_refs_are_unsupported() {
    let e = elab(
        "module leaf; initial $display(top.x); endmodule\n\
         module top; reg x; leaf u(); endmodule\n",
    );
    e.assert_has("UN0301");
    let e = elab(
        "module leaf; reg y; initial y = u2.r; endmodule\n\
         module other; reg r; endmodule\n\
         module top; leaf u(); other u2(); endmodule\n",
    );
    // 祖先のモジュール名でもトップのモジュール名でもない名前 (兄弟のインスタンス名) は EL0008。
    e.assert_has("EL0008");
    assert!(!e.codes().contains(&"UN0301"), "{}", e.dump());
    // 祖先のインスタンスのモジュール名から始まる (§23.8 の上向きの名前)。
    let e = elab(
        "module leaf; reg y; initial y = mid.r; endmodule\n\
         module mid; reg r; leaf l(); endmodule\n\
         module top; mid m(); endmodule\n",
    );
    e.assert_has("UN0301");
    // 別のトップのモジュール名。
    let e = elab("module a; reg r; endmodule\nmodule b; initial $display(a.r); endmodule\n");
    e.assert_has("UN0301");
    // インスタンス化されない (トップでもない) モジュールの名前は EL0008。
    let e = elab_opts(
        "module a; reg r; endmodule\nmodule b; initial $display(a.r); endmodule\n",
        &svsim_elab::ElabOptions {
            tops: vec!["b".into()],
            ..svsim_elab::ElabOptions::default()
        },
    );
    e.assert_has("EL0008");
}

/// パラメータを階層名で参照するのは `UN0303` (M2)。
#[test]
fn hier_param_is_unsupported() {
    let e = elab(&format!(
        "{SUB}module top; dut d(); integer x; initial x = d.u_sub.P; endmodule\n"
    ));
    e.assert_has("UN0303");
}

/// §13.3.1、§13.4.2: automatic のタスクの中の項目は階層名で参照できない (`SM0022`)。
#[test]
fn automatic_items_are_not_referable() {
    let e = elab(&format!(
        "{SUB}module top; dut d(); reg x; initial x = d.u_sub.at.y; endmodule\n"
    ));
    e.assert_has("SM0022");
}

/// §13.4.4: 関数の中から階層名でタスクを呼ぶのは `SM0017` (T10 からの申し送り)。
#[test]
fn hier_task_in_function_is_sm0017() {
    let e = elab(&format!(
        "{SUB}module top; dut d(); reg [7:0] y;\n\
         function g(input a); begin d.u_sub.t(8'h1, y); g = a; end endfunction\n\
         endmodule\n"
    ));
    e.assert_has("SM0017");
}

/// 関数とタスクの取り違え: 式でタスク (`SM0009`)、文で関数 (`UN0214`、SV)。
#[test]
fn function_task_mixups() {
    let e = elab(&format!(
        "{SUB}module top; dut d(); reg [7:0] x; initial x = d.u_sub.t(1, x); endmodule\n"
    ));
    e.assert_has("SM0009");
    assert!(!e.codes().contains(&"SM0114"), "{}", e.dump());
    let e = elab(&format!(
        "{SUB}module top; dut d(); initial d.u_sub.f(1); endmodule\n"
    ));
    e.assert_has("UN0214");
}

/// §13.3、§10.4: 階層名のタスクの output 引数は変数 (T10 からの申し送り)。
#[test]
fn hier_task_output_args() {
    let e = elab(&format!(
        "{SUB}module top; dut d(); wire [7:0] w; initial d.u_sub.t(1, w); endmodule\n"
    ));
    e.assert_has("SM0018");
    let e = elab(&format!(
        "{SUB}module top; dut d(); reg [7:0] a, b; initial d.u_sub.t(1, a + b); endmodule\n"
    ));
    e.assert_has("SM0018");
    let e = elab(&format!(
        "{SUB}module top; dut d(); initial d.u_sub.t(1, d.u_sub.w); endmodule\n"
    ));
    e.assert_has("SM0018");
    let e = elab(&format!(
        "{SUB}module top; dut d(); reg [7:0] a; initial d.u_sub.t(1, a); endmodule\n"
    ));
    e.assert_clean();
}

/// §10.4、§10.3: 階層名の代入の左辺の種類 (手続きは変数、連続代入はネット)。
#[test]
fn hier_assignment_targets() {
    let e = elab(&format!(
        "{SUB}module top; dut d(); initial d.u_sub.w = 1; endmodule\n"
    ));
    e.assert_has("SM0018");
    let e = elab(&format!(
        "{SUB}module top; dut d(); assign d.u_sub.r = 1; endmodule\n"
    ));
    e.assert_has("SM0018");
    let e = elab(&format!(
        "{SUB}module top; dut d(); assign d.u_sub.w = 4'h3; endmodule\n"
    ));
    e.assert_clean();
}

/// 階層名の位置のキー: タスク呼び出しは文、関数呼び出しは式。
#[test]
fn site_keys() {
    let e = elab(&format!(
        "{SUB}module top; dut d(); reg [7:0] x; initial begin d.u_sub.t(x, x); x = d.u_sub.f(x); end endmodule\n"
    ));
    let d = e.assert_clean();
    let top = e.inst("top");
    let m = e.module_of(top);
    let (st, _) = m
        .stmts
        .iter_enumerated()
        .find(|(_, s)| matches!(s.kind, StmtKind::TaskCall { .. }))
        .unwrap();
    assert!(matches!(
        d.hier_target(top, SiteKey::TaskCall(st)),
        Some(HierTarget::Subr { .. })
    ));
    let (ce, _) = m
        .exprs
        .iter_enumerated()
        .find(|(_, x)| matches!(x.kind, ExprKind::Call { .. }))
        .unwrap();
    assert!(matches!(
        d.hier_target(top, SiteKey::Expr(ce)),
        Some(HierTarget::Subr { .. })
    ));
}

/// no-op のシステムタスク (`$fsdbDumpvars`) の引数は解決しない (`SM0114` も出さない)。
#[test]
fn noop_task_args_are_ignored() {
    let e = elab(
        "module leaf; endmodule\n\
         module top; leaf u(); initial begin $fsdbDumpvars(0, top); $fsdbDumpvars(0, top.u); end endmodule\n",
    );
    assert!(e.errors().is_empty(), "{}", e.dump());
    assert!(e.design.is_some());
}

/// 10: スコープ (インスタンス) を値の位置に書いた `$display(top.u1)` は `EL0009` で、`%m` を案内する
/// (§21.2.1.1)。
#[test]
fn scope_as_value_message() {
    let e = elab(
        "module leaf; endmodule\n\
         module top; leaf u1(); initial $display(top.u1); endmodule\n",
    );
    e.assert_has("EL0009");
    assert!(
        e.diags.iter().any(|d| d.message.contains("%m")),
        "{}",
        e.dump()
    );
}
