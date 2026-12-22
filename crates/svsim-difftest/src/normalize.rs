//! 標準出力の正規化と行ごとの比較 (plan.md §9.3)。
//!
//! # 正規化の規則 (TC39 の「T9a が決めて doc に書く」分を含む)
//! 1. 出力を `\n` で行に分ける。**最後の行の改行の有無は区別しない** (`"a\nb"` と `"a\nb\n"` は同じ)。
//!    ただし改行だけの行 (空行) は残す (`"a\n\n"` は `["a", ""]`)。
//! 2. **行末の空白は残す** (`%5d` などの書式で意味を持つため)。`\r` も普通の文字として扱う
//!    (`\r\n` を `\n` に直さない)。**比較はバイト単位**で行い、UTF-8 として不正なバイトの置き換えは
//!    表示のときだけ行う (M2-T4-fix)。
//! 3. 次のツール固有の行を行の列から除く (他の行の順序と内容は変えない):
//!    - Icarus: `VCD info: dumpfile <name> opened for output.`
//!    - `$finish`/`$stop` の終了の行 (下の 4)
//! 4. 終了の行は捨てずに、(種類, 時刻) の列 ([`NormalizedOutput::ends`]) として取り出す (M2-T4-fix):
//!    - Icarus: `<file>:<line>: $finish called at <t> (<unit>)`。v13 は引数を書いた呼び出しを
//!      `$finish(1) called at ...` と表示するので、`(<n>)` があってもよい。
//!    - sv-sim: `$finish called at <t> (<file>:<line>)` (plan.md §6.4、行頭から)
//!    - どちらも `$stop` は同じ形。時刻が 10 進の整数でない等、形の違う行は普通の行として残す。
//!
//! # 終了の行の比べ方 (IEEE 1800-2023 §20.2、M2-T4-fix)
//! - [`compare_lines`] は、行の列が一致した後で、終了の列 (種類と時刻と回数) も比べる。ファイル名と行番号、
//!   引数、他の行との前後は比べない。
//! - **時刻の単位は両方とも設計全体の精度 (`timescale` の精度の最小。§3.14.3) の刻み**なので、換算せずに
//!   整数どうしを比べる。確かめたもの: Icarus の期待出力 `timescale_mix` (1ns/1ps・10ns/1ns・1ps/1ps の
//!   混在) の `300753 (1ps)` と sv-sim の `300753`、ivtest の `sdf_interconnect1` (1ns/1ps で 25 ns の
//!   `$finish` が `25000 (1ps)`)。sv-sim の行には単位が無いので、Icarus の行の単位の文字列は比べない。
//! - **片方にだけ終了の行があれば不一致**。`$finish(0)` は Icarus も sv-sim も何も表示しない (§20.2 の
//!   表の 0) ので、両方に無くて一致する。期待出力に行が無いことは「Icarus では表示する `$finish` に
//!   達しなかった」ことを意味し、例外は設けない (ツールの版などで行の無い期待出力が見つかったら、
//!   規則を緩めずに既知の差として登録する)。
//!
//! 終了コードは比べない (§9.3)。

use std::fmt;

/// 終了の行の種類 (§20.2)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EndKind {
    /// `$finish`。
    Finish,
    /// `$stop`。
    Stop,
}

impl EndKind {
    /// タスクの名前 (`$finish`、`$stop`)。
    pub fn name(self) -> &'static str {
        match self {
            EndKind::Finish => "$finish",
            EndKind::Stop => "$stop",
        }
    }
}

/// 出力に現れた `$finish`/`$stop` の 1 回 (モジュールの doc の 4)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EndCall {
    /// 種類。
    pub kind: EndKind,
    /// 時刻 (設計全体の精度の刻み)。
    pub time: u64,
}

impl fmt::Display for EndCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}", self.kind.name(), self.time)
    }
}

/// 正規化した出力 (行の列と、終了の列)。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NormalizedOutput {
    /// 行 (改行文字は含まない)。
    pub lines: Vec<Vec<u8>>,
    /// `$finish`/`$stop` の列 (現れた順)。
    pub ends: Vec<EndCall>,
}

impl NormalizedOutput {
    /// 行を `\n` でつなぎ、各行の後に `\n` を付けたもの (空なら空)。終了の列は含まない。
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = Vec::new();
        for l in &self.lines {
            s.extend_from_slice(l);
            s.push(b'\n');
        }
        s
    }
}

/// 出力を正規化する (規則はモジュールの doc)。
pub fn normalize_output(text: &(impl AsRef<[u8]> + ?Sized)) -> NormalizedOutput {
    let text = text.as_ref();
    let mut out = NormalizedOutput::default();
    if text.is_empty() {
        return out;
    }
    let body = text.strip_suffix(b"\n").unwrap_or(text);
    for l in body.split(|b| *b == b'\n') {
        if let Some(e) = parse_end_line(l) {
            out.ends.push(e);
        } else if !is_vcd_info_line(l) {
            out.lines.push(l.to_vec());
        }
    }
    out
}

/// Icarus の `VCD info: dumpfile x.vcd opened for output.` の行か。
fn is_vcd_info_line(line: &[u8]) -> bool {
    line.starts_with(b"VCD info: dumpfile ") && line.ends_with(b" opened for output.")
}

/// 終了の行 (モジュールの doc の 4) なら、その種類と時刻。
pub fn parse_end_line(line: &[u8]) -> Option<EndCall> {
    // sv-sim: $finish called at <time> (<file>:<line>)
    if let Some((e, _)) = parse_end_call(line) {
        return Some(e);
    }
    // Icarus: <file>:<line>: $finish called at <t> (<unit>)。ファイル名に `: $` があってもよいよう、
    // 全部の位置を試す
    (0..line.len()).find_map(|i| {
        let rest = line[i..].strip_prefix(b": ")?;
        if rest.first() != Some(&b'$') || !is_file_line_prefix(&line[..i]) {
            return None;
        }
        let (e, tail) = parse_end_call(rest)?;
        is_time_unit(tail).then_some(e)
    })
}

/// `$finish called at <t> (<x>)` (`$stop`、`$finish(<n>)` も) を読む。`<x>` も返す。
fn parse_end_call(s: &[u8]) -> Option<(EndCall, &[u8])> {
    let (kind, s) = [EndKind::Finish, EndKind::Stop]
        .into_iter()
        .find_map(|k| Some((k, s.strip_prefix(k.name().as_bytes())?)))?;
    let s = match s.strip_prefix(b"(") {
        Some(r) => r[digits(r)..].strip_prefix(b")")?,
        None => s,
    };
    let s = s.strip_prefix(b" called at ")?;
    let n = digits(s);
    let time = std::str::from_utf8(&s[..n]).ok()?.parse().ok()?;
    let tail = s[n..].strip_prefix(b" (")?.strip_suffix(b")")?;
    Some((EndCall { kind, time }, tail))
}

/// 先頭の 10 進の数字の数。
fn digits(s: &[u8]) -> usize {
    s.iter().take_while(|b| b.is_ascii_digit()).count()
}

/// Icarus の時間の単位 (`1s`、`100ps` 等) か。
fn is_time_unit(s: &[u8]) -> bool {
    let n = digits(s);
    n > 0 && matches!(&s[n..], b"s" | b"ms" | b"us" | b"ns" | b"ps" | b"fs")
}

/// `<file>:<digits>` の形か。
fn is_file_line_prefix(s: &[u8]) -> bool {
    match s.iter().rposition(|b| *b == b':') {
        Some(p) => p > 0 && p + 1 < s.len() && s[p + 1..].iter().all(u8::is_ascii_digit),
        None => false,
    }
}

/// [`LineDiff`] が指すもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffPart {
    /// 出力の行。
    Line,
    /// `$finish`/`$stop` の列 ([`NormalizedOutput::ends`])。
    End,
}

/// 2 つの出力の最初の違い。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineDiff {
    /// 行の違いか、終了の列の違いか。行が 1 つでも違えば行。
    pub part: DiffPart,
    /// 最初に違う行 (終了) の番号 (1 始まり、正規化後の行・終了の列で数える)。
    pub line: usize,
    /// 期待側の行 (`None` は期待側が先に終わった)。終了なら `$finish at <t>` の形。
    pub expected: Option<Vec<u8>>,
    /// 実際の行 (`None` は実際の出力が先に終わった)。
    pub actual: Option<Vec<u8>>,
    /// 期待側の行 (終了) の数。
    pub expected_len: usize,
    /// 実際の行 (終了) の数。
    pub actual_len: usize,
}

impl LineDiff {
    /// 表示用の (期待, 実際)。UTF-8 として不正なバイトは置き換える。置き換えると同じに見えるときは、
    /// 印字できないバイトを `\xNN` で書く。
    pub fn shown(&self) -> (String, String) {
        let lossy = |o: &Option<Vec<u8>>| {
            o.as_ref()
                .map(|b| format!("{:?}", String::from_utf8_lossy(b)))
        };
        let escaped = |o: &Option<Vec<u8>>| o.as_ref().map(|b| format!("\"{}\"", b.escape_ascii()));
        let (mut e, mut a) = (lossy(&self.expected), lossy(&self.actual));
        if e == a {
            (e, a) = (escaped(&self.expected), escaped(&self.actual));
        }
        let end = || "<end of output>".to_owned();
        (e.unwrap_or_else(end), a.unwrap_or_else(end))
    }
}

impl fmt::Display for LineDiff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (e, a) = self.shown();
        let (at, unit) = match self.part {
            DiffPart::Line => ("line", "lines"),
            DiffPart::End => ("$finish/$stop call", "calls"),
        };
        write!(
            f,
            "first difference at {at} {} (expected {} {unit}, actual {} {unit})\n  expected: {e}\n  actual:   {a}",
            self.line, self.expected_len, self.actual_len,
        )
    }
}

/// 正規化した 2 つの出力を行ごとに比べ、行が全部同じなら終了の列も比べる (モジュールの doc)。
/// 一致すれば `None`。
pub fn compare_lines(expected: &NormalizedOutput, actual: &NormalizedOutput) -> Option<LineDiff> {
    first_diff(DiffPart::Line, &expected.lines, &actual.lines, Vec::clone).or_else(|| {
        first_diff(DiffPart::End, &expected.ends, &actual.ends, |e| {
            e.to_string().into_bytes()
        })
    })
}

fn first_diff<T: PartialEq>(
    part: DiffPart,
    expected: &[T],
    actual: &[T],
    show: impl Fn(&T) -> Vec<u8>,
) -> Option<LineDiff> {
    let n = expected.len().max(actual.len());
    (0..n).find_map(|i| {
        let e = expected.get(i);
        let a = actual.get(i);
        (e != a).then(|| LineDiff {
            part,
            line: i + 1,
            expected: e.map(&show),
            actual: a.map(&show),
            expected_len: expected.len(),
            actual_len: actual.len(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> NormalizedOutput {
        NormalizedOutput {
            lines: v.iter().map(|s| s.as_bytes().to_vec()).collect(),
            ends: Vec::new(),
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
        let n = normalize_output(text);
        assert_eq!(n.lines, lines(&["a = 1", "", "b =   2  "]).lines);
        // 終了の行は (種類, 時刻) の列になる (M2-T4-fix)
        assert_eq!(
            n.ends,
            [finish(100), stop(5000), finish(100), stop(7)],
            "{:?}",
            n.ends
        );
    }

    fn finish(time: u64) -> EndCall {
        EndCall {
            kind: EndKind::Finish,
            time,
        }
    }

    fn stop(time: u64) -> EndCall {
        EndCall {
            kind: EndKind::Stop,
            time,
        }
    }

    /// Icarus の行の形: v13 の引数付き、`:` や空白を含むファイル名、単位。sv-sim の位置が分からない形 (`?`)。
    #[test]
    fn end_line_forms() {
        for (l, want) in [
            ("ivltests/t.v:6: $finish(1) called at 0 (1s)", finish(0)),
            ("t.v:6: $stop(2) called at 12 (100ps)", stop(12)),
            ("C:/a b/t.v:6: $finish called at 3 (1fs)", finish(3)),
            ("a:1: $x.v:6: $finish called at 3 (10ns)", finish(3)),
            ("$finish called at 2 (?)", finish(2)),
            ("$stop called at 0 (file#0@29)", stop(0)),
            (
                "$finish called at 18446744073709551615 (t.v:1)",
                finish(u64::MAX),
            ),
        ] {
            assert_eq!(parse_end_line(l.as_bytes()), Some(want), "{l}");
        }
    }

    /// M2-T4-fix の 1 (§20.2): 時刻・種類・有無・回数の違いは不一致 (直す前は行を捨てていて一致になった)。
    #[test]
    fn end_calls_are_compared() {
        let ic = "a\nt.v:9: $finish called at 100 (1ps)\n";
        let same = |e: &str, a: &str| compare_lines(&normalize_output(e), &normalize_output(a));
        // 位置と引数の書き方は比べない
        assert_eq!(same(ic, "a\n$finish called at 100 (u.v:1)\n"), None);
        assert_eq!(
            same(
                "t.v:9: $finish(1) called at 5 (1s)\n",
                "$finish called at 5 (t.v:9)\n"
            ),
            None
        );
        // $finish(0) は両方とも何も表示しない
        assert_eq!(same("a\n", "a\n"), None);
        // 時刻
        let d = same(ic, "a\n$finish called at 99 (t.v:9)\n").unwrap();
        assert_eq!((d.part, d.line), (DiffPart::End, 1));
        assert_eq!(d.expected.as_deref(), Some(&b"$finish at 100"[..]));
        assert_eq!(d.actual.as_deref(), Some(&b"$finish at 99"[..]));
        // 有無 (両方向)、種類、回数
        let d = same(ic, "a\n").unwrap();
        assert_eq!(
            (d.part, d.expected_len, d.actual_len),
            (DiffPart::End, 1, 0)
        );
        assert!(
            d.to_string().contains("$finish/$stop call 1") && d.to_string().contains("<end of"),
            "{d}"
        );
        assert!(same("a\n", "a\n$finish called at 100 (t.v:9)\n").is_some());
        assert!(same(ic, "a\n$stop called at 100 (t.v:9)\n").is_some());
        let twice = "a\n$stop called at 1 (t.v:1)\n$stop called at 1 (t.v:1)\n";
        assert!(same("a\nt.v:1: $stop called at 1 (1s)\n", twice).is_some());
        // 行も違えば行の違いを報告する
        assert_eq!(same(ic, "b\n").unwrap().part, DiffPart::Line);
    }

    /// M2-T4-fix の 2: 比較はバイト単位 (lossy にすると同じ文字になるバイトも区別する)。表示で違いが分かる。
    #[test]
    fn bytes_are_compared_and_shown() {
        let e = normalize_output(b"x\xff\n");
        let a = normalize_output(b"x\xfe\n");
        assert_eq!(e.lines, [b"x\xff".to_vec()]);
        let d = compare_lines(&e, &a).unwrap();
        let s = d.to_string();
        assert!(s.contains(r"x\xff") && s.contains(r"x\xfe"), "{s}");
        // 片方だけ不正なら置き換えた表示
        let d = compare_lines(&e, &normalize_output("x")).unwrap();
        assert_eq!(d.shown(), ("\"x\u{fffd}\"".into(), "\"x\"".into()));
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
            // 形の違う終了の行 (M2-T4-fix: 前は行頭が一致するだけで捨てていた)
            "$finish called at noon",
            "$finish called at 1",
            "$finish called at x (t.v:1)",
            "t.v:1: $finish called at 1 (abc)",
        ];
        for l in keep {
            assert_eq!(normalize_output(l), lines(&[l]), "dropped: {l}");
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
    fn to_bytes_round_trip() {
        let n = lines(&["a", "", "b"]);
        assert_eq!(n.to_bytes(), b"a\n\nb\n");
        assert_eq!(normalize_output(&n.to_bytes()), n);
    }

    /// TC39 比較: 1 行だけ違う出力は不一致で、最初に違う行番号と両方の行を報告する。
    #[test]
    fn compare_reports_first_difference() {
        let e = lines(&["a", "b", "c"]);
        assert_eq!(compare_lines(&e, &e.clone()), None);
        let d = compare_lines(&e, &lines(&["a", "B", "c"])).unwrap();
        assert_eq!(d.line, 2);
        assert_eq!(d.expected.as_deref(), Some(&b"b"[..]));
        assert_eq!(d.actual.as_deref(), Some(&b"B"[..]));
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
        assert_eq!(d.actual.as_deref(), Some(&b"b"[..]));
        let d = compare_lines(&lines(&["a", ""]), &lines(&["a"])).unwrap();
        assert_eq!(
            (d.line, d.expected.as_deref(), d.actual),
            (2, Some(&b""[..]), None)
        );
    }
}
