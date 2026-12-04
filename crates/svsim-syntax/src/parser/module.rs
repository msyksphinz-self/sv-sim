//! 最上位、モジュール、ポート、インスタンスとその配列、generate、ゲート、関数・タスク、
//! specify/specparam の読み飛ばしのパース (IEEE 1800-2023 §23, §27〜§30、M1-T6b)。
//!
//! M1-T4 ではシグネチャだけのスタブ。中身は M1-T6b が書く。
//! モジュール項目の中の文は [`super::stmt::statement`] を、宣言は [`super::types::decl`] を呼ぶ。

use super::Parser;

/// 最上位の項目 1 つ (A.1.2 description) を読み、今のノード (`SourceText`) の子にする:
/// `ModuleDecl`、未対応の構文 (UDP・`config`・SystemVerilog の `package` 等。`UN0001` と `Unsupported`)、
/// それ以外 (`SY0001` と回復)。
///
/// ファイルの終わりでは呼ばない ([`super::parse_file`] が保証する)。トークンを 1 つ以上消費すること
/// (消費しなければ `parse_file` が 1 トークンを `Error` にして進める)。
///
/// スタブ: `SY0001` を 1 件出して、ファイルの終わりまでを `Error` ノードにする。
pub fn description(p: &mut Parser<'_>) {
    p.error("module parsing is not implemented yet (M1-T6b)");
    p.skip_until(super::TokenSet::EMPTY, super::TokenSet::EMPTY);
}
