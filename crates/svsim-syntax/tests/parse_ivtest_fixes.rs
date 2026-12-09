//! ivtest の Parse の Fail の調査で見つかったパーサの不具合の回帰テスト (M1-T6e)。
//!
//! 入力はすべて自作の最小の入力 (ivtest のソースは写さない)。ゴールドは CST の S 式。
//!
//! - 遅延の値と、その後の基数付きの数値 (`#1 'h5`): 1364-2005 A.6.5 / 1800-2023 A.2.2.3 delay_value
//!   は unsigned_number だけなので、`#` の直後のサイズ付きの数値は作らない (§5.7.1)。
//! - システム関数のデータ型の引数 (`$bits(integer)`): 1800-2023 A.8.2 system_tf_call、§20.6.2。
//!   SystemVerilog の構文なので `UN0001` (以前は `SY0001`)。
//! - 非 ANSI のポート宣言・旧形式のタスク/関数の引数宣言の利用者定義の型 (`input foo_t a;`):
//!   1800-2023 A.2.1.2、A.2.7、§6.18。`UN0001` (以前は `SY0001`)。

mod common;

use common::*;
use svsim_common::diag::DiagSink;
use svsim_syntax::keywords::KeywordVersion;
use svsim_syntax::parser::{ParseOptions, PreprocessedTokens, parse_file};
use svsim_syntax::syntax_kind::SyntaxKind;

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

/// 種類 `kind` のノードの S 式を全部。
fn sexprs(out: &Parsed, kind: SyntaxKind) -> Vec<String> {
    find_all(&out.tree, kind)
        .into_iter()
        .map(|n| out.tree.to_sexpr(n.id()))
        .collect()
}

/// 木に `Error` ノードが無いこと。
fn assert_no_error_node(out: &Parsed, src: &str) {
    assert!(
        find_all(&out.tree, SyntaxKind::Error).is_empty(),
        "{src}: {}",
        out.sexpr()
    );
}

// ------------------------------------------------------------------------------------------------
// 遅延の値の後の基数付きの数値 (§5.7.1、§9.4.5、A.2.2.3 delay_value)
// ------------------------------------------------------------------------------------------------

#[test]
fn delay_value_does_not_take_the_following_base_as_its_size() {
    // `#1 'h5`: lexer は `1` の後に空白と基数が続くので `1` を IntSize にする (§5.7.1 はサイズと `'` の
    // 間の空白を許す)。delay_value は unsigned_number だけなので、遅延は `1`、代入する値は `'h5`。
    let cases = [
        (
            "d = #1 'h00010203;",
            "(BlockingAssignStmt (NameExpr Ident) '=' (Delay '#' (LiteralExpr IntSize)) \
             (LiteralExpr IntBase IntDigits) ';')",
        ),
        // `# 9_7 'D 3`: 遅延 97、値 'D3 (基数と数字の間の空白も可、§5.7.1)
        (
            "i = # 9_7 'D 3;",
            "(BlockingAssignStmt (NameExpr Ident) '=' (Delay '#' (LiteralExpr IntSize)) \
             (LiteralExpr IntBase IntDigits) ';')",
        ),
        // 空白なしでも同じ (delay_value に基数付きの数値は無い)
        (
            "i <= #4'd5;",
            "(NonblockingAssignStmt (NameExpr Ident) '<=' (Delay '#' (LiteralExpr IntSize)) \
             (LiteralExpr IntBase IntDigits) ';')",
        ),
        // サイズ付きの値はそのまま (遅延 9、値 1'd0)
        (
            "i = # 9  1'd0;",
            "(BlockingAssignStmt (NameExpr Ident) '=' (Delay '#' (LiteralExpr UnsizedDecimal)) \
             (LiteralExpr IntSize IntBase IntDigits) ';')",
        ),
    ];
    for (stmt, want) in cases {
        let src = format!("module m;\nreg [31:0] d, i;\ninitial begin\n{stmt}\nend\nendmodule\n");
        let out = parse_ver(&src, V);
        assert!(out.diags.is_empty(), "{src}: {:?}", out.diags);
        assert_no_error_node(&out, &src);
        let got = sexprs(&out, SyntaxKind::BlockingAssignStmt)
            .into_iter()
            .chain(sexprs(&out, SyntaxKind::NonblockingAssignStmt))
            .collect::<Vec<_>>();
        assert_eq!(got, [want.to_string()], "{src}");
    }
}

#[test]
fn delay_control_statement_with_based_number_is_a_syntax_error() {
    // `#4'd5 ;` の文: 遅延 `4` の後の文が `'d5 ;` になり、文として読めない (A.2.2.3、A.6.4)。
    let src = "module m;\ninitial #4'd5 ;\nendmodule\n";
    let out = parse_ver(src, V);
    assert_eq!(out.codes(), ["SY0001"], "{:?}", out.diags);
    // 普通の遅延の文は従来どおり
    let src = "module m;\nreg a;\ninitial begin #1 a = 1; #2.5; #(3) a = 0; end\nendmodule\n";
    let out = parse_ver(src, V);
    assert!(out.diags.is_empty(), "{src}: {:?}", out.diags);
    assert_eq!(
        sexprs(&out, SyntaxKind::Delay),
        [
            "(Delay '#' (LiteralExpr UnsizedDecimal))",
            "(Delay '#' (LiteralExpr RealLit))",
            "(Delay '#' '(' (LiteralExpr UnsizedDecimal) ')')",
        ]
    );
}

// ------------------------------------------------------------------------------------------------
// システム関数のデータ型の引数 (1800-2023 A.8.2 system_tf_call、§20.6.2 $bits)
// ------------------------------------------------------------------------------------------------

#[test]
fn system_function_data_type_argument_is_unsupported_not_syntax_error() {
    // `logic`・`int` は 1364-2005 のキーワード表では識別子 (式として読む) なので SV だけ。
    let cases = [
        (V, "integer"),
        (V, "time"),
        (V, "reg [3:0]"),
        (V, "real"),
        (SV, "integer"),
        (SV, "realtime"),
        (SV, "logic [3:0]"),
        (SV, "int"),
    ];
    for (ver, arg) in cases {
        let src = format!(
            "module m;\nreg [3:0] x;\ninitial if ($bits(x) == $bits({arg})) $display(\"ok\");\nendmodule\n"
        );
        let out = parse_ver(&src, ver);
        assert_eq!(out.codes(), ["UN0001"], "{src}: {:?}", out.diags);
        assert_no_error_node(&out, &src);
        let calls = sexprs(&out, SyntaxKind::SystemCallExpr);
        assert!(
            calls
                .iter()
                .any(|c| c.starts_with("(SystemCallExpr SystemIdent (ArgList '(' (Unsupported")),
            "{src}: {calls:?}"
        );
    }
}

#[test]
fn system_function_data_type_argument_gold() {
    // データ型の引数は `Unsupported` ノード 1 つ (範囲を含む)、後ろの式の引数は普通に読む。
    let src = "module m;\ninitial $display($bits(integer), $size(reg [7:0], 1));\nendmodule\n";
    let out = parse_ver(src, V);
    assert_eq!(out.codes(), ["UN0001", "UN0001"], "{:?}", out.diags);
    assert_no_error_node(&out, src);
    let calls = sexprs(&out, SyntaxKind::SystemCallExpr);
    assert_eq!(
        calls[1..],
        [
            "(SystemCallExpr SystemIdent (ArgList '(' (Unsupported integer) ')'))".to_string(),
            "(SystemCallExpr SystemIdent (ArgList '(' (Unsupported reg '[' UnsizedDecimal ':' \
             UnsizedDecimal ']') ',' (LiteralExpr UnsizedDecimal) ')'))"
                .to_string(),
        ],
        "{}",
        out.sexpr()
    );
}

#[test]
fn system_function_expression_arguments_are_unchanged() {
    // 式の引数・空の引数 (A.8.2 list_of_arguments) は従来どおり診断なし
    let src = "module m;\nreg [3:0] x;\ninitial $display($bits(x), , x, $size(x, 1));\nendmodule\n";
    let out = parse_ver(src, V);
    assert!(out.diags.is_empty(), "{src}: {:?}", out.diags);
    // キャスト `integer'(x)` (§6.24.1) は従来どおりの「式の始まり」の UN0001
    let src = "module m;\ninitial $display(integer'(3));\nendmodule\n";
    let out = parse_ver(src, SV);
    assert_eq!(out.codes(), ["UN0001"], "{:?}", out.diags);
    assert!(
        out.diags[0]
            .message
            .contains("expression starting with `integer`"),
        "{:?}",
        out.diags
    );
}

#[test]
fn user_function_with_type_argument_is_still_a_syntax_error() {
    // データ型の引数はシステム関数だけ (A.8.2 tf_call の引数は式)
    let src = "module m;\ninitial x = f(integer);\nendmodule\n";
    let out = parse_ver(src, V);
    assert!(out.codes().contains(&"SY0001"), "{:?}", out.diags);
}

// ------------------------------------------------------------------------------------------------
// 非 ANSI のポート宣言・旧形式の引数宣言の利用者定義の型 (1800-2023 A.2.1.2、A.2.7、§6.18)
// ------------------------------------------------------------------------------------------------

#[test]
fn non_ansi_port_decl_with_user_defined_type_is_unsupported() {
    let src = "module m(a, b);\n  input foo_t a;\n  output wire bar_t b;\nendmodule\n";
    let out = parse_ver(src, SV);
    assert_eq!(out.codes(), ["UN0001", "UN0001"], "{:?}", out.diags);
    assert_no_error_node(&out, src);
    assert_eq!(
        sexprs(&out, SyntaxKind::PortDecl),
        [
            "(PortDecl input (Unsupported Ident) (Declarator Ident) ';')",
            "(PortDecl output wire (Unsupported Ident) (Declarator Ident) ';')",
        ]
    );
}

#[test]
fn task_old_style_argument_with_user_defined_type_is_unsupported() {
    // 旧形式の引数宣言 (A.2.7 tf_item_declaration → tf_port_declaration)。後続の
    // `input integer i;` (1364-2005 A.2.7 task_port_type) は従来どおり読める。
    let src = "module m;\n  task t1;\n    input foo_t i;\n    begin end\n  endtask\n  \
               task t2;\n    input integer i;\n    begin end\n  endtask\nendmodule\n";
    let out = parse_ver(src, V);
    assert_eq!(out.codes(), ["UN0001"], "{:?}", out.diags);
    assert_no_error_node(&out, src);
    assert_eq!(
        sexprs(&out, SyntaxKind::PortDecl),
        [
            "(PortDecl input (Unsupported Ident) (Declarator Ident) ';')",
            "(PortDecl input (DataType integer) (Declarator Ident) ';')",
        ]
    );
}

#[test]
fn non_ansi_port_decl_verilog_forms_are_unchanged() {
    // `input a;`、`input [3:0] a, b;`、`output integer x;` (1364-2005 A.2.1.2)、
    // `output x; integer x;` (§12.3.3 の宣言の分割) は診断なし。
    let src = "module m(a, b, c, x, y);\n  input a;\n  input [3:0] b, c;\n  output integer x;\n  \
               output y;\n  integer y;\nendmodule\n";
    let out = parse_ver(src, V);
    assert!(out.diags.is_empty(), "{src}: {:?}", out.diags);
    assert_no_error_node(&out, src);
}
