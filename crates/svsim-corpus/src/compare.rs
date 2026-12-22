//! Compare 段階: シミュレーションの出力と期待 (ivtest のゴールド等) の照合 (M2 plan.md §9.2、M2-T4)。
//!
//! 照合のしかたはケースの `meta` に書く ([`CompareSpec`]。ivtest のアダプタが作る。[`crate::ivtest`])。
//! ここには「何と何をどう比べるか」の純関数だけを置き、ファイルを読んだり作業ディレクトリを作ったり
//! するのは runner (`svsim-corpus` の `runners.rs` の `CompareRunner`) が行う。
//!
//! ivtest のドライバ (`vvp_reg.pl` と `perl-lib/Diff.pm`、GPL) は**挙動だけ**を読んで、次の規則にした
//! (コードは写していない。固定コミット v13_0 `dfeee909`)。ドライバは iverilog と vvp の標準出力と
//! 標準エラーを 1 つのログにまとめて比べるが、sv-sim はコンパイルの警告の文言が Icarus と違うので、
//! **sv-sim のシミュレーションの標準出力だけ**を比べる (Icarus の警告の行を含むゴールドは一致しない。
//! 基準の計測 `docs/milestones/M2/ivtest-baseline.md` で件数を数えた)。
//!
//! # 照合の種類 ([`CompareSpec`])
//!
//! | 一覧の 4/5 欄目 | 種類 | 規則 |
//! |---|---|---|
//! | `gold=<f>` | [`CompareSpec::Gold`] | 正規化した出力とゴールド `gold/<f>` が行ごとに一致 ([`compare_gold`]) |
//! | `unordered=<f>` | [`CompareSpec::Gold`] (`unordered`) | 正規化した行を並べ替えてから一致 (行の多重集合が同じ) |
//! | `diff=<a>:<b>[:<n>]` | [`CompareSpec::File`] | ケースの作業ディレクトリのファイル `a` と、`<root>/<b>` が、先頭の `n` 行を除いて行ごとに一致 ([`compare_file`]) |
//! | なし | [`CompareSpec::Passed`] | 出力に `PASSED` だけの行がある ([`has_passed_line`]) |
//!
//! - **正規化** (標準出力とゴールド): `svsim-difftest` の Icarus の行の規則
//!   ([`svsim_difftest::normalize::normalize_output`]。最後の行の改行の有無を区別しない、
//!   `VCD info: dumpfile ...` の行を除き、`$finish called at ...` の行は (種類, 時刻) の列に移す) を
//!   両方に掛ける。その前に
//!   **`\r\n` を `\n` にする** (ivtest のドライバは `\r\n` を `\n` にしてから比べる。ゴールドには
//!   CRLF のものがある)。行末の空白は残す (ドライバも残す)。
//! - **`$finish`/`$stop` の行** (M2-T4-fix。IEEE 1800-2023 §20.2): 行の列が一致した後で、(種類, 時刻) の列が
//!   ゴールドと同じことを確かめる (`unordered=` でも順に比べる)。時刻はどちらも設計全体の精度の刻み。
//!   **ゴールドに行が無いのに sv-sim が表示した (またはその逆) なら不一致**にする。ドライバは
//!   `$finish` の行も含めて 1 行ずつ比べるので、固定コミットのゴールドに行が無いのは「この版の Icarus が
//!   表示しなかった」からで、理由は `$finish(0)` (どちらのツールも表示しない) か、表示する `$finish`
//!   に達しないことだけ (`regress-vlg.list`・`regress-fsv.list` のゴールドには行が 1 つも無く、呼び出しは
//!   ほとんどが `$finish(0)`)。Icarus の版の違いで行の無いゴールドが後で見つかっても、規則は緩めずに既知の差
//!   として登録する。
//! - **バイト単位**: 比較はすべてバイト列で行い、メッセージの表示だけ UTF-8 として不正なバイトを置き換える。
//! - **`PASSED` の行** (ゴールドが無い `normal` のケース): ドライバは「ログに、前後の空白を除くと
//!   大文字小文字を区別せずに `passed` だけの行が 1 行でもあれば合格」とする (`FAILED` の行があっても、
//!   `PASSED` の行があれば合格)。同じ規則にする (空白は ASCII の空白と `\x0b`)。正規化はしない。
//!   期待の出力が無いので、`$finish` の時刻も比べない。
//! - **出力ファイルの比較** (`diff=`): ドライバは先頭の `n` 行を**両方**から読み飛ばし、残りを行ごとに
//!   比べ、出力ファイルの余分な行も不一致にする。`\r\n` は `\n` にする。ここでは同じ規則に、最後の行の
//!   改行の有無を区別しないことだけを足す。ツールの行の正規化はしない (VCD 等のファイルなので)。
//!   `n` が数でなければ 0 (ドライバの数値の解釈と同じ)。`b` が無ければ比べられない (ドライバも失敗にする)。
//!   読み飛ばした後に**両方とも行が残らなければ、何も比べていないので失敗**にする
//!   ([`CAT_NOTHING_COMPARED`]。両方が空のファイルのときも。M2-T4-fix)。
//! - ゴールド・期待のファイルが無い (読めない) ときは失敗 (ドライバも失敗にする)。
//!
//! # 対象のケース
//!
//! ivtest の種類 `normal` のケースだけが Compare まで進む ([`crate::ivtest`] の「種類 → 期待」)。
//! `CE` のゴールド (Icarus のエラーメッセージ) と `RE` のゴールドは、sv-sim のメッセージと比べても
//! 意味が無いので比べない (`CE` は Elaborate まで、`RE` は Simulate までの判定のまま)。

use std::collections::BTreeMap;
use std::fmt;

use svsim_difftest::normalize::{
    DiffPart, LineDiff, NormalizedOutput, compare_lines, normalize_output,
};

/// `meta` のキー: 照合の種類 (`gold` / `unordered` / `diff` / `passed`)。このキーが無いケースは照合しない。
pub const META_COMPARE: &str = "compare";
/// `meta` のキー: ゴールド・期待のファイル (チェックアウトからの相対パス)。
pub const META_COMPARE_GOLD: &str = "compare_gold";
/// `meta` のキー: 比べる出力ファイル (`diff=` の `a`。ケースの作業ディレクトリからの相対パス)。
pub const META_COMPARE_OUTPUT: &str = "compare_output";
/// `meta` のキー: 読み飛ばす先頭の行数 (`diff=` の `n`)。
pub const META_COMPARE_SKIP: &str = "compare_skip";

/// `Fail` の分類: 出力がゴールド・期待のファイルと違う。
pub const CAT_MISMATCH: &str = "compare-mismatch";
/// `Fail` の分類: 行は全部同じで、`$finish`/`$stop` の種類・時刻・回数がゴールドと違う。
pub const CAT_END_MISMATCH: &str = "compare-finish-mismatch";
/// `Fail` の分類: `diff=` の比較で、読み飛ばした後に比べる行が 1 行も無い。
pub const CAT_NOTHING_COMPARED: &str = "compare-nothing-compared";
/// `Fail` の分類: ゴールドの無いケースの出力に `PASSED` の行が無い。
pub const CAT_NO_PASSED: &str = "compare-no-passed";
/// `Fail` の分類: ゴールド・期待のファイルが無い・読めない。
pub const CAT_GOLD_MISSING: &str = "compare-gold-missing";
/// `Fail` の分類: `diff=` の出力ファイルが作業ディレクトリに無い (sv-sim が書かなかった)。
pub const CAT_OUTPUT_MISSING: &str = "compare-output-missing";
/// `Fail` の分類: シミュレーションの出力が無い (Simulate を経ずに Compare を呼んだ。内部の誤り)。
pub const CAT_NO_OUTPUT: &str = "compare-no-output";
/// `Fail` の分類: `meta` の照合の指定が誤っている (内部の誤り)。
pub const CAT_BAD_SPEC: &str = "compare-bad-spec";

/// 照合の指定 (モジュールの doc の表)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CompareSpec {
    /// 標準出力とゴールドを比べる。
    Gold {
        /// ゴールド (チェックアウトからの相対パス)。
        gold: String,
        /// 行の順序を問わない (`unordered=`)。
        unordered: bool,
    },
    /// ケースの作業ディレクトリの出力ファイルと期待のファイルを比べる (`diff=`)。
    File {
        /// 出力ファイル (作業ディレクトリからの相対パス)。
        output: String,
        /// 期待のファイル (チェックアウトからの相対パス)。`None` は指定が無い (比べられない)。
        gold: Option<String>,
        /// 先頭の読み飛ばす行数。
        skip: usize,
    },
    /// 出力に `PASSED` の行があることを確かめる (ゴールドの無いケース)。
    Passed,
}

impl CompareSpec {
    /// `meta` に書く (キーは [`META_COMPARE`] 等)。
    pub fn write_meta(&self, meta: &mut BTreeMap<String, String>) {
        let mut put = |k: &str, v: &str| {
            meta.insert(k.to_string(), v.to_string());
        };
        match self {
            CompareSpec::Gold { gold, unordered } => {
                put(META_COMPARE, if *unordered { "unordered" } else { "gold" });
                put(META_COMPARE_GOLD, gold);
            }
            CompareSpec::File { output, gold, skip } => {
                put(META_COMPARE, "diff");
                put(META_COMPARE_OUTPUT, output);
                if let Some(g) = gold {
                    put(META_COMPARE_GOLD, g);
                }
                put(META_COMPARE_SKIP, &skip.to_string());
            }
            CompareSpec::Passed => put(META_COMPARE, "passed"),
        }
    }

    /// `meta` から読む。[`META_COMPARE`] が無ければ `Ok(None)` (照合しないケース)。形が誤っていれば `Err`。
    pub fn from_meta(meta: &BTreeMap<String, String>) -> Result<Option<CompareSpec>, String> {
        let Some(kind) = meta.get(META_COMPARE) else {
            return Ok(None);
        };
        let gold = meta.get(META_COMPARE_GOLD).cloned();
        let need_gold = || {
            gold.clone()
                .ok_or_else(|| format!("`{META_COMPARE_GOLD}` is missing"))
        };
        Ok(Some(match kind.as_str() {
            "gold" | "unordered" => CompareSpec::Gold {
                gold: need_gold()?,
                unordered: kind == "unordered",
            },
            "diff" => CompareSpec::File {
                output: meta
                    .get(META_COMPARE_OUTPUT)
                    .cloned()
                    .ok_or_else(|| format!("`{META_COMPARE_OUTPUT}` is missing"))?,
                gold,
                skip: meta
                    .get(META_COMPARE_SKIP)
                    .map_or(Ok(0), |s| s.parse::<usize>())
                    .map_err(|e| format!("`{META_COMPARE_SKIP}`: {e}"))?,
            },
            "passed" => CompareSpec::Passed,
            other => return Err(format!("unknown compare kind `{other}`")),
        }))
    }
}

/// 照合の不一致。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Mismatch {
    /// 最初の違い (行番号は比べた行で数える。[`compare_file`] では元のファイルの行番号)。
    Diff(LineDiff),
    /// 1 行も比べなかった ([`compare_file`])。
    NothingCompared {
        /// 読み飛ばした行数の指定。
        skip: usize,
        /// 期待のファイルの行数。
        expected_len: usize,
        /// 出力ファイルの行数。
        actual_len: usize,
    },
}

impl Mismatch {
    /// `Fail` の分類。
    pub fn category(&self) -> &'static str {
        match self {
            Mismatch::Diff(d) => match d.part {
                DiffPart::Line => CAT_MISMATCH,
                DiffPart::End => CAT_END_MISMATCH,
            },
            Mismatch::NothingCompared { .. } => CAT_NOTHING_COMPARED,
        }
    }
}

impl fmt::Display for Mismatch {
    /// 1 行の説明 (`results.jsonl` の `message` に入れる)。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let d = match self {
            Mismatch::Diff(d) => d,
            Mismatch::NothingCompared {
                skip,
                expected_len,
                actual_len,
            } => {
                return write!(
                    f,
                    "nothing to compare after skipping {skip} lines (expected {expected_len} lines, got {actual_len} lines)"
                );
            }
        };
        let (at, unit) = match d.part {
            DiffPart::Line => ("line", "lines"),
            DiffPart::End => ("$finish/$stop call", "calls"),
        };
        let (e, a) = d.shown();
        let or_end = |o: &Option<Vec<u8>>, s: String| if o.is_some() { s } else { "<end>".into() };
        write!(
            f,
            "{at} {}: expected {}, got {} (expected {} {unit}, got {} {unit})",
            d.line,
            or_end(&d.expected, e),
            or_end(&d.actual, a),
            d.expected_len,
            d.actual_len
        )
    }
}

/// `\r\n` を `\n` にしてから正規化する (ivtest のドライバの `\r\n` → `\n`。ツールの行の判定より先に行う)。
fn normalize(text: &[u8]) -> NormalizedOutput {
    let mut t = Vec::with_capacity(text.len());
    for (i, b) in text.iter().enumerate() {
        if *b != b'\r' || text.get(i + 1) != Some(&b'\n') {
            t.push(*b);
        }
    }
    normalize_output(&t)
}

/// 標準出力とゴールドを比べる (モジュールの doc)。一致すれば `None`。
pub fn compare_gold(gold: &[u8], actual: &[u8], unordered: bool) -> Option<Mismatch> {
    let mut e = normalize(gold);
    let mut a = normalize(actual);
    if unordered {
        e.lines.sort_unstable();
        a.lines.sort_unstable();
    }
    compare_lines(&e, &a).map(Mismatch::Diff)
}

/// ファイルを行に分ける (最後の行の改行の有無を区別しない。行末の `\r` を 1 つ除く)。
fn file_lines(text: &[u8]) -> Vec<&[u8]> {
    if text.is_empty() {
        return Vec::new();
    }
    let body = text.strip_suffix(b"\n").unwrap_or(text);
    body.split(|b| *b == b'\n')
        .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
        .collect()
}

/// 出力ファイルと期待のファイルを、先頭の `skip` 行を両方から除いて比べる (モジュールの doc)。
/// 一致すれば `None`。1 行も比べなければ [`Mismatch::NothingCompared`]。
pub fn compare_file(expected: &[u8], actual: &[u8], skip: usize) -> Option<Mismatch> {
    let e = file_lines(expected);
    let a = file_lines(actual);
    let n = e.len().max(a.len());
    if n <= skip {
        return Some(Mismatch::NothingCompared {
            skip,
            expected_len: e.len(),
            actual_len: a.len(),
        });
    }
    (skip..n).find_map(|i| {
        let x = e.get(i);
        let y = a.get(i);
        (x != y).then(|| {
            Mismatch::Diff(LineDiff {
                part: DiffPart::Line,
                line: i + 1,
                expected: x.map(|s| s.to_vec()),
                actual: y.map(|s| s.to_vec()),
                expected_len: e.len(),
                actual_len: a.len(),
            })
        })
    })
}

/// 出力に `PASSED` だけの行 (前後の空白を除いて大文字小文字を区別しない) があるか (モジュールの doc)。
pub fn has_passed_line(output: &[u8]) -> bool {
    let space = |b: &u8| b.is_ascii_whitespace() || *b == b'\x0b';
    output.split(|b| *b == b'\n').any(|l| {
        let start = l.iter().position(|b| !space(b)).unwrap_or(l.len());
        let end = l.iter().rposition(|b| !space(b)).map_or(start, |p| p + 1);
        l[start..end].eq_ignore_ascii_case(b"passed")
    })
}

/// [`CompareSpec::File`] の `diff=` の値 (`<a>:<b>[:<n>]`) を分ける。`(a, b, n)`。
///
/// `n` が数でなければ 0 (ivtest のドライバの数値の解釈と同じ)。
pub fn split_diff_field(v: &str) -> (&str, Option<&str>, usize) {
    let mut it = v.split(':');
    let a = it.next().unwrap_or("");
    let b = it.next().filter(|s| !s.is_empty());
    let n = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (a, b, n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 文字列で書くための包み。
    fn compare_gold(g: &str, a: &str, unordered: bool) -> Option<Mismatch> {
        super::compare_gold(g.as_bytes(), a.as_bytes(), unordered)
    }

    fn compare_file(e: &str, a: &str, skip: usize) -> Option<Mismatch> {
        super::compare_file(e.as_bytes(), a.as_bytes(), skip)
    }

    fn diff(m: Option<Mismatch>) -> LineDiff {
        match m {
            Some(Mismatch::Diff(d)) => d,
            o => panic!("{o:?}"),
        }
    }

    // TC54 #1/#2: ゴールドとの一致・1 行の違い
    #[test]
    fn gold_match_and_mismatch() {
        assert_eq!(compare_gold("a\nb\n", "a\nb\n", false), None);
        let m = diff(compare_gold("a\nb\nc\n", "a\nx\nc\n", false));
        assert_eq!(m.line, 2);
        assert_eq!(m.expected.as_deref(), Some(&b"b"[..]));
        assert_eq!(m.actual.as_deref(), Some(&b"x"[..]));
        let m = Mismatch::Diff(m);
        assert_eq!(m.category(), CAT_MISMATCH);
        assert!(
            m.to_string()
                .starts_with("line 2: expected \"b\", got \"x\"")
        );
        // 余分な行・足りない行
        let m = diff(compare_gold("a\n", "a\nb\n", false));
        assert_eq!((m.line, m.expected, m.actual), (2, None, Some("b".into())));
        let m = diff(compare_gold("a\nb\n", "a\n", false));
        assert_eq!((m.line, m.actual), (2, None));
        // 空の出力と空のゴールド
        assert_eq!(compare_gold("", "", false), None);
    }

    // TC54 #3: 正規化 ($finish の行、VCD info の行、最後の改行、CRLF)。行末の空白は残す
    #[test]
    fn gold_normalization() {
        let gold = "VCD info: dumpfile x.vcd opened for output.\r\nv = 1\r\n./ivltests/t.v:9: $finish called at 10 (1s)\r\n";
        let ours = "v = 1\n$finish called at 10 (./ivltests/t.v:9)\n";
        assert_eq!(compare_gold(gold, ours, false), None);
        assert_eq!(compare_gold("a\nb", "a\nb\n", false), None);
        assert!(compare_gold("a \n", "a\n", false).is_some());
        // 空行は残る
        assert!(compare_gold("a\n\nb\n", "a\nb\n", false).is_some());
    }

    // M2-T4-fix の 1 (§20.2): $finish/$stop の時刻・有無・種類。直す前はどれも一致になった
    #[test]
    fn end_calls_must_match_the_gold() {
        let gold = "v = 1\n./ivltests/t.v:9: $finish called at 10 (1s)\n";
        for (ours, want) in [
            ("v = 1\n$finish called at 10 (t.v:9)\n", None),
            (
                "v = 1\n$finish called at 11 (t.v:9)\n",
                Some("$finish at 11"),
            ),
            ("v = 1\n$stop called at 10 (t.v:9)\n", Some("$stop at 10")),
            ("v = 1\n", Some("<end>")),
        ] {
            for unordered in [false, true] {
                let m = compare_gold(gold, ours, unordered);
                assert_eq!(
                    m.as_ref().map(Mismatch::category),
                    want.map(|_| CAT_END_MISMATCH)
                );
                if let (Some(m), Some(w)) = (m, want) {
                    let s = m.to_string();
                    assert!(
                        s.starts_with("$finish/$stop call 1: expected \"$finish at 10\", got ")
                            && s.contains(w),
                        "{s}"
                    );
                }
            }
        }
        // ゴールドに行が無い: Icarus は表示しなかった。sv-sim だけが表示したら不一致
        assert_eq!(compare_gold("v = 1\n", "v = 1\n", false), None);
        let m = compare_gold("v = 1\n", "v = 1\n$finish called at 10 (t.v:9)\n", false);
        assert_eq!(m.map(|m| m.category()), Some(CAT_END_MISMATCH));
    }

    // M2-T4-fix の 2: 不正な UTF-8 のバイトの違い。直す前は両方とも U+FFFD になって一致した
    #[test]
    fn bytes_are_compared() {
        let m = super::compare_gold(b"x\xff\n", b"x\xfe\n", false).unwrap();
        assert!(m.to_string().contains(r"x\xff"), "{m}");
        assert!(super::compare_gold(b"\xff\n", b"\xfe\n", true).is_some());
        assert_eq!(super::compare_gold(b"\xff\r\n", b"\xff\n", false), None);
        assert!(super::compare_file(b"\xff\n", b"\xfe\n", 0).is_some());
        assert!(super::compare_file(b"\xff\n", "\u{fffd}\n".as_bytes(), 0).is_some());
        assert!(has_passed_line(b"\xff\nPASSED\n"));
        assert!(!has_passed_line(b"PASSED\xff\n"));
    }

    // M2-T4-fix の 5: 1 行も比べなければ失敗。直す前は一致になった
    #[test]
    fn file_compare_needs_a_line() {
        for (e, a, skip) in [("a\nb\n", "c\n", 2), ("a\n", "b\n", 99), ("", "", 0)] {
            let m = compare_file(e, a, skip).unwrap();
            assert_eq!(m.category(), CAT_NOTHING_COMPARED, "{e:?} {a:?} {skip}");
            assert!(m.to_string().starts_with("nothing to compare"), "{m}");
        }
        // 片方だけに行が残れば普通の違い
        let m = compare_file("a\nb\n", "a\n", 1).unwrap();
        assert_eq!(m.category(), CAT_MISMATCH);
        assert_eq!(compare_file("a\nb\n", "x\nb\n", 1), None);
    }

    // TC54 #4: unordered= は行の順序を問わない (多重集合)
    #[test]
    fn unordered_gold() {
        assert_eq!(compare_gold("a\nb\nc\n", "c\na\nb\n", true), None);
        assert!(compare_gold("a\nb\nc\n", "c\na\nb\n", false).is_some());
        // 回数が違えば不一致
        assert!(compare_gold("a\na\nb\n", "a\nb\nb\n", true).is_some());
    }

    // TC54 #5: diff= の出力ファイルの比較 (先頭 n 行を両方から除く)
    #[test]
    fn file_compare_with_skip() {
        assert_eq!(compare_file("x\ny\nz\n", "x\ny\nz", 0), None);
        let m = diff(compare_file("x\ny\n", "x\nq\n", 0));
        assert_eq!(m.line, 2);
        // 先頭の 2 行は比べない
        assert_eq!(
            compare_file("$date a\n$version b\nz\n", "1\n2\nz\n", 2),
            None
        );
        assert!(compare_file("1\n2\nz\n", "1\n2\nz\nextra\n", 2).is_some());
        assert!(compare_file("1\n2\nz\n", "1\n2\n", 2).is_some());
        // CRLF
        assert_eq!(compare_file("a\r\nb\r\n", "a\nb\n", 0), None);
        // ツールの行は除かない (ファイルの比較)
        assert!(compare_file("VCD info: dumpfile x opened for output.\na\n", "a\n", 0).is_some());
    }

    // TC54 #6: ゴールドの無い normal のケースの規則 (PASSED だけの行)
    #[test]
    fn passed_line_rule() {
        for (out, want) in [
            ("PASSED\n", true),
            ("  passed  \n", true),
            ("Passed\r\n", true),
            ("\tPASSED\x0b\n", true),
            ("FAILED\nPASSED\n", true),
            ("x\nPASSED", true),
            ("PASSED.\n", false),
            ("Test PASSED\n", false),
            ("PASSED: all\n", false),
            ("FAILED\n", false),
            ("", false),
        ] {
            assert_eq!(has_passed_line(out.as_bytes()), want, "{out:?}");
        }
    }

    #[test]
    fn diff_field() {
        assert_eq!(
            split_diff_field("work/a.vcd:gold/a.vcd.gold:2"),
            ("work/a.vcd", Some("gold/a.vcd.gold"), 2)
        );
        assert_eq!(
            split_diff_field("work/a.dat:gold/a.dat"),
            ("work/a.dat", Some("gold/a.dat"), 0)
        );
        assert_eq!(split_diff_field("a"), ("a", None, 0));
        assert_eq!(split_diff_field("a:b:x"), ("a", Some("b"), 0));
    }

    #[test]
    fn spec_meta_round_trip() {
        for spec in [
            CompareSpec::Gold {
                gold: "iv/gold/a.gold".into(),
                unordered: false,
            },
            CompareSpec::Gold {
                gold: "iv/gold/a.gold".into(),
                unordered: true,
            },
            CompareSpec::File {
                output: "work/a.vcd".into(),
                gold: Some("iv/gold/a.vcd".into()),
                skip: 2,
            },
            CompareSpec::File {
                output: "work/a.vcd".into(),
                gold: None,
                skip: 0,
            },
            CompareSpec::Passed,
        ] {
            let mut m = BTreeMap::new();
            spec.write_meta(&mut m);
            assert_eq!(CompareSpec::from_meta(&m), Ok(Some(spec.clone())), "{m:?}");
        }
        assert_eq!(CompareSpec::from_meta(&BTreeMap::new()), Ok(None));
        let mut m = BTreeMap::new();
        m.insert(META_COMPARE.to_string(), "gold".to_string());
        assert!(CompareSpec::from_meta(&m).is_err());
        m.insert(META_COMPARE.to_string(), "bogus".to_string());
        assert!(CompareSpec::from_meta(&m).is_err());
    }
}
