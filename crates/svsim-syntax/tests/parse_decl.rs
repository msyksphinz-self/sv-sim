//! 宣言と型のパースのテスト (IEEE 1800-2023 §6、§27.4、M1-T5、test-plan M1-TC24)。

mod common;

use common::*;
use svsim_syntax::ast::AstNode;
use svsim_syntax::ast::expr::{DataType, GenvarDecl, NetDecl, ParamDecl, VarDecl};
use svsim_syntax::keywords::Keyword;
use svsim_syntax::parser::{ParseOptions, types};
use svsim_syntax::syntax_kind::SyntaxKind;
use svsim_syntax::token::{Punct, TokenKind};

/// 宣言 1 つの S 式 (診断なし)。
fn gold(src: &str) -> String {
    let out = parse_decls(src, V);
    assert!(out.diags.is_empty(), "{src}: {:?}", out.diags);
    assert!(!out.first().has_error(), "{src}: {}", out.sexpr());
    out.items()
}

#[test]
fn var_decls_gold() {
    // §6.8 変数の宣言、§6.11 integer/time、§6.12 real/realtime、§15.5 event
    let cases = [
        ("reg a;", "(VarDecl (DataType reg) (Declarator Ident) ';')"),
        (
            "integer i;",
            "(VarDecl (DataType integer) (Declarator Ident) ';')",
        ),
        (
            "time t;",
            "(VarDecl (DataType time) (Declarator Ident) ';')",
        ),
        (
            "real r;",
            "(VarDecl (DataType real) (Declarator Ident) ';')",
        ),
        (
            "realtime rt;",
            "(VarDecl (DataType realtime) (Declarator Ident) ';')",
        ),
        (
            "event e;",
            "(VarDecl (DataType event) (Declarator Ident) ';')",
        ),
        (
            "reg signed [7:0] a, b = 1;",
            "(VarDecl (DataType reg signed (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')) (Declarator Ident) ',' (Declarator Ident '=' (LiteralExpr UnsizedDecimal)) ';')",
        ),
        // §7.4 unpacked 配列 (多次元)
        (
            "reg [7:0] mem [0:255][0:3];",
            "(VarDecl (DataType reg (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')) (Declarator Ident (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']') (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')) ';')",
        ),
        (
            "integer arr [1:4], j = 2 + 3;",
            "(VarDecl (DataType integer) (Declarator Ident (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')) ',' (Declarator Ident '=' (BinaryExpr (LiteralExpr UnsizedDecimal) '+' (LiteralExpr UnsizedDecimal))) ';')",
        ),
        (
            "real r = 1.5;",
            "(VarDecl (DataType real) (Declarator Ident '=' (LiteralExpr RealLit)) ';')",
        ),
    ];
    for (src, want) in cases {
        assert_eq!(gold(src), want, "{src}");
    }
    // ビュー
    let out = parse_decls("reg signed [7:0] a, b = 1;", V);
    let v = VarDecl::cast(out.first()).unwrap();
    let dt = v.data_type().unwrap();
    assert_eq!(dt.keyword(), Some(Keyword::Reg));
    assert_eq!(dt.signing(), Some(true));
    assert_eq!(dt.ranges().count(), 1);
    assert_eq!(v.declarators().count(), 2);
}

#[test]
fn net_decls_gold() {
    // §6.7 ネットの宣言、§10.3.1 ネット宣言の代入
    let cases = [
        ("wire w;", "(NetDecl wire (Declarator Ident) ';')"),
        ("tri t;", "(NetDecl tri (Declarator Ident) ';')"),
        (
            "wire [3:0] w = a & b;",
            "(NetDecl wire (DataType (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')) (Declarator Ident '=' (BinaryExpr (NameExpr Ident) '&' (NameExpr Ident))) ';')",
        ),
        (
            "wire signed [7:0] x, y;",
            "(NetDecl wire (DataType signed (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')) (Declarator Ident) ',' (Declarator Ident) ';')",
        ),
        // 構文のみ (M2): 他のネット型
        ("wand a;", "(NetDecl wand (Declarator Ident) ';')"),
        ("wor a;", "(NetDecl wor (Declarator Ident) ';')"),
        ("tri0 a;", "(NetDecl tri0 (Declarator Ident) ';')"),
        ("tri1 a;", "(NetDecl tri1 (Declarator Ident) ';')"),
        ("trireg a;", "(NetDecl trireg (Declarator Ident) ';')"),
        ("supply0 a;", "(NetDecl supply0 (Declarator Ident) ';')"),
        ("supply1 a;", "(NetDecl supply1 (Declarator Ident) ';')"),
        ("triand a;", "(NetDecl triand (Declarator Ident) ';')"),
        ("trior a;", "(NetDecl trior (Declarator Ident) ';')"),
        ("uwire a;", "(NetDecl uwire (Declarator Ident) ';')"),
        // §28.11 強度
        (
            "wire (strong0, weak1) w;",
            "(NetDecl wire (DriveStrength '(' strong0 ',' weak1 ')') (Declarator Ident) ';')",
        ),
        (
            "trireg (large) t;",
            "(NetDecl trireg (ChargeStrength '(' large ')') (Declarator Ident) ';')",
        ),
        // §6.7 ネット遅延
        (
            "wire #5 w;",
            "(NetDecl wire (Delay '#' (LiteralExpr UnsizedDecimal)) (Declarator Ident) ';')",
        ),
        (
            "wire (pull1, supply0) vectored [3:0] #(1, 2) w = a;",
            "(NetDecl wire (DriveStrength '(' pull1 ',' supply0 ')') vectored (DataType (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')) (Delay '#' '(' (LiteralExpr UnsizedDecimal) ',' (LiteralExpr UnsizedDecimal) ')') (Declarator Ident '=' (NameExpr Ident)) ';')",
        ),
        (
            "wire scalared w;",
            "(NetDecl wire scalared (Declarator Ident) ';')",
        ),
    ];
    for (src, want) in cases {
        assert_eq!(gold(src), want, "{src}");
    }
    let out = parse_decls("wire (strong0, weak1) vectored [3:0] #5 w = a, x;", V);
    let n = NetDecl::cast(out.first()).unwrap();
    assert_eq!(n.net_type(), Some(Keyword::Wire));
    assert_eq!(n.strength().unwrap().kind(), SyntaxKind::DriveStrength);
    assert_eq!(n.vectored_or_scalared(), Some(Keyword::Vectored));
    assert_eq!(n.data_type().unwrap().ranges().count(), 1);
    assert!(n.delay().is_some());
    assert_eq!(n.declarators().count(), 2);
}

#[test]
fn param_decls_gold() {
    // §6.20 パラメータ
    let cases = [
        (
            "parameter W = 8, D = W*2;",
            "(ParamDecl parameter (Declarator Ident '=' (LiteralExpr UnsizedDecimal)) ',' (Declarator Ident '=' (BinaryExpr (NameExpr Ident) '*' (LiteralExpr UnsizedDecimal))) ';')",
        ),
        (
            "localparam X = 1;",
            "(ParamDecl localparam (Declarator Ident '=' (LiteralExpr UnsizedDecimal)) ';')",
        ),
        (
            "parameter signed [3:0] P = -1;",
            "(ParamDecl parameter (DataType signed (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')) (Declarator Ident '=' (UnaryExpr '-' (LiteralExpr UnsizedDecimal))) ';')",
        ),
        (
            "parameter real R = 1.5;",
            "(ParamDecl parameter (DataType real) (Declarator Ident '=' (LiteralExpr RealLit)) ';')",
        ),
        (
            "parameter integer I = 3;",
            "(ParamDecl parameter (DataType integer) (Declarator Ident '=' (LiteralExpr UnsizedDecimal)) ';')",
        ),
        // A.2.4 param_assignment は constant_mintypmax_expression
        (
            "parameter P = 1:2:3;",
            "(ParamDecl parameter (Declarator Ident '=' (MinTypMaxExpr (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal))) ';')",
        ),
    ];
    for (src, want) in cases {
        assert_eq!(gold(src), want, "{src}");
    }
    let out = parse_decls("localparam [7:0] A = 1, B = 2;", V);
    let pd = ParamDecl::cast(out.first()).unwrap();
    assert!(pd.is_local());
    assert_eq!(pd.declarators().count(), 2);
    assert_eq!(pd.data_type().unwrap().ranges().count(), 1);
}

#[test]
fn genvar_and_attributes() {
    // §27.4 (構文のみ)
    assert_eq!(
        gold("genvar i, j;"),
        "(GenvarDecl genvar Ident ',' Ident ';')"
    );
    let out = parse_decls("genvar i, j;", V);
    let g = GenvarDecl::cast(out.first()).unwrap();
    assert_eq!(g.names().count(), 2);
    // §5.12 属性は宣言のノードの先頭の子
    assert_eq!(
        gold("(* keep *) reg r;"),
        "(VarDecl (Attribute '(' '*' (AttrSpec Ident) '*' ')') (DataType reg) (Declarator Ident) ';')"
    );
}

#[test]
fn several_decls_in_a_row() {
    let src = "wire a; reg [1:0] b;\nparameter P = 1; integer i, j;";
    let out = parse_decls(src, V);
    assert!(out.diags.is_empty(), "{:?}", out.diags);
    let kinds: Vec<_> = out.tree.root().child_nodes().map(|n| n.kind()).collect();
    assert_eq!(
        kinds,
        [
            SyntaxKind::NetDecl,
            SyntaxKind::VarDecl,
            SyntaxKind::ParamDecl,
            SyntaxKind::VarDecl
        ]
    );
}

#[test]
fn sv_types_are_unsupported_and_recover() {
    // TC24: logic/bit/int/typedef/struct は UN0001 + 回復して後続の宣言を正しく読む。
    for src in [
        "logic [7:0] a;\nreg b;",
        "bit b;\nreg b;",
        "int i = 1;\nreg b;",
        "typedef logic [3:0] nib_t;\nreg b;",
        "struct packed { logic a; int b; } s;\nreg b;",
        "typedef enum { A, B } e_t;\nreg b;",
        "parameter int W = 8;\nreg b;",
    ] {
        let out = parse_decls(src, SV);
        assert_eq!(out.codes(), ["UN0001"], "{src}: {}", out.sexpr());
        let last = out.tree.root().child_nodes().last().unwrap();
        assert_eq!(
            out.tree.to_sexpr(last.id()),
            "(VarDecl (DataType reg) (Declarator Ident) ';')",
            "{src}"
        );
        assert!(
            find_all(&out.tree, SyntaxKind::Error).is_empty(),
            "{src}: {}",
            out.sexpr()
        );
    }
    // 単純な型は VarDecl のまま (型の部分だけ Unsupported)
    let out = parse_decls("logic [7:0] a;", SV);
    assert_eq!(
        out.items(),
        "(VarDecl (DataType (Unsupported logic) (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')) (Declarator Ident) ';')"
    );
    assert!(
        DataType::cast(out.first().child_of_kind(SyntaxKind::DataType).unwrap())
            .unwrap()
            .is_unsupported()
    );
    // 複合のものは宣言全体が Unsupported
    let out = parse_decls("typedef enum { A, B } e_t;", SV);
    assert_eq!(out.first().kind(), SyntaxKind::Unsupported);
    // 1364 のキーワード表では `logic` は識別子 (宣言の始まりではない)
    parse("logic", V, &ParseOptions::default(), |p| {
        assert!(!types::at_decl_start(p));
        p.bump();
    });
}

#[test]
fn decl_recovery() {
    // `;` の欠落: 次が行頭なら挿入扱い (SY0002)。
    let out = parse_decls("reg a\nreg b;", V);
    assert_eq!(out.codes(), ["SY0002"]);
    assert_eq!(out.tree.root().child_nodes().count(), 2);
    // `;` の欠落: 次が同期点 (キーワード) でも挿入扱い。
    let out = parse_decls("reg a wire b;", V);
    assert_eq!(out.codes(), ["SY0002"]);
    // 余計なトークン: `;` まで読み飛ばす。
    let out = parse_decls("reg a b c; reg d;", V);
    assert_eq!(out.codes(), ["SY0001"]);
    let last = out.tree.root().child_nodes().last().unwrap();
    assert_eq!(
        out.tree.to_sexpr(last.id()),
        "(VarDecl (DataType reg) (Declarator Ident) ';')"
    );
    // キーワードを識別子に (TC28 の 8): `reg module;`
    let out = parse_decls("reg module;", V);
    assert_eq!(out.codes(), ["SY0001"]);
    // 初期化子の欠落
    let out = parse_decls("reg a = ; reg b;", V);
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(out.tree.root().child_nodes().count(), 2);
    // 範囲の誤り (TC28 の 13 の型の部分): `]` は閉じ記号なので挿入扱い。
    let out = parse_decls("reg [7:0 a;\nreg b;", V);
    assert_eq!(out.codes(), ["SY0002"]);
    assert_eq!(out.first().kind(), SyntaxKind::VarDecl);
    assert_eq!(VarDecl::cast(out.first()).unwrap().declarators().count(), 1);
    let last = out.tree.root().child_nodes().last().unwrap();
    assert_eq!(last.kind(), SyntaxKind::VarDecl);
    assert!(!last.has_error());
    // 強度の誤り
    let out = parse_decls("wire (strong0, a) w;", V);
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(out.first().kind(), SyntaxKind::NetDecl);
}

#[test]
fn data_type_or_implicit_forms() {
    // ポート・関数の戻り値の型の部分 (A.2.2.1)。暗黙の型 `[7:0]`、`signed` も DataType。
    for (src, want) in [
        (
            "[7:0] a",
            Some(
                "(DataType (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']'))",
            ),
        ),
        ("signed a", Some("(DataType signed)")),
        ("integer a", Some("(DataType integer)")),
        ("reg unsigned a", Some("(DataType reg unsigned)")),
        ("a", None),
        ("wire a", None),
    ] {
        let mut got = None;
        let out = parse(src, V, &ParseOptions::default(), |p| {
            got = types::data_type_or_implicit(p);
            while !p.at_eof() {
                p.bump();
            }
        });
        assert!(out.diags.is_empty());
        match want {
            Some(w) => {
                assert!(got.is_some(), "{src}");
                assert_eq!(out.tree.to_sexpr(out.first().id()), w, "{src}");
            }
            None => assert!(got.is_none(), "{src}"),
        }
    }
    assert!(types::is_net_type(TokenKind::Kw(Keyword::Uwire)));
    assert!(!types::is_net_type(TokenKind::Kw(Keyword::Reg)));
    assert!(!types::is_net_type(TokenKind::Punct(Punct::Semi)));
}

fn ppl(src: &str, ver: svsim_syntax::keywords::KeywordVersion) -> Parsed {
    let out = parse(src, ver, &ParseOptions::default(), |p| {
        assert!(types::param_port_list(p).is_some());
    });
    out.assert_lossless(src);
    out
}

#[test]
fn param_port_list_gold() {
    // A.1.3 parameter_port_list
    let out = ppl("#(parameter W = 8, localparam X = 1)", V);
    assert!(out.diags.is_empty(), "{:?}", out.diags);
    assert_eq!(
        out.items(),
        "(ParamPortList '#' '(' (ParamDecl parameter (Declarator Ident '=' (LiteralExpr UnsizedDecimal))) ',' (ParamDecl localparam (Declarator Ident '=' (LiteralExpr UnsizedDecimal))) ')')"
    );
    // `parameter` を省いた続きの項目は直前の ParamDecl の Declarator
    let out = ppl("#(parameter A = 1, B = 2, parameter [3:0] C = 3)", V);
    assert!(out.diags.is_empty(), "{:?}", out.diags);
    assert_eq!(
        out.items(),
        "(ParamPortList '#' '(' (ParamDecl parameter (Declarator Ident '=' (LiteralExpr UnsizedDecimal)) ',' (Declarator Ident '=' (LiteralExpr UnsizedDecimal))) ',' (ParamDecl parameter (DataType (Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')) (Declarator Ident '=' (LiteralExpr UnsizedDecimal))) ')')"
    );
    // 1800-2023 A.1.3: 先頭のキーワードの省略と空の並び
    let out = ppl("#(W = 8)", V);
    assert!(out.diags.is_empty(), "{:?}", out.diags);
    assert_eq!(
        out.items(),
        "(ParamPortList '#' '(' (ParamDecl (Declarator Ident '=' (LiteralExpr UnsizedDecimal))) ')')"
    );
    let out = ppl("#()", V);
    assert!(out.diags.is_empty());
    assert_eq!(out.items(), "(ParamPortList '#' '(' ')')");
    // 型パラメータ (SV) は UN
    let out = ppl("#(parameter type T = int, parameter W = 1)", SV);
    assert_eq!(out.codes(), ["UN0001"]);
    assert_eq!(find_all(&out.tree, SyntaxKind::ParamDecl).len(), 2);
    // 誤り: 閉じ忘れ
    let out = ppl("#(parameter W = 8", V);
    assert_eq!(out.codes(), ["SY0002"]);
    // 誤り: 項目でないもの
    let out = ppl("#(parameter W = 8, ;)", V);
    assert_eq!(out.codes(), ["SY0001"]);
    // 次が `#` でなければ何もしない
    parse("(", V, &ParseOptions::default(), |p| {
        assert!(types::param_port_list(p).is_none());
        p.bump();
    });
}
