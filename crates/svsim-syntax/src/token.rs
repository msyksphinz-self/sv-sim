//! トークンの種類と `Token`、`TokenStream` (plan.md §3.1、M1-T2)。
//!
//! - [`TokenKind`] は IEEE 1800-2023 §5 の全トークン (SystemVerilog のものを含む) を表す。
//! - [`Token`] はトークン 1 個。先行するトリビアは [`TokenStream`] のトリビア配列の範囲で持つ。
//! - [`TokenStream`] はファイル (と include の中身、マクロ展開の結果) のトークン列。
//!   プリプロセッサが作り、パーサが読む (plan.md §2.1)。

use std::fmt;

use svsim_common::source::{FileId, Span};

use crate::keywords::Keyword;
use crate::trivia::{Trivia, TriviaRange};

svsim_common::define_index! {
    /// マクロ展開の ID (プリプロセッサの展開表の添字。plan.md §3.2)。
    /// 展開の外のトークンは [`ExpnId::NONE`]。
    pub struct ExpnId;
}

impl ExpnId {
    /// 展開の外。
    pub const NONE: ExpnId = ExpnId::from_u32(u32::MAX);

    /// [`ExpnId::NONE`] なら `true`。
    pub fn is_none(self) -> bool {
        self == ExpnId::NONE
    }
}

/// トークンの種類。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TokenKind {
    /// 単純識別子 (§5.6)。字句解析器はキーワードもこれで返す (キーワード化はプリプロセッサ。§3.1 Q-1)。
    Ident,
    /// エスケープ識別子 `\foo+bar` (§5.6.1)。綴りは `\` を含み、終わりの空白は含まない。
    EscapedIdent,
    /// システムタスク・関数の名前 `$display` (§5.6.3)。`$root`、`$unit` もこれ。
    SystemIdent,
    /// キーワード (Annex B)。
    Kw(Keyword),
    /// 基数付きの数値のサイズ部 `4` in `4'b1010` (§5.7.1)。後ろ (空白を挟んでよい) に [`TokenKind::IntBase`] が続く。
    IntSize,
    /// 基数 `'b`、`'sh`、`'D` 等 (§5.7.1)。`'` と基数の文字の間に空白は入らない。
    IntBase,
    /// 基数の後の数字列 `1010`、`dead_beef`、`x`、`?` 等 (§5.7.1)。基数の後に空白を挟んでよい。
    IntDigits,
    /// サイズなし・基数なしの単一ビット値 `'0 '1 'x 'z` (§5.7.1、SystemVerilog)。
    UnbasedUnsized,
    /// サイズ・基数なしの 10 進数 `123`、`1_000` (§5.7.1)。
    UnsizedDecimal,
    /// 実数 `1.5`、`2e10`、`1.0E-3` (§5.7.2)。
    RealLit,
    /// 時間リテラル `10ns`、`1.5ps`、`1step` (§5.8)。
    TimeLit,
    /// 文字列 `"..."` (§5.9)。1800-2023 の三重引用符の文字列 `"""..."""` もこれ。綴りは引用符を含む。
    StringLit,
    /// 演算子・区切り記号 (§5.5、§11.3 等)。
    Punct(Punct),
    /// コンパイラ指令 `` `define`` 等 (§22)。種類は [`directive_kind`] で引く。プリプロセッサが消費する。
    Directive,
    /// マクロの使用 `` `NAME`` (§22.5.1)。プリプロセッサが消費する。
    MacroUsage,
    /// 不正な文字 (LX 診断済み)。
    Unknown,
    /// ファイルの終わり。綴りは空。末尾のトリビアはこのトークンの先行トリビアになる。
    Eof,
}

impl TokenKind {
    /// キーワードなら `Some`。
    pub fn keyword(self) -> Option<Keyword> {
        match self {
            TokenKind::Kw(k) => Some(k),
            _ => None,
        }
    }

    /// 演算子・区切り記号なら `Some`。
    pub fn punct(self) -> Option<Punct> {
        match self {
            TokenKind::Punct(p) => Some(p),
            _ => None,
        }
    }
}

macro_rules! define_puncts {
    ($($name:ident = $text:literal,)*) => {
        /// 演算子・区切り記号 (IEEE 1800-2023 §5.5、§11.3、Annex A.8)。SystemVerilog のものを含む。
        ///
        /// 字句解析は最長一致で切る。ただし属性の開始 `(*` と終わり `*)`、`.*`、`[*` などは
        /// 1 トークンにせず、パーサが並び (と [`TokenFlags::SPACE_BEFORE`]) で判断する (plan.md §3.5、R-6)。
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        #[repr(u8)]
        pub enum Punct {
            $(
                #[doc = concat!("綴り `` ", $text, " ``")]
                $name,
            )*
        }

        impl Punct {
            /// 全部の記号。
            pub const ALL: &'static [Punct] = &[$(Punct::$name,)*];

            /// 綴り。
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Punct::$name => $text,)*
                }
            }
        }
    };
}

define_puncts! {
    LParen = "(",
    RParen = ")",
    LBracket = "[",
    RBracket = "]",
    LBrace = "{",
    RBrace = "}",
    Semi = ";",
    Colon = ":",
    Comma = ",",
    Dot = ".",
    Apostrophe = "'",
    ApostropheLBrace = "'{",
    Hash = "#",
    HashHash = "##",
    HashMinusHash = "#-#",
    HashEqHash = "#=#",
    At = "@",
    AtAt = "@@",
    Question = "?",
    Dollar = "$",
    Eq = "=",
    PlusEq = "+=",
    MinusEq = "-=",
    StarEq = "*=",
    SlashEq = "/=",
    PercentEq = "%=",
    AmpEq = "&=",
    PipeEq = "|=",
    CaretEq = "^=",
    ShlEq = "<<=",
    ShrEq = ">>=",
    AShlEq = "<<<=",
    AShrEq = ">>>=",
    Plus = "+",
    Minus = "-",
    Star = "*",
    Slash = "/",
    Percent = "%",
    StarStar = "**",
    PlusPlus = "++",
    MinusMinus = "--",
    Bang = "!",
    Tilde = "~",
    Amp = "&",
    TildeAmp = "~&",
    Pipe = "|",
    TildePipe = "~|",
    Caret = "^",
    TildeCaret = "~^",
    CaretTilde = "^~",
    AmpAmp = "&&",
    AmpAmpAmp = "&&&",
    PipePipe = "||",
    MinusGt = "->",
    MinusGtGt = "->>",
    LtMinusGt = "<->",
    EqEq = "==",
    BangEq = "!=",
    EqEqEq = "===",
    BangEqEq = "!==",
    EqEqQuestion = "==?",
    BangEqQuestion = "!=?",
    Lt = "<",
    LtEq = "<=",
    Gt = ">",
    GtEq = ">=",
    Shl = "<<",
    Shr = ">>",
    AShl = "<<<",
    AShr = ">>>",
    ColonColon = "::",
    ColonEq = ":=",
    ColonSlash = ":/",
    PipeMinusGt = "|->",
    PipeEqGt = "|=>",
    EqGt = "=>",
    StarGt = "*>",
    PlusColon = "+:",
    MinusColon = "-:",
    MacroQuote = "`\"",
    MacroEscapedQuote = "`\\`\"",
    MacroPaste = "``",
}

impl fmt::Display for Punct {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// コンパイラ指令の種類 (IEEE 1800-2023 §22、Annex E)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DirectiveKind {
    /// `` `begin_keywords`` (§22.14)
    BeginKeywords,
    /// `` `celldefine`` (§22.10)
    Celldefine,
    /// `` `default_nettype`` (§22.8)
    DefaultNettype,
    /// `` `define`` (§22.5.1)
    Define,
    /// `` `else`` (§22.6)
    Else,
    /// `` `elsif`` (§22.6)
    Elsif,
    /// `` `end_keywords`` (§22.14)
    EndKeywords,
    /// `` `endcelldefine`` (§22.10)
    Endcelldefine,
    /// `` `endif`` (§22.6)
    Endif,
    /// `` `ifdef`` (§22.6)
    Ifdef,
    /// `` `ifndef`` (§22.6)
    Ifndef,
    /// `` `include`` (§22.4)
    Include,
    /// `` `line`` (§22.12)
    Line,
    /// `` `nounconnected_drive`` (§22.9)
    NounconnectedDrive,
    /// `` `pragma`` (§22.11)
    Pragma,
    /// `` `resetall`` (§22.3)
    Resetall,
    /// `` `timescale`` (§22.7)
    Timescale,
    /// `` `unconnected_drive`` (§22.9)
    UnconnectedDrive,
    /// `` `undef`` (§22.5.2)
    Undef,
    /// `` `undefineall`` (§22.5.3)
    Undefineall,
    /// `` `__FILE__`` (§22.13)
    File,
    /// `` `__LINE__`` (§22.13)
    LineMacro,
    /// `` `default_decay_time`` (Annex E、任意)
    DefaultDecayTime,
    /// `` `default_trireg_strength`` (Annex E、任意)
    DefaultTriregStrength,
    /// `` `delay_mode_distributed`` (Annex E、任意)
    DelayModeDistributed,
    /// `` `delay_mode_path`` (Annex E、任意)
    DelayModePath,
    /// `` `delay_mode_unit`` (Annex E、任意)
    DelayModeUnit,
    /// `` `delay_mode_zero`` (Annex E、任意)
    DelayModeZero,
}

/// 指令名 (`` ` `` の後の綴り) とその種類の表。
const DIRECTIVES: &[(&str, DirectiveKind)] = &[
    ("__FILE__", DirectiveKind::File),
    ("__LINE__", DirectiveKind::LineMacro),
    ("begin_keywords", DirectiveKind::BeginKeywords),
    ("celldefine", DirectiveKind::Celldefine),
    ("default_decay_time", DirectiveKind::DefaultDecayTime),
    ("default_nettype", DirectiveKind::DefaultNettype),
    (
        "default_trireg_strength",
        DirectiveKind::DefaultTriregStrength,
    ),
    ("define", DirectiveKind::Define),
    (
        "delay_mode_distributed",
        DirectiveKind::DelayModeDistributed,
    ),
    ("delay_mode_path", DirectiveKind::DelayModePath),
    ("delay_mode_unit", DirectiveKind::DelayModeUnit),
    ("delay_mode_zero", DirectiveKind::DelayModeZero),
    ("else", DirectiveKind::Else),
    ("elsif", DirectiveKind::Elsif),
    ("end_keywords", DirectiveKind::EndKeywords),
    ("endcelldefine", DirectiveKind::Endcelldefine),
    ("endif", DirectiveKind::Endif),
    ("ifdef", DirectiveKind::Ifdef),
    ("ifndef", DirectiveKind::Ifndef),
    ("include", DirectiveKind::Include),
    ("line", DirectiveKind::Line),
    ("nounconnected_drive", DirectiveKind::NounconnectedDrive),
    ("pragma", DirectiveKind::Pragma),
    ("resetall", DirectiveKind::Resetall),
    ("timescale", DirectiveKind::Timescale),
    ("unconnected_drive", DirectiveKind::UnconnectedDrive),
    ("undef", DirectiveKind::Undef),
    ("undefineall", DirectiveKind::Undefineall),
];

/// 指令名 (`` ` `` を除いた綴り) から指令の種類を引く。指令でなければ `None` (マクロの使用)。
pub fn directive_kind(name: &[u8]) -> Option<DirectiveKind> {
    DIRECTIVES
        .iter()
        .find(|(n, _)| n.as_bytes() == name)
        .map(|&(_, k)| k)
}

impl DirectiveKind {
    /// 指令名 (`` ` `` を除く)。
    pub fn name(self) -> &'static str {
        DIRECTIVES
            .iter()
            .find(|(_, k)| *k == self)
            .map(|&(n, _)| n)
            .unwrap_or("")
    }
}

/// トークンの属性のビット集合。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TokenFlags(u8);

impl TokenFlags {
    /// 何もなし。
    pub const NONE: TokenFlags = TokenFlags(0);
    /// 行の最初のトークン (ファイル先頭、または先行トリビアに改行がある)。
    pub const AT_LINE_START: TokenFlags = TokenFlags(1 << 0);
    /// 先行トリビアがある (空白・注釈など)。`.*` や `(*` の並びの判断に使う。
    pub const SPACE_BEFORE: TokenFlags = TokenFlags(1 << 1);
    /// マクロ展開の結果 (plan.md §3.2)。プリプロセッサが付ける。
    pub const FROM_EXPANSION: TokenFlags = TokenFlags(1 << 2);
    /// `` `include`` したファイル由来。プリプロセッサが付ける。
    pub const FROM_INCLUDE: TokenFlags = TokenFlags(1 << 3);
    /// 字句の誤りがあり、LX 診断を出し済み (閉じていない文字列、基数に合わない数字など)。
    /// 後段は同じ誤りを重ねて診断しない。
    pub const MALFORMED: TokenFlags = TokenFlags(1 << 4);

    /// 生のビット。
    pub fn bits(self) -> u8 {
        self.0
    }

    /// `other` のビットが全部立っていれば `true`。
    pub fn contains(self, other: TokenFlags) -> bool {
        self.0 & other.0 == other.0
    }

    /// `other` のビットを立てる。
    pub fn insert(&mut self, other: TokenFlags) {
        self.0 |= other.0;
    }

    /// `other` のビットを下ろす。
    pub fn remove(&mut self, other: TokenFlags) {
        self.0 &= !other.0;
    }
}

impl std::ops::BitOr for TokenFlags {
    type Output = TokenFlags;
    fn bitor(self, rhs: TokenFlags) -> TokenFlags {
        TokenFlags(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for TokenFlags {
    fn bitor_assign(&mut self, rhs: TokenFlags) {
        self.0 |= rhs.0;
    }
}

impl fmt::Debug for TokenFlags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const NAMES: [(TokenFlags, &str); 5] = [
            (TokenFlags::AT_LINE_START, "AT_LINE_START"),
            (TokenFlags::SPACE_BEFORE, "SPACE_BEFORE"),
            (TokenFlags::FROM_EXPANSION, "FROM_EXPANSION"),
            (TokenFlags::FROM_INCLUDE, "FROM_INCLUDE"),
            (TokenFlags::MALFORMED, "MALFORMED"),
        ];
        let mut first = true;
        f.write_str("TokenFlags(")?;
        for (flag, name) in NAMES {
            if self.contains(flag) {
                if !first {
                    f.write_str(" | ")?;
                }
                f.write_str(name)?;
                first = false;
            }
        }
        f.write_str(")")
    }
}

/// トークン 1 個。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Token {
    /// 種類。
    pub kind: TokenKind,
    /// 綴りがある場所 (実ファイル、またはマクロ展開の仮想ファイル)。
    pub span: Span,
    /// マクロ展開の中なら展開 ID。展開外は [`ExpnId::NONE`]。
    pub expn: ExpnId,
    /// 先行するトリビア ([`TokenStream`] のトリビア配列の範囲)。
    pub leading: TriviaRange,
    /// 属性。
    pub flags: TokenFlags,
}

/// トークン列とトリビア配列。
///
/// プリプロセッサが [`TokenStream::push`] で積み、パーサが読む。最後は [`TokenKind::Eof`] で終わる約束
/// (末尾のトリビアを持たせるため)。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenStream {
    tokens: Vec<Token>,
    trivia: Vec<Trivia>,
}

impl TokenStream {
    /// 空の列。
    pub fn new() -> Self {
        Self::default()
    }

    /// トークンを 1 個積み、その添字を返す。`leading` は先行トリビアで、トリビア配列の末尾に写す。
    ///
    /// # Panics
    /// トリビアの個数が `u32` を超えるとき。
    pub fn push(
        &mut self,
        kind: TokenKind,
        span: Span,
        expn: ExpnId,
        flags: TokenFlags,
        leading: &[Trivia],
    ) -> usize {
        let start = u32::try_from(self.trivia.len()).expect("TokenStream: too many trivia");
        let len = u32::try_from(leading.len()).expect("TokenStream: too many trivia");
        self.trivia.extend_from_slice(leading);
        self.tokens.push(Token {
            kind,
            span,
            expn,
            leading: TriviaRange { start, len },
            flags,
        });
        self.tokens.len() - 1
    }

    /// 全トークン。
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    /// トークンの種類を書き換える (プリプロセッサのキーワード化用)。
    pub fn set_kind(&mut self, index: usize, kind: TokenKind) {
        self.tokens[index].kind = kind;
    }

    /// 全トリビア。
    pub fn trivia(&self) -> &[Trivia] {
        &self.trivia
    }

    /// トークン `tok` の先行トリビア。
    pub fn leading(&self, tok: &Token) -> &[Trivia] {
        &self.trivia[tok.leading.range()]
    }

    /// トークンの個数 (Eof を含む)。
    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    /// トークンが無ければ `true`。
    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    /// ファイル `file` (内容 `text`) の再構成 (plan.md §3.2 の規則、受け入れ基準 S-3)。
    ///
    /// 先頭から順に、各トークンについて「先行トリビアのうち `file` 由来で展開外のもの」の綴りと、
    /// 「トークンが `file` 由来で展開外ならその綴り」を並べる。字句解析だけの列 ([`crate::lexer::lex_file`])
    /// では、これが元のバイト列と一致する。
    ///
    /// # Panics
    /// span が `text` の範囲外のとき。
    pub fn reconstruct(&self, file: FileId, text: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len());
        for tok in &self.tokens {
            for t in self.leading(tok) {
                if t.span.file == file && t.expn.is_none() {
                    out.extend_from_slice(&text[t.span.lo as usize..t.span.hi as usize]);
                }
            }
            if tok.span.file == file && tok.expn.is_none() {
                out.extend_from_slice(&text[tok.span.lo as usize..tok.span.hi as usize]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punct_spellings_unique() {
        let mut v: Vec<&str> = Punct::ALL.iter().map(|p| p.as_str()).collect();
        let n = v.len();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), n);
    }

    #[test]
    fn directive_table() {
        assert_eq!(directive_kind(b"define"), Some(DirectiveKind::Define));
        assert_eq!(directive_kind(b"__LINE__"), Some(DirectiveKind::LineMacro));
        assert_eq!(directive_kind(b"FOO"), None);
        assert_eq!(directive_kind(b"Define"), None);
        for &(n, k) in DIRECTIVES {
            assert_eq!(k.name(), n);
        }
    }

    #[test]
    fn flags_ops() {
        let mut f = TokenFlags::AT_LINE_START | TokenFlags::SPACE_BEFORE;
        assert!(f.contains(TokenFlags::AT_LINE_START));
        assert!(!f.contains(TokenFlags::MALFORMED));
        f.insert(TokenFlags::MALFORMED);
        f.remove(TokenFlags::AT_LINE_START);
        assert_eq!(f, TokenFlags::SPACE_BEFORE | TokenFlags::MALFORMED);
        assert_eq!(format!("{f:?}"), "TokenFlags(SPACE_BEFORE | MALFORMED)");
    }

    #[test]
    fn expn_none() {
        assert!(ExpnId::NONE.is_none());
        assert!(!ExpnId::from_u32(0).is_none());
    }
}
