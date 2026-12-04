//! 標準出力の正規化と行ごとの比較 (plan.md §9.3)。
//!
//! # 正規化の規則 (TC39 の「T9a が決めて doc に書く」分を含む)
//! 1. 出力を `\n` で行に分ける。**最後の行の改行の有無は区別しない** (`"a\nb"` と `"a\nb\n"` は同じ)。
//!    ただし改行だけの行 (空行) は残す (`"a\n\n"` は `["a", ""]`)。
//! 2. **行末の空白は残す** (`%5d` などの書式で意味を持つため)。`\r` も普通の文字として扱う
//!    (`\r\n` を `\n` に直さない)。比較はバイト単位で行う。
//! 3. 次のツール固有の行を除く (他の行の順序と内容は変えない):
//!    - Icarus: `VCD info: dumpfile <name> opened for output.`
//!    - Icarus: `<file>:<line>: $finish called at <t> (<unit>)`、同じ形の `$stop called at`
//!    - sv-sim: `$finish called at ...`、`$stop called at ...` (plan.md §6.4、行頭から)
//!
//! 終了コードは比べない (§9.3)。

use std::fmt;

/// 正規化した出力 (行の列。改行文字は含まない)。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NormalizedOutput {
    /// 行。
    pub lines: Vec<String>,
}

impl NormalizedOutput {
    /// 行を `\n` でつなぎ、各行の後に `\n` を付けた文字列 (空なら空文字列)。
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for l in &self.lines {
            s.push_str(l);
            s.push('\n');
        }
        s
    }
}

/// 出力を正規化する (規則はモジュールの doc)。
pub fn normalize_output(text: &str) -> NormalizedOutput {
    let body = text.strip_suffix('\n').unwrap_or(text);
    if text.is_empty() {
        return NormalizedOutput::default();
    }
    let lines = body
        .split('\n')
        .filter(|l| !is_tool_line(l))
        .map(str::to_owned)
        .collect();
    NormalizedOutput { lines }
}

/// 除く対象のツール固有の行か。
pub fn is_tool_line(line: &str) -> bool {
    // Icarus: VCD info: dumpfile x.vcd opened for output.
    if line.starts_with("VCD info: dumpfile ") && line.ends_with(" opened for output.") {
        return true;
    }
    // sv-sim: $finish called at <time> (<file>:<line>)   (plan.md §6.4)
    if line.starts_with("$finish called at ") || line.starts_with("$stop called at ") {
        return true;
    }
    // Icarus: <file>:<line>: $finish called at <t> (<unit>)
    for key in [": $finish called at ", ": $stop called at "] {
        if let Some(pos) = line.find(key)
            && is_file_line_prefix(&line[..pos])
            && line.ends_with(')')
        {
            return true;
        }
    }
    false
}

/// `<file>:<digits>` の形か。
fn is_file_line_prefix(s: &str) -> bool {
    match s.rsplit_once(':') {
        Some((file, num)) => {
            !file.is_empty() && !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit())
        }
        None => false,
    }
}

/// 2 つの出力の最初の違い。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineDiff {
    /// 最初に違う行の番号 (1 始まり、正規化後の行で数える)。
    pub line: usize,
    /// 期待側の行 (`None` は期待側が先に終わった)。
    pub expected: Option<String>,
    /// 実際の行 (`None` は実際の出力が先に終わった)。
    pub actual: Option<String>,
    /// 期待側の行数。
    pub expected_len: usize,
    /// 実際の行数。
    pub actual_len: usize,
}

impl fmt::Display for LineDiff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let show = |o: &Option<String>| match o {
            Some(s) => format!("{s:?}"),
            None => "<end of output>".to_owned(),
        };
        write!(
            f,
            "first difference at line {} (expected {} lines, actual {} lines)\n  expected: {}\n  actual:   {}",
            self.line,
            self.expected_len,
            self.actual_len,
            show(&self.expected),
            show(&self.actual)
        )
    }
}

/// 正規化した 2 つの出力を行ごとに比べる。一致すれば `None`。
pub fn compare_lines(expected: &NormalizedOutput, actual: &NormalizedOutput) -> Option<LineDiff> {
    let n = expected.lines.len().max(actual.lines.len());
    (0..n).find_map(|i| {
        let e = expected.lines.get(i);
        let a = actual.lines.get(i);
        (e != a).then(|| LineDiff {
            line: i + 1,
            expected: e.cloned(),
            actual: a.cloned(),
            expected_len: expected.lines.len(),
            actual_len: actual.lines.len(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> NormalizedOutput {
        NormalizedOutput {
            lines: v.iter().map(|s| s.to_string()).collect(),
        }
    }

    /// TC39 正規化: ツール固有の行だけが消え、他の行 (空行を含む) の順序と内容は不変 (§9.3)。
    #[test]
    fn drops_tool_lines_only() {
        let text = "VCD info: dumpfile x.vcd opened for output.\n\
                    a = 1\n\
                    \n\
                    top.v:12: $finish called at 100 (1s)\n\
                    sub/t b.v:3: $stop called at 5000 (1ps)\n\
                    $finish called at 100 (top.v:12)\n\
                    $stop called at 7 (top.v:3)\n\
                    b =   2  \n";
        assert_eq!(normalize_output(text), lines(&["a = 1", "", "b =   2  "]));
    }

    #[test]
    fn keeps_lookalike_lines() {
        let keep = [
            "VCD info: dumpfile x.vcd",
            "x: $finish called at 100 (1s)",
            "top.v:: $finish called at 1 (1s)",
            "top.v:1: $finish called at 1",
            " $finish called at 1 (t.v:1)",
            "note: $finish called at 1 (1s)",
        ];
        for l in keep {
            assert!(!is_tool_line(l), "dropped: {l}");
        }
    }

    /// TC39: 最終行の改行の有無は区別しない。行末の空白は残す。
    #[test]
    fn trailing_newline_and_spaces() {
        assert_eq!(normalize_output("a\nb"), normalize_output("a\nb\n"));
        assert_eq!(normalize_output("a\n\n"), lines(&["a", ""]));
        assert_ne!(normalize_output("a \n"), normalize_output("a\n"));
        assert_eq!(normalize_output(""), lines(&[]));
        assert_eq!(normalize_output("\n"), lines(&[""]));
        assert_eq!(normalize_output("a\r\n"), lines(&["a\r"]));
    }

    #[test]
    fn to_text_round_trip() {
        let n = lines(&["a", "", "b"]);
        assert_eq!(n.to_text(), "a\n\nb\n");
        assert_eq!(normalize_output(&n.to_text()), n);
    }

    /// TC39 比較: 1 行だけ違う出力は不一致で、最初に違う行番号と両方の行を報告する。
    #[test]
    fn compare_reports_first_difference() {
        let e = lines(&["a", "b", "c"]);
        assert_eq!(compare_lines(&e, &e.clone()), None);
        let d = compare_lines(&e, &lines(&["a", "B", "c"])).unwrap();
        assert_eq!(d.line, 2);
        assert_eq!(d.expected.as_deref(), Some("b"));
        assert_eq!(d.actual.as_deref(), Some("B"));
        let s = d.to_string();
        assert!(
            s.contains("line 2") && s.contains("\"b\"") && s.contains("\"B\""),
            "{s}"
        );
    }

    #[test]
    fn compare_length_mismatch() {
        let d = compare_lines(&lines(&["a"]), &lines(&["a", "b"])).unwrap();
        assert_eq!(d.line, 2);
        assert_eq!(d.expected, None);
        assert_eq!(d.actual.as_deref(), Some("b"));
        let d = compare_lines(&lines(&["a", ""]), &lines(&["a"])).unwrap();
        assert_eq!(
            (d.line, d.expected.as_deref(), d.actual),
            (2, Some(""), None)
        );
    }
}
