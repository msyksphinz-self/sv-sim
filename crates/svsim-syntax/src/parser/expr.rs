//! 式、範囲、リテラル、連結、呼び出し、min:typ:max、遅延のパース (IEEE 1800-2023 §11、M1-T5)。
//!
//! M1-T4 ではシグネチャだけのスタブ (何も読まずに `None` を返す)。中身は M1-T5 が書く。
//!
//! 式は Pratt で読み、優先順位と結合性は §11.3.2 (plan.md §3.5)。式のノードは
//! [`Parser::complete_expr`] で閉じ、木の深さ (`max_expr_depth`、N-5) を数える。
//! 括弧・連結など構文の入れ子 1 段ごとに [`Parser::nested`] で包む (`max_nesting`、R-7)。

use super::{CompletedExpr, CompletedMarker, Parser};

/// 次のトークンが式を始められるなら `true` (識別子、リテラル、`(`、`{`、単項演算子、システム名 等)。
///
/// スタブ: 常に `false`。
pub fn at_expr_start(p: &Parser<'_>) -> bool {
    let _ = p;
    false
}

/// 式 (A.8.3 expression。条件演算子 `?:` を含む) を 1 つ読む。
///
/// 次のトークンが式を始められなければ `SY0001` を出して `None` を返す (何も消費しない。
/// 回復は呼び出し側)。`<=` は比較として読む (文の位置のノンブロッキング代入は stmt.rs が
/// [`lvalue`] の後で判定する)。
///
/// スタブ: 何も読まずに `None`。
pub fn expr(p: &mut Parser<'_>) -> Option<CompletedExpr> {
    let _ = p;
    None
}

/// min:typ:max 式 (§11.11、A.8.3 mintypmax_expression) を読む: `a` または `a : b : c`
/// (`MinTypMaxExpr`)。遅延の値・ポートの接続・パラメータの値の位置で使う。括弧の中の
/// `(a:b:c)` は [`expr`] が `ParenExpr` の中に `MinTypMaxExpr` として読む。
///
/// 失敗時の扱いは [`expr`] と同じ。スタブ: `None`。
pub fn mintypmax_expr(p: &mut Parser<'_>) -> Option<CompletedExpr> {
    let _ = p;
    None
}

/// 左辺と、文の位置の呼び出し (A.8.5 variable_lvalue / net_lvalue と A.8.2 の呼び出し) を読む:
/// 名前・階層名とその選択 (`a[3]`、`m[1][2][3:0]`、`a[i+:4]`)、連結 `{a, b}`、
/// 関数・タスクの呼び出し `t(a)`、`tb.dut.drive(1)`、`$display(...)`。2 項演算子は読まない
/// (`a <= b` の `<=` の手前で止まる)。
///
/// 文の位置で、続くトークン (`=`、`<=`、`;`) を見て代入か呼び出しの文かを決めるのに使う (stmt.rs)。
/// 失敗時の扱いは [`expr`] と同じ。スタブ: `None`。
pub fn lvalue(p: &mut Parser<'_>) -> Option<CompletedExpr> {
    let _ = p;
    None
}

/// 範囲 `[msb : lsb]` (A.2.5 packed_dimension / unpacked_dimension) を `Range` ノードにする。
/// 次が `[` でなければ何もせず `None`。
///
/// スタブ: `None`。
pub fn range(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    let _ = p;
    None
}

/// 遅延 `#5`、`#d`、`#(1:2:3)`、`#(1, 2, 3)`、`#1.5` (§9.4.1、A.2.2.3) を `Delay` ノードにする。
/// 次が `#` でなければ何もせず `None`。文・ネットの宣言・連続代入・ゲート・代入内の遅延で使う。
///
/// スタブ: `None`。
pub fn delay(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    let _ = p;
    None
}
