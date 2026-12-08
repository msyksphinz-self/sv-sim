//! svsim-syntax の診断コードの表 (plan.md §2.7。接頭辞 LX (字句解析)、SY (構文解析)、UN)。
//!
//! UN の番号はこの crate では `UN0xx` を使う (マネージャ決定: crate ごとに範囲を分ける)。

use svsim_common::diag::DiagCode;

/// 構文解析 (SY) と未対応 (UN0xx) のコードは `parser` で定義し、ここで再エクスポートして [`ALL`] に含める
/// (マネージャ決定。T5/T6 が新しいコードを足すときは parser 側に定義し、ここにも並べる)。
pub use crate::parser::{SY0001, SY0002, SY0003, SY0004, SY0005, SY0006, SY0007, UN0001};

/// 閉じていないブロック注釈 `/* ...` (IEEE 1800-2023 §5.4)。注釈はファイル末尾までとして続ける。
pub const LX0001: DiagCode = DiagCode("LX0001");
/// 閉じていない文字列 (§5.9)。改行 (エスケープされていないもの) かファイル末尾で打ち切る。
pub const LX0002: DiagCode = DiagCode("LX0002");
/// ソースに現れてはならない文字 (§5.6 の識別子・§5.5 の演算子のどれでもない文字。非 ASCII、制御文字など)。
pub const LX0003: DiagCode = DiagCode("LX0003");
/// 基数付きの数値の数字が基数に合わない (§5.7.1。`'b2`、`'hg`、`'d` の x/z と数字の混在など)。
pub const LX0004: DiagCode = DiagCode("LX0004");
/// 基数付きの数値の数字が `_` で始まる (§5.7.1 の文法: 最初の文字は数字)。
pub const LX0005: DiagCode = DiagCode("LX0005");
/// 中身の無いエスケープ識別子 (`\` の直後が空白かファイル末尾。§5.6.1)。
pub const LX0006: DiagCode = DiagCode("LX0006");
/// `` ` `` の後に指令名・マクロ名が無い (§22.5.1)。
pub const LX0007: DiagCode = DiagCode("LX0007");

/// この crate の全診断コード。一意性は svsim-driver の単体テストで全 crate の表を集めて検査する (plan.md §2.7)。
///
/// コードを足したら `pub const XX0000: DiagCode = DiagCode("XX0000");` を定義し、ここにも並べる。
pub const ALL: &[DiagCode] = &[
    LX0001, LX0002, LX0003, LX0004, LX0005, LX0006, LX0007, SY0001, SY0002, SY0003, SY0004, SY0005,
    SY0006, SY0007, UN0001,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_well_formed_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for c in ALL {
            assert_eq!(c.0.len(), 6, "{}", c.0);
            assert!(["LX", "SY", "UN"].contains(&&c.0[..2]), "{}", c.0);
            assert!(c.0[2..].bytes().all(|b| b.is_ascii_digit()), "{}", c.0);
            if c.0.starts_with("UN") {
                assert!(c.0.starts_with("UN00"), "syntax の UN は UN0xx: {}", c.0);
            }
            assert!(seen.insert(c.0), "duplicate {}", c.0);
        }
    }
}
