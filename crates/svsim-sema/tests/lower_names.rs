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

/// §6.10: 暗黙のネットは連結・複製・選択の中の識別子にも及ぶ (ポートの接続、ゲートの端子、連続代入の左辺)。
/// `default_nettype none` (§22.8) なら、どれも SM0005。
#[test]
fn implicit_nets_inside_expressions_6_10() {
    let child = "module c(inout [1:0] a, input b); endmodule\n";
    let cases: [(&str, &[&str]); 7] = [
        ("c u({n1, n2}, {n3});", &["n1", "n2", "n3"]),
        ("c u(.a({n1, {n2}}), .b((n3)));", &["n1", "n2", "n3"]),
        ("c u(, {2{n1}});", &["n1"]),
        ("wire [3:0] w; c u(, w[n1]);", &["n1"]),
        ("wire [3:0] w; c u(w[n1 +: 2], );", &["n1"]),
        ("and g(n1, {n2, n3}, {n4});", &["n1", "n2", "n3", "n4"]),
        ("assign {n1, {n2, n3}} = 3'b101;", &["n1", "n2", "n3"]),
    ];
    for (body, names) in cases {
        let l = lower(&format!("module m; {body} endmodule\n{child}"));
        l.assert_clean();
        for n in names {
            let (_, d) = l.decl(l.module("m"), n);
            assert!(d.implicit, "{body}: {n}");
            assert_eq!(d.ty, HirType::implicit());
        }
        let l = lower(&format!(
            "`default_nettype none\nmodule m; {} endmodule\n`default_nettype wire\n{child}",
            body.replace("wire [3:0] w;", "wire [3:0] w; wire k;")
        ));
        assert_eq!(l.errors(), vec!["SM0005"; names.len()], "{body}");
    }
    // 1 度作れば、後の参照は同じネット。
    let l = lower(&format!(
        "module m; wire y; c u({{n1, n1}}, n1); assign y = n1; endmodule\n{child}"
    ));
    l.assert_clean();
}

/// §6.10: 暗黙のネットにならない位置: 連続代入の右辺、パラメータの値、手続きの代入、演算子の式と
/// 呼び出しの引数 ([要VCS確認 V-71])、定数でなければならない位置 (複製の回数、部分選択の範囲・幅)。
#[test]
fn not_implicit_nets_6_10() {
    for body in [
        "wire y; assign y = {n1};",
        "wire y; assign {y} = n1;",
        "c #(.P({n1})) u();",
        "reg r; initial {r, n1} = 0;",
        "c u(, !n1);",
        "c u(, {~n1});",
        "c u(, $signed(n1));",
        "wire y; and g(y, ~n1);",
        "c u(, {n1{1'b0}});",
        "wire [3:0] w; c u(w[n1:0], );",
        "wire [3:0] w; c u(w[0 +: n1], );",
    ] {
        let l = lower(&format!(
            "module m; {body} endmodule\n\
             module c(inout [1:0] a, input b); parameter P = 1; endmodule\n"
        ));
        assert_eq!(l.errors(), vec!["SM0001"], "{body}");
    }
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

/// §13.3.1/§13.4.2 (M1-T10-fix major 1): automatic のタスク・関数の項目は階層名で参照できない
/// (SM0022)。自分自身の中からの階層名も禁止。static のものは良い。
#[test]
fn automatic_items_not_hierarchically_referenced() {
    let task = "task automatic t; reg x; begin : b reg y; x = 1; end endtask\n";
    for body in [
        "initial $display(t.x);",
        "initial t.x = 2;",
        "initial $display(t.b.y);",
    ] {
        let l = lower(&format!("module m; {task} {body} endmodule\n"));
        assert_eq!(l.errors(), vec!["SM0022"], "{body}");
    }
    // 自分自身の中から。
    let l = lower("module m; task automatic t; reg x; t.x = 1; endtask endmodule\n");
    assert_eq!(l.errors(), vec!["SM0022"]);
    // 単純名は良い。static のタスクの項目は階層名で参照できる。
    let l = lower(
        "module m; task automatic t; reg x; x = 1; endtask\n\
         task s; reg x; x = 1; endtask initial s.x = 2; endmodule\n",
    );
    l.assert_clean();
}

/// PLAN §10.4 (M1-T10-fix major 2): no-op のタスクの引数のモジュール名・インスタンス名・階層名を
/// 解決できなくても診断しない。
#[test]
fn noop_tasks_scope_args() {
    let l = lower(
        "module tb; child dut(); reg r;\n\
         initial begin\n\
           $fsdbDumpfile(\"a.fsdb\"); $fsdbDumpvars(0, tb); $fsdbDumpvars(0, dut);\n\
           $fsdbDumpvars(0, tb.dut.x); $vcdpluson(0, tb); $vcdplusoff(tb.dut); $fsdbDumpvars(r);\n\
         end\n\
         endmodule\n\
         module child; reg x; endmodule\n",
    );
    l.assert_clean();
}

/// §23.2.2.3 (M1-T10-fix minor 6): 変数の入力・双方向ポートは SystemVerilog (UN0216、M3)。
/// 変数の出力ポートは良い。
#[test]
fn variable_input_ports_are_sv() {
    for src in [
        "module m(input reg a); endmodule\n",
        "module m(input integer a); endmodule\n",
        "module m(a); input a; reg a; endmodule\n",
        "module m(a); reg a; input a; endmodule\n",
    ] {
        let l = lower(src);
        assert_eq!(l.errors(), vec!["UN0216"], "{src}");
        assert!(l.diags[0].message.contains("M3"));
    }
    let l = lower("module m(output reg a, output integer b); endmodule\n");
    l.assert_clean();
}

/// §6.20.1 (M1-T10-fix minor 7): 空の `#()` では本体の parameter を local にしない。
#[test]
fn empty_param_port_list() {
    let l = lower("module m #(); parameter B = 2; endmodule\n");
    l.assert_clean();
    let m = l.module("m");
    assert!(!m.has_param_port_list);
    assert_eq!(l.decl(m, "B").1.kind, DeclKind::Param { local: false });
}

/// M1-T10-fix minor 10: 宣言子・ポートが共有する型の部分の範囲は 1 回だけ下ろし、同じ式を指す。
#[test]
fn shared_range_lowered_once() {
    let l = lower(
        "module m(input [7:0] a, b); wire [3:0] c, d;\n\
         task t(input [5:0] x, y); ; endtask endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    for (p, q) in [("a", "b"), ("c", "d"), ("x", "y")] {
        let tp = l.decl(m, p).1.ty.packed.unwrap();
        let tq = l.decl(m, q).1.ty.packed.unwrap();
        assert_eq!(tp, tq, "{p} {q}");
    }
}

/// V-47 (M1-T10-fix minor 11): 関数・タスクの本体からモジュールの変数を宣言前に参照、暗黙のネットより
/// 前の使用は SM0002 ([要VCS確認 V-47])。
#[test]
fn forward_refs_v47() {
    let l = lower("module m; task t; x = 1; endtask reg x; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0002"]);
    let l = lower("module m; wire y; assign y = w; assign w = 1'b0; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0002"]);
    assert!(l.diags[0].message.contains("implicit"));
}

/// M1-T10-fix nit: インスタンスの添字 (パス 1 の名前の表とパス 2 の `instances`) が一致する
/// (両パスとも、モジュール名の無いインスタンス化を同じ条件で飛ばす)。
#[test]
fn instance_index_alignment() {
    let l = lower(
        "module tb; child u1(); child u2(); initial $display(u2.x); endmodule\n\
         module child; reg x; endmodule\n",
    );
    l.assert_clean();
    let m = l.module("tb");
    let k = m
        .exprs
        .iter()
        .find_map(|e| match &e.kind {
            ExprKind::HierName(p) => p.first_instance,
            _ => None,
        })
        .unwrap();
    assert_eq!(m.instances[k as usize].name.map(|s| l.name(s)), Some("u2"));
}

/// §23.9 (M1-T30 M-b): 内側のスコープで参照より後に宣言される同名の名前は、その位置ではまだ無いもの
/// として外側を探す。外側にも参照より前の宣言が無いときだけ R-5 の SM0002。
#[test]
fn later_inner_decl_falls_back_to_outer_23_9() {
    // 関数の戻り値・引数の範囲の `w` はモジュールの localparam (後の `input w` ではない)。
    let l = lower(
        "module m; localparam w = 8;\n\
         function [w-1:0] f; input [w-1:0] w; begin f = w; end endfunction\n\
         endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    let (lp, d) = l.decl(m, "w");
    assert!(matches!(d.kind, DeclKind::Param { .. }), "{:?}", d.kind);
    let refs = m
        .exprs
        .iter()
        .filter(|e| matches!(e.kind, ExprKind::Name(x) if x == lp))
        .count();
    assert_eq!(refs, 2, "the two ranges refer to the localparam");
    // 名前付きブロックの中の初期値: 後の同名の宣言ではなくモジュールの変数。
    let l =
        lower("module m; integer x; initial begin : b integer y = x; integer x; end endmodule\n");
    l.assert_clean();
    // 外側に無ければ従来どおり SM0002。
    let l = lower("module m; initial begin : b integer y = x; integer x; end endmodule\n");
    assert_eq!(l.errors(), vec!["SM0002"]);
    // 外側の宣言も参照より後なら SM0002 (R-5)。
    let l = lower(
        "module m; function [w-1:0] f; input [w-1:0] w; f = w; endfunction localparam w = 8; endmodule\n",
    );
    assert_eq!(l.errors(), vec!["SM0002", "SM0002"]);
}

/// §5.12 (M1-T30 M-c): 属性の値は定数式 (`attr_spec ::= attr_name [= constant_expression]`)。
/// パラメータ・リテラル・定数の演算は可。変数・ネットの参照は SM0107、未宣言の名前は SM0001。
#[test]
fn attribute_value_must_be_constant_5_12() {
    for src in [
        "module m; parameter P = 2; (* a = P + 1, b, c = \"s\" *) reg r; endmodule\n",
        "module m; localparam P = 2; initial begin (* full_case = P *) case (1) default: ; endcase end endmodule\n",
        "module m; reg [3:0] r; initial r = r + (* mode = 1 *) 1; endmodule\n",
        "module m; function f; input [1:0] i; parameter Q = 1; (* a = Q *) f = i; endfunction endmodule\n",
    ] {
        let l = lower(src);
        assert!(l.errors().is_empty(), "{src}: {:?}", l.errors());
    }
    let l = lower("module m; integer N; (* attr = N *) initial $display(N); endmodule\n");
    assert_eq!(l.errors(), vec!["SM0107"]);
    let l = lower("module m; wire w; (* attr = w + 1 *) reg r; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0107"]);
    let l = lower("module m; (* attr = nosuch *) reg r; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0001"]);
    // 関数の中の属性は関数のスコープで探す (引数は定数でない)。
    let l = lower("module m; function f; input i; (* a = i *) f = i; endfunction endmodule\n");
    assert_eq!(l.errors(), vec!["SM0107"]);
}
