//! モジュールのパースのテスト (IEEE 1800-2023 §23, §27〜§30, §13、M1-T6b、test-plan M1-TC26)。
//!
//! ゴールドは CST の S 式 (`SyntaxTree::to_sexpr`)。モジュール項目の中の文は `parser/stmt.rs` が読む
//! (M1-T6a と並行して書いたテストは文の中身の形を固定しない。文のノードが 1 つあり、その綴りが
//! 入力どおりで、診断が無いことだけを見る)。T6a と結合した後の `initial`/`always`/関数・タスクの本体の
//! 形は [`integrated_bodies_gold`] で固定する (M1-T6c)。エラー回復のゴールドは `tests/recovery.rs`、
//! 深い入れ子は `tests/nesting.rs`。
//!
//! ゴールドの略記 ([`g`]): `$N` = `(LiteralExpr UnsizedDecimal)`、`$I` = `(NameExpr Ident)`、
//! `$R` = `(Range '[' $N ':' $N ']')`。

mod common;

use common::*;
use svsim_common::diag::DiagSink;
use svsim_syntax::ast::AstNode;
use svsim_syntax::ast::expr::Expr;
use svsim_syntax::ast::module::{
    Connection, Direction, FunctionDecl, ModuleDecl, ModuleItem, SourceText, TaskDecl,
};
use svsim_syntax::keywords::{Keyword, KeywordVersion};
use svsim_syntax::parser::{ParseOptions, PreprocessedTokens, parse_file};
use svsim_syntax::syntax_kind::SyntaxKind;

// ------------------------------------------------------------------------------------------------
// 補助
// ------------------------------------------------------------------------------------------------

/// ゴールドの略記を展開する。
fn g(s: &str) -> String {
    s.replace("$R", "(Range '[' $N ':' $N ']')")
        .replace("$N", "(LiteralExpr UnsizedDecimal)")
        .replace("$I", "(NameExpr Ident)")
}

/// ファイル全体を `parse_file` でパースする (ロスレスを確かめる)。
fn parse_ver(src: &str, ver: KeywordVersion) -> Parsed {
    let (sm, file, ts) = lex(src, ver);
    let mut d = DiagSink::new();
    let tree = parse_file(
        PreprocessedTokens { file, tokens: &ts },
        &ParseOptions {
            keyword_version: ver,
            ..ParseOptions::default()
        },
        &mut d,
    );
    let out = Parsed {
        sm,
        file,
        tree,
        diags: d.diagnostics().to_vec(),
    };
    out.assert_lossless(src);
    out
}

/// Verilog (1364-2005) のキーワード表でパースする。
fn parse_v(src: &str) -> Parsed {
    parse_ver(src, V)
}

/// SystemVerilog (1800-2023) のキーワード表でパースする。
fn parse_sv(src: &str) -> Parsed {
    parse_ver(src, SV)
}

/// 診断が無いこと (`SY`・`UN` とも 0 件)。
fn assert_clean(out: &Parsed, src: &str) {
    assert!(out.diags.is_empty(), "{src}: {:?}", out.diags);
}

/// ファイル全体の根の子 (Eof を除く) の S 式 (診断なし)。
fn file_gold(src: &str) -> String {
    let out = parse_v(src);
    assert_clean(&out, src);
    out.items()
}

/// 最初のモジュールの子ノードの S 式を空白区切りで。
fn module_child_nodes(out: &Parsed) -> String {
    let m = out
        .tree
        .root()
        .child_of_kind(SyntaxKind::ModuleDecl)
        .expect("no module");
    m.child_nodes()
        .map(|n| out.tree.to_sexpr(n.id()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `item` をモジュール `module m; ... endmodule` の本体に置いてパースし、モジュールの子ノードの
/// S 式を返す (診断なし)。
fn item_gold(item: &str) -> String {
    let src = format!("module m;\n{item}\nendmodule\n");
    let out = parse_v(&src);
    assert_clean(&out, &src);
    let m = out.tree.root().child_nodes().next().unwrap();
    assert_eq!(m.kind(), SyntaxKind::ModuleDecl, "{}", out.sexpr());
    assert!(!m.has_error(), "{src}: {}", out.sexpr());
    module_child_nodes(&out)
}

/// 本体に文を含む項目 (`initial` 等) を読み、文の綴りが `stmt` であること・診断が無いことを確かめる。
/// 文のノードの形 (stmt.rs、M1-T6a) は見ない。
fn assert_stmt_child(out: &Parsed, node: svsim_syntax::cst::NodeRef<'_>, stmt: &str) {
    let kids: Vec<_> = node.child_nodes().collect();
    let last = kids.last().expect("statement node");
    let text = String::from_utf8(last.text(&out.sm)).unwrap();
    assert_eq!(text.trim(), stmt);
}

// ------------------------------------------------------------------------------------------------
// モジュールの宣言とポート (§23.2)
// ------------------------------------------------------------------------------------------------

#[test]
fn module_and_macromodule() {
    // §23.2 module_declaration: module / macromodule、ポートなし、空のポートの並び。
    assert_eq!(
        file_gold("module m; endmodule"),
        "(ModuleDecl module Ident ';' endmodule)"
    );
    assert_eq!(
        file_gold("macromodule m; endmodule"),
        "(ModuleDecl macromodule Ident ';' endmodule)"
    );
    assert_eq!(
        file_gold("module m(); endmodule"),
        "(ModuleDecl module Ident (PortList '(' ')') ';' endmodule)"
    );
    assert_eq!(
        file_gold("module a; endmodule\nmodule b; endmodule"),
        "(ModuleDecl module Ident ';' endmodule) (ModuleDecl module Ident ';' endmodule)"
    );
    // エスケープ識別子の名前 (§5.6.1)
    assert_eq!(
        file_gold("module \\m+1 ; endmodule"),
        "(ModuleDecl module EscapedIdent ';' endmodule)"
    );
}

#[test]
fn ansi_ports_gold() {
    // §23.2.2.2 ANSI 形式。方向・型を省いた `b` は前を引き継ぐ (§23.2.2.3)。
    assert_eq!(
        file_gold("module m(input wire [7:0] a, b, output reg c, inout d); endmodule"),
        g("(ModuleDecl module Ident (PortList '(' \
           (AnsiPort input wire (DataType $R) Ident) ',' \
           (AnsiPort Ident) ',' \
           (AnsiPort output (DataType reg) Ident) ',' \
           (AnsiPort inout Ident) ')') ';' endmodule)")
    );
    // 符号・integer・初期値 (1364-2005 A.2.1.2 の `output reg a = 0`)・unpacked 次元
    assert_eq!(
        file_gold(
            "module m(input signed [3:0] a, output integer i, output reg [1:0] q = 0, input w [0:3]); endmodule"
        ),
        g("(ModuleDecl module Ident (PortList '(' \
           (AnsiPort input (DataType signed $R) Ident) ',' \
           (AnsiPort output (DataType integer) Ident) ',' \
           (AnsiPort output (DataType reg $R) Ident '=' $N) ',' \
           (AnsiPort input Ident $R) ')') ';' endmodule)")
    );
}

#[test]
fn non_ansi_ports_gold() {
    // §23.2.2.1 非 ANSI 形式: 名前、部分選択、明示的な名前、連結、空のポート。本体の宣言。
    assert_eq!(
        file_gold(
            "module m(a, b[3:0], .c(d), {e, f}, ); input a; output [3:0] b; inout wire c, d; endmodule"
        ),
        g("(ModuleDecl module Ident (PortList '(' \
           (Port $I) ',' \
           (Port (PartSelectExpr $I '[' $N ':' $N ']')) ',' \
           (Port '.' Ident '(' $I ')') ',' \
           (Port (ConcatExpr '{' $I ',' $I '}')) ',' \
           (Port) ')') ';' \
           (PortDecl input (Declarator Ident) ';') \
           (PortDecl output (DataType $R) (Declarator Ident) ';') \
           (PortDecl inout wire (Declarator Ident) ',' (Declarator Ident) ';') \
           endmodule)")
    );
    // `output reg [7:0] q = 0;` (§23.2.2.1、変数のポートの初期値)
    assert_eq!(
        item_gold("output reg [7:0] q = 0;"),
        g("(PortDecl output (DataType reg $R) (Declarator Ident '=' $N) ';')")
    );
}

#[test]
fn header_parameters_gold() {
    // §23.2 / A.1.3 parameter_port_list (中身は types.rs の ParamPortList)
    assert_eq!(
        file_gold("module m #(parameter W = 8, localparam X = 1) (input [W-1:0] a); endmodule"),
        g("(ModuleDecl module Ident \
           (ParamPortList '#' '(' (ParamDecl parameter (Declarator Ident '=' $N)) ',' \
           (ParamDecl localparam (Declarator Ident '=' $N)) ')') \
           (PortList '(' (AnsiPort input (DataType (Range '[' (BinaryExpr $I '-' $N) ':' $N ']')) Ident) ')') \
           ';' endmodule)")
    );
    // 本体の parameter (§6.20)
    assert_eq!(
        item_gold("parameter W = 8, D = W*2;"),
        g(
            "(ParamDecl parameter (Declarator Ident '=' $N) ',' (Declarator Ident '=' (BinaryExpr $I '*' $N)) ';')"
        )
    );
}

/// A.1.3 parameter_port_declaration (M1-T30 S-a): `parameter`/`localparam` を省いた要素は
/// `data_type list_of_param_assignments` で、暗黙の型 (符号・範囲だけ) は誤り。
#[test]
fn param_port_omitted_keyword_a_1_3() {
    // 合法: 先頭の型なし、明示した型、`parameter` の後の暗黙の型と続きの名前、型を変える要素
    for src in [
        "module m #(A = 1, B = 2); endmodule",
        "module m #(integer A = 1); endmodule",
        "module m #(parameter real A = 1.0, integer B = 2); endmodule",
        "module m #(parameter [7:0] A = 1, B = 2); endmodule",
        "module m #(parameter signed A = 1, localparam signed [3:0] B = 2); endmodule",
        "module m #(A = 1, reg [7:0] B = 2); endmodule",
    ] {
        assert_clean(&parse_v(src), src);
    }
    // 不正: キーワードを省いて暗黙の型
    for src in [
        "module m #([7:0] A = 1); endmodule",
        "module m #(signed A = 1); endmodule",
        "module m #(unsigned [3:0] A = 1); endmodule",
        "module m #(parameter real A = 1.0, signed B = 2); endmodule",
        "module m #(A = 1, [3:0] B = 2); endmodule",
    ] {
        let out = parse_v(src);
        let codes: Vec<_> = out
            .diags
            .iter()
            .filter_map(|d| d.code)
            .map(|c| c.0)
            .collect();
        assert_eq!(codes, ["SY0001"], "{src}: {:?}", out.diags);
    }
}

#[test]
fn module_views() {
    // ast/module.rs のビュー
    let src = "module top #(parameter W = 4) (input wire [W-1:0] a, output b); wire x; endmodule\n\
               macromodule n(a, .b(c)); input a; endmodule";
    let out = parse_v(src);
    assert_clean(&out, src);
    let st = SourceText::cast(out.tree.root()).unwrap();
    let mods: Vec<ModuleDecl<'_>> = st.modules().collect();
    assert_eq!(mods.len(), 2);
    let m = mods[0];
    assert_eq!(m.name().unwrap().text(&out.sm), b"top");
    assert!(!m.is_macromodule());
    assert_eq!(m.param_ports().unwrap().decls().count(), 1);
    let ports = m.ports().unwrap();
    assert!(ports.is_ansi());
    let ap: Vec<_> = ports.ansi_ports().collect();
    assert_eq!(ap.len(), 2);
    assert_eq!(ap[0].direction(), Some(Direction::Input));
    assert_eq!(ap[0].net_type(), Some(Keyword::Wire));
    assert_eq!(ap[0].data_type().unwrap().ranges().count(), 1);
    assert_eq!(ap[0].name().unwrap().text(&out.sm), b"a");
    assert_eq!(ap[1].direction(), Some(Direction::Output));
    assert!(ap[1].data_type().is_none());
    let items: Vec<_> = m.items().collect();
    assert_eq!(items.len(), 1);
    assert!(matches!(items[0], ModuleItem::NetDecl(_)));

    let n = mods[1];
    assert!(n.is_macromodule());
    let ports = n.ports().unwrap();
    assert!(!ports.is_ansi());
    let ps: Vec<_> = ports.ports().collect();
    assert_eq!(ps.len(), 2);
    assert!(ps[0].explicit_name().is_none());
    assert!(matches!(ps[0].expr(), Some(Expr::Name(_))));
    assert_eq!(ps[1].explicit_name().unwrap().text(&out.sm), b"b");
    let ModuleItem::PortDecl(pd) = n.items().next().unwrap() else {
        panic!("PortDecl")
    };
    assert_eq!(pd.direction(), Some(Direction::Input));
    assert_eq!(pd.declarators().count(), 1);
}

// ------------------------------------------------------------------------------------------------
// 宣言・連続代入・initial/always (§6, §10.3, §9.2)
// ------------------------------------------------------------------------------------------------

#[test]
fn declarations_in_module() {
    // §6.7, §6.8 (宣言は types.rs) と §27.4 genvar
    assert_eq!(
        item_gold("wire [3:0] w = a & b;\nreg r;\ninteger i;\ngenvar k;"),
        g(
            "(NetDecl wire (DataType $R) (Declarator Ident '=' (BinaryExpr $I '&' $I)) ';') \
           (VarDecl (DataType reg) (Declarator Ident) ';') \
           (VarDecl (DataType integer) (Declarator Ident) ';') \
           (GenvarDecl genvar Ident ';')"
        )
    );
}

#[test]
fn continuous_assign_gold() {
    // §10.3 continuous_assign: 複数の代入、遅延、駆動強度 (構文のみ M2)、連結の左辺
    assert_eq!(
        item_gold("assign a = b, c = d;"),
        g("(ContinuousAssign assign (NetAssign $I '=' $I) ',' (NetAssign $I '=' $I) ';')")
    );
    assert_eq!(
        item_gold("assign #1 {x, y[0]} = a + b;"),
        g("(ContinuousAssign assign (Delay '#' $N) \
           (NetAssign (ConcatExpr '{' $I ',' (IndexExpr $I '[' $N ']') '}') '=' (BinaryExpr $I '+' $I)) ';')")
    );
    assert_eq!(
        item_gold("assign (strong0, weak1) w = a;"),
        g(
            "(ContinuousAssign assign (DriveStrength '(' strong0 ',' weak1 ')') (NetAssign $I '=' $I) ';')"
        )
    );
    let src = "module m; assign a = b, c = d; endmodule";
    let out = parse_v(src);
    let ModuleItem::ContinuousAssign(ca) = ModuleDecl::cast(out.first())
        .unwrap()
        .items()
        .next()
        .unwrap()
    else {
        panic!()
    };
    let assigns: Vec<_> = ca.assigns().collect();
    assert_eq!(assigns.len(), 2);
    assert!(matches!(assigns[1].lhs(), Some(Expr::Name(_))));
    assert!(matches!(assigns[1].rhs(), Some(Expr::Name(_))));
}

#[test]
fn initial_and_always() {
    // §9.2.1 initial、§9.2.2 always。本体の文は stmt.rs (形はここでは見ない)。
    let src = "module m;\n\
               initial begin a = 1; #5 a = 0; end\n\
               always @(posedge clk) q <= d;\n\
               initial $display(\"x\");\n\
               always #5 clk = ~clk;\n\
               endmodule";
    let out = parse_v(src);
    assert_clean(&out, src);
    let m = ModuleDecl::cast(out.first()).unwrap();
    let items: Vec<_> = m.items().collect();
    assert_eq!(items.len(), 4);
    let want = [
        (
            SyntaxKind::InitialConstruct,
            "initial",
            "begin a = 1; #5 a = 0; end",
        ),
        (
            SyntaxKind::AlwaysConstruct,
            "always",
            "@(posedge clk) q <= d;",
        ),
        (SyntaxKind::InitialConstruct, "initial", "$display(\"x\");"),
        (SyntaxKind::AlwaysConstruct, "always", "#5 clk = ~clk;"),
    ];
    for (item, (kind, kw, stmt)) in items.iter().zip(want) {
        assert_eq!(item.kind(), kind);
        let n = item.syntax();
        assert_eq!(
            n.child_tokens().next().unwrap().text(&out.sm),
            kw.as_bytes()
        );
        assert_eq!(n.child_nodes().count(), 1, "{}", out.tree.to_sexpr(n.id()));
        assert_stmt_child(&out, n, stmt);
    }
}

// ------------------------------------------------------------------------------------------------
// インスタンス (§23.3)
// ------------------------------------------------------------------------------------------------

#[test]
fn instances_gold() {
    // §23.3.2.1 順序の接続、空の接続、§23.3.2.2 名前付きの接続、`.a()`、複数のインスタンス
    assert_eq!(
        item_gold("foo u1 (a, , b), u2 (.x(y), .z()), u3 ();"),
        g("(ModuleInstantiation Ident \
           (HierInstance Ident '(' (OrderedConnection $I) ',' (OrderedConnection) ',' (OrderedConnection $I) ')') ',' \
           (HierInstance Ident '(' (NamedConnection '.' Ident '(' $I ')') ',' (NamedConnection '.' Ident '(' ')') ')') ',' \
           (HierInstance Ident '(' ')') ';')")
    );
    // §23.10.2 パラメータの上書き (順序・名前付き・min:typ:max)
    assert_eq!(
        item_gold("foo #(4, 1:2:3) u (a);"),
        g("(ModuleInstantiation Ident \
           (ParamValueAssign '#' '(' (OrderedConnection $N) ',' (OrderedConnection (MinTypMaxExpr $N ':' $N ':' $N)) ')') \
           (HierInstance Ident '(' (OrderedConnection $I) ')') ';')")
    );
    assert_eq!(
        item_gold("foo #(.W(4), .D()) u (.a(x[3:0]));"),
        g("(ModuleInstantiation Ident \
           (ParamValueAssign '#' '(' (NamedConnection '.' Ident '(' $N ')') ',' (NamedConnection '.' Ident '(' ')') ')') \
           (HierInstance Ident '(' (NamedConnection '.' Ident '(' (PartSelectExpr $I '[' $N ':' $N ']') ')') ')') ';')")
    );
    // 式の接続、属性付きの接続 (A.4.1.1 `{attribute_instance}`、意味は無視)
    assert_eq!(
        item_gold("foo u ((* a *) .p(x + 1), {y, z});"),
        g("(ModuleInstantiation Ident (HierInstance Ident '(' \
           (NamedConnection (Attribute '(' '*' (AttrSpec Ident) '*' ')') '.' Ident '(' (BinaryExpr $I '+' $N) ')') ',' \
           (OrderedConnection (ConcatExpr '{' $I ',' $I '}')) ')') ';')")
    );
}

#[test]
fn instance_array_gold() {
    // §23.3.3.5 インスタンスの配列 (Verilog-2001。構文のみ、M2)
    assert_eq!(
        item_gold("foo u [3:0] (.a(x));"),
        g(
            "(ModuleInstantiation Ident (HierInstance Ident (InstanceArray $R) '(' \
           (NamedConnection '.' Ident '(' $I ')') ')') ';')"
        )
    );
}

#[test]
fn instance_views() {
    let src = "module m; foo #(.W(8)) u1 (a, , .b(c)), u2 [1:0] (); endmodule";
    let out = parse_v(src);
    assert_clean(&out, src);
    let ModuleItem::ModuleInstantiation(mi) = ModuleDecl::cast(out.first())
        .unwrap()
        .items()
        .next()
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(mi.module_name().unwrap().text(&out.sm), b"foo");
    let pv: Vec<_> = mi.param_values().unwrap().connections().collect();
    assert_eq!(pv.len(), 1);
    let Connection::Named(w) = pv[0] else {
        panic!()
    };
    assert_eq!(w.name().unwrap().text(&out.sm), b"W");
    assert!(matches!(w.expr(), Some(Expr::Literal(_))));
    let insts: Vec<_> = mi.instances().collect();
    assert_eq!(insts.len(), 2);
    assert_eq!(insts[0].name().unwrap().text(&out.sm), b"u1");
    assert!(insts[0].array().is_none());
    let conns: Vec<_> = insts[0].connections().collect();
    assert_eq!(conns.len(), 3);
    let Connection::Ordered(c1) = conns[1] else {
        panic!()
    };
    assert!(c1.is_empty());
    let Connection::Named(c2) = conns[2] else {
        panic!()
    };
    assert_eq!(c2.name().unwrap().text(&out.sm), b"b");
    assert!(!c2.is_unsupported());
    assert_eq!(insts[1].array().unwrap().ranges().count(), 1);
    assert_eq!(insts[1].connections().count(), 0);
}

// ------------------------------------------------------------------------------------------------
// 関数・タスク (§13)
// ------------------------------------------------------------------------------------------------

#[test]
fn function_old_style() {
    // §13.4 旧形式: `function [7:0] f; input [7:0] a; reg t; <文> endfunction`
    let src = "module m;\nfunction [7:0] f;\n  input [7:0] a;\n  reg t;\n  begin f = a; end\nendfunction\nendmodule";
    let out = parse_v(src);
    assert_clean(&out, src);
    let ModuleItem::FunctionDecl(f) = ModuleDecl::cast(out.first())
        .unwrap()
        .items()
        .next()
        .unwrap()
    else {
        panic!()
    };
    let n = f.syntax();
    // 文 (最後の子ノード) を除いた形
    let kids: Vec<_> = n.child_nodes().collect();
    let head: Vec<_> = kids[..kids.len() - 1]
        .iter()
        .map(|k| out.tree.to_sexpr(k.id()))
        .collect();
    assert_eq!(
        head.join(" "),
        g(
            "(DataType $R) (PortDecl input (DataType $R) (Declarator Ident) ';') (VarDecl (DataType reg) (Declarator Ident) ';')"
        )
    );
    assert_stmt_child(&out, n, "begin f = a; end");
    let toks: Vec<_> = n.child_tokens().map(|t| t.text(&out.sm).to_vec()).collect();
    assert_eq!(toks, [&b"function"[..], b"f", b";", b"endfunction"]);
    assert_eq!(f.name().unwrap().text(&out.sm), b"f");
    assert!(!f.is_automatic());
    assert_eq!(f.return_type().unwrap().ranges().count(), 1);
    assert!(f.ports().is_none());
    assert_eq!(f.decls().count(), 2);
}

#[test]
fn function_ansi_and_signed() {
    // §13.4 `function automatic integer f(input integer n);`、`function signed [3:0] g`
    let src = "module m;\n\
               function automatic integer f(input integer n, input [3:0] a, b);\n  f = n;\nendfunction\n\
               function signed [3:0] g;\n  input x;\n  g = x;\nendfunction\n\
               endmodule";
    let out = parse_v(src);
    assert_clean(&out, src);
    let fs: Vec<FunctionDecl<'_>> = ModuleDecl::cast(out.first())
        .unwrap()
        .items()
        .filter_map(|i| match i {
            ModuleItem::FunctionDecl(f) => Some(f),
            _ => None,
        })
        .collect();
    assert_eq!(fs.len(), 2);
    let f = fs[0];
    assert!(f.is_automatic());
    assert_eq!(f.return_type().unwrap().keyword(), Some(Keyword::Integer));
    assert_eq!(
        out.tree.to_sexpr(f.ports().unwrap().syntax().id()),
        g(
            "(TfPortList '(' (TfPortItem input (DataType integer) Ident) ',' \
           (TfPortItem input (DataType $R) Ident) ',' (TfPortItem Ident) ')')"
        )
    );
    let items: Vec<_> = f.ports().unwrap().items().collect();
    assert_eq!(items[0].direction(), Some(Direction::Input));
    assert_eq!(items[2].direction(), None);
    assert_eq!(items[2].name().unwrap().text(&out.sm), b"b");
    assert_stmt_child(&out, f.syntax(), "f = n;");
    let g2 = fs[1];
    assert_eq!(g2.return_type().unwrap().signing(), Some(true));
    assert_eq!(g2.name().unwrap().text(&out.sm), b"g");
    assert_stmt_child(&out, g2.syntax(), "g = x;");
}

#[test]
fn tasks() {
    // §13.3 `task automatic t(input a, output b);` と旧形式の宣言
    let src = "module m;\n\
               task automatic t(input a, output [7:0] b);\n  b = a;\nendtask\n\
               task u;\n  input a;\n  output reg [1:0] b;\n  integer i;\n  begin #1 b = a; end\nendtask\n\
               endmodule";
    let out = parse_v(src);
    assert_clean(&out, src);
    let ts: Vec<TaskDecl<'_>> = ModuleDecl::cast(out.first())
        .unwrap()
        .items()
        .filter_map(|i| match i {
            ModuleItem::TaskDecl(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(ts.len(), 2);
    assert!(ts[0].is_automatic());
    assert_eq!(ts[0].name().unwrap().text(&out.sm), b"t");
    assert_eq!(
        out.tree.to_sexpr(ts[0].ports().unwrap().syntax().id()),
        g(
            "(TfPortList '(' (TfPortItem input Ident) ',' (TfPortItem output (DataType $R) Ident) ')')"
        )
    );
    assert_stmt_child(&out, ts[0].syntax(), "b = a;");
    assert!(!ts[1].is_automatic());
    assert!(ts[1].ports().is_none());
    let decls: Vec<_> = ts[1].decls().map(|d| out.tree.to_sexpr(d.id())).collect();
    assert_eq!(
        decls.join(" "),
        g("(PortDecl input (Declarator Ident) ';') \
           (PortDecl output (DataType reg $R) (Declarator Ident) ';') \
           (VarDecl (DataType integer) (Declarator Ident) ';')")
    );
    assert_stmt_child(&out, ts[1].syntax(), "begin #1 b = a; end");
}

// ------------------------------------------------------------------------------------------------
// generate (§27、構文のみ M2)
// ------------------------------------------------------------------------------------------------

#[test]
fn generate_gold() {
    // §27.3 generate 領域、§27.4 ループ、§27.3 名前付きブロック、§27.5 条件 (空の else)
    assert_eq!(
        item_gold(
            "generate for (i = 0; i < 4; i = i + 1) begin : g if (i == 0) foo u(); else ; end endgenerate"
        ),
        g("(GenerateRegion generate (LoopGenerate for '(' \
           (VariableAssign $I '=' $N) ';' (BinaryExpr $I '<' $N) ';' \
           (VariableAssign $I '=' (BinaryExpr $I '+' $N)) ')' \
           (GenerateBlock begin ':' Ident \
           (IfGenerate if '(' (BinaryExpr $I '==' $N) ')' (ModuleInstantiation Ident (HierInstance Ident '(' ')') ';') else ';') \
           end)) endgenerate)")
    );
    // generate 領域の外の generate (1364-2005 §12.4、1800 §27.3 は領域を省略可)
    assert_eq!(
        item_gold("for (j = 0; j < 2; j = j + 1) wire w;"),
        g(
            "(LoopGenerate for '(' (VariableAssign $I '=' $N) ';' (BinaryExpr $I '<' $N) ';' \
           (VariableAssign $I '=' (BinaryExpr $I '+' $N)) ')' (NetDecl wire (Declarator Ident) ';'))"
        )
    );
    // `genvar` 付きの for は SystemVerilog (1364-2005 A.4.2 genvar_initialization に genvar は無い): UN0001
    let src = "module m;\nfor (genvar j = 0; j < 2; j = j + 1) wire w;\nendmodule\n";
    let out = parse_sv(src);
    assert_eq!(out.codes(), ["UN0001"], "{:?}", out.diags);
    assert_eq!(
        module_child_nodes(&out),
        g(
            "(LoopGenerate for '(' (Unsupported genvar) (VariableAssign $I '=' $N) ';' (BinaryExpr $I '<' $N) ';' \
           (VariableAssign $I '=' (BinaryExpr $I '+' $N)) ')' (NetDecl wire (Declarator Ident) ';'))"
        )
    );
    let ModuleItem::LoopGenerate(lg) = ModuleDecl::cast(out.first())
        .unwrap()
        .items()
        .next()
        .unwrap()
    else {
        panic!()
    };
    assert!(lg.declares_genvar());
    // §27.5 case の generate (複数のラベル、`default` の `:` の省略)
    assert_eq!(
        item_gold("case (W) 1, 2: foo v(); default bar z(); endcase"),
        g("(CaseGenerate case '(' $I ')' \
           (CaseGenerateItem $N ',' $N ':' (ModuleInstantiation Ident (HierInstance Ident '(' ')') ';')) \
           (CaseGenerateItem default (ModuleInstantiation Ident (HierInstance Ident '(' ')') ';')) endcase)")
    );
    // if/else if の連鎖と名前なしのブロック
    assert_eq!(
        item_gold("if (A) begin wire a; end else if (B) wire b; else begin end"),
        g(
            "(IfGenerate if '(' $I ')' (GenerateBlock begin (NetDecl wire (Declarator Ident) ';') end) else \
           (IfGenerate if '(' $I ')' (NetDecl wire (Declarator Ident) ';') else (GenerateBlock begin end)))"
        )
    );
}

#[test]
fn generate_views() {
    let src = "module m;\n\
               if (A) wire a; else wire b;\n\
               for (i = 0; i < 2; i = i + 1) begin : blk end\n\
               case (S) 0: wire c; default: ; endcase\n\
               endmodule";
    let out = parse_v(src);
    assert_clean(&out, src);
    let items: Vec<_> = ModuleDecl::cast(out.first()).unwrap().items().collect();
    let ModuleItem::IfGenerate(ig) = items[0] else {
        panic!()
    };
    assert!(matches!(ig.cond(), Some(Expr::Name(_))));
    assert!(matches!(ig.then_item(), Some(ModuleItem::NetDecl(_))));
    assert!(matches!(ig.else_item(), Some(ModuleItem::NetDecl(_))));
    assert_ne!(ig.then_item(), ig.else_item());
    let ModuleItem::LoopGenerate(lg) = items[1] else {
        panic!()
    };
    assert!(!lg.declares_genvar());
    assert!(lg.cond().is_some());
    // init/step は VariableAssign のビュー
    assert_eq!(
        out.tok_text(lg.init().unwrap().lhs().unwrap().syntax()),
        "i"
    );
    assert_eq!(
        out.tok_text(lg.init().unwrap().rhs().unwrap().syntax()),
        "0"
    );
    assert_eq!(
        out.tok_text(lg.step().unwrap().rhs().unwrap().syntax()),
        "i+1"
    );
    let Some(ModuleItem::GenerateBlock(b)) = lg.body() else {
        panic!()
    };
    assert_eq!(b.label().unwrap().text(&out.sm), b"blk");
    assert_eq!(b.items().count(), 0);
    let ModuleItem::CaseGenerate(cg) = items[2] else {
        panic!()
    };
    let cis: Vec<_> = cg.items().collect();
    assert_eq!(cis.len(), 2);
    assert_eq!(cis[0].labels().count(), 1);
    assert!(!cis[0].is_default());
    assert!(cis[1].is_default());
    assert!(cis[1].body().is_none());
}

// ------------------------------------------------------------------------------------------------
// ゲート・defparam・specify (§28, §23.10.1, §30)
// ------------------------------------------------------------------------------------------------

#[test]
fn gates_gold() {
    // §28 ゲート (構文のみ M2): 遅延、名前なし、強度、pullup の強度 1 個、配列
    assert_eq!(
        item_gold("and #5 g1 (y, a, b), (z, c, d);"),
        g("(GateInstantiation and (Delay '#' $N) \
           (GateInstance Ident '(' $I ',' $I ',' $I ')') ',' (GateInstance '(' $I ',' $I ',' $I ')') ';')")
    );
    assert_eq!(
        item_gold("bufif0 (strong0, weak1) #(1, 2) b1 [3:0] (o, i, en);"),
        g(
            "(GateInstantiation bufif0 (DriveStrength '(' strong0 ',' weak1 ')') \
           (Delay '#' '(' $N ',' $N ')') (GateInstance Ident (InstanceArray $R) '(' $I ',' $I ',' $I ')') ';')"
        )
    );
    assert_eq!(
        item_gold("pullup (pull1) p (y);"),
        "(GateInstantiation pullup (DriveStrength '(' pull1 ')') (GateInstance Ident '(' (NameExpr Ident) ')') ';')"
    );
    let src = "module m; not n1 (a, b); endmodule";
    let out = parse_v(src);
    let ModuleItem::GateInstantiation(gi) = ModuleDecl::cast(out.first())
        .unwrap()
        .items()
        .next()
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(gi.gate(), Some(Keyword::Not));
    let inst = gi.instances().next().unwrap();
    assert_eq!(inst.terminals().count(), 2);
}

#[test]
fn defparam_gold() {
    // §23.10.1 defparam (構文のみ M2)
    assert_eq!(
        item_gold("defparam u1.W = 4, top.u2.D = 1:2:3;"),
        g(
            "(Defparam defparam (DefparamAssign (HierNameExpr Ident '.' Ident) '=' $N) ',' \
           (DefparamAssign (HierNameExpr Ident '.' Ident '.' Ident) '=' (MinTypMaxExpr $N ':' $N ':' $N)) ';')"
        )
    );
}

#[test]
fn specify_and_specparam_are_skipped() {
    // §30 specify (パス遅延・タイミング検査)、§30.4 specparam (モジュール項目)。中身は読まない。
    assert_eq!(
        item_gold(
            "specify\n  specparam tpd = 1:2:3;\n  (a => b) = (tpd, 2);\n  if (en) (c *> d) = 1;\n  $setup(d, posedge clk, 1);\nendspecify"
        ),
        "(SpecifyBlock specify specparam Ident '=' UnsizedDecimal ':' UnsizedDecimal ':' UnsizedDecimal ';' \
         '(' Ident '=>' Ident ')' '=' '(' Ident ',' UnsizedDecimal ')' ';' \
         if '(' Ident ')' '(' Ident '*>' Ident ')' '=' UnsizedDecimal ';' \
         SystemIdent '(' Ident ',' posedge Ident ',' UnsizedDecimal ')' ';' endspecify)"
    );
    assert_eq!(
        item_gold("specparam tRise = 1, tFall [1:0] = 2;"),
        "(Specparam specparam Ident '=' UnsizedDecimal ',' Ident '[' UnsizedDecimal ':' UnsizedDecimal ']' '=' UnsizedDecimal ';')"
    );
    let src = "module m; specify endspecify specparam x = 1; endmodule";
    let out = parse_v(src);
    let items: Vec<_> = ModuleDecl::cast(out.first()).unwrap().items().collect();
    assert!(matches!(items[0], ModuleItem::SpecifyBlock(_)));
    assert!(matches!(items[1], ModuleItem::Specparam(_)));
}

// ------------------------------------------------------------------------------------------------
// 属性 (§5.12)
// ------------------------------------------------------------------------------------------------

#[test]
fn attributes_on_items() {
    // §5.12 属性はモジュール項目・モジュール・ポートの前に書ける (意味は無視、R-6)
    assert_eq!(
        item_gold("(* keep *) reg r;"),
        "(VarDecl (Attribute '(' '*' (AttrSpec Ident) '*' ')') (DataType reg) (Declarator Ident) ';')"
    );
    assert_eq!(
        file_gold("(* top = 1 *) module m((* p *) input a); (* cont *) assign a = 1; endmodule"),
        g(
            "(ModuleDecl (Attribute '(' '*' (AttrSpec Ident '=' $N) '*' ')') module Ident \
           (PortList '(' (AnsiPort (Attribute '(' '*' (AttrSpec Ident) '*' ')') input Ident) ')') ';' \
           (ContinuousAssign (Attribute '(' '*' (AttrSpec Ident) '*' ')') assign (NetAssign $I '=' $N) ';') endmodule)"
        )
    );
    // 関数の本体の宣言の前の属性
    let src = "module m; function f; (* a *) input x; f = x; endfunction endmodule";
    let out = parse_v(src);
    assert_clean(&out, src);
    let ModuleItem::FunctionDecl(f) = ModuleDecl::cast(out.first())
        .unwrap()
        .items()
        .next()
        .unwrap()
    else {
        panic!()
    };
    let d = f.decls().next().unwrap();
    assert_eq!(d.kind(), SyntaxKind::PortDecl);
    assert_eq!(
        d.child_nodes().next().unwrap().kind(),
        SyntaxKind::Attribute
    );
}

// ------------------------------------------------------------------------------------------------
// 未対応 (UN) の回復 (§1.3: UDP、config、SystemVerilog)
// ------------------------------------------------------------------------------------------------

/// `src` の後に `module after; wire w; endmodule` を置いてパースし、`UN0001` だけが出て、
/// 後続のモジュールが正しく読めること (TC26)。最上位の S 式を返す。
fn un_then_module(src: &str, ver: KeywordVersion, n_un: usize) -> String {
    let full = format!("{src}\nmodule after; wire w; endmodule\n");
    let out = parse_ver(&full, ver);
    assert_eq!(out.codes(), vec!["UN0001"; n_un], "{full}: {:?}", out.diags);
    let last = out.tree.root().child_nodes().last().expect("nodes");
    assert_eq!(
        out.tree.to_sexpr(last.id()),
        "(ModuleDecl module Ident ';' (NetDecl wire (Declarator Ident) ';') endmodule)",
        "{full}"
    );
    out.items()
}

#[test]
fn udp_and_config_are_unsupported() {
    // §29 UDP、§33 config: UN0001 と Unsupported (M1 では未対応、plan.md §1.3)
    let s = un_then_module(
        "primitive p (o, a);\n  output o; input a;\n  table 0 : 1; 1 : 0; endtable\nendprimitive",
        V,
        1,
    );
    assert!(s.starts_with("(Unsupported primitive Ident"), "{s}");
    assert!(s.contains("endtable endprimitive)"), "{s}");
    let s = un_then_module(
        "config cfg;\n  design lib.top;\n  default liblist lib;\nendconfig",
        V,
        1,
    );
    assert!(s.starts_with("(Unsupported config Ident ';' design"), "{s}");
    // 2 つ続いても両方報告する
    un_then_module("primitive p(o, a); endprimitive config c; endconfig", V, 2);
}

#[test]
fn sv_top_level_constructs_are_unsupported() {
    // SystemVerilog の設計単位 (M3 以降)
    for (src, head) in [
        ("package pk; int x; endpackage", "(Unsupported package"),
        ("class C; int a; endclass : C", "(Unsupported class"),
        (
            "interface I; logic a; endinterface",
            "(Unsupported interface",
        ),
        ("program P; endprogram", "(Unsupported program"),
        ("virtual class V; endclass", "(Unsupported virtual class"),
        ("typedef logic [3:0] nib_t;", "(Unsupported typedef"),
        ("import pk::*;", "(Unsupported import"),
        (
            "function automatic int f(); return 1; endfunction",
            "(Unsupported function",
        ),
    ] {
        let s = un_then_module(src, SV, 1);
        assert!(s.starts_with(head), "{src}: {s}");
    }
}

#[test]
fn sv_module_items_are_unsupported() {
    // always_ff / always_comb (§9.2.2)、利用者定義の型、`.*` 接続、モジュールの中の class
    let src = "module m(input logic a, intf.mp bus);\n\
               always_ff @(posedge clk) if (a) q <= 1; else q <= 0;\n\
               always_comb begin x = 1; end\n\
               my_t y;\n\
               foo u(.*), w(.a, .b(c));\n\
               class D; endclass\n\
               endmodule : m";
    // logic、intf.mp、always_ff、always_comb、my_t、.*、.a、class、`: m` の 9 件
    let s = un_then_module(src, SV, 9);
    assert!(
        s.contains("(Unsupported always_ff '@' '(' posedge Ident ')' if '(' Ident ')' Ident '<=' UnsizedDecimal ';' else Ident '<=' UnsizedDecimal ';')"),
        "{s}"
    );
    assert!(s.contains("(Unsupported always_comb begin"), "{s}");
    assert!(s.contains("(Unsupported Ident Ident ';')"), "{s}");
    assert!(s.contains("(NamedConnection (Unsupported '.' '*'))"), "{s}");
    assert!(
        s.contains("(NamedConnection (Unsupported '.' Ident))"),
        "{s}"
    );
    assert!(s.contains("(Unsupported class Ident ';' endclass)"), "{s}");
    assert!(s.contains("endmodule (Unsupported ':' Ident))"), "{s}");
    let out = parse_sv(&format!("{src}\n"));
    let m = ModuleDecl::cast(out.first()).unwrap();
    assert!(m.has_unsupported());
    // 未対応の項目は items() に含めない
    assert_eq!(
        m.items().map(|i| i.kind()).collect::<Vec<_>>(),
        [SyntaxKind::ModuleInstantiation]
    );
    let ap: Vec<_> = m.ports().unwrap().ansi_ports().collect();
    assert!(ap[0].data_type().unwrap().is_unsupported() && ap[1].has_unsupported());
}

#[test]
fn sv_function_forms_are_unsupported() {
    let src = "module m;\n\
               function void f(ref int a, input int b = 1); endfunction : f\n\
               task static t; endtask\n\
               endmodule";
    let out = parse_sv(src);
    assert!(
        out.codes().iter().all(|c| *c == "UN0001"),
        "{:?}",
        out.diags
    );
    assert!(out.codes().len() >= 4, "{:?}", out.diags);
    let m = ModuleDecl::cast(out.first()).unwrap();
    let items: Vec<_> = m.items().collect();
    let ModuleItem::FunctionDecl(f) = items[0] else {
        panic!()
    };
    assert!(f.has_unsupported());
    assert_eq!(f.ports().unwrap().items().count(), 2);
    let ModuleItem::TaskDecl(t) = items[1] else {
        panic!()
    };
    assert!(t.has_unsupported());
}

// ------------------------------------------------------------------------------------------------
// 構文エラー (SY) の回復 (plan.md §3.5)
// ------------------------------------------------------------------------------------------------

#[test]
fn statement_at_top_level() {
    // モジュールの外の文: SY0001、次のモジュールまで Error
    let out = parse_v("a = 1;\nmodule m; endmodule");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(
        out.items(),
        "(Error Ident '=' UnsizedDecimal ';') (ModuleDecl module Ident ';' endmodule)"
    );
}

#[test]
fn statement_in_module_body() {
    // モジュール項目の位置の文: SY0001、`;` までを Error にして続ける
    let out = parse_v("module m;\n  x = 1;\n  wire w;\nendmodule");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(
        module_child_nodes(&out),
        "(Error Ident '=' UnsizedDecimal ';') (NetDecl wire (Declarator Ident) ';')"
    );
}

#[test]
fn missing_endmodule() {
    // `endmodule` の欠落: 次の `module` の手前で SY0002 (挿入扱い) を出し、次のモジュールを読む
    let out = parse_v("module a;\n  wire w;\nmodule b; endmodule");
    assert_eq!(out.codes(), ["SY0002"]);
    assert_eq!(
        out.items(),
        "(ModuleDecl module Ident ';' (NetDecl wire (Declarator Ident) ';')) (ModuleDecl module Ident ';' endmodule)"
    );
    // ファイルの終わり
    let out = parse_v("module a;\n  wire w;\n");
    assert_eq!(out.codes(), ["SY0002"]);
}

#[test]
fn missing_semicolons() {
    // ヘッダの後の `;` の欠落 (改行の後に項目) と、項目の `;` の欠落: SY0002 (fix-it 付き)
    let out = parse_v("module m(a)\n  input a;\n  wire w\n  assign w = a;\nendmodule");
    assert_eq!(out.codes(), ["SY0002", "SY0002"]);
    assert!(out.diags.iter().all(|d| !d.fixits.is_empty()));
    assert_eq!(
        module_child_nodes(&out),
        g(
            "(PortList '(' (Port $I) ')') (PortDecl input (Declarator Ident) ';') \
           (NetDecl wire (Declarator Ident)) (ContinuousAssign assign (NetAssign $I '=' $I) ';')"
        )
    );
}

#[test]
fn errors_in_ports_and_connections() {
    // ポート宣言の誤り `input [7:0 a`: `]` の挿入 (SY0002)
    let out = parse_v("module m(input [7:0 a, output b); endmodule");
    assert_eq!(out.codes(), ["SY0002"]);
    let ports = ModuleDecl::cast(out.first()).unwrap().ports().unwrap();
    assert_eq!(ports.ansi_ports().count(), 2);
    // インスタンスの接続の誤り: 後続の項目は読める
    let out = parse_v("module m;\n  foo u (.a(x) .b(y));\n  wire w;\nendmodule");
    assert_eq!(out.codes(), ["SY0001"]);
    let items: Vec<_> = ModuleDecl::cast(out.first())
        .unwrap()
        .items()
        .map(|i| i.kind())
        .collect();
    assert_eq!(
        items,
        [SyntaxKind::ModuleInstantiation, SyntaxKind::NetDecl]
    );
}

#[test]
fn missing_end_keywords() {
    // `endfunction`/`endtask`/`endgenerate`/`end` の欠落: `endmodule` の手前で SY0002
    for (src, kind) in [
        (
            "module m; function f; input a; f = a; endmodule",
            SyntaxKind::FunctionDecl,
        ),
        ("module m; task t; endmodule", SyntaxKind::TaskDecl),
        (
            "module m; generate wire w; endmodule",
            SyntaxKind::GenerateRegion,
        ),
        (
            "module m; if (a) begin wire w; endmodule",
            SyntaxKind::IfGenerate,
        ),
        (
            "module m; case (a) 1: wire w; endmodule",
            SyntaxKind::CaseGenerate,
        ),
        (
            "module m; specify (a => b) = 1; endmodule",
            SyntaxKind::SpecifyBlock,
        ),
    ] {
        let out = parse_v(src);
        assert_eq!(out.codes(), ["SY0002"], "{src}");
        let m = ModuleDecl::cast(out.first()).unwrap();
        assert_eq!(m.items().next().unwrap().kind(), kind, "{src}");
        // endmodule はモジュールのもの
        assert_eq!(
            m.syntax().child_tokens().last().unwrap().text(&out.sm),
            b"endmodule",
            "{src}"
        );
    }
}

#[test]
fn stray_tokens() {
    // 余分な `end`、`)`、モジュール項目にならないキーワード
    let out = parse_v("module m;\n  end\n  wire w;\nendmodule");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(
        module_child_nodes(&out),
        "(Error end) (NetDecl wire (Declarator Ident) ';')"
    );
    // `) ;` と `else ;` の間に正常な消費が無いので、2 つ目は報告しない (plan.md §3.5 回復 3)。
    let out = parse_v("module m;\n  ) ;\n  else ;\n  wire w;\nendmodule");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(out.first().children_of_kind(SyntaxKind::Error).count(), 2);
    assert!(module_child_nodes(&out).ends_with("(NetDecl wire (Declarator Ident) ';')"));
    // 最上位の余分な endmodule
    let out = parse_v("module m; endmodule endmodule module n; endmodule");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(
        SourceText::cast(out.tree.root()).unwrap().modules().count(),
        2
    );
}

#[test]
fn many_errors_do_not_panic() {
    // 誤りだらけの入力でも panic せず、ロスレス (S-3)。
    for src in [
        "module",
        "module m(",
        "module m(input",
        "module m #(",
        "module m; foo",
        "module m; foo #(",
        "module m; foo u (.a(",
        "module m; and (",
        "module m; function",
        "module m; task t(input",
        "module m; generate for (",
        "module m; case (a",
        "module m; if (",
        "module m; specify",
        "module m; specparam",
        "module m; assign",
        "module m; defparam a.b",
        "(*",
        "(* a *)",
        "module m; (* a *)",
        "module m; function f; (* a *)",
        "endmodule endmodule",
        "primitive",
        ") ) ] } end endmodule",
    ] {
        let _ = parse_v(src);
        let _ = parse_sv(src);
    }
}

// ------------------------------------------------------------------------------------------------
// 入れ子の深さ (R-7、plan.md §3.5。generate の入れ子も max_nesting に数える)
// ------------------------------------------------------------------------------------------------

/// cargo test の既定と同じ 2 MiB のスタックのスレッドでパースし、診断のコードを返す。
fn codes_in_small_stack(src: String) -> Vec<&'static str> {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || parse_v(&src).codes())
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn generate_nesting_limit() {
    // 領域 `generate` は 1 段に数える。領域の中の裸の `begin` は 1364-2001 互換で受ける (m-2)。
    // 領域の入れ子は SY0001 になるので (m-3)、深さは `begin`・ループ・条件・case で測る。
    let max = ParseOptions::DEFAULT_MAX_NESTING as usize;
    for (n, want) in [(max, 0usize), (max + 1, 1), (100_000, 1)] {
        let srcs = [
            format!(
                "module m; generate {} wire w; {} endgenerate endmodule",
                "begin ".repeat(n - 1),
                "end ".repeat(n - 1)
            ),
            format!(
                "module m; for (i=0;i<1;i=i+1) {} wire w; {} endmodule",
                "begin for (i=0;i<1;i=i+1) ".repeat((n - 1) / 2),
                "end ".repeat((n - 1) / 2)
            ),
            format!("module m; {} wire w; endmodule", "if (a) ".repeat(n)),
            format!(
                "module m; {} wire w; endmodule",
                "for (i=0;i<1;i=i+1) ".repeat(n)
            ),
            format!(
                "module m; {} wire w; {} endmodule",
                "case (a) 1: ".repeat(n),
                "endcase ".repeat(n)
            ),
        ];
        // 2 つ目は外側のループ 1 段 + `begin for` 2 段 × (n - 1) / 2 回 (n = max で 511 段、max + 1 で 513 段)。
        for src in srcs {
            let head: String = src.chars().take(48).collect();
            let codes = codes_in_small_stack(src);
            assert_eq!(codes.len(), want, "{n} {head}: {codes:?}");
            assert!(
                codes.iter().all(|c| *c == "SY0003"),
                "{n} {head}: {codes:?}"
            );
        }
    }
}

/// モジュールの `initial` の中の 2000 本の `else if` の連鎖は入れ子に数えない (§12.4)。診断なしで通り、
/// 後続のモジュールも残る (2 MiB のスタック。M1-T6ab-fix M-1)。
#[test]
fn long_else_if_chain_in_initial() {
    let src = format!(
        "module m;\ninitial\n  if (s == 0) x = 0;\n{}  else x = 1;\nendmodule\nmodule after; wire w; endmodule\n",
        (1..=2000)
            .map(|i| format!("  else if (s == {i}) x = {i};\n"))
            .collect::<String>()
    );
    let (codes, kinds) = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let out = parse_v(&src);
            let kinds: Vec<_> = out.tree.root().child_nodes().map(|n| n.kind()).collect();
            (out.codes(), kinds)
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(codes, Vec::<&str>::new());
    assert_eq!(kinds, [SyntaxKind::ModuleDecl, SyntaxKind::ModuleDecl]);
}

/// `if` 文・if の generate の then 側の入れ子が上限を超えたら、SY0003 が 1 件だけで、続く `else` の枝は
/// 同じ `Error` に入る。後続のモジュールは残る (M1-T6ab-fix M-1 (b))。
#[test]
fn if_then_overflow_in_module() {
    let max = ParseOptions::DEFAULT_MAX_NESTING as usize;
    for n in [max + 1, 3000] {
        let srcs = [
            format!(
                "module m;\ninitial {}x = 1;{}\nendmodule\nmodule after; wire w; endmodule\n",
                "if (a) ".repeat(n),
                " else x = 0;".repeat(n)
            ),
            format!(
                "module m;\n{}wire w;{}\nendmodule\nmodule after; wire w; endmodule\n",
                "if (a) ".repeat(n),
                " else wire v;".repeat(n)
            ),
        ];
        for src in srcs {
            let head: String = src.chars().take(40).collect();
            let (codes, n_mod) = std::thread::Builder::new()
                .stack_size(2 << 20)
                .spawn(move || {
                    let out = parse_v(&src);
                    let n_mod = SourceText::cast(out.tree.root()).unwrap().modules().count();
                    (out.codes(), n_mod)
                })
                .unwrap()
                .join()
                .unwrap();
            assert_eq!(codes, ["SY0003"], "{n} {head}");
            assert_eq!(n_mod, 2, "{n} {head}");
        }
    }
}

// ------------------------------------------------------------------------------------------------
// 関数・タスクの本体の誤りと SystemVerilog の形 (M1-T6ab-fix M-2、m-1、m-4、m-5)
// ------------------------------------------------------------------------------------------------

/// 関数・タスクの本体のネット宣言と `genvar` は書けない (1364-2005 A.2.6/A.2.7、1800-2023 A.2.7):
/// SY0001 を出して宣言を `Error` で包む。
#[test]
fn net_and_genvar_in_function_or_task_body() {
    for (src, decl) in [
        (
            "module m;\nfunction f;\n  input a;\n  wire w;\n  f = a;\nendfunction\nendmodule",
            "(Error (NetDecl wire (Declarator Ident) ';'))",
        ),
        (
            "module m;\ntask t;\n  genvar g;\n  x = 1;\nendtask\nendmodule",
            "(Error (GenvarDecl genvar Ident ';'))",
        ),
        (
            "module m;\ntask t;\n  (* a *) tri [1:0] w;\n  x = 1;\nendtask\nendmodule",
            "(Error (Attribute '(' '*' (AttrSpec Ident) '*' ')') (NetDecl tri (DataType (Range '[' \
             (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')) (Declarator Ident) ';'))",
        ),
    ] {
        let out = parse_v(src);
        assert_eq!(out.codes(), ["SY0001"], "{src}: {:?}", out.diags);
        let tf = ModuleDecl::cast(out.first())
            .unwrap()
            .items()
            .next()
            .unwrap()
            .syntax();
        let err = tf.child_of_kind(SyntaxKind::Error).expect("Error");
        assert_eq!(out.tree.to_sexpr(err.id()), decl, "{src}");
        // 本体の文と endfunction/endtask は正しく読める
        assert_eq!(
            tf.child_nodes().filter(|n| n.kind().is_stmt()).count(),
            1,
            "{src}"
        );
        assert!(
            matches!(
                tf.child_tokens().last().unwrap().kind(),
                svsim_syntax::token::TokenKind::Kw(Keyword::Endfunction | Keyword::Endtask)
            ),
            "{src}"
        );
    }
}

/// 関数・タスクの本体の SystemVerilog の宣言は UN0001 (begin の中と同じ。m-1)。
#[test]
fn sv_declarations_in_function_or_task_body() {
    for (src, n_un) in [
        ("task t; automatic int i; x = 1; endtask", 1),
        ("task t; static int i; x = 1; endtask", 1),
        (
            "function f; input a; const int c = 1; f = a; endfunction",
            1,
        ),
        ("task t; my_t x; endtask", 2), // 宣言と、文の無い本体
        ("task t; my_t [3:0] x = 1, y; x = 1; endtask", 1),
        ("function f; input a; my_t x; f = a; endfunction", 1),
    ] {
        let full = format!("module m;\n{src}\nendmodule\n");
        let out = parse_sv(&full);
        assert_eq!(out.codes(), vec!["UN0001"; n_un], "{src}: {:?}", out.diags);
        let m = ModuleDecl::cast(out.first()).unwrap();
        let tf = m.items().next().unwrap().syntax();
        assert!(
            tf.child_of_kind(SyntaxKind::Unsupported).is_some(),
            "{src}: {}",
            out.tree.to_sexpr(tf.id())
        );
        assert_eq!(
            tf.child_tokens().last().unwrap().text(&out.sm),
            if src.starts_with("task") {
                &b"endtask"[..]
            } else {
                &b"endfunction"[..]
            },
            "{src}"
        );
    }
}

/// 関数・タスクの本体の SystemVerilog の形 (m-4): 文が 2 つ以上、文が無い本体、関数の空の `()`。
#[test]
fn sv_function_and_task_body_forms() {
    // 2 つ目以降の文は 1 つずつ Unsupported で包み、診断は 1 件
    let out = parse_sv("module m;\ntask t; x = 1; y = 2; z = 3; endtask\nendmodule");
    assert_eq!(out.codes(), ["UN0001"], "{:?}", out.diags);
    let ModuleItem::TaskDecl(t) = ModuleDecl::cast(out.first())
        .unwrap()
        .items()
        .next()
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(t.stmts().count(), 1);
    assert_eq!(
        t.syntax()
            .children_of_kind(SyntaxKind::Unsupported)
            .map(|u| out.tree.to_sexpr(u.id()))
            .collect::<Vec<_>>(),
        [
            "(Unsupported (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';'))",
            "(Unsupported (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';'))",
        ]
    );
    // 文の無い本体: 空の Unsupported
    let out = parse_sv("module m;\ntask t; endtask\nfunction f; input a; endfunction\nendmodule");
    assert_eq!(out.codes(), ["UN0001", "UN0001"], "{:?}", out.diags);
    assert_eq!(
        module_child_nodes(&out),
        "(TaskDecl task Ident ';' (Unsupported) endtask) \
         (FunctionDecl function Ident ';' (PortDecl input (Declarator Ident) ';') (Unsupported) endfunction)"
    );
    // 関数の空の引数の並び (1364-2005 A.2.6 function_port_list は 1 個以上)。タスクの `()` は書ける (A.2.7)。
    let out = parse_sv("module m;\nfunction f(); f = 1; endfunction\ntask t(); endtask\nendmodule");
    assert_eq!(out.codes(), ["UN0001", "UN0001"], "{:?}", out.diags);
    let items: Vec<_> = ModuleDecl::cast(out.first()).unwrap().items().collect();
    let ModuleItem::FunctionDecl(f) = items[0] else {
        panic!()
    };
    assert!(f.ports().is_none() && f.has_unsupported());
    assert_eq!(
        out.tree.to_sexpr(
            f.syntax()
                .child_of_kind(SyntaxKind::Unsupported)
                .unwrap()
                .id()
        ),
        "(Unsupported (TfPortList '(' ')'))"
    );
    let ModuleItem::TaskDecl(t) = items[1] else {
        panic!()
    };
    assert_eq!(t.ports().unwrap().items().count(), 0);
    // `task t();` に文があれば診断なし
    let out = parse_v("module m;\ntask t(); x = 1; endtask\nendmodule");
    assert!(out.diags.is_empty(), "{:?}", out.diags);
}

/// 文の後の宣言は begin の中と同じく SY0001 (A.2.6/A.2.7: 宣言は文の前)。
#[test]
fn declaration_after_statement_in_task() {
    for (src, err) in [
        (
            "task t; x = 1; reg r; endtask",
            "(Error (VarDecl (DataType reg) (Declarator Ident) ';'))",
        ),
        (
            "task t; x = 1; input a; endtask",
            "(Error (PortDecl input (Declarator Ident) ';'))",
        ),
    ] {
        let full = format!("module m;\n{src}\nendmodule\n");
        let out = parse_v(&full);
        assert_eq!(out.codes(), ["SY0001"], "{src}: {:?}", out.diags);
        let ModuleItem::TaskDecl(t) = ModuleDecl::cast(out.first())
            .unwrap()
            .items()
            .next()
            .unwrap()
        else {
            panic!()
        };
        let e = t.syntax().child_of_kind(SyntaxKind::Error).unwrap();
        assert_eq!(out.tree.to_sexpr(e.id()), err, "{src}");
        assert_eq!(t.stmts().count(), 1);
    }
}

/// `endtask`/`endfunction` の書き忘れ: 文の後のネット宣言で止まり、SY0002 を出してネット宣言を
/// モジュール項目として読む (m-5)。
#[test]
fn missing_endtask_stops_at_net_declaration() {
    for src in [
        "module m;\ntask t;\n  x = 1;\nwire w;\nassign w = 1;\nendmodule",
        "module m;\nfunction f;\n  input a;\n  f = a;\nwire w;\nassign w = 1;\nendmodule",
    ] {
        let out = parse_v(src);
        assert_eq!(out.codes(), ["SY0002"], "{src}: {:?}", out.diags);
        let kinds: Vec<_> = ModuleDecl::cast(out.first())
            .unwrap()
            .items()
            .map(|i| i.kind())
            .collect();
        assert_eq!(
            kinds[1..],
            [SyntaxKind::NetDecl, SyntaxKind::ContinuousAssign],
            "{src}"
        );
    }
}

// ------------------------------------------------------------------------------------------------
// 裸の begin と generate の領域の入れ子 (M1-T6ab-fix m-2、m-3)
// ------------------------------------------------------------------------------------------------

/// モジュール直下の裸の `begin` は SY0001 (ブロックを読んで Error で包む)。generate の構文の本体と、
/// generate の領域の中 (1364-2001 互換) では GenerateBlock。
#[test]
fn bare_begin_outside_generate_region() {
    let out = parse_v("module m;\nbegin wire w; end\nwire v;\nendmodule");
    assert_eq!(out.codes(), ["SY0001"], "{:?}", out.diags);
    assert_eq!(
        module_child_nodes(&out),
        "(Error (GenerateBlock begin (NetDecl wire (Declarator Ident) ';') end)) \
         (NetDecl wire (Declarator Ident) ';')"
    );
    // 領域の外の generate のブロックの中の裸の begin も SY0001
    let out = parse_v("module m;\nif (A) begin begin end end\nendmodule");
    assert_eq!(out.codes(), ["SY0001"], "{:?}", out.diags);
    // generate の構文の本体の begin、領域の中の裸の begin (入れ子も) は受ける
    for src in [
        "module m;\nif (A) begin : a end else begin end\nendmodule",
        "module m;\nfor (i = 0; i < 2; i = i + 1) begin : g end\nendmodule",
        "module m;\ncase (A) 0: begin end endcase\nendmodule",
        "module m;\ngenerate begin : b wire w; begin end end endgenerate\nendmodule",
        "module m;\ngenerate if (A) begin begin end end endgenerate\nendmodule",
    ] {
        let out = parse_v(src);
        assert!(out.diags.is_empty(), "{src}: {:?}", out.diags);
    }
}

/// generate の領域の入れ子は SY0001 (1364-2005 §12.4、1800-2023 A.4.2)。内側の領域は読んで Error で包み、
/// 後続の項目は読める。
#[test]
fn nested_generate_region_is_an_error() {
    let out =
        parse_v("module m;\ngenerate generate wire w; endgenerate endgenerate\nwire v;\nendmodule");
    assert_eq!(out.codes(), ["SY0001"], "{:?}", out.diags);
    assert_eq!(
        module_child_nodes(&out),
        "(GenerateRegion generate (Error (GenerateRegion generate (NetDecl wire (Declarator Ident) ';') \
         endgenerate)) endgenerate) (NetDecl wire (Declarator Ident) ';')"
    );
    // 領域を閉じた後の領域は入れ子ではない
    let out = parse_v("module m;\ngenerate endgenerate generate endgenerate\nendmodule");
    assert!(out.diags.is_empty(), "{:?}", out.diags);
}

// ------------------------------------------------------------------------------------------------
// T6a (文) と T6b (モジュール) の結合後の統合ゴールド (M1-T6c、STATUS「T6c への申し送り」)
// ------------------------------------------------------------------------------------------------

/// `initial`/`always`/関数・タスクの本体の CST ゴールド (本体の宣言と文、旧形式の引数、属性の後の
/// 宣言と文の切り替え)。モジュールの子ノードの S 式を固定する (`g` の略記を使う)。
#[test]
fn integrated_bodies_gold() {
    let cases: &[(&str, &str)] = &[
        // §9.2.1 initial と名前付きブロックの宣言 (A.6.3 seq_block: 宣言の後に文)
        (
            "initial begin : blk\n  reg [3:0] r;\n  integer i;\n  r = 0;\n  for (i = 0; i < 4; i = i + 1) r = r + 1;\nend",
            "(InitialConstruct initial (SeqBlock begin ':' Ident (VarDecl (DataType reg $R) \
             (Declarator Ident) ';') (VarDecl (DataType integer) (Declarator Ident) ';') \
             (BlockingAssignStmt $I '=' $N ';') (ForStmt for '(' (VariableAssign $I '=' $N) ';' \
             (BinaryExpr $I '<' $N) ';' (VariableAssign $I '=' (BinaryExpr $I '+' $N)) ')' \
             (BlockingAssignStmt $I '=' (BinaryExpr $I '+' $N) ';')) end))",
        ),
        // §9.2.2 always と §9.4.2 イベント制御、if/else、ノンブロッキング代入
        (
            "always @(posedge clk or negedge rst_n)\n  if (!rst_n) q <= 0;\n  else q <= d;",
            "(AlwaysConstruct always (TimingControlStmt (EventControl '@' '(' (EventExpr posedge $I) \
             or (EventExpr negedge $I) ')') (IfStmt if '(' (UnaryExpr '!' $I) ')' \
             (NonblockingAssignStmt $I '<=' $N ';') else (NonblockingAssignStmt $I '<=' $I ';'))))",
        ),
        // always の @* と case
        (
            "always @* begin\n  case (s)\n    2'b00: y = a;\n    default: y = b;\n  endcase\nend",
            "(AlwaysConstruct always (TimingControlStmt (ImplicitEventControl '@' '*') (SeqBlock \
             begin (CaseStmt case '(' $I ')' (CaseItem (LiteralExpr IntSize IntBase IntDigits) ':' \
             (BlockingAssignStmt $I '=' $I ';')) (CaseItem default ':' (BlockingAssignStmt $I '=' $I \
             ';')) endcase) end)))",
        ),
        // §13.4 関数: 旧形式の引数宣言 (A.2.6 tf_item_declaration)、変数宣言、begin の本体
        (
            "function [7:0] f;\n  input [7:0] a;\n  input b;\n  reg [7:0] t;\n  begin\n    t = a;\n    f = b ? t : ~t;\n  end\nendfunction",
            "(FunctionDecl function (DataType $R) Ident ';' (PortDecl input (DataType $R) (Declarator \
             Ident) ';') (PortDecl input (Declarator Ident) ';') (VarDecl (DataType reg $R) \
             (Declarator Ident) ';') (SeqBlock begin (BlockingAssignStmt $I '=' $I ';') \
             (BlockingAssignStmt $I '=' (CondExpr $I '?' $I ':' (UnaryExpr '~' $I)) ';') end) \
             endfunction)",
        ),
        // 関数: ANSI 形式の引数、automatic、integer の戻り値、本体の文 1 つ
        (
            "function automatic integer g(input integer n);\n  g = n * 2;\nendfunction",
            "(FunctionDecl function automatic (DataType integer) Ident (TfPortList '(' (TfPortItem \
             input (DataType integer) Ident) ')') ';' (BlockingAssignStmt $I '=' (BinaryExpr $I '*' \
             $N) ';') endfunction)",
        ),
        // §13.3 タスク: 旧形式の input/output/inout、reg、タイミング制御付きの本体
        (
            "task t;\n  input a;\n  output [1:0] b;\n  inout c;\n  reg r;\n  begin\n    r = a;\n    #1 b = {r, c};\n  end\nendtask",
            "(TaskDecl task Ident ';' (PortDecl input (Declarator Ident) ';') (PortDecl output \
             (DataType $R) (Declarator Ident) ';') (PortDecl inout (Declarator Ident) ';') (VarDecl \
             (DataType reg) (Declarator Ident) ';') (SeqBlock begin (BlockingAssignStmt $I '=' $I \
             ';') (TimingControlStmt (Delay '#' $N) (BlockingAssignStmt $I '=' (ConcatExpr '{' $I ',' \
             $I '}') ';')) end) endtask)",
        ),
        // タスク: ANSI 形式の引数と、本体の文 1 つ (イベント制御)
        (
            "task automatic w(input x);\n  @(posedge x) ;\nendtask",
            "(TaskDecl task automatic Ident (TfPortList '(' (TfPortItem input Ident) ')') ';' \
             (TimingControlStmt (EventControl '@' '(' (EventExpr posedge $I) ')') (NullStmt ';')) \
             endtask)",
        ),
        // §5.12 属性の後の宣言と文の切り替え (タスクの本体、名前付きブロック)
        (
            "task t2;\n  (* a *) input a;\n  (* b *) reg r;\n  (* c *) r = a;\nendtask",
            "(TaskDecl task Ident ';' (PortDecl (Attribute '(' '*' (AttrSpec Ident) '*' ')') input \
             (Declarator Ident) ';') (VarDecl (Attribute '(' '*' (AttrSpec Ident) '*' ')') (DataType \
             reg) (Declarator Ident) ';') (BlockingAssignStmt (Attribute '(' '*' (AttrSpec Ident) '*' \
             ')') $I '=' $I ';') endtask)",
        ),
        (
            "initial begin : b2\n  (* a *) reg r;\n  (* b *) integer i;\n  (* c *) r = 1;\nend",
            "(InitialConstruct initial (SeqBlock begin ':' Ident (VarDecl (Attribute '(' '*' \
             (AttrSpec Ident) '*' ')') (DataType reg) (Declarator Ident) ';') (VarDecl (Attribute '(' \
             '*' (AttrSpec Ident) '*' ')') (DataType integer) (Declarator Ident) ';') \
             (BlockingAssignStmt (Attribute '(' '*' (AttrSpec Ident) '*' ')') $I '=' $N ';') end))",
        ),
        // 関数の本体の文の後の属性付きの宣言は SY0001 になる (別のテスト) ので、ここは文の前だけ
        (
            "function f2;\n  (* a *) input a;\n  (* b *) f2 = a;\nendfunction",
            "(FunctionDecl function Ident ';' (PortDecl (Attribute '(' '*' (AttrSpec Ident) '*' ')') \
             input (Declarator Ident) ';') (BlockingAssignStmt (Attribute '(' '*' (AttrSpec Ident) \
             '*' ')') $I '=' $I ';') endfunction)",
        ),
    ];
    let mut bad = Vec::new();
    for (item, want) in cases {
        let got = item_gold(item);
        if got != g(want) {
            bad.push(format!("{item:?}\n  got:  {got}\n  want: {}", g(want)));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// ------------------------------------------------------------------------------------------------
// 空の項目 `;` (M1-T6d)
// ------------------------------------------------------------------------------------------------

/// 警告の (コード, 行:列) の並び。
fn diag_positions(out: &Parsed) -> Vec<String> {
    out.diags
        .iter()
        .map(|d| {
            let l = d.labels.iter().find(|l| l.primary).expect("primary label");
            let lc = out.sm.line_col(l.span.file, l.span.lo);
            let sev = match d.severity {
                svsim_common::diag::Severity::Warning => "warning",
                _ => "not-warning",
            };
            format!(
                "{} {sev} {}:{}",
                d.code.map_or("-", |c| c.0),
                lc.line,
                lc.col
            )
        })
        .collect()
}

/// 空の項目 `;` の位置と、その CST (根の S 式) のゴールド。`;` はノードを作らず、そのまま今のノードの
/// 子のトークンになる (`SourceText`・`ModuleDecl`・`GenerateRegion`・`GenerateBlock` の子)。
///
/// IEEE 1800-2023: A.1.2 description ::= {attribute_instance} package_item、A.1.4 module_item →
/// non_port_module_item → module_or_generate_item → module_common_item →
/// module_or_generate_item_declaration、A.4.2 generate_item → module_or_generate_item。どれも
/// A.1.11 package_or_generate_item_declaration ::= ... | `;` に至る。
/// 1364-2005 (A.1.3 description、A.1.5 module_item / module_or_generate_item) には無い。
fn empty_item_cases() -> Vec<(&'static str, &'static str, Vec<&'static str>)> {
    vec![
        // 最上位: モジュールの前、`endmodule;` (sv-tests 5.6.4)、モジュールの間の `;;`
        (
            ";\nmodule m;\nendmodule;\n;;module n; endmodule",
            "(SourceText ';' (ModuleDecl module Ident ';' endmodule) ';' ';' ';' (ModuleDecl module \
             Ident ';' endmodule) Eof)",
            vec!["1:1", "3:10", "4:1", "4:2"],
        ),
        // 最上位: 属性付きの空の項目 (属性は SourceText の子のノードになる)
        (
            "(* a *) ;\nmodule m; endmodule",
            "(SourceText (Attribute '(' '*' (AttrSpec Ident) '*' ')') ';' (ModuleDecl module Ident \
             ';' endmodule) Eof)",
            vec!["1:9"],
        ),
        // モジュール項目: 先頭、宣言の後の `;;`、`initial begin ... end;` (sv-tests 5.8)、
        // `endfunction;`・`endtask;`
        (
            "module m;\n;\nwire a;;\ninitial begin\nend;\nfunction f; input x; f = x; endfunction;\n\
             task t; ; endtask;\nendmodule",
            "(SourceText (ModuleDecl module Ident ';' ';' (NetDecl wire (Declarator Ident) ';') ';' \
             (InitialConstruct initial (SeqBlock begin end)) ';' (FunctionDecl function Ident ';' \
             (PortDecl input (Declarator Ident) ';') (BlockingAssignStmt $I '=' $I ';') endfunction) \
             ';' (TaskDecl task Ident ';' (NullStmt ';') endtask) ';' endmodule) Eof)",
            vec!["2:1", "3:8", "5:4", "6:40", "7:18"],
        ),
        // モジュール項目: 属性付き
        (
            "module m;\n(* a *) ;\nendmodule",
            "(SourceText (ModuleDecl module Ident ';' (Attribute '(' '*' (AttrSpec Ident) '*' ')') \
             ';' endmodule) Eof)",
            vec!["2:9"],
        ),
        // generate の領域・ブロックの中、generate の構文の後 (`end;`、`endgenerate;`)
        (
            "module m;\ngenerate\n;\nif (1) begin\n;\nend;\nendgenerate;\nendmodule",
            "(SourceText (ModuleDecl module Ident ';' (GenerateRegion generate ';' (IfGenerate if \
             '(' $N ')' (GenerateBlock begin ';' end)) ';' endgenerate) ';' endmodule) Eof)",
            vec!["3:1", "5:1", "6:4", "7:12"],
        ),
        // generate の領域の外の generate のブロック・ループの generate の後
        (
            "module m;\nfor (i = 0; i < 2; i = i + 1) begin : g ; end ;\nendmodule",
            "(SourceText (ModuleDecl module Ident ';' (LoopGenerate for '(' (VariableAssign $I '=' $N) \
             ';' (BinaryExpr $I '<' $N) ';' (VariableAssign $I '=' (BinaryExpr $I '+' $N)) ')' \
             (GenerateBlock begin ':' Ident ';' end)) ';' endmodule) Eof)",
            vec!["2:41", "2:47"],
        ),
    ]
}

/// SystemVerilog (1800-2023) のキーワード表: 空の項目 `;` を診断なしで受理する (M1-T6d)。
#[test]
fn empty_items_sv_gold() {
    for (src, want, _) in empty_item_cases() {
        let out = parse_sv(src);
        assert_clean(&out, src);
        assert_eq!(out.sexpr(), g(want), "{src:?}");
    }
}

/// Verilog (1364-2005) のキーワード表: 1364-2005 の文法には無いので警告 `SY0007` (V-48、VCS 互換) を
/// 各 `;` に 1 件ずつ出し、SystemVerilog と同じ木で受理する (M1-T6d)。
#[test]
fn empty_items_verilog_warn() {
    for (src, want, pos) in empty_item_cases() {
        let out = parse_v(src);
        assert_eq!(out.sexpr(), g(want), "{src:?}");
        let want_diags: Vec<String> = pos.iter().map(|p| format!("SY0007 warning {p}")).collect();
        assert_eq!(diag_positions(&out), want_diags, "{src:?}");
    }
}

/// sv-tests の `chapter-5/5.6.4--compiler-directives-debug.sv` (`endmodule;`) と
/// `chapter-5/5.8-time-literals.sv` (`initial begin ... end;`) の形 (M1-T6d)。
/// AST の項目の列挙には空の項目は現れない。
#[test]
fn empty_items_sv_tests_shapes() {
    let src = "module directives();\n  initial $display(\"x\");\nendmodule;\n\
               module top();\n  time a;\n  initial begin\n    a = 1;\n  end;\n\nendmodule\n";
    let out = parse_sv(src);
    assert_clean(&out, src);
    let st = SourceText::cast(out.tree.root()).unwrap();
    let mods: Vec<_> = st.modules().collect();
    assert_eq!(mods.len(), 2);
    assert_eq!(mods[0].items().count(), 1);
    assert_eq!(mods[1].items().count(), 2);
    // Verilog のキーワード表でも受理する (警告 2 件)
    let out = parse_v(src);
    assert_eq!(out.codes(), ["SY0007", "SY0007"]);
    assert!(
        out.diags
            .iter()
            .all(|d| d.severity == svsim_common::diag::Severity::Warning)
    );
}

/// 空の項目の警告は構文エラーの上限 (`max_errors_per_file`) に数えない。
#[test]
fn empty_item_warnings_do_not_count_as_errors() {
    let src = format!("module m;\n{}\nendmodule", ";".repeat(150));
    let out = parse_v(&src);
    assert_eq!(out.diags.len(), 150);
    assert!(out.codes().iter().all(|c| *c == "SY0007"));
    assert!(!out.tree.root().has_error());
}
