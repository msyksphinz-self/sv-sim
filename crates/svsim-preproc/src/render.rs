//! `svsim preprocess` の出力形式 (plan.md §3.2、§7.1)。

use std::fmt::Write as _;

use svsim_common::source::{SourceMap, Span};
use svsim_syntax::token::{Punct, TokenFlags, TokenKind, TokenStream};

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

/// 基数の `'` より後ろの部分 (`b`、`sh` など。§5.7.1) か。
fn is_base_letters(s: &[u8]) -> bool {
    let s = s.to_ascii_lowercase();
    matches!(
        s.strip_prefix(b"s").unwrap_or(&s),
        [b'b' | b'o' | b'd' | b'h']
    )
}

/// プリプロセスの結果をテキストにする (`svsim preprocess` の出力)。
///
/// - 指令、マクロの使用、偽の区間、注釈は出さない。
/// - 行頭のトークン ([`TokenFlags::AT_LINE_START`]) の前で改行し、前に空白があったトークンの前には
///   空白 1 個を入れる。エスケープ識別子の後と、語のように続くトークンの間には必ず空白を入れる
///   (出力を字句解析し直したときに同じトークン列になるように)。例外は基数付きの数値の桁で、マクロ展開で
///   分かれた部品 (`` 8'h`V`` の `1F` → `1` と `F`) は構文解析器が 1 つの桁の並びとして読むので、空白を
///   入れない。桁の直後の `?` が桁でない (条件演算子の) ときは空白を入れる (§5.7.1)。
/// - 出力は入力だけで決まる (同じ入力なら同じバイト列)。末尾は改行で終わる (空なら空)。
pub fn render_text(sm: &SourceMap, pf: &PreprocessedFile) -> String {
    render_tokens(sm, &pf.tokens)
}

/// [`render_text`] のトークン列版。
pub fn render_tokens(sm: &SourceMap, ts: &TokenStream) -> String {
    let mut out = String::new();
    let mut prev: Option<TokenKind> = None;
    let mut prev_span = None;
    // 直前までが基数、または基数付きの数値の桁。
    let mut in_digits = false;
    let mut split_base = false;
    for t in ts.tokens() {
        if t.kind == TokenKind::Eof {
            break;
        }
        let digits = in_digits
            && matches!(
                t.kind,
                TokenKind::Ident
                    | TokenKind::IntDigits
                    | TokenKind::UnsizedDecimal
                    | TokenKind::RealLit
                    | TokenKind::TimeLit
                    | TokenKind::Punct(Punct::Question)
            );
        let glued = !t.flags.contains(TokenFlags::AT_LINE_START)
            && !t.flags.contains(TokenFlags::SPACE_BEFORE);
        // 直前が基数で終わっている (`'` と、マクロ展開でできた `b`・`sh` を含む)。
        let base = matches!(
            prev,
            Some(TokenKind::IntBase | TokenKind::Punct(Punct::Apostrophe))
        ) || split_base;
        // 条件演算子の `?` (桁の `?` は、基数の直後か、同じテキストの中で続いているものだけ)。
        let cond = digits
            && t.kind == TokenKind::Punct(Punct::Question)
            && !base
            && prev_span.is_none_or(|p: Span| p.file != t.span.file || p.hi != t.span.lo);
        if let Some(pk) = prev {
            if t.flags.contains(TokenFlags::AT_LINE_START) {
                out.push('\n');
            } else if t.flags.contains(TokenFlags::SPACE_BEFORE)
                || (wordlike(pk) && wordlike(t.kind) && !digits)
                || cond
                || pk == TokenKind::EscapedIdent
            {
                out.push(' ');
            }
        }
        out.push_str(&String::from_utf8_lossy(sm.snippet(t.span)));
        split_base = prev == Some(TokenKind::Punct(Punct::Apostrophe))
            && t.kind == TokenKind::Ident
            && is_base_letters(sm.snippet(t.span));
        in_digits = t.kind == TokenKind::IntBase
            || (t.kind == TokenKind::Punct(Punct::Apostrophe))
            || (digits && !cond && (glued || base));
        prev = Some(t.kind);
        prev_span = Some(t.span);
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
