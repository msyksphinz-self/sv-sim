//! 診断の出し口 (同じ診断を 1 回だけ出す)。

use std::collections::HashSet;

use svsim_common::diag::{DiagCode, DiagSink, Diagnostic, Label, Severity};
use svsim_common::source::Span;

/// 同じ診断 (重大度・コード・文言・ラベルが同じ) を 1 回だけ `out` に出す。
pub(crate) struct Diags<'a> {
    out: &'a mut DiagSink,
    seen: HashSet<Diagnostic>,
    errors: usize,
}

impl<'a> Diags<'a> {
    pub(crate) fn new(out: &'a mut DiagSink) -> Self {
        Diags {
            out,
            seen: HashSet::new(),
            errors: 0,
        }
    }

    /// 出したエラーの数 (重複を除く)。
    pub(crate) fn errors(&self) -> usize {
        self.errors
    }

    pub(crate) fn emit(&mut self, d: Diagnostic) {
        if self.seen.contains(&d) {
            return;
        }
        if d.severity == Severity::Error {
            self.errors += 1;
        }
        self.seen.insert(d.clone());
        self.out.emit(d);
    }

    pub(crate) fn error(&mut self, code: DiagCode, span: Span, msg: impl Into<String>) {
        self.emit(
            Diagnostic::error(msg)
                .with_code(code)
                .with_label(Label::primary(span, "")),
        );
    }

    pub(crate) fn warn(&mut self, code: DiagCode, span: Span, msg: impl Into<String>) {
        self.emit(
            Diagnostic::warning(msg)
                .with_code(code)
                .with_label(Label::primary(span, "")),
        );
    }

    /// 未対応の機能 (`UN`)。`until` は回す先のマイルストーン。
    pub(crate) fn unsupported(&mut self, code: DiagCode, span: Span, what: &str, until: &str) {
        self.error(
            code,
            span,
            format!("{what} is not supported yet (planned for {until})"),
        );
    }
}
