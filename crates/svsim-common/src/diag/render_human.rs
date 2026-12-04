//! 診断の人間向け表示 (M0 plan.md §4.2、タスク M0-T10。M1 plan.md §3.3 の拡張はタスク M1-T22)。
//!
//! 形式 (rustc に似せる):
//! ```text
//! error[E0001]: message
//!  --> file.sv:2:8
//!   |
//! 2 | assign a = b;
//!   |        ^ primary label
//!   |            - secondary label
//!   |
//!   = note: note text
//! ```
//! - ラベルは位置 (ファイル、開始位置) の順に表示する。同じ行のラベルは、ソース行を 1 回だけ
//!   表示して下線の行を並べる。主ラベルの下線は `^`、副ラベルは `-`。
//! - 主ラベルと別のファイルのラベルの前には ` ::: file:line:col` を出す。
//! - **複数行にまたがる span** (M1-T22) は、開始行と終了行を表示する。開始行は開始位置から行末まで、
//!   終了行は行頭の空白の後ろから終了位置までに印を付け、メッセージは終了行の印の後ろに書く。
//!   間に行があれば ` | ...` の 1 行で省略する。span が改行で終わる (終了位置が行頭) ときは、
//!   その改行の行を終了行とする。
//! - 長さ 0 の span は下線 1 文字。
//! - **位置** (`-->`、`:::`、展開の注記) は `` `line`` (IEEE 1800-2023 §22.12) を反映する。
//!   付け替えがあるときは、物理的な位置を括弧で後ろに付ける ([`crate::source::PresentedLoc`])。
//!   ソース行とその行番号 (左端) は物理的なもの。
//! - **マクロ展開の注記** (M1-T22、M1 plan.md §3.3): 主ラベルがマクロ展開の仮想ファイル
//!   ([`FileOrigin::MacroExpansion`]) の中にあれば、使用位置をたどって展開ごとに
//!   `= note: in this macro expansion (used at …, defined at …)` を付ける。最大
//!   [`MAX_EXPANSION_NOTES`] 段で、それより深い分は件数だけの注記にまとめる。
//!   展開の注記は利用者の注記より前に出す。(綴りの位置が展開の外にあるトークンの展開の注記は、
//!   展開表を持つプリプロセッサが [`macro_expansion_note`] で作って診断に足す。)
//! - ソース行は損失のある UTF-8 変換で表示する。不正なバイトは 1 バイトを U+FFFD 1 文字にする
//!   (列の数え方 [`crate::source::LineCol`] と揃えるため)。タブは空白 4 つにする。
//! - **全角文字の表示幅** (M1-T22): East Asian Width が W/F の主な範囲 (CJK、かな、ハングル、
//!   全角形、主な絵文字) の文字は 2 桁、その他は 1 桁として下線の位置と幅を決める。
//!   外部 crate を使わない簡易表なので、結合文字 (幅 0) や曖昧幅 (A) は 1 桁として扱う。
//!   ヘッダの列番号 (`file:line:col`) は文字単位のまま。
//! - 色は付けない。fix-it は表示しない。

use super::Diagnostic;
use crate::source::{FileId, FileOrigin, SourceFile, SourceMap, Span};
use std::fmt::Write as _;

/// タブを置き換える空白の数。
const TAB_WIDTH: usize = 4;

/// マクロ展開の注記の最大の段数 (M1 plan.md §3.3)。これを超える分は件数だけの注記にまとめる。
pub const MAX_EXPANSION_NOTES: usize = 8;

/// 診断を人間向けの文字列にする。各行は `\n` で終わる。
pub fn render_human(sm: &SourceMap, d: &Diagnostic) -> String {
    let mut out = String::new();

    // ヘッダ
    out.push_str(d.severity.as_str());
    if let Some(code) = d.code {
        let _ = write!(out, "[{}]", code.0);
    }
    let _ = writeln!(out, ": {}", d.message);

    // ラベルを位置の順に並べる (同じ位置なら主ラベルを先に、そのあと元の順)。
    let mut labels: Vec<_> = d.labels.iter().collect();
    labels.sort_by_key(|l| (l.span.file, l.span.lo, !l.primary));
    let layouts: Vec<LabelLines> = labels
        .iter()
        .map(|l| LabelLines::new(sm.file(l.span.file), l.span))
        .collect();

    // 行番号の桁数 (開始行と終了行の大きい方)
    let max_line = layouts.iter().map(|l| l.end_line).max();
    let w = max_line.map_or(0, |n| n.to_string().len());
    let pad = " ".repeat(w);

    let mut notes: Vec<String> = Vec::new();
    if let Some(primary) = d.primary_span() {
        notes.extend(expansion_chain_notes(sm, primary));
        let _ = writeln!(out, "{pad}--> {}", location(sm, primary));
        let _ = writeln!(out, "{pad} |");
        let mut cur_file = primary.file;
        let mut prev_line: Option<(FileId, u32)> = None;
        for (l, lay) in labels.iter().zip(&layouts) {
            let file = sm.file(l.span.file);
            if l.span.file != cur_file {
                let _ = writeln!(out, "{pad}::: {}", location(sm, l.span));
                cur_file = l.span.file;
                prev_line = None;
            }
            let mark = if l.primary { '^' } else { '-' };
            let mut print_line = |out: &mut String, line: u32| {
                if prev_line != Some((l.span.file, line)) {
                    let (display, _) = display_line(file.line_text(line));
                    let _ = writeln!(out, "{line:>w$} | {display}");
                    prev_line = Some((l.span.file, line));
                }
            };
            if lay.start_line == lay.end_line {
                print_line(&mut out, lay.start_line);
                let cols = display_line(file.line_text(lay.start_line)).1;
                underline(&mut out, &pad, &cols, lay.start_col, lay.end_col, mark);
                finish_underline(&mut out, &l.message);
            } else {
                // 開始行: 開始位置から行末まで (メッセージは付けない)
                print_line(&mut out, lay.start_line);
                let cols = display_line(file.line_text(lay.start_line)).1;
                let eol = cols.len() - 1;
                underline(&mut out, &pad, &cols, lay.start_col, eol, mark);
                out.push('\n');
                if lay.end_line > lay.start_line + 1 {
                    let _ = writeln!(out, "{pad} | ...");
                }
                // 終了行: 行頭の空白の後ろから終了位置まで
                print_line(&mut out, lay.end_line);
                let bytes = file.line_text(lay.end_line);
                let cols = display_line(bytes).1;
                let indent = leading_blank_chars(bytes).min(lay.end_col.saturating_sub(1));
                underline(&mut out, &pad, &cols, indent, lay.end_col, mark);
                finish_underline(&mut out, &l.message);
            }
        }
        notes.extend(d.notes.iter().cloned());
        if !notes.is_empty() {
            let _ = writeln!(out, "{pad} |");
        }
    } else {
        notes.extend(d.notes.iter().cloned());
    }

    for note in &notes {
        let _ = writeln!(out, "{pad} = note: {note}");
    }
    out
}

/// 1 つのラベルが占める行と、行内の文字位置 (0 始まり、終わりは含まない)。
struct LabelLines {
    start_line: u32,
    /// 開始行の中の開始の文字位置。
    start_col: usize,
    end_line: u32,
    /// 終了行の中の終了の文字位置 (含まない)。
    end_col: usize,
}

impl LabelLines {
    fn new(file: &SourceFile, span: Span) -> Self {
        let start = file.line_col(span.lo);
        let start_chars = line_chars(file, start.line);
        let start_col = (start.col as usize - 1).min(start_chars);
        let end = file.line_col(span.hi.max(span.lo));
        let (end_line, end_col) = if end.line == start.line {
            (start.line, (end.col as usize - 1).min(start_chars))
        } else if end.col == 1 {
            // span が改行で終わる: 改行の行 (前の行) の行末まで
            let line = end.line - 1;
            (line, line_chars(file, line))
        } else {
            let chars = line_chars(file, end.line);
            (end.line, (end.col as usize - 1).min(chars))
        };
        LabelLines {
            start_line: start.line,
            start_col,
            end_line,
            end_col,
        }
    }
}

/// 行の文字数 (行末の `\r\n` を除く。不正なバイトは 1 バイト 1 文字)。
fn line_chars(file: &SourceFile, line: u32) -> usize {
    display_line(file.line_text(line)).1.len() - 1
}

/// 行頭の空白 (空白とタブ) の文字数。
fn leading_blank_chars(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .take_while(|&&b| b == b' ' || b == b'\t')
        .count()
}

/// 文字位置 `[c0, c1)` に印を付けた下線の行を書く (改行とメッセージは書かない)。
/// 幅 0 の範囲は 1 桁の印にする。
fn underline(out: &mut String, pad: &str, cols: &[usize], c0: usize, c1: usize, mark: char) {
    let line_chars = cols.len() - 1;
    let c0 = c0.min(line_chars);
    let c1 = c1.clamp(c0, line_chars);
    let indent = cols[c0];
    let width = (cols[c1] - indent).max(1);
    let _ = write!(
        out,
        "{pad} | {}{}",
        " ".repeat(indent),
        mark.to_string().repeat(width)
    );
}

/// 下線の行を、メッセージ (空なら付けない) と改行で閉じる。
fn finish_underline(out: &mut String, message: &str) {
    if !message.is_empty() {
        let _ = write!(out, " {message}");
    }
    out.push('\n');
}

/// `file:line:col` (span の開始位置。`` `line`` を反映する)。
fn location(sm: &SourceMap, span: Span) -> String {
    sm.presented_location(span.file, span.lo).to_string()
}

/// マクロ展開の注記の文: `in expansion of macro `NAME` (used at …, defined at …)`。
///
/// `macro_name` が無ければ `in this macro expansion (…)`。位置は `` `line`` を反映する。
/// プリプロセッサが展開表 (M1 plan.md §3.2 の `Expansion`) から注記を作るときにも使う
/// (展開の入れ子の数だけ、内側から順に [`MAX_EXPANSION_NOTES`] 個まで)。
pub fn macro_expansion_note(
    sm: &SourceMap,
    macro_name: Option<&str>,
    call_site: Span,
    def_site: Span,
) -> String {
    let what = match macro_name {
        Some(n) => format!("in expansion of macro `{n}`"),
        None => "in this macro expansion".to_string(),
    };
    format!(
        "{what} (used at {}, defined at {})",
        location(sm, call_site),
        location(sm, def_site)
    )
}

/// [`MAX_EXPANSION_NOTES`] を超えて省略した展開の注記の文。
pub fn omitted_expansions_note(n: usize) -> String {
    if n == 1 {
        "... and 1 more macro expansion".to_string()
    } else {
        format!("... and {n} more macro expansions")
    }
}

/// `span` がマクロ展開の仮想ファイルの中なら、使用位置をたどって展開の注記を作る (内側から)。
fn expansion_chain_notes(sm: &SourceMap, span: Span) -> Vec<String> {
    let mut notes = Vec::new();
    let mut omitted = 0usize;
    let mut file = span.file;
    while let FileOrigin::MacroExpansion {
        call_site,
        def_site,
    } = sm.file(file).origin()
    {
        if notes.len() < MAX_EXPANSION_NOTES {
            notes.push(macro_expansion_note(sm, None, *call_site, *def_site));
        } else {
            omitted += 1;
        }
        // 使用位置は自分より前に登録したファイルにあるはず。そうでなければ (誤った登録)、
        // 無限にたどらないようにここで止める。
        if call_site.file >= file {
            break;
        }
        file = call_site.file;
    }
    if omitted > 0 {
        notes.push(omitted_expansions_note(omitted));
    }
    notes
}

/// 文字の表示幅 (East Asian Width の W/F の主な範囲を 2、その他を 1 とする簡易表)。
///
/// 範囲は Unicode の `EastAsianWidth.txt` の W/F の主な塊 (記憶。外部 crate を使わないため
/// 自前で持つ)。細かい例外 (塊の中の N の文字など) は無視する。
fn char_width(ch: char) -> usize {
    const WIDE: &[(u32, u32)] = &[
        (0x1100, 0x115F),   // Hangul Jamo (初声)
        (0x2E80, 0x303E),   // CJK 部首補助、康熙部首、CJK の記号と句読点 (U+3000 全角空白を含む)
        (0x3041, 0x33FF),   // ひらがな、カタカナ、注音、ハングル互換字母、漢文、CJK 互換
        (0x3400, 0x4DBF),   // CJK 統合漢字拡張 A
        (0x4E00, 0x9FFF),   // CJK 統合漢字
        (0xA000, 0xA4CF),   // イ文字
        (0xA960, 0xA97F),   // Hangul Jamo 拡張 A
        (0xAC00, 0xD7A3),   // ハングル音節
        (0xF900, 0xFAFF),   // CJK 互換漢字
        (0xFE10, 0xFE19),   // 縦書き形
        (0xFE30, 0xFE6F),   // CJK 互換形、小字形
        (0xFF00, 0xFF60),   // 全角形
        (0xFFE0, 0xFFE6),   // 全角記号
        (0x16FE0, 0x18CFF), // 西夏文字など
        (0x1AFF0, 0x1B2FF), // かな補助、かな拡張
        (0x1F300, 0x1F64F), // 絵文字 (その他の記号と絵文字、顔文字)
        (0x1F680, 0x1F6FF), // 交通と地図の記号
        (0x1F900, 0x1F9FF), // 補助の記号と絵文字
        (0x20000, 0x2FFFD), // CJK 統合漢字拡張 B〜 (SIP)
        (0x30000, 0x3FFFD), // TIP
    ];
    let c = ch as u32;
    if WIDE.iter().any(|&(lo, hi)| lo <= c && c <= hi) {
        2
    } else {
        1
    }
}

/// 行のバイト列を表示用の文字列にする。
///
/// 戻り値の 2 つ目は、各文字の表示上の開始桁 (末尾に行全体の幅を足したもの。長さは文字数 + 1)。
fn display_line(bytes: &[u8]) -> (String, Vec<usize>) {
    let mut s = String::new();
    let mut cols = vec![0usize];
    let mut col = 0usize;
    for chunk in bytes.utf8_chunks() {
        for ch in chunk.valid().chars() {
            if ch == '\t' {
                s.push_str(&" ".repeat(TAB_WIDTH));
                col += TAB_WIDTH;
            } else {
                s.push(ch);
                col += char_width(ch);
            }
            cols.push(col);
        }
        for _ in chunk.invalid() {
            s.push(char::REPLACEMENT_CHARACTER);
            col += 1;
            cols.push(col);
        }
    }
    (s, cols)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::{DiagCode, FixIt, Label, Severity};
    use crate::source::FileOrigin;

    fn sm_one(text: &str) -> (SourceMap, crate::source::FileId) {
        let mut sm = SourceMap::new();
        let f = sm.add_file(FileOrigin::Disk("t.sv".into()), text.as_bytes().to_vec());
        (sm, f)
    }

    #[test]
    fn header_only() {
        let (sm, _) = sm_one("");
        let d = Diagnostic::error("no top module").with_note("specify --top");
        assert_eq!(
            render_human(&sm, &d),
            "error: no top module\n = note: specify --top\n"
        );
    }

    #[test]
    fn single_primary_label() {
        let (sm, f) = sm_one("module m;\n  assign a = b;\nendmodule\n");
        // "b" は 2 行目の 14 バイト目 (オフセット 10 + 13 = 23)
        let d = Diagnostic::error("undeclared identifier `b`")
            .with_code(DiagCode("E0001"))
            .with_label(Label::primary(Span::new(f, 23, 24), "not found"));
        assert_eq!(
            render_human(&sm, &d),
            "error[E0001]: undeclared identifier `b`\n\
             \x20--> t.sv:2:14\n\
             \x20 |\n\
             2 |   assign a = b;\n\
             \x20 |              ^ not found\n"
        );
    }

    #[test]
    fn fixits_are_not_rendered() {
        let (sm, f) = sm_one("x\n");
        let d = Diagnostic::new(Severity::Warning, "w")
            .with_label(Label::primary(Span::new(f, 0, 1), ""))
            .with_fixit(FixIt {
                span: Span::new(f, 0, 1),
                replacement: "y".into(),
                message: "rename".into(),
            });
        assert_eq!(
            render_human(&sm, &d),
            "warning: w\n --> t.sv:1:1\n  |\n1 | x\n  | ^\n"
        );
    }

    #[test]
    fn display_line_tabs_and_invalid() {
        let (s, cols) = display_line(b"\ta\xffb");
        assert_eq!(s, "    a\u{fffd}b");
        assert_eq!(cols, vec![0, 4, 5, 6, 7]);
    }

    /// 全角 (East Asian Width W/F) は 2 桁、半角カナ・ラテン・不正なバイトは 1 桁。
    #[test]
    fn display_line_wide_chars() {
        let (_, cols) = display_line("a日ｱＡ한😀é".as_bytes());
        // a=1, 日=2, ｱ (半角カナ)=1, Ａ (全角)=2, 한=2, 😀=2, é=1
        assert_eq!(cols, vec![0, 1, 3, 4, 6, 8, 10, 11]);
        assert_eq!(char_width('\u{3000}'), 2); // 全角空白
        assert_eq!(char_width('\u{303F}'), 1); // 半角の空白記号 (N)
        assert_eq!(char_width('\u{4DC0}'), 1); // 易経記号 (N、拡張 A と統合漢字の間)
        assert_eq!(char_width('\u{20B9F}'), 2); // 拡張 B
        assert_eq!(char_width('~'), 1);
    }

    #[test]
    fn omitted_note_wording() {
        assert_eq!(omitted_expansions_note(1), "... and 1 more macro expansion");
        assert_eq!(
            omitted_expansions_note(3),
            "... and 3 more macro expansions"
        );
    }
}
