//! 文とタイミング制御のパース (IEEE 1800-2023 §9, §12、M1-T6a)。
//!
//! M1-T4 ではシグネチャだけのスタブ。中身は M1-T6a が書く。
//! 文・ブロックの入れ子 1 段ごとに [`Parser::nested`] で包む (`max_nesting`、R-7)。

use super::{CompletedMarker, Parser};
use crate::syntax_kind::SyntaxKind;

/// 次のトークンが文 (statement_or_null。属性 `(*`、`;` を含む) を始めうるなら `true`。
///
/// スタブ: ファイルの終わりとブロックの終わり ([`super::sync::BLOCK_END`]) 以外で `true`。
pub fn at_stmt_start(p: &Parser<'_>) -> bool {
    !p.at_eof() && !p.at_set(super::sync::BLOCK_END)
}

/// 文 1 つ (A.6.4 statement_or_null。前置の属性を含む) を読み、そのノードを返す。
///
/// 必ずノードを 1 つ返す。文を始められないトークンなら `SY0001` を出して回復し、`Error` ノードを返す
/// (同期集合のトークンの手前なら何も消費しない空の `Error` もありうる)。
/// `initial`・`always`・関数・タスクの本体 (module.rs) から呼ぶ。
///
/// スタブ (T6a の完成まで): 文 1 つ分 ([`Parser::skip_balanced`] の規則) を `Error` ノードにまとめる。
/// 診断は出さない (T6b のテストが `SY` 0 を確かめられるように)。
pub fn statement(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    p.skip_balanced();
    m.complete(p, SyntaxKind::Error)
}
