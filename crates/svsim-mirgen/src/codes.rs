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
/// ネットの解決単位が多すぎる ([`crate::nets::MAX_UNITS`] まで。大きな `tri0`/`tri1`/`trireg` 等の配列。M2 plan.md §4.1)。
pub const EL0406: DiagCode = DiagCode("EL0406");
/// 連続代入の左辺・出力ポートの接続・`pullup`/`pulldown` の端子の選択が定数でない (§10.3.2、表 10-1。定数関数は
/// 使える)。どのビットのドライバか決まらない。
pub const EL0407: DiagCode = DiagCode("EL0407");
/// 内部エラー: 1 つの特殊化のインスタンスの間で、連続のドライバの書き込み先の形が違う (本体を共有できない。M2
/// plan.md §4.3)。正しいエラボの結果では起きない。
pub const EL0408: DiagCode = DiagCode("EL0408");
/// (警告) `%v` の引数が、ネットの定数でない選択 (`w[i]`)。値だけを読むので、強度は strong と出る (§21.2.1.5。
/// MIR の `StrengthOf` は定数の選択だけ)。
pub const EL0409: DiagCode = DiagCode("EL0409");
// UN0401 は欠番 (`unconnected_drive` の下の未接続の入力ポート。M2-T14a で実装した)。
// UN0404 は欠番 (代入内の `repeat` イベント制御・ノンブロッキングの代入内イベント制御に予定したが、
// sema の `UN0210` が先に止めて mirgen には来ないので使わない。M1-T14c-fix)。
/// `$strobe`/`$monitor` の引数の automatic 変数 (Postponed で評価する合成関数から参照できない。M3)。
pub const UN0405: DiagCode = DiagCode("UN0405");
/// システムタスクのメモリの引数に automatic の配列 (`$readmemh` 等。M3)。
pub const UN0406: DiagCode = DiagCode("UN0406");
/// 名前付きイベントと、信号全体でない式の項目を 1 つのイベント制御に混ぜたもの (`@(e or v[1])`。
/// §9.4.2。名前付きイベントの起動と式の値の変化を区別できないので M3)。
pub const UN0407: DiagCode = DiagCode("UN0407");
/// 選択は定数だが、ネットの左辺値どうしとしてつなげられない `inout` の接続 (§23.3.3。黙って未接続にしない)。
pub const UN0408: DiagCode = DiagCode("UN0408");
/// 手続き的連続代入 (§10.6) の対象のうち、まだ動かせない変数 (静的なタスクの変数、連続のドライバを持つ実数・2 値の変数
/// など。`overrides.rs`)。
pub const UN0409: DiagCode = DiagCode("UN0409");
/// **一時的なガード** (M2-T5 の統合時、マネージャ): sema (M2-T5) が受け付けるようになった M2a の構文のうち、
/// elab/mirgen/runtime がまだ実行しないもの (幅の違うポートで両方向に値が伝わる接続)。黙って誤った結果を
/// 出さないために未対応にする。
pub const UN0499: DiagCode = DiagCode("UN0499");

/// この crate の全診断コード。一意性は svsim-driver の単体テストで全 crate の表を集めて検査する (plan.md §2.7)。
///
/// コードを足したら `pub const XX0000: DiagCode = DiagCode("XX0000");` を定義し、ここにも並べる。
pub const ALL: &[DiagCode] = &[
    EL0401, EL0402, EL0403, EL0404, EL0405, EL0406, EL0407, EL0408, EL0409, UN0405, UN0406, UN0407,
    UN0408, UN0409, UN0499,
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
