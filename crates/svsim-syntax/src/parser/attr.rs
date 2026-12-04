//! 属性 `(* ... *)` のパース (IEEE 1800-2023 §5.12、M1-T5)。
//!
//! 属性は読んで無視する (R-6)。字句解析は `(` `*` のまま切るので、属性かどうかは位置で判断する。
//! `@(*)`・`@( * )`・`@*` はイベント制御の位置で先に判定する (stmt.rs) ので、ここでは扱わない。
//! `(*)` は属性にしない (中身の無い属性は文法に無い。A.9.1 attribute_instance は attr_spec を 1 つ以上持つ)。

use super::{Parser, TokenSet, expr, sync};
use crate::syntax_kind::SyntaxKind;
use crate::token::{Punct, TokenKind};

/// 次が属性の始まり `(*` なら `true` (`(*)` は属性にしない。plan.md §3.5、R-6)。
///
/// `(` と `*` の間の空白は問わない (`( * a *)` も属性。式の位置で `(` の直後に `*` が来ることは無い)。
pub fn at_attribute(p: &Parser<'_>) -> bool {
    p.at_punct(Punct::LParen)
        && p.nth_at(1, TokenKind::Punct(Punct::Star))
        && !p.nth_at(2, TokenKind::Punct(Punct::RParen))
}

/// 属性の並び `{(* attr_spec {, attr_spec} *)}` (A.9.1) を読み、それぞれを今のノードの子の
/// `Attribute` ノードにする。読んだ属性の個数を返す (無ければ 0 で、何も消費しない)。
///
/// 呼び出し側は、属性を前置できる構文のノードを `start` してからこれを呼ぶ (parser/mod.rs の doc)。
/// 属性の値の式は入れ子 1 段に数える ([`Parser::nested`])。
pub fn attributes(p: &mut Parser<'_>) -> u32 {
    let mut n = 0;
    while at_attribute(p) {
        let m = p.start();
        let _ = p.nested(attribute_body);
        m.complete(p, SyntaxKind::Attribute);
        n += 1;
    }
    n
}

/// 次が属性の終わり `*)` なら `true`。
fn at_attr_end(p: &Parser<'_>) -> bool {
    p.at_punct(Punct::Star) && p.nth_at(1, TokenKind::Punct(Punct::RParen))
}

/// `(* attr_spec {, attr_spec} *)` の中身。
fn attribute_body(p: &mut Parser<'_>) {
    p.bump(); // (
    p.bump(); // *
    loop {
        // attr_spec ::= attr_name [ = constant_expression ]
        let s = p.start();
        if p.at_ident() {
            p.bump();
            if p.eat_punct(Punct::Eq) && expr::expr(p).is_none() {
                s.complete(p, SyntaxKind::AttrSpec);
                recover_to_end(p);
                return;
            }
            s.complete(p, SyntaxKind::AttrSpec);
        } else {
            let found = super::describe_kind(p.current());
            p.error(format!("expected an attribute name, found {found}"));
            s.complete(p, SyntaxKind::AttrSpec);
            recover_to_end(p);
            return;
        }
        if !p.eat_punct(Punct::Comma) {
            break;
        }
    }
    if at_attr_end(p) {
        p.bump();
        p.bump();
    } else {
        p.error("expected `*)` to close the attribute");
        recover_to_end(p);
    }
}

/// 属性の中の誤りの回復: `*)` まで (含む) を `Error` ノードにする。`;`・ブロックの終わり・
/// 最上位の項目の始まり・ファイルの終わりでは、その手前で止まる (`*)` の書き忘れで先を飲み込まない)。
fn recover_to_end(p: &mut Parser<'_>) {
    let stop: TokenSet = sync::SEMI.union(sync::BLOCK_END).union(sync::TOP_START);
    if p.at_eof() || p.at_set(stop) {
        return;
    }
    let m = p.start();
    while !p.at_eof() && !p.at_set(stop) {
        if at_attr_end(p) {
            p.bump();
            p.bump();
            break;
        }
        p.bump();
    }
    m.complete(p, SyntaxKind::Error);
}
