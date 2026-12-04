//! トリビア (空白・注釈・指令・無効テキスト) (plan.md §3.1、M1-T2)。
//!
//! トリビアは意味を持たないが、ロスレスの再構成 (plan.md §3.2、受け入れ基準 S-3) のために
//! トークンの前に付けて残す。字句解析器が作るのは [`TriviaKind::Whitespace`]、
//! [`TriviaKind::Newline`]、[`TriviaKind::LineComment`]、[`TriviaKind::BlockComment`]、
//! [`TriviaKind::LineContinuation`] だけで、残りはプリプロセッサが作る。

use svsim_common::source::Span;

use crate::token::ExpnId;

/// トリビアの種類。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TriviaKind {
    /// 改行以外の空白の並び (空白、タブ、改ページ、単独の `\r`。§5.3)。
    /// ファイル先頭の UTF-8 BOM (`EF BB BF`) もこの種類の 1 個のトリビアにする (R-15)。
    Whitespace,
    /// 改行 1 つ (`\n` または `\r\n`。R-15)。
    Newline,
    /// `//` から行末まで (改行は含まない。§5.4)。
    LineComment,
    /// `/* ... */` (§5.4。入れ子にしない)。閉じていなければファイル末尾まで。
    BlockComment,
    /// 行の継続 `\` + 改行 (`\n` または `\r\n`)。マクロ本体の中で使う (§22.5.1)。
    /// マクロ本体の外に現れたときの扱い (診断するか) はプリプロセッサが決める。
    LineContinuation,
    /// コンパイラ指令の全体 (`` `define ...`` の行全体など)。プリプロセッサが作る。
    Directive,
    /// マクロの使用の綴り全体 (`` `FOO(a, b)``)。プリプロセッサが作る。
    MacroUsage,
    /// 偽の条件の中のテキスト (§22.6)。プリプロセッサが作る。
    DisabledText,
    /// エラー回復で読み飛ばしたトークン。プリプロセッサ・パーサが作る。
    SkippedTokens,
}

/// トリビア 1 個。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Trivia {
    /// 種類。
    pub kind: TriviaKind,
    /// 綴りの位置。
    pub span: Span,
    /// マクロ展開の中 (マクロ本体の中の空白など) なら展開 ID。展開外なら [`ExpnId::NONE`]。
    /// ロスレスの再構成 ([`crate::token::TokenStream::reconstruct`]) は展開外のものだけを使う。
    pub expn: ExpnId,
}

impl Trivia {
    /// 展開外のトリビアを作る。
    pub fn new(kind: TriviaKind, span: Span) -> Self {
        Trivia {
            kind,
            span,
            expn: ExpnId::NONE,
        }
    }
}

/// [`crate::token::TokenStream`] のトリビア配列の範囲 `[start, start + len)`。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct TriviaRange {
    /// 先頭の位置。
    pub start: u32,
    /// 個数。
    pub len: u32,
}

impl TriviaRange {
    /// 空の範囲。
    pub const EMPTY: TriviaRange = TriviaRange { start: 0, len: 0 };

    /// `usize` の範囲にする。
    pub fn range(self) -> std::ops::Range<usize> {
        self.start as usize..(self.start + self.len) as usize
    }

    /// 空なら `true`。
    pub fn is_empty(self) -> bool {
        self.len == 0
    }
}
