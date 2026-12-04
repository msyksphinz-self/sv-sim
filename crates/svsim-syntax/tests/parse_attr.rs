//! 属性のパースのテスト (IEEE 1800-2023 §5.12、A.9.1、M1-T5、R-6)。
//!
//! `(*` と `@(*)` の区別: 字句解析は `(` `*` のまま切るので、`(*)` (`@(*)`・`@( * )`・`@ (*)` の
//! 括弧の部分) は属性にしない。`@*`・`@(*)` 自体はイベント制御の位置で stmt.rs (M1-T6a) が判定する。

mod common;

use common::*;
use svsim_syntax::ast::AstNode;
use svsim_syntax::ast::expr::Attribute;
use svsim_syntax::parser::{ParseOptions, attr};
use svsim_syntax::syntax_kind::SyntaxKind;

/// 属性の並びを読み、残りは読み飛ばす。読んだ個数を返す。
fn attrs(src: &str) -> (Parsed, u32) {
    let mut n = 0;
    let out = parse(src, V, &ParseOptions::default(), |p| {
        n = attr::attributes(p);
        while !p.at_eof() {
            p.bump();
        }
    });
    out.assert_lossless(src);
    (out, n)
}

#[test]
fn attribute_gold() {
    let (out, n) = attrs("(* full_case, parallel_case *)");
    assert_eq!(n, 1);
    assert!(out.diags.is_empty());
    assert_eq!(
        out.items(),
        "(Attribute '(' '*' (AttrSpec Ident) ',' (AttrSpec Ident) '*' ')')"
    );
    let (out, n) = attrs("(* keep = \"true\", w = 4 * 2 *) (* dont_touch *)");
    assert_eq!(n, 2);
    assert!(out.diags.is_empty(), "{:?}", out.diags);
    assert_eq!(
        out.items(),
        "(Attribute '(' '*' (AttrSpec Ident '=' (LiteralExpr StringLit)) ',' (AttrSpec Ident '=' (BinaryExpr (LiteralExpr UnsizedDecimal) '*' (LiteralExpr UnsizedDecimal))) '*' ')') (Attribute '(' '*' (AttrSpec Ident) '*' ')')"
    );
    let a = Attribute::cast(out.first()).unwrap();
    let names: Vec<_> = a
        .specs()
        .map(|s| String::from_utf8_lossy(s.name().unwrap().text(&out.sm)).into_owned())
        .collect();
    assert_eq!(names, ["keep", "w"]);
    assert!(a.specs().all(|s| s.value().is_some()));
    // 空白を挟んだ `( *` も属性 (式の位置で `(` の直後に `*` が来ることは無い)
    let (out, n) = attrs("( * a * )");
    assert_eq!(n, 1);
    assert!(out.diags.is_empty());
}

#[test]
fn star_paren_is_not_an_attribute() {
    // R-6: `(*)`・`( * )` は属性にしない (`@(*)` の括弧の部分)。何も消費しない。
    for src in ["(*)", "( * )", "(  *)", "(a)", "a", "(", "*"] {
        let (out, n) = attrs(src);
        assert_eq!(n, 0, "{src}");
        assert!(out.diags.is_empty(), "{src}");
        assert!(
            find_all(&out.tree, SyntaxKind::Attribute).is_empty(),
            "{src}"
        );
    }
    // `@(*)` の並び: `@` の後の `(` で at_attribute は false。
    parse("@(*) @( * ) @ (*) @*", V, &ParseOptions::default(), |p| {
        while !p.at_eof() {
            assert!(!attr::at_attribute(p));
            p.bump();
        }
    });
    // 属性の位置の `(*)` 単独は属性にならない (呼び出し側の文法が誤りとして扱う。panic しない)。
    let out = parse_decls("(*) reg a;", V);
    assert!(!out.diags.is_empty());
    assert!(find_all(&out.tree, SyntaxKind::Attribute).is_empty());
}

#[test]
fn attribute_errors_recover() {
    // 名前が無い
    let (out, n) = attrs("(* = 1 *) x");
    assert_eq!(n, 1);
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(out.first().kind(), SyntaxKind::Attribute);
    // `*)` まで読み飛ばし、後ろは残す
    assert_eq!(out.tree.root().child_tokens().count(), 2, "{}", out.sexpr()); // x, Eof
    // 閉じ忘れ: `;` の手前で止まる
    let (out, _) = attrs("(* a b ; reg");
    assert_eq!(out.codes(), ["SY0001"]);
    // 値の欠落
    let (out, _) = attrs("(* a = *) x");
    assert_eq!(out.codes(), ["SY0001"]);
    assert_eq!(out.tree.root().child_tokens().count(), 2, "{}", out.sexpr());
}

#[test]
fn deeply_nested_attributes_hit_nesting_limit() {
    // 属性の値の式の中の属性: 入れ子 1 段に数える (R-7)。2 MiB のスレッドで落ちない。
    let h = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(|| {
            // 段 k: `(* a = b + <段 k+1> c *)`、最も内側: `(* a = c *)` (演算子の後の属性、A.8.3)。
            let make = |n: usize| {
                let mut src = "(* a = b + ".repeat(n);
                src.push_str("(* a = c *)");
                src.push_str(&" c *)".repeat(n));
                src
            };
            let (out, n) = attrs(&make(100));
            assert!(out.diags.is_empty(), "{:?}", out.codes());
            assert_eq!(n, 1);
            assert_eq!(find_all(&out.tree, SyntaxKind::Attribute).len(), 101);
            let (out, _) = attrs(&make(10_000));
            assert_eq!(out.codes(), ["SY0003"]);
        })
        .unwrap();
    h.join().unwrap();
}
