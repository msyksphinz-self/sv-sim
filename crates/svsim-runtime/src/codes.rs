//! svsim-runtime の診断コードの表 (plan.md §2.7。接頭辞 RT、UN)。
//!
//! RT の番号はこの crate では `RT0xxx` を使う (svsim-interp と同じ接頭辞なので範囲を分ける。
//! interp は `RT1xxx` を想定)。UN の番号は `UN5xx` (マネージャ決定: runtime は UN5xx)。
//! 実行時のエラーはすべて終了コード 3 (plan.md §7.2)。

use svsim_common::diag::DiagCode;

/// 燃料 (命令数、`--fuel`) が尽きた (plan.md §6.6)。
pub const RT0001: DiagCode = DiagCode("RT0001");
/// 同じ時刻のデルタの回数が `--max-delta` を超えた (0 遅延の無限ループ。plan.md §6.6、N-14)。
/// 1 つのスレッドが同じ Active 領域の区切りの中で `--max-delta` を超えて再実行された場合も同じコード
/// (Active 領域の中で互いに起こし合うループ。plan.md §6.3、M1-T28)。
pub const RT0002: DiagCode = DiagCode("RT0002");
/// サブルーチンの呼び出しの深さが `--max-call-depth` を超えた (plan.md §5.4、R-7)。
pub const RT0003: DiagCode = DiagCode("RT0003");
/// フレームの合計が `--max-frame-words` を超えた (plan.md §5.4、R-7)。
pub const RT0004: DiagCode = DiagCode("RT0004");
/// Postponed 領域で信号に書き込もうとした (§4.4.2.9。`SubrStatic` 以外。plan.md §6.4、N-7)。
pub const RT0005: DiagCode = DiagCode("RT0005");
/// Postponed 領域でノンブロッキング代入を予約しようとした (§4.4.2.9、N-7)。
pub const RT0006: DiagCode = DiagCode("RT0006");
/// Postponed 領域で名前付きイベントを起動しようとした (§4.4.2.9、§15.5.1、N-7)。
pub const RT0007: DiagCode = DiagCode("RT0007");
/// (警告) 遅延の後の時刻が表せる範囲 (`u64`) を溢れたので、その事象は起きない (§9.4.1、N-14、V-31)。
pub const RT0008: DiagCode = DiagCode("RT0008");
/// 実行時のその他のエラー (backend・システムタスクが文言を付けて返すもの)。
pub const RT0009: DiagCode = DiagCode("RT0009");
// RT0010〜RT0019 は M2-T10、RT0020〜RT0029 は M2-T11、RT0030〜RT0039 は M2-T12 (docs/milestones/M2/plan.md §2.5)。

// ---- M2-T11b (スイッチ網) ----
/// (注記) スイッチ網の `wand`/`wor` の節点と制御 x/z のスイッチの組が多く、総当たりをやめて広めの範囲で解いた
/// (4 値は正しい値か x。網ごとに 1 回だけ。M2 plan §4.9.3)。
pub const RT0020: DiagCode = DiagCode("RT0020");

// ---- M2-T12 (上書き・切り離したスレッド) ----
/// 切り離したスレッドの引数が本体の automatic 変数と合わない (MIR の不整合。M2 plan §5.3)。
pub const RT0030: DiagCode = DiagCode("RT0030");
/// Postponed 領域で切り離したスレッドを起動しようとした (§4.4.2.9、N-7)。
pub const RT0031: DiagCode = DiagCode("RT0031");

/// (警告) `$readmemh`/`$readmemb` のファイルを開けない。メモリは変えない (§21.4、Q-8 決定)。
pub const RT0101: DiagCode = DiagCode("RT0101");
/// (警告) `$readmemh`/`$readmemb` のファイルの書式の誤り・対象がメモリでない等。メモリは変えない (§21.4)。
pub const RT0102: DiagCode = DiagCode("RT0102");
/// (警告) `$readmemh`/`$readmemb` のアドレスが範囲外 (§21.4、[要VCS確認 V-35])。
pub const RT0103: DiagCode = DiagCode("RT0103");
/// (警告) `$readmemh`/`$readmemb` のデータが指定の範囲より少ない (§21.4、[要VCS確認 V-35])。
pub const RT0104: DiagCode = DiagCode("RT0104");
/// (注記) VCS/Verdi 固有のタスクを無視した (初回だけ。PLAN §10.4)。
pub const RT0105: DiagCode = DiagCode("RT0105");
/// (警告) システムタスクの引数の誤り (`$timeformat` の範囲外の単位、実行時の書式の誤り等)。
pub const RT0106: DiagCode = DiagCode("RT0106");
/// (警告) VCD のファイルを開けない・書けない。VCD の書き出しを止める (§21.7、M1-T17)。
pub const RT0107: DiagCode = DiagCode("RT0107");
/// (警告) VCD のタスクの使い方の誤り (ヘッダの後の `$dumpfile`/`$dumpvars`、スコープの引数が複数の
/// インスタンスに当たる・当たらない等)。その呼び出しは無視するか、注記どおりに扱う (§21.7.1、M1-T17)。
pub const RT0108: DiagCode = DiagCode("RT0108");

/// 実行時に未対応のシステムタスク・関数 (sema を通ったが runtime がまだ実装していないもの)。
pub const UN5001: DiagCode = DiagCode("UN5001");

/// この crate の全診断コード。一意性は svsim-driver の単体テストで全 crate の表を集めて検査する (plan.md §2.7)。
///
/// コードを足したら `pub const XX0000: DiagCode = DiagCode("XX0000");` を定義し、ここにも並べる。
pub const ALL: &[DiagCode] = &[
    RT0001, RT0002, RT0003, RT0004, RT0005, RT0006, RT0007, RT0008, RT0009, RT0101, RT0102, RT0103,
    RT0104, RT0105, RT0106, RT0107, RT0108, UN5001, RT0020, RT0030, RT0031,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// 一意で、システムタスクのコード (`systask::codes::ALL`) を全部含む (M1-T23)。
    #[test]
    fn all_codes_unique_and_complete() {
        let mut v: Vec<&str> = ALL.iter().map(|c| c.0).collect();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), ALL.len());
        for c in crate::systask::codes::ALL {
            assert!(ALL.contains(c), "{c:?} missing from codes::ALL");
        }
    }
}
