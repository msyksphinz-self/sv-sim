//! svsim-mirgen の診断コードの表 (plan.md §2.7。接頭辞 EL、UN)。
//!
//! EL の番号はこの crate では `EL04xx`、UN の番号は `UN04xx` を使う (crate ごとに範囲を分ける。
//! elab は `EL00xx`/`UN03xx`)。

use svsim_common::diag::DiagCode;

/// 信号 (unpacked 配列を含む) の配置がアリーナのアドレス空間 (`u32` ワード) に収まらない
/// (plan.md §5.3、R-24。panic せずに診断する)。
pub const EL0401: DiagCode = DiagCode("EL0401");
/// 設計全体の信号の配置、またはインスタンスごとの信号表 (`inst_slots`/`inst_refs`) が `u32` の範囲を
/// 溢れる (plan.md §5.1、R-24)。
pub const EL0402: DiagCode = DiagCode("EL0402");
/// 本体のフレーム (automatic なサブルーチンの引数・戻り値・局所変数、一時値) が `u32` ワードに収まらない
/// (plan.md §5.4、R-24)。
pub const EL0403: DiagCode = DiagCode("EL0403");
/// (警告) 待つ信号の無いイベント制御・`wait` (`wait (0)`、`@(1)` 等。§9.4.2、N-2)。プロセスは永久に待つ。
pub const EL0404: DiagCode = DiagCode("EL0404");
/// `fork` の入れ子が深すぎる ([`crate::stmt::MAX_FORK_NESTING`] 段まで。fork の子から親のフレームを
/// たどる段数 (`AutoPlace::up` と検証器の env の鎖) が `u8` のため。§9.3.2。M1-T18-fix m-8)。
pub const EL0405: DiagCode = DiagCode("EL0405");
/// `` `unconnected_drive pull0/pull1`` の下のモジュールの未接続の入力ポート (§22.9。引き上げ・引き下げの
/// 強さは M2)。
pub const UN0401: DiagCode = DiagCode("UN0401");
// UN0404 は欠番 (代入内の `repeat` イベント制御・ノンブロッキングの代入内イベント制御に予定したが、
// sema の `UN0210` が先に止めて mirgen には来ないので使わない。M1-T14c-fix)。
/// `$strobe`/`$monitor` の引数の automatic 変数 (Postponed で評価する合成関数から参照できない。M3)。
pub const UN0405: DiagCode = DiagCode("UN0405");
/// システムタスクのメモリの引数に automatic の配列 (`$readmemh` 等。M3)。
pub const UN0406: DiagCode = DiagCode("UN0406");
/// 名前付きイベントと、信号全体でない式の項目を 1 つのイベント制御に混ぜたもの (`@(e or v[1])`。
/// §9.4.2。名前付きイベントの起動と式の値の変化を区別できないので M3)。
pub const UN0407: DiagCode = DiagCode("UN0407");
/// **一時的なガード** (M2-T5 の統合時、マネージャ): sema (M2-T5) が受け付けるようになった M2a の構文のうち、
/// elab/mirgen/runtime がまだ実行しないもの (ゲート・スイッチ・pull、`wire`/`tri` 以外のネット種別、
/// `inout` ポート、駆動強度・遅延付きの連続代入とネット、手続き的連続代入 `assign`/`force` 系)。
/// 黙って誤った結果を出さないために未対応にする。M2-T8〜T14 で各機能を配線したら、その分の検査を外す。
pub const UN0499: DiagCode = DiagCode("UN0499");

/// この crate の全診断コード。一意性は svsim-driver の単体テストで全 crate の表を集めて検査する (plan.md §2.7)。
///
/// コードを足したら `pub const XX0000: DiagCode = DiagCode("XX0000");` を定義し、ここにも並べる。
pub const ALL: &[DiagCode] = &[
    EL0401, EL0402, EL0403, EL0404, EL0405, UN0401, UN0405, UN0406, UN0407, UN0499,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_unique_and_well_formed() {
        let mut v: Vec<&str> = ALL.iter().map(|c| c.0).collect();
        for c in &v {
            assert!(c.starts_with("EL04") || c.starts_with("UN04"), "{c}");
            assert_eq!(c.len(), 6);
        }
        let n = v.len();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), n);
    }
}
