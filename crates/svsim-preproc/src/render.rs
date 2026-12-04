//! `svsim preprocess` の出力形式 (plan.md §3.2、§7.1)。

use std::fmt::Write as _;

use svsim_common::source::SourceMap;
use svsim_syntax::token::{TokenFlags, TokenKind, TokenStream};

use crate::PreprocessedFile;

/// 語のように続く綴りのトークン (間に空白が無いと字句解析で 1 つにつながるもの)。
fn wordlike(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Ident
            | TokenKind::Kw(_)
            | TokenKind::SystemIdent
            | TokenKind::EscapedIdent
            | TokenKind::IntSize
            | TokenKind::IntDigits
            | TokenKind::UnsizedDecimal
            | TokenKind::RealLit
            | TokenKind::TimeLit
            | TokenKind::UnbasedUnsized
    )
}

/// プリプロセスの結果をテキストにする (`svsim preprocess` の出力)。
///
/// - 指令、マクロの使用、偽の区間、注釈は出さない。
/// - 行頭のトークン ([`TokenFlags::AT_LINE_START`]) の前で改行し、前に空白があったトークンの前には
///   空白 1 個を入れる。エスケープ識別子の後と、語のように続くトークンの間には必ず空白を入れる
///   (出力を字句解析し直したときに同じトークン列になるように)。
/// - 出力は入力だけで決まる (同じ入力なら同じバイト列)。末尾は改行で終わる (空なら空)。
pub fn render_text(sm: &SourceMap, pf: &PreprocessedFile) -> String {
    render_tokens(sm, &pf.tokens)
}

/// [`render_text`] のトークン列版。
pub fn render_tokens(sm: &SourceMap, ts: &TokenStream) -> String {
    let mut out = String::new();
    let mut prev: Option<TokenKind> = None;
    for t in ts.tokens() {
        if t.kind == TokenKind::Eof {
            break;
        }
        if let Some(pk) = prev {
            if t.flags.contains(TokenFlags::AT_LINE_START) {
                out.push('\n');
            } else if t.flags.contains(TokenFlags::SPACE_BEFORE)
                || (wordlike(pk) && wordlike(t.kind))
                || pk == TokenKind::EscapedIdent
            {
                out.push(' ');
            }
        }
        out.push_str(&String::from_utf8_lossy(sm.snippet(t.span)));
        prev = Some(t.kind);
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// トークンの綴りを空白 1 個で区切って並べる (Eof を除く。テストの期待値の形)。
pub fn render_spellings(sm: &SourceMap, ts: &TokenStream) -> String {
    let mut out = String::new();
    for t in ts.tokens() {
        if t.kind == TokenKind::Eof {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&String::from_utf8_lossy(sm.snippet(t.span)));
    }
    out
}

/// `--trace-includes` の記録をテキストにする。1 件につき
/// `include "name" at file:line:col` の行と、候補ごとの `  tried <path>` / `  chosen <path>` の行。
pub fn render_include_trace(sm: &SourceMap, pf: &PreprocessedFile) -> String {
    let mut out = String::new();
    for inc in &pf.includes {
        let (open, close) = if inc.angle { ('<', '>') } else { ('"', '"') };
        let loc = sm.presented_location(inc.at.file, inc.at.lo);
        let _ = writeln!(out, "include {open}{}{close} at {loc}", inc.name);
        for c in &inc.candidates {
            let mark = if Some(c) == inc.chosen.as_ref() {
                "chosen"
            } else {
                "tried "
            };
            let _ = writeln!(out, "  {mark} {}", c.display());
            if Some(c) == inc.chosen.as_ref() {
                break;
            }
        }
        if inc.chosen.is_none() {
            let _ = writeln!(out, "  not found");
        }
    }
    out
}
