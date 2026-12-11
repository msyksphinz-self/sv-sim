//! svsim-driver の診断コードの表 (plan.md §2.7。接頭辞 DR、UN)。
//!
//! DR はオプション・filelist・ファイルの読み込み・全体の打ち切りの診断 (plan.md §7.1)。
//! 終了コード (plan.md §7.2) は [`is_usage_error`] のものが 2 (使い方の誤り)、それ以外のエラーが 1。

use svsim_common::diag::DiagCode;

/// 入力ファイルが無い、または読めない (plan.md §7.2: 終了コード 2)。
pub const DR0001: DiagCode = DiagCode("DR0001");
/// 入力ファイルが大きすぎる (`SourceFile` の上限 4 GiB 以上。plan.md §7.1 R-24)。読む前に大きさを確かめる。
pub const DR0002: DiagCode = DiagCode("DR0002");
/// filelist の中の環境変数 (`$VAR`、`${VAR}`) が定義されていない (plan.md §7.1 R-18、STATUS M1-TP Q-8:
/// エラー、終了コード 1)。
pub const DR0003: DiagCode = DiagCode("DR0003");
/// filelist の書き方の誤り (閉じていない `/* */`、閉じていない `${`、filelist の入れ子が深すぎる・循環)。
pub const DR0004: DiagCode = DiagCode("DR0004");
/// 意味の無い VCS のオプション (`-full64`、`-debug_access+all` 等) を無視した (警告。PLAN §10.4)。
pub const DR0005: DiagCode = DiagCode("DR0005");
/// エラー診断の総数が `--max-errors` に達したので、その段階の終わりで打ち切った (注記。plan.md §7.1 R-31)。
pub const DR0006: DiagCode = DiagCode("DR0006");
/// 入力ファイルが許された場所の外にある (コーパスの runner がチェックアウトの外に出ない検査をフックで
/// 有効にしたとき。plan.md §8.6)。
pub const DR0007: DiagCode = DiagCode("DR0007");
/// 入力ファイルが 1 つも無い (plan.md §7.2: 終了コード 2)。
pub const DR0008: DiagCode = DiagCode("DR0008");

/// `-y` のライブラリディレクトリが無い (警告。M1-T18)。
pub const DR0009: DiagCode = DiagCode("DR0009");
/// 内部エラー: 生成した MIR が検証器 (`svsim_mir::verify`) を通らなかった (実行しない。M1-T18)。
pub const DR0010: DiagCode = DiagCode("DR0010");
/// `-l` のログファイルを開けない・書けない (使い方の誤り、終了コード 2。M1-T18、M1-T18-fix m-3)。
pub const DR0011: DiagCode = DiagCode("DR0011");

/// `-v`/`-y` で見つけたライブラリのファイルが読めない (エラー、終了コード 1。M1-T18-fix)。
pub const DR0012: DiagCode = DiagCode("DR0012");
/// `--vcd` のファイルが入力ファイルと同じ (上書きを防ぐ。使い方の誤り、終了コード 2。M1-T18-fix)。
pub const DR0013: DiagCode = DiagCode("DR0013");

/// この crate の全診断コード。一意性は [`all_codes`] を使う単体テストで全 crate の表を集めて検査する
/// (plan.md §2.7、受け入れ基準 A-4)。
///
/// コードを足したら `pub const XX0000: DiagCode = DiagCode("XX0000");` を定義し、ここにも並べる。
pub const ALL: &[DiagCode] = &[
    DR0001, DR0002, DR0003, DR0004, DR0005, DR0006, DR0007, DR0008, DR0009, DR0010, DR0011, DR0012,
    DR0013,
];

/// 終了コード 2 (使い方の誤り。plan.md §7.2) にする診断コード。
pub fn is_usage_error(code: DiagCode) -> bool {
    code == DR0001 || code == DR0008 || code == DR0011 || code == DR0013
}

/// 全 crate の診断コードの表 (crate 名, 表)。一意性の検査と、コードの一覧の表示に使う。
pub fn all_codes() -> Vec<(&'static str, &'static [DiagCode])> {
    vec![
        ("svsim-syntax", svsim_syntax::codes::ALL),
        ("svsim-preproc", svsim_preproc::codes::ALL),
        ("svsim-sema", svsim_sema::codes::ALL),
        ("svsim-elab", svsim_elab::codes::ALL),
        ("svsim-mirgen", svsim_mirgen::codes::ALL),
        ("svsim-runtime", svsim_runtime::codes::ALL),
        ("svsim-interp", svsim_interp::codes::ALL),
        ("svsim-driver", ALL),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// plan.md §2.7 / 受け入れ基準 A-4: 全 crate の診断コードが一意で、`<接頭辞><4 桁>` の形。
    /// 接頭辞は crate ごとに決まったもの (UN はどの crate でもよい)。
    #[test]
    fn all_codes_unique_and_well_formed() {
        let allowed: BTreeMap<&str, &[&str]> = [
            ("svsim-syntax", &["LX", "SY", "UN"][..]),
            ("svsim-preproc", &["PP", "UN"][..]),
            ("svsim-sema", &["SM", "UN"][..]),
            ("svsim-elab", &["EL", "UN"][..]),
            ("svsim-mirgen", &["EL", "SM", "UN"][..]),
            ("svsim-runtime", &["RT", "UN"][..]),
            ("svsim-interp", &["RT", "UN"][..]),
            ("svsim-driver", &["DR", "UN"][..]),
        ]
        .into_iter()
        .collect();
        let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
        let mut total = 0;
        for (krate, codes) in all_codes() {
            for c in codes {
                total += 1;
                let s = c.0;
                assert_eq!(s.len(), 6, "{krate}: {s}");
                let (prefix, digits) = s.split_at(2);
                assert!(
                    digits.bytes().all(|b| b.is_ascii_digit()),
                    "{krate}: {s} must be <prefix><4 digits>"
                );
                assert!(
                    allowed[krate].contains(&prefix),
                    "{krate}: unexpected prefix in {s}"
                );
                if let Some(prev) = seen.insert(s, krate) {
                    panic!("duplicate diagnostic code {s} in {prev} and {krate}");
                }
            }
        }
        assert!(total >= ALL.len());
        assert!(seen.contains_key("SY0001") && seen.contains_key("PP0001"));
    }

    #[test]
    fn usage_codes() {
        assert!(is_usage_error(DR0001));
        assert!(is_usage_error(DR0008));
        assert!(!is_usage_error(DR0003)); // M1-TP Q-8: 未定義の環境変数は終了コード 1
        assert!(!is_usage_error(DR0002));
    }
}
