//! 診断の出力 (plan.md §7.1 `--diag-format`、R-31 `--max-errors`)。

use svsim_common::diag::{Diagnostic, Severity, render_human, render_json};
use svsim_common::source::SourceMap;

use crate::codes;
use crate::options::DiagFormat;

/// 診断を出力用の文字列にする。
///
/// - 順序は `diags` のまま (呼び出し側が決定的な順に並べておく。[`crate::frontend::FrontendOutput::diags`])。
/// - `max_errors` (0 は上限なし) 件のエラーを出した後の診断は出さない (R-31)。打ち切りの報告
///   (`DR0006`) は最後に出す。
/// - `human` は [`render_human`] の連結 (診断の間に空行は入れない)、`json` は 1 行に 1 件。
pub fn render_diagnostics(
    sm: &SourceMap,
    diags: &[Diagnostic],
    format: DiagFormat,
    max_errors: usize,
) -> String {
    let mut out = String::new();
    let mut errors = 0usize;
    let mut omitted = 0usize;
    let mut tail = Vec::new();
    for d in diags {
        if d.code == Some(codes::DR0006) {
            tail.push(d);
            continue;
        }
        if max_errors != 0 && errors >= max_errors {
            omitted += 1;
            continue;
        }
        if d.severity == Severity::Error {
            errors += 1;
        }
        push(&mut out, sm, d, format);
    }
    if omitted > 0 && tail.is_empty() {
        // 打ち切りの報告が無い (呼び出し側が打ち切らなかった) ときも、省略した件数は 1 行で報告する
        let d = Diagnostic::new(
            Severity::Note,
            format!("{omitted} more diagnostics not shown (--max-errors {max_errors})"),
        )
        .with_code(codes::DR0006);
        push(&mut out, sm, &d, format);
    }
    for d in tail {
        let mut d = d.clone();
        if omitted > 0 {
            d.message
                .push_str(&format!("; {omitted} more diagnostics not shown"));
        }
        push(&mut out, sm, &d, format);
    }
    out
}

fn push(out: &mut String, sm: &SourceMap, d: &Diagnostic, format: DiagFormat) {
    match format {
        DiagFormat::Human => out.push_str(&render_human(sm, d)),
        DiagFormat::Json => {
            out.push_str(&render_json(sm, d).to_string());
            out.push('\n');
        }
    }
}

/// `-l` のログファイルを開けない・書けない診断 (`DR0011`、終了コード 2。M1-T18-fix m-3) を出力用の文字列にする。
pub fn render_log_error(path: &std::path::Path, err: &str, format: DiagFormat) -> String {
    let d = Diagnostic::error(format!("cannot write log file {}: {err}", path.display()))
        .with_code(codes::DR0011);
    render_diagnostics(&SourceMap::new(), &[d], format, 0)
}

/// 診断 1 件を 1 行にする (`file:line:col: severity[code]: message`)。コーパスの結果のメッセージ等に使う。
pub fn one_line(sm: &SourceMap, d: &Diagnostic) -> String {
    let mut s = String::new();
    if let Some(span) = d.primary_span() {
        s.push_str(&sm.presented_location(span.file, span.lo).to_string());
        s.push_str(": ");
    }
    s.push_str(d.severity.as_str());
    if let Some(c) = d.code {
        s.push('[');
        s.push_str(c.0);
        s.push(']');
    }
    s.push_str(": ");
    s.push_str(&d.message);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_common::diag::Label;
    use svsim_common::source::{FileOrigin, Span};

    fn setup() -> (SourceMap, Vec<Diagnostic>) {
        let mut sm = SourceMap::new();
        let f = sm.add_file(FileOrigin::Disk("a.v".into()), b"abc\ndef\n".to_vec());
        let ds = (0..5)
            .map(|i| {
                Diagnostic::error(format!("e{i}"))
                    .with_code(svsim_syntax::codes::SY0001)
                    .with_label(Label::primary(Span::new(f, i, i + 1), ""))
            })
            .collect();
        (sm, ds)
    }

    // R-31: max_errors 件の後は出さず、件数を 1 行で報告する
    #[test]
    fn truncation() {
        let (sm, mut ds) = setup();
        let all = render_diagnostics(&sm, &ds, DiagFormat::Json, 0);
        assert_eq!(all.lines().count(), 5);
        let cut = render_diagnostics(&sm, &ds, DiagFormat::Json, 2);
        let lines: Vec<&str> = cut.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(
            lines[2].contains("DR0006") && lines[2].contains("3 more"),
            "{cut}"
        );
        // 打ち切りの報告 (DR0006) があれば最後に出し、省略の件数を付ける
        ds.insert(
            0,
            Diagnostic::new(Severity::Note, "5 errors in total; stopping after parsing")
                .with_code(codes::DR0006),
        );
        let cut = render_diagnostics(&sm, &ds, DiagFormat::Human, 2);
        assert_eq!(cut.matches("error[SY0001]").count(), 2);
        assert!(
            cut.trim_end().ends_with("3 more diagnostics not shown"),
            "{cut}"
        );
    }

    #[test]
    fn one_line_format() {
        let (sm, ds) = setup();
        assert_eq!(one_line(&sm, &ds[1]), "a.v:1:2: error[SY0001]: e1");
        assert_eq!(
            one_line(&sm, &Diagnostic::error("x").with_code(codes::DR0001)),
            "error[DR0001]: x"
        );
    }
}
