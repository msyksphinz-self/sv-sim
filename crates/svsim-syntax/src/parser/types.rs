//! データ型、ネット型、宣言、パラメータのパース (IEEE 1800-2023 §6、M1-T5)。
//!
//! M1-T4 ではシグネチャだけのスタブ。中身は M1-T5 が書く。
//! SystemVerilog の型キーワード (`logic`、`bit`、`int`、`typedef`、`struct` 等) は `UN0001` で回復する。

use super::{CompletedMarker, Marker, Parser};
use crate::syntax_kind::SyntaxKind;
use crate::token::TokenKind;

/// ネット型のキーワード (`wire tri wand wor tri0 tri1 trireg supply0 supply1 triand trior uwire`、§6.7) なら `true`。
///
/// スタブ: 常に `false`。
pub fn is_net_type(kind: TokenKind) -> bool {
    let _ = kind;
    false
}

/// 次のトークンが宣言 (ネット・変数・`parameter`/`localparam`・`genvar`・`event`、
/// および `UN` で回復する SystemVerilog の型) を始めるなら `true`。ポート宣言 (`input` 等) と
/// `specparam` は含まない (module.rs が扱う)。
///
/// スタブ: 常に `false`。
pub fn at_decl_start(p: &Parser<'_>) -> bool {
    let _ = p;
    false
}

/// 宣言 1 つ (`NetDecl`・`VarDecl`・`ParamDecl`・`GenvarDecl`、末尾の `;` を含む) を読み、
/// `m` をその種類で閉じる。`m` は呼び出し側が属性の前で開いたマーカ (parser/mod.rs の doc)。
/// [`at_decl_start`] が `true` のときに呼ぶ。
///
/// スタブ: `;` まで (含む) を読み飛ばし、`m` を `Error` で閉じる (診断は出さない)。
pub fn decl(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.skip_until(super::TokenSet::EMPTY, super::sync::SEMI);
    m.complete(p, SyntaxKind::Error)
}

/// 型の部分 (`DataType` ノード) を読む: `[reg|integer|time|real|realtime|event] [signed|unsigned] {Range}`。
/// 何も無ければ (暗黙の型で符号も範囲も無い) 何もせず `None`。ポート・関数の戻り値・宣言で使う。
/// ネット型のキーワードは読まない (呼び出し側が [`is_net_type`] で見て消費する)。
///
/// スタブ: `None`。
pub fn data_type_or_implicit(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    let _ = p;
    None
}

/// モジュールのヘッダのパラメータの並び `#( parameter W = 8, ... )` (A.1.3) を `ParamPortList` ノードにする。
/// 次が `#` でなければ何もせず `None`。
///
/// スタブ: `None`。
pub fn param_port_list(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    let _ = p;
    None
}
