//! 名前解決・前方参照・暗黙のネット・ポート・インスタンス (M1-T10、plan.md §4.1 R-5、test-plan TC44/TC61)。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;
use svsim_sema::hir::*;

/// 基本の形: ANSI ポート、パラメータ、変数、always、連続代入 (§23.2.2.2、§6.20、§10.3)。
#[test]
fn basic_module_shape() {
    let l = lower(
        "module m #(parameter W = 8) (input wire [W-1:0] a, output reg [W-1:0] q);\n\
         localparam L = W * 2;\n\
         wire [W-1:0] w = a;\n\
         integer i;\n\
         always @(posedge a[0]) q <= w;\n\
         assign w2 = a[0];\n\
         endmodule\n",
    );
    // w2 は暗黙のネット (§6.10)。
    l.assert_clean();
    let m = l.module("m");
    assert_eq!(m.port_style, PortStyle::Ansi);
    assert_eq!(m.ports.len(), 2);
    assert_eq!(m.ports[0].dir, PortDir::Input);
    assert_eq!(m.ports[1].dir, PortDir::Output);
    assert!(m.has_param_port_list);
    assert_eq!(m.params.len(), 2);
    let (_, w) = l.decl(m, "W");
    assert_eq!(w.kind, DeclKind::Param { local: false });
    let (_, lp) = l.decl(m, "L");
    assert_eq!(lp.kind, DeclKind::Param { local: true });
    let (_, a) = l.decl(m, "a");
    assert_eq!(a.kind, DeclKind::Net(NetKind::Wire));
    assert!(a.ty.packed.is_some());
    let (_, q) = l.decl(m, "q");
    assert_eq!(q.kind, DeclKind::Var);
    assert_eq!(q.ty.base, BaseType::Reg);
    let (_, wd) = l.decl(m, "w");
    assert!(wd.init.is_some(), "net declaration assignment §10.3.1");
    let (_, i) = l.decl(m, "i");
    assert_eq!(i.ty.base, BaseType::Integer);
    let (_, w2) = l.decl(m, "w2");
    assert!(w2.implicit);
    assert_eq!(w2.kind, DeclKind::Net(NetKind::Wire));
    assert_eq!(m.procs.len(), 1);
    assert_eq!(m.cont_assigns.len(), 1);
    match &st(m, m.procs[0].body).kind {
        StmtKind::Timed {
            control: Timing::Event(items),
            body,
        } => {
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].edge, Edge::Pos);
            assert!(matches!(
                st(m, *body).kind,
                StmtKind::Assign {
                    nonblocking: true,
                    ..
                }
            ));
        }
        k => panic!("{k:?}"),
    }
}

/// R-5: モジュールの末尾で定義した関数を上の always から呼べる。後で定義したモジュールを
/// インスタンス化できる。下向きの階層名は前方参照できる (エラボに回す)。
#[test]
fn forward_refs_allowed_r5() {
    let l = lower(
        "module tb;\n\
         reg [7:0] r;\n\
         always @(r) r = f(r);\n\
         initial $display(\"%d\", tb.dut.cnt);\n\
         initial tb.dut.drive(1);\n\
         child dut();\n\
         function [7:0] f(input [7:0] x); f = x + 1; endfunction\n\
         endmodule\n\
         module child; reg [3:0] cnt; task drive(input v); cnt = v; endtask endmodule\n",
    );
    l.assert_clean();
    let m = l.module("tb");
    let mut found_call = false;
    let mut found_hier = false;
    for e in m.exprs.iter() {
        match &e.kind {
            ExprKind::Call {
                callee: Callee::Subr(s),
                ..
            } => {
                assert_eq!(l.name(m.subrs[*s].name), "f");
                found_call = true;
            }
            ExprKind::HierName(p) => {
                assert_eq!(p.segs.len(), 3);
                assert_eq!(p.first_instance, None, "`tb` is the module's own name");
                found_hier = true;
            }
            _ => {}
        }
    }
    assert!(found_call && found_hier);
    // tb.dut.drive(1) はタスク呼び出しの文 (Callee::Hier)。
    assert!(m.stmts.iter().any(|s| matches!(
        &s.kind,
        StmtKind::TaskCall {
            callee: Callee::Hier(_),
            ..
        }
    )));
    assert_eq!(m.instances.len(), 1);
    assert_eq!(l.name(m.instances[0].module), "child");
}

/// `dut.x` (先頭がこのモジュールのインスタンス) は first_instance を持つ。
#[test]
fn hier_name_from_instance() {
    let l = lower(
        "module tb; child dut(); initial $display(dut.x); endmodule\n\
         module child; reg x; endmodule\n",
    );
    l.assert_clean();
    let m = l.module("tb");
    assert!(m.exprs.iter().any(|e| matches!(
        &e.kind,
        ExprKind::HierName(p) if p.first_instance == Some(0)
    )));
}

/// R-5: 変数・パラメータの宣言前の参照は SM0002。
#[test]
fn use_before_declaration_is_error_r5() {
    let l = lower("module m; initial x = 1; reg x; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0002"]);
    let l = lower("module m; reg [P-1:0] r; parameter P = 4; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0002"]);
    // 連続代入の右辺 (暗黙のネットの文脈ではない)。
    let l = lower("module m; wire y; assign y = w; wire w; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0002"]);
}

/// 未宣言の名前 (§23.9) は SM0001。
#[test]
fn undeclared_name() {
    let l = lower("module m; initial nope = 1; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0001"]);
    let l = lower("module m; initial t; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0008"]);
}

/// §6.10: ポートの接続と連続代入の左辺の未宣言の識別子は 1 ビットの暗黙のネット。
#[test]
fn implicit_nets_6_10() {
    let l = lower(
        "module m; child u(.a(n1), .b(n2)); assign n3 = n1; assign n4 = n2; endmodule\n\
         module child(input a, output b); assign b = a; endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    for n in ["n1", "n2", "n3", "n4"] {
        let (_, d) = l.decl(m, n);
        assert!(d.implicit, "{n}");
        assert_eq!(d.kind, DeclKind::Net(NetKind::Wire));
        assert_eq!(d.ty, HirType::implicit());
        assert_eq!(d.scope, MODULE_SCOPE);
    }
    // 位置指定の接続も同じ。
    let l = lower(
        "module m; child u(x, y); endmodule\n\
         module child(input a, output b); assign b = a; endmodule\n",
    );
    l.assert_clean();
    assert!(l.decl(l.module("m"), "x").1.implicit);
}

/// §22.8: `default_nettype` の型で暗黙のネットを作る。`none` なら SM0005。
#[test]
fn default_nettype_22_8() {
    let l = lower("`default_nettype tri\nmodule m; assign a = 1'b0; endmodule\n");
    l.assert_clean();
    let m = l.module("m");
    assert_eq!(l.decl(m, "a").1.kind, DeclKind::Net(NetKind::Tri));
    assert_eq!(m.default_nettype, NetTypeOrNone::Net(NetKind::Tri));

    let l = lower("`default_nettype none\nmodule m; assign a = 1'b0; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0005"]);
    let l = lower(
        "`default_nettype none\nmodule m; c u(.p(x)); endmodule\nmodule c(input wire p); endmodule\n",
    );
    assert_eq!(l.errors(), vec!["SM0005"]);
    // 型の無いポートも none ではエラー。
    let l = lower("`default_nettype none\nmodule m(input a); endmodule\n");
    assert_eq!(l.errors(), vec!["SM0010"]);
    let l = lower("`default_nettype none\nmodule m(input wire a); endmodule\n");
    l.assert_clean();
}

/// §6.10 / plan §4.1: 暗黙に宣言した後で同じ名前を明示的に宣言したら SM0004。
#[test]
fn implicit_then_explicit_is_redeclaration() {
    let l = lower("module m; assign w = 1'b1; wire w; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0004"]);
    let l = lower("module m; c u(.p(w)); wire w; endmodule\nmodule c(input p); endmodule\n");
    assert_eq!(l.errors(), vec!["SM0004"]);
}

/// §3.13: 同じスコープの再宣言は SM0003 (変数どうし、変数とタスク、ブロックと変数)。
#[test]
fn redeclaration_3_13() {
    let l = lower("module m; reg a; wire a; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0003"]);
    let l = lower("module m; reg t; task t; ; endtask endmodule\n");
    assert_eq!(l.errors(), vec!["SM0003"]);
    let l = lower("module m; reg b; initial begin : b end endmodule\n");
    assert_eq!(l.errors(), vec!["SM0003"]);
    let l = lower("module m; initial begin : blk reg x; integer x; end endmodule\n");
    assert_eq!(l.errors(), vec!["SM0003"]);
    // 別のスコープなら隠してよい (§23.9)。
    let l = lower("module m; reg x; initial begin : blk reg x; x = 1; end endmodule\n");
    l.assert_clean();
    // ANSI のポートの再宣言 (§23.2.2.2)。
    let l = lower("module m(input a); wire a; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0003"]);
}

/// §23.2.2.1: 非 ANSI のポート。方向の宣言とネット・変数の宣言は 1 つにまとめる (どちらの順でも)。
#[test]
fn non_ansi_ports_23_2_2_1() {
    let l = lower(
        "module m(a, q, .r(rr), {c, d});\n\
         input [3:0] a;\n\
         output [3:0] q; reg [3:0] q;\n\
         reg rr; output rr;\n\
         input c, d;\n\
         endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    assert_eq!(m.port_style, PortStyle::NonAnsi);
    assert_eq!(m.ports.len(), 4);
    let names: Vec<Option<&str>> = m.ports.iter().map(|p| p.name.map(|s| l.name(s))).collect();
    assert_eq!(names, vec![Some("a"), Some("q"), Some("r"), None]);
    assert_eq!(m.ports[1].dir, PortDir::Output);
    let (qid, q) = l.decl(m, "q");
    assert_eq!(m.ports[1].decl, Some(qid));
    assert_eq!(q.kind, DeclKind::Var);
    assert_eq!(q.ty.base, BaseType::Reg);
    match &q.role {
        DeclRole::Port { dir, port_ty, .. } => {
            assert_eq!(*dir, PortDir::Output);
            assert!(port_ty.as_ref().is_some_and(|t| t.packed.is_some()));
        }
        r => panic!("{r:?}"),
    }
    let (_, rr) = l.decl(m, "rr");
    assert_eq!(rr.kind, DeclKind::Var);
    assert!(matches!(
        rr.role,
        DeclRole::Port {
            dir: PortDir::Output,
            ..
        }
    ));
    let (_, a) = l.decl(m, "a");
    assert_eq!(a.kind, DeclKind::Net(NetKind::Wire));
    assert!(matches!(
        ek(m, m.ports[3].expr.unwrap()),
        ExprKind::Concat(_)
    ));
}

/// §23.2.2.1: 並びの名前に方向の宣言が無い、方向の宣言が並びに無い、は SM0010。
#[test]
fn non_ansi_port_errors() {
    let l = lower("module m(a, b); input a; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0010"]);
    let l = lower("module m(a); input a; output b; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0010"]);
    let l = lower("module m; input a; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0010"]);
    let l = lower("module m(input a); input b; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0010"]);
    // ポート宣言とネット宣言の両方に型を書いたら再宣言。
    let l = lower("module m(a); input wire a; wire a; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0003"]);
}

/// §23.2.2.3: ANSI のポートの方向と型の引き継ぎ。
#[test]
fn ansi_inheritance_23_2_2_3() {
    let l = lower("module m(input signed [7:0] a, b, output reg c, d); endmodule\n");
    l.assert_clean();
    let m = l.module("m");
    let (_, b) = l.decl(m, "b");
    assert_eq!(b.kind, DeclKind::Net(NetKind::Wire));
    assert_eq!(b.ty.signing, Some(true));
    assert!(b.ty.packed.is_some());
    let (_, d) = l.decl(m, "d");
    assert_eq!(d.kind, DeclKind::Var);
    assert!(matches!(
        d.role,
        DeclRole::Port {
            dir: PortDir::Output,
            ..
        }
    ));
}

/// §9.3.4、§23.6: 名前付きブロックのスコープ。モジュールの中の `blk.x` は宣言に解決する。
#[test]
fn named_block_scopes() {
    let l = lower(
        "module m;\n\
         initial begin : outer\n\
           reg x;\n\
           begin : inner reg y; y = x; end\n\
           x = inner.y;\n\
         end\n\
         initial $display(outer.inner.y);\n\
         endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    let (yid, y) = l.decl(m, "y");
    let sc = &m.scopes[y.scope];
    assert_eq!(sc.kind, ScopeKind::Block { fork: false });
    assert_eq!(sc.name.map(|s| l.name(s)), Some("inner"));
    let names_to_y = m
        .exprs
        .iter()
        .filter(|e| e.kind == ExprKind::Name(yid))
        .count();
    assert_eq!(names_to_y, 3, "y = x, inner.y, outer.inner.y");
    assert!(
        m.lookup(MODULE_SCOPE, l.interner.get("outer").unwrap())
            .is_some()
    );
}

/// §13.4.1: 関数の中の関数名は戻り値の変数、`f(...)` は再帰呼び出し。automatic の宣言の寿命。
#[test]
fn function_return_and_recursion_13_4() {
    let l = lower(
        "module m;\n\
         function automatic integer fact(input integer n);\n\
           begin : b integer t; t = n; fact = (n <= 1) ? 1 : t * fact(n - 1); end\n\
         endfunction\n\
         initial $display(fact(5));\n\
         endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    assert_eq!(m.subrs.len(), 1);
    let s = &m.subrs[SubrId::from_u32(0)];
    assert_eq!(s.kind, SubrKind::Function);
    assert_eq!(s.lifetime, Lifetime::Automatic);
    assert_eq!(s.args.len(), 1);
    let ret = s.ret.unwrap();
    assert_eq!(m.decls[ret].ty.base, BaseType::Integer);
    assert_eq!(m.decls[ret].role, DeclRole::SubrReturn(SubrId::from_u32(0)));
    assert_eq!(m.decls[ret].lifetime, Lifetime::Automatic);
    let (_, t) = l.decl(m, "t");
    assert_eq!(
        t.lifetime,
        Lifetime::Automatic,
        "block inside automatic function"
    );
    let calls = m
        .exprs
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                ExprKind::Call {
                    callee: Callee::Subr(_),
                    ..
                }
            )
        })
        .count();
    assert_eq!(calls, 2);
    assert!(m.exprs.iter().any(|e| e.kind == ExprKind::Name(ret)));
}

/// 旧形式の引数 (1364-2005 A.2.6/A.2.7)。
#[test]
fn old_style_args() {
    let l = lower(
        "module m;\n\
         task t; input [3:0] a; output reg [3:0] b; inout c; reg tmp; begin tmp = c; b = a; end endtask\n\
         function [3:0] f; input [3:0] x; f = x; endfunction\n\
         endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    let t = &m.subrs[SubrId::from_u32(0)];
    let dirs: Vec<PortDir> = t
        .args
        .iter()
        .map(|d| match m.decls[*d].role {
            DeclRole::SubrArg { dir, .. } => dir,
            _ => panic!(),
        })
        .collect();
    assert_eq!(dirs, vec![PortDir::Input, PortDir::Output, PortDir::Inout]);
    assert_eq!(t.lifetime, Lifetime::Static);
    assert_eq!(l.decl(m, "tmp").1.lifetime, Lifetime::Static);
}

/// §3.13: 同じ名前のモジュールの 2 つ目の定義は SM0006。
#[test]
fn duplicate_module() {
    let l = lower_files(&[
        ("a.v", "module m; endmodule\n"),
        ("b.v", "module m; endmodule\n"),
    ]);
    assert_eq!(l.errors(), vec!["SM0006"]);
    assert_eq!(l.hir.modules.len(), 1);
}

/// STATUS 2026-12-06 の申し送り: モジュールとして解決するインスタンスに名前が無い・遅延・強度は
/// SM0011 (A.4.1.1)。解決できない名前 (UDP かもしれない) は sema では検査しない。
#[test]
fn instance_udp_forms() {
    let l = lower("module m; c (a); endmodule\nmodule c(input p); endmodule\n");
    assert_eq!(l.errors(), vec!["SM0011"]);
    // モジュール直下の `t(a);` も同じ (パーサは名前の無いインスタンスとして読む)。
    let l = lower("module m; reg a; c(a); endmodule\nmodule c(input p); endmodule\n");
    assert_eq!(l.errors(), vec!["SM0011"]);
    let l = lower("module m; c #5 u(a); endmodule\nmodule c(input p); endmodule\n");
    assert_eq!(l.errors(), vec!["SM0011"]);
    let l = lower("module m; c (strong0, weak1) u(a); endmodule\nmodule c(input p); endmodule\n");
    assert_eq!(l.errors(), vec!["SM0011"]);
    // 未定義の名前: sema は何も言わない (エラボが未定義のモジュールとして扱う)。
    let l = lower("module m; udp1 (a, b); endmodule\n");
    l.assert_clean();
    let m = l.module("m");
    assert_eq!(m.instances[0].name, None);
    assert!(m.instances[0].udp_only_form().is_some());
}

/// §23.3.2: 位置指定と名前付きの混在、同じポートの 2 回の接続は SM0012。
#[test]
fn connection_lists_23_3_2() {
    let child = "module c(input a, input b); endmodule\n";
    let l = lower(&format!(
        "module m; reg x, y; c u(x, .b(y)); endmodule\n{child}"
    ));
    assert_eq!(l.errors(), vec!["SM0012"]);
    let l = lower(&format!(
        "module m; reg x, y; c u(.a(x), .a(y)); endmodule\n{child}"
    ));
    assert_eq!(l.errors(), vec!["SM0012"]);
    let l = lower(&format!(
        "module m; reg x; c #(.W(1)) u(.a(x), .b()); endmodule\n{child}"
    ));
    l.assert_clean();
    let m = l.module("m");
    match &m.instances[0].ports {
        Conns::Named(v) => {
            assert_eq!(v.len(), 2);
            assert!(v[1].expr.is_none());
        }
        c => panic!("{c:?}"),
    }
    assert!(matches!(m.instances[0].params, Some(Conns::Named(_))));
}

/// §5.6.1: エスケープ識別子 `\a ` は `a` と同じ。
#[test]
fn escaped_identifier_5_6_1() {
    let l = lower("module m; reg \\x ; initial x = 1; endmodule\n");
    l.assert_clean();
}

/// §6.20.1: ヘッダにパラメータの並びがあれば本体の `parameter` は localparam。
#[test]
fn body_parameter_becomes_local_6_20_1() {
    let l = lower("module m #(parameter A = 1); parameter B = 2; endmodule\n");
    l.assert_clean();
    let m = l.module("m");
    assert_eq!(l.decl(m, "B").1.kind, DeclKind::Param { local: true });
    let l = lower("module m; parameter B = 2; endmodule\n");
    assert_eq!(
        l.decl(l.module("m"), "B").1.kind,
        DeclKind::Param { local: false }
    );
}

/// §22.7: `timescale はモジュールに写す。
#[test]
fn timescale_is_recorded() {
    let l = lower("`timescale 1ns/10ps\nmodule m; endmodule\nmodule n; endmodule\n");
    l.assert_clean();
    let ts = l.module("m").timescale.unwrap();
    assert_eq!(ts.unit, svsim_mir::TimeExp(-9));
    assert_eq!(ts.precision, svsim_mir::TimeExp(-11));
    let l = lower("module m; endmodule\n`timescale 1us/1ns\nmodule n; endmodule\n");
    assert!(l.module("m").timescale.is_none());
    assert!(l.module("n").timescale.is_some());
}

/// 値として使えない名前 (SM0007)。
#[test]
fn not_a_value() {
    let l = lower("module m; reg x; task t; ; endtask initial x = t; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0007"]);
}
