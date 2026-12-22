//! 逐次の字句解析器 `Lexer` (IEEE 1800-2023 §5、plan.md §3.1、M1-T2)。
//!
//! # 方針
//! - 入力は**バイト列** (M0 §4.1)。識別子は ASCII (§5.6)。文字列や注釈の中の非 ASCII バイトはそのまま通す。
//! - キーワードは決めない。単語は [`TokenKind::Ident`] で返し、キーワード化はプリプロセッサが
//!   その位置で有効な版の表で行う (plan.md §3.1、Q-1)。[`lex_file`] は版を渡せばその場でキーワード化する
//!   (プリプロセッサを通さない用途・テスト用)。
//! - **ロスレス**: 全バイトがトークンかトリビアのどれか 1 つに属する。トークンとその先行トリビアを
//!   順に連結すると入力のバイト列に一致する (`tests/lexer_roundtrip.rs`)。
//! - 改行と BOM (R-15): `\r\n` は改行 1 つ、単独の `\r` は空白。ファイル先頭の UTF-8 BOM は
//!   空白のトリビア 1 個にする。
//! - 数値リテラル (§5.7.1) はサイズ・基数・数字を別トークンに切る (間に空白を挟んでよいため)。
//!   値は sema が `svsim_logic::literal` で求める。
//! - 属性 `(* ... *)` (§5.12) は `(` `*` … `*` `)` のまま切る。属性かどうかはパーサが位置で判断する (R-6)。
//! - 誤り (閉じていない注釈・文字列、不正な文字、基数に合わない数字) は LX 診断を出して続ける。
//!   誤りのあるトークンには [`TokenFlags::MALFORMED`] を付ける。

use svsim_common::diag::{DiagCode, DiagSink, Diagnostic, Label};
use svsim_common::source::{FileId, Span};

use crate::codes;
use crate::keywords::{KeywordVersion, keyword};
use crate::token::{ExpnId, Punct, TokenFlags, TokenKind, TokenStream, directive_kind};
use crate::trivia::{Trivia, TriviaKind};

/// 字句解析器が返すトークン 1 個 (先行トリビアは [`Lexer::leading_trivia`] で取る)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RawToken {
    /// 種類。キーワードは [`TokenKind::Ident`] で返る。
    pub kind: TokenKind,
    /// 綴りの位置。
    pub span: Span,
    /// 属性 ([`TokenFlags::AT_LINE_START`]、[`TokenFlags::SPACE_BEFORE`]、[`TokenFlags::MALFORMED`])。
    pub flags: TokenFlags,
}

/// 逐次の字句解析器。プリプロセッサが 1 トークンずつ取り出す。
///
/// [`Lexer::next_raw`] はトークンを 1 個返し、その先行トリビアを内部の配列に置く
/// ([`Lexer::leading_trivia`] で、次に `next_raw` を呼ぶまで読める)。ファイルの終わりでは
/// [`TokenKind::Eof`] を返し続ける。
#[derive(Debug)]
pub struct Lexer<'s> {
    text: &'s [u8],
    file: FileId,
    pos: u32,
    /// 直前に基数 (`'h` 等) を返したとき、その基数の文字 (小文字)。次のトークンを数字列として読む。
    pending_base: Option<u8>,
    /// `` `define`` の行の中。本体は改行で終わる (§22.5.1) ので、本体の最後の基数は次の行の語を桁にしない。
    in_define: bool,
    /// 直前のトークンの後に改行があったか (ファイル先頭は `true`)。
    line_start: bool,
    trivia: Vec<Trivia>,
}

/// 識別子の 2 文字目以降に使える文字 (§5.6)。
fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

/// 識別子の先頭に使える文字 (§5.6)。
fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

/// 空白 (§5.3: 空白、タブ、改行、改ページ)。`\r` も空白として扱う (R-15)。
fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0C)
}

/// トークンの先頭になりうる文字 (印字可能な ASCII)。
fn is_printable(b: u8) -> bool {
    (33..=126).contains(&b)
}

/// 基数の文字 (§5.7.1)。
fn is_base_char(b: u8) -> bool {
    matches!(b.to_ascii_lowercase(), b'b' | b'o' | b'd' | b'h')
}

/// 時間リテラルの単位 (§5.8)。
const TIME_UNITS: [&[u8]; 6] = [b"s", b"ms", b"us", b"ns", b"ps", b"fs"];

impl<'s> Lexer<'s> {
    /// `text` (ファイル `file` の内容) を先頭から読む字句解析器を作る。
    ///
    /// # Panics
    /// `text` が 4 GiB 以上のとき ([`Span`] のオフセットは `u32`)。
    pub fn new(text: &'s [u8], file: FileId) -> Self {
        assert!(
            u32::try_from(text.len()).is_ok(),
            "Lexer: input larger than 4 GiB"
        );
        Lexer {
            text,
            file,
            pos: 0,
            pending_base: None,
            in_define: false,
            line_start: true,
            trivia: Vec::new(),
        }
    }

    /// 読んでいるファイル。
    pub fn file(&self) -> FileId {
        self.file
    }

    /// 現在のバイトオフセット (次のトリビアかトークンの先頭)。
    pub fn pos(&self) -> u32 {
        self.pos
    }

    /// 入力のバイト列。
    pub fn text(&self) -> &'s [u8] {
        self.text
    }

    /// 直前の [`Lexer::next_raw`] が返したトークンの先行トリビア。
    pub fn leading_trivia(&self) -> &[Trivia] {
        &self.trivia
    }

    /// `span` の綴り。
    pub fn spelling(&self, span: Span) -> &'s [u8] {
        &self.text[span.lo as usize..span.hi as usize]
    }

    #[inline]
    fn peek(&self, i: u32) -> u8 {
        self.text.get((self.pos + i) as usize).copied().unwrap_or(0)
    }

    #[inline]
    fn at_end(&self) -> bool {
        self.pos as usize >= self.text.len()
    }

    #[inline]
    fn len(&self) -> u32 {
        self.text.len() as u32
    }

    fn span(&self, lo: u32, hi: u32) -> Span {
        Span::new(self.file, lo, hi)
    }

    fn push_trivia(&mut self, kind: TriviaKind, lo: u32) {
        let span = self.span(lo, self.pos);
        self.trivia.push(Trivia::new(kind, span));
    }

    fn error(&self, diags: &mut DiagSink, code: DiagCode, span: Span, msg: impl Into<String>) {
        diags.emit(
            Diagnostic::error(msg)
                .with_code(code)
                .with_label(Label::primary(span, "")),
        );
    }

    /// 次のトークンを読む。先行トリビアは [`Lexer::leading_trivia`] に置く。
    pub fn next_raw(&mut self, diags: &mut DiagSink) -> RawToken {
        self.trivia.clear();
        self.lex_trivia(diags);
        let mut flags = TokenFlags::NONE;
        if self.line_start {
            flags |= TokenFlags::AT_LINE_START;
        }
        if !self.trivia.is_empty() {
            flags |= TokenFlags::SPACE_BEFORE;
        }
        self.line_start = false;
        let lo = self.pos;
        if self.at_end() {
            self.pending_base = None;
            return RawToken {
                kind: TokenKind::Eof,
                span: self.span(lo, lo),
                flags,
            };
        }
        let (kind, malformed) = self.lex_token(diags);
        if malformed {
            flags |= TokenFlags::MALFORMED;
        }
        debug_assert!(self.pos > lo, "lexer made no progress");
        RawToken {
            kind,
            span: self.span(lo, self.pos),
            flags,
        }
    }

    /// 改行 (行の継続でないもの) を読んだ。
    fn end_line(&mut self) {
        self.line_start = true;
        if std::mem::take(&mut self.in_define) {
            self.pending_base = None;
        }
    }

    /// トリビアを読み進める (§5.3 空白、§5.4 注釈)。
    fn lex_trivia(&mut self, diags: &mut DiagSink) {
        // ファイル先頭の UTF-8 BOM (R-15)。
        if self.pos == 0 && self.text.starts_with(&[0xEF, 0xBB, 0xBF]) {
            self.pos = 3;
            self.push_trivia(TriviaKind::Whitespace, 0);
        }
        loop {
            let lo = self.pos;
            match self.peek(0) {
                _ if self.at_end() => return,
                b'\n' => {
                    self.pos += 1;
                    self.push_trivia(TriviaKind::Newline, lo);
                    self.end_line();
                }
                b'\r' if self.peek(1) == b'\n' => {
                    self.pos += 2;
                    self.push_trivia(TriviaKind::Newline, lo);
                    self.end_line();
                }
                b' ' | b'\t' | 0x0C | b'\r' => {
                    while !self.at_end() {
                        match self.peek(0) {
                            b' ' | b'\t' | 0x0C => self.pos += 1,
                            b'\r' if self.peek(1) != b'\n' => self.pos += 1,
                            _ => break,
                        }
                    }
                    self.push_trivia(TriviaKind::Whitespace, lo);
                }
                b'/' if self.peek(1) == b'/' => {
                    // §5.4: 行末まで。`\r\n` の `\r` は改行の側に残す。
                    while !self.at_end() && self.peek(0) != b'\n' {
                        if self.peek(0) == b'\r' && self.peek(1) == b'\n' {
                            break;
                        }
                        self.pos += 1;
                    }
                    self.push_trivia(TriviaKind::LineComment, lo);
                }
                b'/' if self.peek(1) == b'*' => {
                    // §5.4: `*/` まで。入れ子にしない (中の `/*` はただの文字)。
                    self.pos += 2;
                    let mut closed = false;
                    while !self.at_end() {
                        if self.peek(0) == b'*' && self.peek(1) == b'/' {
                            self.pos += 2;
                            closed = true;
                            break;
                        }
                        self.pos += 1;
                    }
                    if !closed {
                        let sp = self.span(lo, lo + 2);
                        self.error(diags, codes::LX0001, sp, "unterminated block comment");
                    }
                    self.push_trivia(TriviaKind::BlockComment, lo);
                }
                b'\\' if self.peek(1) == b'\n' => {
                    self.pos += 2;
                    self.push_trivia(TriviaKind::LineContinuation, lo);
                }
                b'\\' if self.peek(1) == b'\r' && self.peek(2) == b'\n' => {
                    self.pos += 3;
                    self.push_trivia(TriviaKind::LineContinuation, lo);
                }
                _ => return,
            }
        }
    }

    /// トークン 1 個を読む。戻り値は (種類、誤りがあったか)。
    fn lex_token(&mut self, diags: &mut DiagSink) -> (TokenKind, bool) {
        if let Some(base) = self.pending_base.take() {
            let c = self.peek(0);
            if c.is_ascii_alphanumeric() || c == b'_' || c == b'?' {
                return self.lex_based_digits(base, diags);
            }
        }
        let lo = self.pos;
        let c = self.peek(0);
        match c {
            _ if is_ident_start(c) => {
                self.pos += 1;
                self.eat_while(is_ident_continue);
                (TokenKind::Ident, false)
            }
            b'0'..=b'9' => (self.lex_number(), false),
            b'\\' => {
                // §5.6.1: `\` から空白まで。印字可能な ASCII (33〜126) だけ。
                self.pos += 1;
                self.eat_while(is_printable);
                if self.pos == lo + 1 {
                    let sp = self.span(lo, self.pos);
                    self.error(
                        diags,
                        codes::LX0006,
                        sp,
                        "escaped identifier has no characters",
                    );
                    (TokenKind::Unknown, true)
                } else {
                    (TokenKind::EscapedIdent, false)
                }
            }
            b'$' => {
                // §5.6.3
                self.pos += 1;
                if is_ident_continue(self.peek(0)) {
                    self.eat_while(is_ident_continue);
                    (TokenKind::SystemIdent, false)
                } else {
                    (TokenKind::Punct(Punct::Dollar), false)
                }
            }
            b'\'' => self.lex_apostrophe(),
            b'"' => self.lex_string(diags),
            b'`' => self.lex_backtick(diags),
            _ => {
                if let Some((p, n)) = self.punct() {
                    self.pos += n;
                    (TokenKind::Punct(p), false)
                } else {
                    // 不正な文字の並び (印字可能な ASCII でも空白でもないバイト)。
                    self.eat_while(|b| !is_printable(b) && !is_space(b));
                    let sp = self.span(lo, self.pos);
                    self.error(diags, codes::LX0003, sp, "invalid character in source text");
                    (TokenKind::Unknown, true)
                }
            }
        }
    }

    fn eat_while(&mut self, f: impl Fn(u8) -> bool) {
        while !self.at_end() && f(self.peek(0)) {
            self.pos += 1;
        }
    }

    fn eat_decimal_digits(&mut self) {
        self.eat_while(|b| b.is_ascii_digit() || b == b'_');
    }

    /// 10 進の数字で始まるもの: サイズ、サイズなし 10 進数、実数、時間リテラル (§5.7.1, §5.7.2, §5.8)。
    fn lex_number(&mut self) -> TokenKind {
        let lo = self.pos;
        self.eat_decimal_digits();
        let mut is_real = false;
        let mut has_exp = false;
        if self.peek(0) == b'.' && self.peek(1).is_ascii_digit() {
            self.pos += 1;
            self.eat_decimal_digits();
            is_real = true;
        }
        if matches!(self.peek(0), b'e' | b'E') {
            let n = if matches!(self.peek(1), b'+' | b'-') {
                2
            } else {
                1
            };
            if self.peek(n).is_ascii_digit() {
                self.pos += n;
                self.eat_decimal_digits();
                is_real = true;
                has_exp = true;
            }
        }
        if !has_exp && is_ident_start(self.peek(0)) {
            // §5.8: 時間リテラル。数値と単位の間に空白は入らない。`1step` (§A.2.2.3 の delay_value) も受ける。
            let num_hi = self.pos;
            let mut end = self.pos;
            while (end as usize) < self.text.len() && is_ident_continue(self.text[end as usize]) {
                end += 1;
            }
            let word = &self.text[num_hi as usize..end as usize];
            let num = &self.text[lo as usize..num_hi as usize];
            if TIME_UNITS.contains(&word) || (word == b"step" && num == b"1") {
                self.pos = end;
                return TokenKind::TimeLit;
            }
        }
        if is_real {
            return TokenKind::RealLit;
        }
        // §5.7.1: サイズと `'` の間には空白を挟んでよい。後ろに基数が続くならサイズ。
        let mut i = self.pos as usize;
        while i < self.text.len() && is_space(self.text[i]) {
            i += 1;
        }
        let at = |k: usize| self.text.get(k).copied().unwrap_or(0);
        if at(i) == b'\''
            && (is_base_char(at(i + 1))
                || (matches!(at(i + 1), b's' | b'S') && is_base_char(at(i + 2))))
        {
            TokenKind::IntSize
        } else {
            TokenKind::UnsizedDecimal
        }
    }

    /// `'` で始まるもの: 基数、`'0 '1 'x 'z`、`'{`、`'` (§5.7.1、§10.9、§6.24)。
    fn lex_apostrophe(&mut self) -> (TokenKind, bool) {
        let c1 = self.peek(1);
        let c2 = self.peek(2);
        if is_base_char(c1) {
            self.pos += 2;
            self.pending_base = Some(c1.to_ascii_lowercase());
            (TokenKind::IntBase, false)
        } else if matches!(c1, b's' | b'S') && is_base_char(c2) {
            self.pos += 3;
            self.pending_base = Some(c2.to_ascii_lowercase());
            (TokenKind::IntBase, false)
        } else if matches!(c1, b'0' | b'1' | b'x' | b'X' | b'z' | b'Z') && !is_ident_continue(c2) {
            self.pos += 2;
            (TokenKind::UnbasedUnsized, false)
        } else if c1 == b'{' {
            self.pos += 2;
            (TokenKind::Punct(Punct::ApostropheLBrace), false)
        } else {
            self.pos += 1;
            (TokenKind::Punct(Punct::Apostrophe), false)
        }
    }

    /// 基数の後の数字列 (§5.7.1)。英数字・`_`・`?` の並びを 1 トークンにし、基数に合うか検査する。
    fn lex_based_digits(&mut self, base: u8, diags: &mut DiagSink) -> (TokenKind, bool) {
        let lo = self.pos;
        self.eat_while(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'?');
        let digits = &self.text[lo as usize..self.pos as usize];
        let sp = self.span(lo, self.pos);
        if digits[0] == b'_' {
            self.error(
                diags,
                codes::LX0005,
                sp,
                "digits of a based number must not start with '_'",
            );
            return (TokenKind::IntDigits, true);
        }
        let is_xz = |b: u8| matches!(b, b'x' | b'X' | b'z' | b'Z' | b'?');
        let ok = match base {
            b'b' => digits
                .iter()
                .all(|&b| matches!(b, b'0' | b'1' | b'_') || is_xz(b)),
            b'o' => digits
                .iter()
                .all(|&b| matches!(b, b'0'..=b'7' | b'_') || is_xz(b)),
            b'h' => digits
                .iter()
                .all(|&b| b.is_ascii_hexdigit() || b == b'_' || is_xz(b)),
            _ => {
                // 'd: 10 進の数字の並び、または x/z/? 1 文字の後に `_` だけ (§5.7.1 decimal_number)。
                digits.iter().all(|&b| b.is_ascii_digit() || b == b'_')
                    || (is_xz(digits[0]) && digits[1..].iter().all(|&b| b == b'_'))
            }
        };
        if !ok {
            let name = match base {
                b'b' => "binary",
                b'o' => "octal",
                b'h' => "hexadecimal",
                _ => "decimal",
            };
            self.error(
                diags,
                codes::LX0004,
                sp,
                format!(
                    "invalid digit in {name} number '{}'",
                    String::from_utf8_lossy(digits)
                ),
            );
        }
        (TokenKind::IntDigits, !ok)
    }

    /// 文字列 (§5.9)。三重引用符の文字列 (1800-2023) は改行を含んでよい。
    fn lex_string(&mut self, diags: &mut DiagSink) -> (TokenKind, bool) {
        let lo = self.pos;
        let triple = self.peek(1) == b'"' && self.peek(2) == b'"';
        self.pos += if triple { 3 } else { 1 };
        loop {
            if self.at_end() {
                break;
            }
            match self.peek(0) {
                b'\\' => {
                    // エスケープ (§5.9.1)。`\` + 改行 (`\r\n` を含む) は行の継続。
                    if self.peek(1) == b'\r' && self.peek(2) == b'\n' {
                        self.pos += 3;
                    } else {
                        self.pos = (self.pos + 2).min(self.len());
                    }
                }
                b'"' if !triple => {
                    self.pos += 1;
                    return (TokenKind::StringLit, false);
                }
                b'"' if self.peek(1) == b'"' && self.peek(2) == b'"' => {
                    self.pos += 3;
                    return (TokenKind::StringLit, false);
                }
                b'\n' if !triple => break,
                b'\r' if !triple && self.peek(1) == b'\n' => break,
                _ => self.pos += 1,
            }
        }
        let sp = self.span(lo, lo + if triple { 3 } else { 1 });
        self.error(diags, codes::LX0002, sp, "unterminated string literal");
        (TokenKind::StringLit, true)
    }

    /// `` ` `` で始まるもの: 指令、マクロの使用、`` `" `` `` `\`" `` ` `` ` (§22)。
    fn lex_backtick(&mut self, diags: &mut DiagSink) -> (TokenKind, bool) {
        let lo = self.pos;
        let c1 = self.peek(1);
        if c1 == b'"' {
            self.pos += 2;
            return (TokenKind::Punct(Punct::MacroQuote), false);
        }
        if c1 == b'`' {
            self.pos += 2;
            return (TokenKind::Punct(Punct::MacroPaste), false);
        }
        if c1 == b'\\' && self.peek(2) == b'`' && self.peek(3) == b'"' {
            self.pos += 4;
            return (TokenKind::Punct(Punct::MacroEscapedQuote), false);
        }
        if c1 == b'\\' && is_printable(self.peek(2)) {
            // エスケープ識別子のマクロ名 (§22.5.1 text_macro_identifier ::= identifier)。
            self.pos += 2;
            self.eat_while(is_printable);
            return (TokenKind::MacroUsage, false);
        }
        if is_ident_start(c1) {
            self.pos += 1;
            self.eat_while(is_ident_continue);
            let name = &self.text[lo as usize + 1..self.pos as usize];
            self.in_define |= name == b"define";
            let kind = if directive_kind(name).is_some() {
                TokenKind::Directive
            } else {
                TokenKind::MacroUsage
            };
            return (kind, false);
        }
        self.pos += 1;
        let sp = self.span(lo, self.pos);
        self.error(
            diags,
            codes::LX0007,
            sp,
            "'`' must be followed by a directive or macro name",
        );
        (TokenKind::Unknown, true)
    }

    /// 演算子・区切り記号 (§5.5、§11.3、Annex A.8)。最長一致。注釈の開始 `//` `/*` は先に除いてある。
    fn punct(&self) -> Option<(Punct, u32)> {
        use Punct::*;
        let b1 = self.peek(1);
        let b2 = self.peek(2);
        let b3 = self.peek(3);
        Some(match self.peek(0) {
            b'(' => (LParen, 1),
            b')' => (RParen, 1),
            b'[' => (LBracket, 1),
            b']' => (RBracket, 1),
            b'{' => (LBrace, 1),
            b'}' => (RBrace, 1),
            b';' => (Semi, 1),
            b',' => (Comma, 1),
            b'.' => (Dot, 1),
            b'?' => (Question, 1),
            b':' => match b1 {
                b':' => (ColonColon, 2),
                b'=' => (ColonEq, 2),
                // `:/*` `://` は `:` と注釈 (例: `[7:/*msb*/0]`)。
                b'/' if b2 != b'/' && b2 != b'*' => (ColonSlash, 2),
                _ => (Colon, 1),
            },
            b'#' => match (b1, b2) {
                (b'#', _) => (HashHash, 2),
                (b'-', b'#') => (HashMinusHash, 3),
                (b'=', b'#') => (HashEqHash, 3),
                _ => (Hash, 1),
            },
            b'@' => {
                if b1 == b'@' {
                    (AtAt, 2)
                } else {
                    (At, 1)
                }
            }
            b'=' => match (b1, b2) {
                (b'=', b'=') => (EqEqEq, 3),
                (b'=', b'?') => (EqEqQuestion, 3),
                (b'=', _) => (EqEq, 2),
                (b'>', _) => (EqGt, 2),
                _ => (Eq, 1),
            },
            b'+' => match b1 {
                b'+' => (PlusPlus, 2),
                b'=' => (PlusEq, 2),
                b':' => (PlusColon, 2),
                _ => (Plus, 1),
            },
            b'-' => match (b1, b2) {
                (b'>', b'>') => (MinusGtGt, 3),
                (b'>', _) => (MinusGt, 2),
                (b'-', _) => (MinusMinus, 2),
                (b'=', _) => (MinusEq, 2),
                (b':', _) => (MinusColon, 2),
                _ => (Minus, 1),
            },
            b'*' => match b1 {
                b'*' => (StarStar, 2),
                b'=' => (StarEq, 2),
                b'>' => (StarGt, 2),
                _ => (Star, 1),
            },
            b'/' => {
                if b1 == b'=' {
                    (SlashEq, 2)
                } else {
                    (Slash, 1)
                }
            }
            b'%' => {
                if b1 == b'=' {
                    (PercentEq, 2)
                } else {
                    (Percent, 1)
                }
            }
            b'!' => match (b1, b2) {
                (b'=', b'=') => (BangEqEq, 3),
                (b'=', b'?') => (BangEqQuestion, 3),
                (b'=', _) => (BangEq, 2),
                _ => (Bang, 1),
            },
            b'~' => match b1 {
                b'&' => (TildeAmp, 2),
                b'|' => (TildePipe, 2),
                b'^' => (TildeCaret, 2),
                _ => (Tilde, 1),
            },
            b'&' => match (b1, b2) {
                (b'&', b'&') => (AmpAmpAmp, 3),
                (b'&', _) => (AmpAmp, 2),
                (b'=', _) => (AmpEq, 2),
                _ => (Amp, 1),
            },
            b'|' => match (b1, b2) {
                (b'-', b'>') => (PipeMinusGt, 3),
                (b'=', b'>') => (PipeEqGt, 3),
                (b'|', _) => (PipePipe, 2),
                (b'=', _) => (PipeEq, 2),
                _ => (Pipe, 1),
            },
            b'^' => match b1 {
                b'~' => (CaretTilde, 2),
                b'=' => (CaretEq, 2),
                _ => (Caret, 1),
            },
            b'<' => match (b1, b2, b3) {
                (b'<', b'<', b'=') => (AShlEq, 4),
                (b'<', b'<', _) => (AShl, 3),
                (b'<', b'=', _) => (ShlEq, 3),
                (b'<', _, _) => (Shl, 2),
                (b'-', b'>', _) => (LtMinusGt, 3),
                (b'=', _, _) => (LtEq, 2),
                _ => (Lt, 1),
            },
            b'>' => match (b1, b2, b3) {
                (b'>', b'>', b'=') => (AShrEq, 4),
                (b'>', b'>', _) => (AShr, 3),
                (b'>', b'=', _) => (ShrEq, 3),
                (b'>', _, _) => (Shr, 2),
                (b'=', _, _) => (GtEq, 2),
                _ => (Gt, 1),
            },
            _ => return None,
        })
    }
}

/// ファイル全体を字句解析して [`TokenStream`] にする (プリプロセッサを通さない用途・テスト用)。
///
/// `ver` を渡すと、識別子をその版のキーワード表でキーワードにする (§22.14)。
/// 指令やマクロの使用は [`TokenKind::Directive`]・[`TokenKind::MacroUsage`] のまま残す。
/// 列は [`TokenKind::Eof`] で終わる。
pub fn lex_file(
    text: &[u8],
    file: FileId,
    ver: Option<KeywordVersion>,
    diags: &mut DiagSink,
) -> TokenStream {
    let mut lx = Lexer::new(text, file);
    let mut ts = TokenStream::new();
    loop {
        let t = lx.next_raw(diags);
        let mut kind = t.kind;
        if let (TokenKind::Ident, Some(v)) = (kind, ver)
            && let Some(k) = keyword(lx.spelling(t.span), v)
        {
            kind = TokenKind::Kw(k);
        }
        ts.push(kind, t.span, ExpnId::NONE, t.flags, lx.leading_trivia());
        if t.kind == TokenKind::Eof {
            return ts;
        }
    }
}
