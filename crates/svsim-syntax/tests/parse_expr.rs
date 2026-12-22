//! 式のパースのテスト (IEEE 1800-2023 §11、M1-T5、test-plan M1-TC23)。
//!
//! ゴールドは CST の S 式 (`SyntaxTree::to_sexpr`)。優先順位は括弧付きの文字列で確かめる。

mod common;

use common::*;
use svsim_syntax::ast::AstNode;
use svsim_syntax::ast::expr::{ArgList, Delay, Expr, PartSelectExpr};
use svsim_syntax::parser::{self, ParseOptions, expr};
use svsim_syntax::syntax_kind::SyntaxKind;
use svsim_syntax::token::{Punct, TokenKind};

// ------------------------------------------------------------------------------------------------
// 優先順位と結合性 (§11.3.2 Table 11-2)
// ------------------------------------------------------------------------------------------------

#[test]
fn precedence_table_tc23() {
    // M1-TC23 の表。
    let cases = [
        ("a + b * c", "(a + (b * c))"),
        ("a - b - c", "((a - b) - c)"),
        // `**` は左結合 (Table 11-2)。sv-tests には `**` の連鎖のケースが無い (報告参照)。
        ("a ** b ** c", "((a ** b) ** c)"),
        // 単項は `**` より強い (Table 11-2)。
        ("-a ** b", "((-a) ** b)"),
        ("a << 1 + 2", "(a << (1 + 2))"),
        ("a < b == c", "((a < b) == c)"),
        ("a & b ^ c | d", "(((a & b) ^ c) | d)"),
        ("a && b || c && d", "((a && b) || (c && d))"),
        ("a ? b : c ? d : e", "(a ? b : (c ? d : e))"),
        ("!a == b", "((!a) == b)"),
        ("a ~^ b", "(a ~^ b)"),
        ("a ^~ b", "(a ^~ b)"),
        ("~&a", "(~&a)"),
        ("~|a", "(~|a)"),
        ("~^a", "(~^a)"),
        ("^~a", "(^~a)"),
    ];
    for (src, want) in cases {
        assert_eq!(expr_bracket(src), want, "{src}");
    }
}

#[test]
fn precedence_all_levels() {
    // §11.3.2: 全段の相対順位。
    let cases = [
        ("a || b && c", "(a || (b && c))"),
        ("a && b | c", "(a && (b | c))"),
        ("a | b ^ c", "(a | (b ^ c))"),
        ("a ^ b & c", "(a ^ (b & c))"),
        ("a & b == c", "(a & (b == c))"),
        ("a == b < c", "(a == (b < c))"),
        ("a < b << c", "(a < (b << c))"),
        ("a << b + c", "(a << (b + c))"),
        ("a + b * c", "(a + (b * c))"),
        ("a * b ** c", "(a * (b ** c))"),
        ("a ** -b", "(a ** (-b))"),
        ("a === b !== c", "((a === b) !== c)"),
        ("a <= b >= c", "((a <= b) >= c)"),
        ("a >>> b <<< c", "((a >>> b) <<< c)"),
        ("a / b % c * d", "(((a / b) % c) * d)"),
        ("a ? b : c || d", "(a ? b : (c || d))"),
        ("a || b ? c : d", "((a || b) ? c : d)"),
        ("a ? b ? c : d : e", "(a ? (b ? c : d) : e)"),
        ("- - a", "(-(-a))"),
        ("~ & a", "(~(&a))"),
        ("a - -b", "(a - (-b))"),
        (
            "a ? b : c ? d : e ? f : g",
            "(a ? b : (c ? d : (e ? f : g)))",
        ),
        ("a ? b : c + d ? e : f", "(a ? b : ((c + d) ? e : f))"),
    ];
    for (src, want) in cases {
        assert_eq!(expr_bracket(src), want, "{src}");
    }
}

#[test]
fn lt_eq_is_comparison_in_expressions() {
    // plan §3.5: 式の中の `<=` は比較。
    assert_eq!(expr_bracket("a <= b"), "(a <= b)");
    assert_eq!(
        expr_gold("a <= b"),
        "(BinaryExpr (NameExpr Ident) '<=' (NameExpr Ident))"
    );
}

// ------------------------------------------------------------------------------------------------
// 一次式とリテラル (§5.7〜§5.9、§23.6)
// ------------------------------------------------------------------------------------------------

#[test]
fn primaries_gold() {
    let cases = [
        ("a", "(NameExpr Ident)"),
        ("\\a+b ", "(NameExpr EscapedIdent)"),
        // §23.6 階層名
        ("tb.dut.cnt", "(HierNameExpr Ident '.' Ident '.' Ident)"),
        // §5.7.1 基数付きの数値は 2〜3 トークン
        ("4'b1010", "(LiteralExpr IntSize IntBase IntDigits)"),
        ("4 'b 1010", "(LiteralExpr IntSize IntBase IntDigits)"),
        ("'hff", "(LiteralExpr IntBase IntDigits)"),
        ("8'sd5", "(LiteralExpr IntSize IntBase IntDigits)"),
        ("4'bxz?1", "(LiteralExpr IntSize IntBase IntDigits)"),
        ("123", "(LiteralExpr UnsizedDecimal)"),
        // §5.7.2 実数、§5.8 時間、§5.9 文字列
        ("1.5e3", "(LiteralExpr RealLit)"),
        ("10ns", "(LiteralExpr TimeLit)"),
        ("\"hi\"", "(LiteralExpr StringLit)"),
        // A.8.4 括弧
        ("(a)", "(ParenExpr '(' (NameExpr Ident) ')')"),
    ];
    for (src, want) in cases {
        assert_eq!(expr_gold(src), want, "{src}");
    }
}

#[test]
fn based_literal_from_macro_expansion() {
    // §5.7.1: 基数の後の数字がマクロ展開由来で `Ident`/`UnsizedDecimal` になった場合
    // (`8'h`V`、`` `define V dead ``)。プリプロセッサはまだ無いので、字句解析の結果の種類を書き換えて模す。
    for (src, idx, kind) in [
        ("8'h dead", 2, TokenKind::Ident),
        ("8'd 255", 2, TokenKind::UnsizedDecimal),
        ("'b x", 1, TokenKind::Ident),
    ] {
        let (sm, f, mut ts) = lex(src, V);
        ts.set_kind(idx, kind);
        let out = parse_tokens(sm, f, &ts, &ParseOptions::default(), |p| {
            let _ = expr::expr(p);
        });
        assert!(out.diags.is_empty(), "{src}: {:?}", out.diags);
        let s = out.items();
        assert!(s.starts_with("(LiteralExpr "), "{src}: {s}");
        assert_eq!(out.first().tokens().count(), idx + 1, "{src}: {s}");
    }
    // サイズの位置の `UnsizedDecimal` (`` `W'hFF``、`` `define W 8 ``)。
    let (sm, f, mut ts) = lex("8 'hFF", V);
    assert_eq!(ts.tokens()[0].kind, TokenKind::IntSize);
    ts.set_kind(0, TokenKind::UnsizedDecimal);
    let out = parse_tokens(sm, f, &ts, &ParseOptions::default(), |p| {
        let _ = expr::expr(p);
    });
    assert!(out.diags.is_empty(), "{:?}", out.diags);
    assert_eq!(
        out.items(),
        "(LiteralExpr UnsizedDecimal IntBase IntDigits)"
    );
}

#[test]
fn literal_errors() {
    // 基数の後に数字が無い。
    let out = parse_expr("4'h + 1");
    assert_eq!(out.codes(), ["SY0001"]);
    assert!(
        out.items()
            .starts_with("(BinaryExpr (LiteralExpr IntSize IntBase) '+'")
    );
}

// ------------------------------------------------------------------------------------------------
// 連結・複製 (§11.4.12)
// ------------------------------------------------------------------------------------------------

#[test]
fn concat_and_replication_gold() {
    assert_eq!(
        expr_gold("{a, b}"),
        "(ConcatExpr '{' (NameExpr Ident) ',' (NameExpr Ident) '}')"
    );
    // §11.4.12.1
    assert_eq!(
        expr_gold("{2{b, c}}"),
        "(ReplicateExpr '{' (LiteralExpr UnsizedDecimal) (ConcatExpr '{' (NameExpr Ident) ',' (NameExpr Ident) '}') '}')"
    );
    assert_eq!(
        expr_gold("{a, {2{b, c}}, 4'h0}"),
        "(ConcatExpr '{' (NameExpr Ident) ',' (ReplicateExpr '{' (LiteralExpr UnsizedDecimal) (ConcatExpr '{' (NameExpr Ident) ',' (NameExpr Ident) '}') '}') ',' (LiteralExpr IntSize IntBase IntDigits) '}')"
    );
    // 回数 0 はパースを通す (意味の検査は sema、TC45)。
    assert_eq!(
        expr_gold("{0{a}}"),
        "(ReplicateExpr '{' (LiteralExpr UnsizedDecimal) (ConcatExpr '{' (NameExpr Ident) '}') '}')"
    );
    // 回数は式。
    assert_eq!(
        expr_gold("{W-1{1'b0}}"),
        "(ReplicateExpr '{' (BinaryExpr (NameExpr Ident) '-' (LiteralExpr UnsizedDecimal)) (ConcatExpr '{' (LiteralExpr IntSize IntBase IntDigits) '}') '}')"
    );
    // 連結の中の連結・複製の中の連結
    assert_eq!(
        expr_gold("{{3{b, c}}, d}"),
        "(ConcatExpr '{' (ReplicateExpr '{' (LiteralExpr UnsizedDecimal) (ConcatExpr '{' (NameExpr Ident) ',' (NameExpr Ident) '}') '}') ',' (NameExpr Ident) '}')"
    );
}

#[test]
fn concat_errors() {
    // 空の要素
    let out = parse_expr("{a, , b}");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(out.find_kind_count(SyntaxKind::NameExpr), 2);
    // 閉じ忘れ (ファイルの終わり)
    let out = parse_expr("{a, b");
    assert_eq!(out.codes(), ["SY0002"]);
    // 複製の中の複製は文法に無い (A.8.1 multiple_concatenation の中は concatenation)。
    let out = parse_expr("{2{3{a}}}");
    assert!(!out.diags.is_empty());
}

trait CountKind {
    fn find_kind_count(&self, k: SyntaxKind) -> usize;
}
impl CountKind for Parsed {
    fn find_kind_count(&self, k: SyntaxKind) -> usize {
        find_all(&self.tree, k).len()
    }
}

// ------------------------------------------------------------------------------------------------
// 選択 (§11.5.1、§11.5.2)
// ------------------------------------------------------------------------------------------------

#[test]
fn selects_gold() {
    assert_eq!(
        expr_gold("a[3]"),
        "(IndexExpr (NameExpr Ident) '[' (LiteralExpr UnsizedDecimal) ']')"
    );
    assert_eq!(
        expr_gold("a[7:0]"),
        "(PartSelectExpr (NameExpr Ident) '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')"
    );
    assert_eq!(
        expr_gold("a[i+:4]"),
        "(PartSelectExpr (NameExpr Ident) '[' (NameExpr Ident) '+:' (LiteralExpr UnsizedDecimal) ']')"
    );
    assert_eq!(
        expr_gold("a[i-:4]"),
        "(PartSelectExpr (NameExpr Ident) '[' (NameExpr Ident) '-:' (LiteralExpr UnsizedDecimal) ']')"
    );
    // §11.5.2 多次元の配列要素とその部分選択
    assert_eq!(
        expr_gold("m[1][2][3:0]"),
        "(PartSelectExpr (IndexExpr (IndexExpr (NameExpr Ident) '[' (LiteralExpr UnsizedDecimal) ']') '[' (LiteralExpr UnsizedDecimal) ']') '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')"
    );
    // 階層名の選択
    assert_eq!(
        expr_gold("tb.mem[i+1]"),
        "(IndexExpr (HierNameExpr Ident '.' Ident) '[' (BinaryExpr (NameExpr Ident) '+' (LiteralExpr UnsizedDecimal)) ']')"
    );
    // 選択は単項より強い
    assert_eq!(expr_bracket("~a[0]"), "(~a[0])");
    // ビュー
    let out = parse_expr("a[i+:4]");
    let ps = PartSelectExpr::cast(out.first()).unwrap();
    assert_eq!(ps.op().unwrap().kind(), TokenKind::Punct(Punct::PlusColon));
    assert_eq!(out.tok_text(ps.left().unwrap().syntax()), "i");
    assert_eq!(out.tok_text(ps.right().unwrap().syntax()), "4");
    assert_eq!(out.tok_text(ps.base().unwrap().syntax()), "a");
}

#[test]
fn select_errors() {
    let out = parse_expr("a[1");
    assert_eq!(out.codes(), ["SY0002"]);
    assert_eq!(out.first().kind(), SyntaxKind::IndexExpr);
    let out = parse_expr("a[]");
    assert_eq!(out.codes(), ["SY0001"]);
    let out = parse_expr("a[1 2]");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(out.first().kind(), SyntaxKind::IndexExpr);
}

// ------------------------------------------------------------------------------------------------
// 呼び出し (§13.4、§20、§21)
// ------------------------------------------------------------------------------------------------

#[test]
fn calls_gold() {
    assert_eq!(
        expr_gold("f(a, b)"),
        "(CallExpr (NameExpr Ident) (ArgList '(' (NameExpr Ident) ',' (NameExpr Ident) ')'))"
    );
    assert_eq!(
        expr_gold("top.u.f(x)"),
        "(CallExpr (HierNameExpr Ident '.' Ident '.' Ident) (ArgList '(' (NameExpr Ident) ')'))"
    );
    assert_eq!(
        expr_gold("$clog2(W)"),
        "(SystemCallExpr SystemIdent (ArgList '(' (NameExpr Ident) ')'))"
    );
    assert_eq!(
        expr_gold("$display()"),
        "(SystemCallExpr SystemIdent (ArgList '(' ')'))"
    );
    assert_eq!(expr_gold("$time"), "(SystemCallExpr SystemIdent)");
    // 空の引数 (A.8.2 list_of_arguments)
    assert_eq!(
        expr_gold("$display(a,,b)"),
        "(SystemCallExpr SystemIdent (ArgList '(' (NameExpr Ident) ',' (EmptyArg) ',' (NameExpr Ident) ')'))"
    );
    assert_eq!(
        expr_gold("$display(,)"),
        "(SystemCallExpr SystemIdent (ArgList '(' (EmptyArg) ',' (EmptyArg) ')'))"
    );
    // 呼び出しの後の選択・演算
    assert_eq!(expr_bracket("f(a) + $time"), "(f(a) + $time)");
    // 関数名の後の属性 (A.8.2 tf_call)
    assert_eq!(
        expr_gold("f (* inline *) (a)"),
        "(CallExpr (NameExpr Ident) (Attribute '(' '*' (AttrSpec Ident) '*' ')') (ArgList '(' (NameExpr Ident) ')'))"
    );
    // ビュー
    let out = parse_expr("$display(a,,b)");
    let Some(Expr::SystemCall(c)) = Expr::cast(out.first()) else {
        panic!()
    };
    let args: Vec<_> = c.args().unwrap().args().map(|a| a.is_some()).collect();
    assert_eq!(args, [true, false, true]);
    let out = parse_expr("f()");
    let al = ArgList::cast(out.first().child_of_kind(SyntaxKind::ArgList).unwrap()).unwrap();
    assert!(al.is_empty());
}

#[test]
fn call_errors() {
    let out = parse_expr("f(a b, c)");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(out.first().kind(), SyntaxKind::CallExpr);
    let out = parse_expr("f(a");
    assert_eq!(out.codes(), ["SY0002"]);
    let out = parse_expr("$f(a, +)");
    assert_eq!(out.codes(), ["SY0001"]);
}

// ------------------------------------------------------------------------------------------------
// min:typ:max (§11.11)
// ------------------------------------------------------------------------------------------------

#[test]
fn mintypmax_gold() {
    assert_eq!(
        expr_gold("(1:2:3)"),
        "(ParenExpr '(' (MinTypMaxExpr (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal)) ')')"
    );
    // 条件演算子の `:` と区別する
    assert_eq!(
        expr_gold("(a ? b : c)"),
        "(ParenExpr '(' (CondExpr (NameExpr Ident) '?' (NameExpr Ident) ':' (NameExpr Ident)) ')')"
    );
    // mintypmax_expr は括弧なしでも読む (遅延・接続・パラメータの値の位置)
    let out = parse("a+1 : b : c", V, &ParseOptions::default(), |p| {
        let _ = expr::mintypmax_expr(p);
    });
    assert!(out.diags.is_empty());
    assert_eq!(
        out.items(),
        "(MinTypMaxExpr (BinaryExpr (NameExpr Ident) '+' (LiteralExpr UnsizedDecimal)) ':' (NameExpr Ident) ':' (NameExpr Ident))"
    );
    // max の欠落
    let out = parse_expr("(1:2)");
    assert_eq!(out.codes(), ["SY0001"]);
}

// ------------------------------------------------------------------------------------------------
// 属性 (§5.12) と SystemVerilog の式の UN
// ------------------------------------------------------------------------------------------------

#[test]
fn attribute_after_operator() {
    // A.8.3: expression binary_operator {attribute_instance} expression
    assert_eq!(
        expr_gold("a + (* foo *) b"),
        "(BinaryExpr (NameExpr Ident) '+' (Attribute '(' '*' (AttrSpec Ident) '*' ')') (NameExpr Ident))"
    );
    assert_eq!(
        expr_gold("- (* foo *) a"),
        "(UnaryExpr '-' (Attribute '(' '*' (AttrSpec Ident) '*' ')') (NameExpr Ident))"
    );
    assert_eq!(
        expr_gold("a ? (* x = 1 *) b : c"),
        "(CondExpr (NameExpr Ident) '?' (Attribute '(' '*' (AttrSpec Ident '=' (LiteralExpr UnsizedDecimal)) '*' ')') (NameExpr Ident) ':' (NameExpr Ident))"
    );
    // ビューは属性を飛ばす
    let out = parse_expr("a + (* foo *) b");
    let Some(Expr::Binary(b)) = Expr::cast(out.first()) else {
        panic!()
    };
    assert_eq!(out.tok_text(b.rhs().unwrap().syntax()), "b");
    assert_eq!(b.op_punct(), Some(Punct::Plus));
}

#[test]
fn sv_expressions_are_unsupported() {
    // M1-TC23 の最後の行: `UN` 診断 + 回復 (M3)。
    for src in [
        "a++",
        "--a",
        "a += 1",
        "int'(x)",
        "a inside {1}",
        "a ==? b",
        "a !=? b",
        "'{1, 2}",
        "x[$]",
        "a -> b",
        "8'(x)",
        "pkg::x",
        "'1",
        "{<<{a, b}}",
        "f(.a(1))",
        "null",
        "(a = b)",
        "tagged Valid (42)",
        "{}",
        "pkg::f(1, 2)",
    ] {
        let out = parse_expr_ver(src, SV);
        assert_eq!(out.codes(), ["UN0001"], "{src}: {}", out.sexpr());
        assert!(
            !find_all(&out.tree, SyntaxKind::Unsupported).is_empty() || src == "'1",
            "{src}: {}",
            out.sexpr()
        );
        // 読み残しが無い (Error ノードにならない)
        assert!(
            find_all(&out.tree, SyntaxKind::Error).is_empty(),
            "{src}: {}",
            out.sexpr()
        );
    }
    // 2 項の形は左右の式を子に持つ
    assert_eq!(
        parse_expr_ver("a ==? b + 1", SV).items(),
        "(Unsupported (NameExpr Ident) '==?' (BinaryExpr (NameExpr Ident) '+' (LiteralExpr UnsizedDecimal)))"
    );
    // UN の後も式を続けて読む
    let out = parse_expr_ver("a++ + b", SV);
    assert_eq!(out.codes(), ["UN0001"]);
    assert_eq!(
        out.items(),
        "(BinaryExpr (Unsupported (NameExpr Ident) '++') '+' (NameExpr Ident))"
    );
}

// ------------------------------------------------------------------------------------------------
// 左辺 (A.8.5) と at_expr_start
// ------------------------------------------------------------------------------------------------

#[test]
fn lvalue_stops_before_binary_operators() {
    for (src, want) in [
        ("a <= b", "(NameExpr Ident)"),
        (
            "m[1][3:0] = b",
            "(PartSelectExpr (IndexExpr (NameExpr Ident) '[' (LiteralExpr UnsizedDecimal) ']') '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')",
        ),
        (
            "{a, b[0]} = c",
            "(ConcatExpr '{' (NameExpr Ident) ',' (IndexExpr (NameExpr Ident) '[' (LiteralExpr UnsizedDecimal) ']') '}')",
        ),
        (
            "tb.dut.drive(1);",
            "(CallExpr (HierNameExpr Ident '.' Ident '.' Ident) (ArgList '(' (LiteralExpr UnsizedDecimal) ')'))",
        ),
        ("t;", "(NameExpr Ident)"),
        (
            "$display(\"x\");",
            "(SystemCallExpr SystemIdent (ArgList '(' (LiteralExpr StringLit) ')'))",
        ),
    ] {
        let mut ok = false;
        let out = parse(src, V, &ParseOptions::default(), |p| {
            ok = expr::lvalue(p).is_some();
            // 残りは読み飛ばす
            while !p.at_eof() {
                p.bump();
            }
        });
        assert!(ok, "{src}");
        assert!(out.diags.is_empty(), "{src}: {:?}", out.diags);
        let first = out.first();
        assert_eq!(out.tree.to_sexpr(first.id()), want, "{src}");
    }
    // 式でないもの
    let out = parse("+ a", V, &ParseOptions::default(), |p| {
        assert!(expr::lvalue(p).is_none());
        assert_eq!(p.token_pos(), 0);
    });
    assert_eq!(out.codes(), ["SY0001"]);
}

#[test]
fn at_expr_start_and_failure_consumes_nothing() {
    for (src, want) in [
        ("a", true),
        ("$t", true),
        ("4'h1", true),
        ("'h1", true),
        ("1.0", true),
        ("\"s\"", true),
        ("(", true),
        ("{", true),
        ("~", true),
        ("-", true),
        (";", false),
        (")", false),
        ("=", false),
        ("end", false),
        ("*", false),
    ] {
        parse(src, V, &ParseOptions::default(), |p| {
            assert_eq!(expr::at_expr_start(p), want, "{src}");
            if !want {
                assert!(expr::expr(p).is_none(), "{src}");
                assert_eq!(p.token_pos(), 0, "{src}");
            }
            while !p.at_eof() {
                p.bump();
            }
        });
    }
}

// ------------------------------------------------------------------------------------------------
// 範囲 (A.2.5) と遅延 (§9.4.1)
// ------------------------------------------------------------------------------------------------

fn range_sexpr(src: &str, ver: svsim_syntax::keywords::KeywordVersion) -> Parsed {
    let out = parse(src, ver, &ParseOptions::default(), |p| {
        while expr::range(p).is_some() {}
    });
    out.assert_lossless(src);
    out
}

#[test]
fn range_gold() {
    let out = range_sexpr("[7:0]", V);
    assert!(out.diags.is_empty());
    assert_eq!(
        out.items(),
        "(Range '[' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ']')"
    );
    let out = range_sexpr("[W-1:0][0:3]", V);
    assert!(out.diags.is_empty());
    assert_eq!(find_all(&out.tree, SyntaxKind::Range).len(), 2);
    // 次が `[` でなければ何もしない
    parse("a", V, &ParseOptions::default(), |p| {
        assert!(expr::range(p).is_none());
        p.bump();
    });
    // §7.4.2 の `[size]` (SV)
    let out = range_sexpr("[8]", SV);
    assert_eq!(out.codes(), ["UN0001"]);
    assert_eq!(out.first().kind(), SyntaxKind::Range);
    // 誤り
    let out = range_sexpr("[7:0", V);
    assert_eq!(out.codes(), ["SY0002"]);
    let out = range_sexpr("[:0]", V);
    assert_eq!(out.codes(), ["SY0001"]);
}

fn delay_out(src: &str) -> Parsed {
    let out = parse(src, V, &ParseOptions::default(), |p| {
        assert!(expr::delay(p).is_some());
    });
    out.assert_lossless(src);
    out
}

#[test]
fn delay_gold() {
    let cases = [
        ("#5", "(Delay '#' (LiteralExpr UnsizedDecimal))"),
        ("#1.5", "(Delay '#' (LiteralExpr RealLit))"),
        ("#1ns", "(Delay '#' (LiteralExpr TimeLit))"),
        ("#d", "(Delay '#' (NameExpr Ident))"),
        ("#(d)", "(Delay '#' '(' (NameExpr Ident) ')')"),
        (
            "#(1:2:3)",
            "(Delay '#' '(' (MinTypMaxExpr (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal)) ')')",
        ),
        (
            "#(1, 2, 3)",
            "(Delay '#' '(' (LiteralExpr UnsizedDecimal) ',' (LiteralExpr UnsizedDecimal) ',' (LiteralExpr UnsizedDecimal) ')')",
        ),
        (
            "#(d + 1)",
            "(Delay '#' '(' (BinaryExpr (NameExpr Ident) '+' (LiteralExpr UnsizedDecimal)) ')')",
        ),
    ];
    for (src, want) in cases {
        let out = delay_out(src);
        assert!(out.diags.is_empty(), "{src}: {:?}", out.diags);
        assert_eq!(out.items(), want, "{src}");
    }
    // `#5 a` の `a` は読まない (文の続き)
    let out = parse("#5 a", V, &ParseOptions::default(), |p| {
        expr::delay(p);
        assert!(p.at_ident());
        p.bump();
    });
    assert!(out.diags.is_empty());
    // ビュー
    let out = delay_out("#(1, 2:3:4, 5)");
    let d = Delay::cast(out.first()).unwrap();
    assert!(d.is_parenthesized());
    let v: Vec<_> = d.values().map(|e| e.map(|e| e.syntax().kind())).collect();
    assert_eq!(
        v,
        [
            Some(SyntaxKind::LiteralExpr),
            Some(SyntaxKind::MinTypMaxExpr),
            Some(SyntaxKind::LiteralExpr)
        ]
    );
    // 誤り
    assert_eq!(delay_out("#;").codes(), ["SY0001"]);
    assert_eq!(delay_out("#(1").codes(), ["SY0002"]);
    // 次が `#` でなければ何もしない
    parse("a", V, &ParseOptions::default(), |p| {
        assert!(expr::delay(p).is_none());
        p.bump();
    });
}

// ------------------------------------------------------------------------------------------------
// 回復 (plan §3.5)
// ------------------------------------------------------------------------------------------------

#[test]
fn recovery_missing_operands() {
    // 演算子の後の被演算子の欠落 (TC28 の 11 の式の部分): SY 1 件、木は BinaryExpr のまま。
    let out = parse_expr("a + ;");
    assert_eq!(out.codes(), ["SY0001"]);
    assert!(out.items().starts_with("(BinaryExpr (NameExpr Ident) '+')"));
    let out = parse_expr("a ? b ;");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(out.first().kind(), SyntaxKind::CondExpr);
    let out = parse_expr("a ? b : ;");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(out.first().kind(), SyntaxKind::CondExpr);
    let out = parse_expr("- ;");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(out.first().kind(), SyntaxKind::UnaryExpr);
    // 閉じない括弧
    let out = parse_expr("(a + b");
    assert_eq!(out.codes(), ["SY0002"]);
    assert_eq!(out.first().kind(), SyntaxKind::ParenExpr);
    // 空の括弧
    let out = parse_expr("()");
    assert_eq!(out.codes(), ["SY0001"]);
    // ファイルの途中で終わる (TC28 の 9)
    let out = parse_expr("a + (b * ");
    assert_eq!(out.codes(), ["SY0001"]);
}

// ------------------------------------------------------------------------------------------------
// 深さの上限 (N-5、R-7)
// ------------------------------------------------------------------------------------------------

fn chain(n: usize, op: &str) -> String {
    let mut s = String::from("a");
    for _ in 1..n {
        s.push_str(op);
        s.push('a');
    }
    s
}

fn parse_with_opts(src: &str, opts: &ParseOptions) -> Parsed {
    parse(src, V, opts, |p| {
        let _ = expr::expr(p);
    })
}

#[test]
fn expr_depth_counts_left_assoc_chains() {
    // N-5: 左結合の連鎖ごとに深さを数える。n 項の連鎖の深さは n (葉 1 + 2 項演算 n-1)。
    let opts = ParseOptions {
        max_expr_depth: 64,
        ..ParseOptions::default()
    };
    let out = parse_with_opts(&chain(64, "+"), &opts);
    assert!(out.diags.is_empty(), "{:?}", out.diags);
    let out = parse_with_opts(&chain(65, "+"), &opts);
    assert_eq!(out.codes(), ["SY0004"]);
    assert_eq!(out.first().kind(), SyntaxKind::Error);
    // 単項の連鎖、条件演算子の右結合の連鎖も同じ
    let un = format!("{}a", "~".repeat(63));
    assert!(parse_with_opts(&un, &opts).diags.is_empty());
    let un = format!("{}a", "~".repeat(64));
    assert_eq!(parse_with_opts(&un, &opts).codes(), ["SY0004"]);
    // `a ? a : a ? a : ... a` で CondExpr k 個の深さは k + 1
    let cond = |k: usize| {
        let mut s = String::new();
        for _ in 0..k {
            s.push_str("a ? a : ");
        }
        s.push('a');
        s
    };
    assert!(parse_with_opts(&cond(63), &opts).diags.is_empty());
    assert_eq!(parse_with_opts(&cond(64), &opts).codes(), ["SY0004"]);
    // 選択の連鎖 `a[0][0]...`
    let sel = |k: usize| format!("a{}", "[0]".repeat(k));
    assert!(parse_with_opts(&sel(63), &opts).diags.is_empty());
    assert_eq!(parse_with_opts(&sel(64), &opts).codes(), ["SY0004"]);
}

#[test]
fn expr_depth_default_limit_exactly() {
    // 既定 2048 ちょうどは通り、+1 は SY0004 が 1 件 (TC33 のパーサの部分)。
    let opts = ParseOptions::default();
    let n = opts.max_expr_depth as usize;
    let out = parse_with_opts(&chain(n, "+"), &opts);
    assert!(out.diags.is_empty());
    let out = parse_with_opts(&chain(n + 1, "+"), &opts);
    assert_eq!(out.codes(), ["SY0004"]);
}

#[test]
fn huge_chains_do_not_overflow() {
    // 10 万項の連鎖・単項・条件演算子・選択: SY0004 が 1 件で正常に終わる (2 MiB のスレッド)。
    let srcs = vec![
        chain(100_000, "+"),
        chain(100_000, " ** "),
        format!("{}a", "- ".repeat(100_000)),
        {
            let mut s = "a ? a : ".repeat(100_000);
            s.push('a');
            s
        },
        format!("a{}", "[0]".repeat(100_000)),
    ];
    let h = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            for src in srcs {
                let out = parse_with_opts(&src, &ParseOptions::default());
                assert_eq!(out.codes(), ["SY0004"], "{}", &src[..20]);
                out.assert_lossless(&src);
            }
        })
        .unwrap();
    h.join().unwrap();
}

#[test]
fn nesting_parens_concat_select_at_limit_on_2mib_stack() {
    // R-7: `max_nesting` ちょうどの括弧・連結・選択・呼び出しの入れ子が 2 MiB のスレッドで通り、+1 は SY0003。
    let h = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(|| {
            let n = ParseOptions::DEFAULT_MAX_NESTING as usize;
            let paren = |k: usize| format!("{}a{}", "(".repeat(k), ")".repeat(k));
            let concat = |k: usize| format!("{}a{}", "{".repeat(k), "}".repeat(k));
            let sel = |k: usize| format!("{}0{}", "a[".repeat(k), "]".repeat(k));
            let call = |k: usize| format!("{}0{}", "f(".repeat(k), ")".repeat(k));
            let mixed = |k: usize| {
                // ( { a[ f( ... の繰り返し (各 1 段)
                let opens = ["(", "{", "a[", "f("];
                let closes = [")", "}", "]", ")"];
                let mut s = String::new();
                for i in 0..k {
                    s.push_str(opens[i % 4]);
                    s.push_str(" -");
                }
                s.push('b');
                for i in (0..k).rev() {
                    s.push_str(closes[i % 4]);
                }
                s
            };
            for make in [
                &paren as &dyn Fn(usize) -> String,
                &concat,
                &sel,
                &call,
                &mixed,
            ] {
                let ok = make(n);
                let out = parse_with_opts(&ok, &ParseOptions::default());
                assert!(out.diags.is_empty(), "{}: {:?}", &ok[..10], out.codes());
                out.assert_lossless(&ok);
                let bad = make(n + 1);
                let out = parse_with_opts(&bad, &ParseOptions::default());
                assert_eq!(out.codes(), ["SY0003"], "{}", &bad[..10]);
                out.assert_lossless(&bad);
                let huge = make(100_000);
                let out = parse_with_opts(&huge, &ParseOptions::default());
                assert_eq!(out.codes(), ["SY0003"]);
            }
        })
        .unwrap();
    h.join().unwrap();
}

#[test]
fn diag_codes_are_registered() {
    // parser の SY/UN は codes::ALL に並んでいる (STATUS 決定事項 M1-T4)。
    for c in parser::CODES {
        assert!(svsim_syntax::codes::ALL.contains(c));
    }
}

// ------------------------------------------------------------------------------------------------
// 部品に分かれた基数付きの数値 (§5.7.1)
// ------------------------------------------------------------------------------------------------

#[test]
fn based_number_takes_every_token_5_7_1() {
    // 大きさ・基数・桁は 1 つの LiteralExpr になる (間の空白は許される)。
    for src in ["8'hff", "8 'h ff", "8 'hff", "'h ff"] {
        let p = parse_expr(src);
        assert!(p.codes().is_empty(), "{src}: {:?}", p.codes());
        assert_eq!(find_all(&p.tree, SyntaxKind::LiteralExpr).len(), 1, "{src}");
        p.assert_lossless(src);
    }
    // 桁の後の空白の先は数値の一部ではない。
    assert!(!parse_expr("8'h 1 f").codes().is_empty());
}
