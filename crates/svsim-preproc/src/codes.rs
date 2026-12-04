//! svsim-preproc の診断コードの表 (plan.md §2.7。接頭辞 PP、UN)。
//!
//! UN の番号はこの crate では `UN01xx` を使う (マネージャ決定: crate ごとに範囲を分ける。preproc は UN1xx)。

use svsim_common::diag::DiagCode;

/// 未定義のマクロの使用 (IEEE 1800-2023 §22.5.1)。同じ名前の 2 回目以降は、1 ファイルにつき
/// 件数の注記にまとめる (plan.md §3.2、R-31)。
pub const PP0001: DiagCode = DiagCode("PP0001");
/// マクロの実引数が仮引数より多い (§22.5.1)。
pub const PP0002: DiagCode = DiagCode("PP0002");
/// 既定値の無い仮引数に実引数が無い (§22.5.1)。
pub const PP0003: DiagCode = DiagCode("PP0003");
/// 引数付きのマクロを括弧なしで使った (§22.5.1: 既定値があっても括弧は必須)。
pub const PP0004: DiagCode = DiagCode("PP0004");
/// マクロの実引数の並びが閉じていない (`)` の前にファイルが終わった。§22.5.1)。
pub const PP0005: DiagCode = DiagCode("PP0005");
/// マクロ展開の入れ子が `max_expansion_depth` を超えた (再帰的なマクロ。plan.md §3.2、R-7)。
pub const PP0006: DiagCode = DiagCode("PP0006");
/// プリプロセッサの燃料 (処理するトークン数の上限) が尽きた (plan.md §3.2、§8.1 の時間切れ)。
pub const PP0007: DiagCode = DiagCode("PP0007");
/// コンパイラ指令の名前をマクロ名にした (§22.5.1: 指令名は定義済みのマクロ名とみなし、再定義できない)。
pub const PP0008: DiagCode = DiagCode("PP0008");
/// `` `define`` の形の誤り (名前が無い、仮引数の並びの誤り、仮引数の重複。§22.5.1)。
pub const PP0009: DiagCode = DiagCode("PP0009");
/// マクロを別の内容で再定義した (警告。§22.5.1 では後の定義が有効)。
pub const PP0010: DiagCode = DiagCode("PP0010");
/// 対応する `` `ifdef``/`` `ifndef`` の無い `` `elsif``/`` `else``/`` `endif`` (§22.6)。
pub const PP0011: DiagCode = DiagCode("PP0011");
/// `` `ifdef``/`` `ifndef`` に対応する `` `endif`` が無い (ファイルの終わり。§22.6)。
pub const PP0012: DiagCode = DiagCode("PP0012");
/// `` `else`` の後の `` `elsif``/`` `else`` (§22.6)。
pub const PP0013: DiagCode = DiagCode("PP0013");
/// `` `ifdef``/`` `ifndef``/`` `elsif`` の後にマクロ名 (または括弧付きの式) が無い、または式の形の誤り (§22.6)。
pub const PP0014: DiagCode = DiagCode("PP0014");
/// `` `include`` のファイル名の形の誤り (`"file"` でも `<file>` でもない。§22.4)。
pub const PP0015: DiagCode = DiagCode("PP0015");
/// `` `include`` のファイルが見つからない、または読めない (§22.4)。
pub const PP0016: DiagCode = DiagCode("PP0016");
/// `` `include`` の入れ子が `max_include_depth` を超えた (再帰的な include。plan.md §3.2)。
pub const PP0017: DiagCode = DiagCode("PP0017");
/// `` `timescale`` の誤り (数が 1/10/100 でない、単位の誤り、精度が単位より粗い。§22.7)。
pub const PP0018: DiagCode = DiagCode("PP0018");
/// `` `default_nettype`` の値の誤り (§22.8)。
pub const PP0019: DiagCode = DiagCode("PP0019");
/// `` `unconnected_drive`` の引数が `pull0`/`pull1` でない、または `` `nounconnected_drive`` に引数がある (§22.9)。
pub const PP0020: DiagCode = DiagCode("PP0020");
/// 設計要素 (module 等) の中の `` `resetall`` (§22.3)。
pub const PP0021: DiagCode = DiagCode("PP0021");
/// `` `pragma`` の後に pragma の名前が無い、または式の括弧の対応の誤り (§22.11)。
pub const PP0022: DiagCode = DiagCode("PP0022");
/// `` `line`` の引数の誤り (行番号が正の整数でない、ファイル名が文字列でない、level が 0/1/2 でない。§22.12)。
pub const PP0023: DiagCode = DiagCode("PP0023");
/// `` `begin_keywords`` の版指定の誤り (§22.14)。
pub const PP0024: DiagCode = DiagCode("PP0024");
/// 対応する `` `begin_keywords`` の無い `` `end_keywords`` (§22.14)。
pub const PP0025: DiagCode = DiagCode("PP0025");
/// マクロ本体専用の記号 (`` `" ``、`` `\`" ``、` `` `) の誤用 (閉じていない `` `" ``、マクロ本体の外での使用。§22.5.1)。
pub const PP0026: DiagCode = DiagCode("PP0026");
/// `` `undef`` の後にマクロ名が無い (§22.5.2)。
pub const PP0027: DiagCode = DiagCode("PP0027");
/// `` `"...`" `` の中の埋め込みマクロの展開の入れ子が深すぎる (実装の上限。plan.md §3.2、R-7)。
pub const PP0028: DiagCode = DiagCode("PP0028");
/// 暗号化エンベロープを持たない `` `pragma protect`` を無視した (警告。§22.11。暗号化エンベロープは UN0101)。
pub const PP0029: DiagCode = DiagCode("PP0029");

/// 1800-2023 の `` `ifdef``/`` `ifndef``/`` `elsif`` の括弧付きの式 (§22.6)。構文だけ読み、偽として扱う
/// (M1 plan.md §1.3、R-15。対応は M3)。
pub const UN0100: DiagCode = DiagCode("UN0100");
/// `` `pragma protect`` の暗号化エンベロープ (IEEE 1735 の `begin_protected`〜`end_protected`、
/// `key_block`/`data_block`/`digest_block`。§22.11、§34)。M1 では扱わない (PLAN §10.3)。
/// それ以外の `` `pragma protect`` は PP0029 (警告) で無視する。
pub const UN0101: DiagCode = DiagCode("UN0101");

/// この crate の全診断コード。一意性は svsim-driver の単体テストで全 crate の表を集めて検査する (plan.md §2.7)。
///
/// コードを足したら `pub const XX0000: DiagCode = DiagCode("XX0000");` を定義し、ここにも並べる。
pub const ALL: &[DiagCode] = &[
    PP0001, PP0002, PP0003, PP0004, PP0005, PP0006, PP0007, PP0008, PP0009, PP0010, PP0011, PP0012,
    PP0013, PP0014, PP0015, PP0016, PP0017, PP0018, PP0019, PP0020, PP0021, PP0022, PP0023, PP0024,
    PP0025, PP0026, PP0027, PP0028, PP0029, UN0100, UN0101,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_well_formed_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for c in ALL {
            assert_eq!(c.0.len(), 6, "{}", c.0);
            assert!(["PP", "UN"].contains(&&c.0[..2]), "{}", c.0);
            assert!(c.0[2..].bytes().all(|b| b.is_ascii_digit()), "{}", c.0);
            if c.0.starts_with("UN") {
                assert!(c.0.starts_with("UN01"), "preproc の UN は UN1xx: {}", c.0);
            }
            assert!(seen.insert(c.0), "duplicate {}", c.0);
        }
    }
}
