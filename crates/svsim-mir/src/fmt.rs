//! 書式 [`FormatSpec`] と書式文字列の解析 [`parse_format`] (IEEE 1800-2023 §21.2.1、M1-T14a)。
//!
//! sema (引数の数・種類の検査、`SM` 診断) と runtime (書式化) の両方が使う (R-4)。
//! runtime は値 → バイト列の変換だけを実装する。
//!
//! # 処理の順
//! 1. 文字列リテラルのエスケープ (§5.9.1 表 5-1) を処理する ([`unescape`])。リテラルの中身は字句解析器が
//!    生のまま持つので、ここで処理する。実行時の文字列 (変数に入れた書式) はすでにバイト列なので処理しない
//!    ([`FmtSyntax::Runtime`])。エスケープで作った `%` (`"\045d"`) も書式として扱う (エスケープ → 書式の順)。
//! 2. 書式指定 `%[flags][width][.prec]<c>` を解析する ([`parse_format`])。
//! 3. システムタスクの引数の列全体を、書式の項目と引数の対応にまとめる ([`FormatSpec::from_args`])。
//!    文字列リテラルの引数は、前の書式の変換指定に使われていなければ書式として解析する (§21.2.1)。
//!
//! # 書式指定 (§21.2.1.2 表 21-2)
//! | 文字 | 意味 | 引数 | M1 |
//! |---|---|---|---|
//! | `%h %x` | 16 進 | 1 | 実行 |
//! | `%d` | 10 進 | 1 | 実行 |
//! | `%o` | 8 進 | 1 | 実行 |
//! | `%b` | 2 進 | 1 | 実行 |
//! | `%c` | 文字 (下位 8 ビット) | 1 | 実行 |
//! | `%s` | 文字列 | 1 | 実行 |
//! | `%t` | 時刻 (`$timeformat`、§20.4.2) | 1 | 実行 |
//! | `%e %f %g` | 実数 (C の `printf` と同じ) | 1 | 実行 |
//! | `%m` | 階層名 (§21.2.1.6) | 0 | 実行 |
//! | `%v` | 強度 (§21.2.1.5) | 1 | M2 |
//! | `%u %z` | 書式なしの 2 値/4 値 (§21.2.1.7) | 1 | M3 |
//! | `%l` | ライブラリの束縛 (§21.2.1.6) | 0 | M3 |
//! | `%p` | 代入パターン (§21.2.1.8) | 1 | M3 |
//!
//! 大文字 (`%H %D …`) は小文字と同じ意味 (大文字かどうかは [`ConvSpec::upper`] に残す)。
//!
//! 幅: `%0d` (最小の表示)、`%5d` (最小 5 文字)、`%05d` (0 で埋める)、実数は `%10.3f` (C と同じ)。
//! 旗 `-` (左寄せ) はすべての変換に、`+`、空白、`#` は実数の変換だけに許す (C の `printf` に合わせる。
//! 整数の変換での扱いは規格に無く、未検証)。

use svsim_logic::fmt::{FieldWidth, FmtRadix};

// ---------------------------------------------------------------------------------------------
// 誤り
// ---------------------------------------------------------------------------------------------

/// 書式の誤りの種類。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FormatErrorKind {
    /// 文字列の最後が `%` (または `%5` のように変換文字が無い)。
    IncompleteSpec,
    /// 未知の変換文字。
    UnknownConversion(u8),
    /// 精度 (`.n`) は実数の変換 (`%e %f %g`) だけ。
    PrecisionNotAllowed(u8),
    /// この変換には使えない旗 (`+`、空白、`#` は実数だけ)。
    FlagNotAllowed {
        /// 旗の文字。
        flag: u8,
        /// 変換文字。
        conv: u8,
    },
    /// 幅か精度が大きすぎる (上限 [`MAX_FIELD_WIDTH`])。
    WidthTooLarge,
    /// 文字列の最後が `\`。
    TrailingBackslash,
    /// `\ddd` の値が 255 (`\377`) を超える。
    OctalEscapeOutOfRange,
    /// `\x` の後に 16 進の数字が無い。
    MissingHexDigits,
    /// 変換指定に対応する引数が無い。
    MissingArgument,
}

/// 書式の誤り (位置付き)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FormatError {
    /// 書式の文字列だった引数の番号 ([`parse_format`] 単独では 0)。
    pub arg: u32,
    /// その文字列の中のバイト位置 (リテラルなら引用符の内側の生の文字列の先頭からの位置)。
    pub pos: u32,
    /// 誤りの種類。
    pub kind: FormatErrorKind,
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.kind {
            FormatErrorKind::IncompleteSpec => write!(f, "incomplete format specification"),
            FormatErrorKind::UnknownConversion(c) => {
                write!(f, "unknown format specification '%{}'", c.escape_ascii())
            }
            FormatErrorKind::PrecisionNotAllowed(c) => write!(
                f,
                "precision is not allowed for '%{}' (only %e %f %g)",
                c.escape_ascii()
            ),
            FormatErrorKind::FlagNotAllowed { flag, conv } => write!(
                f,
                "flag '{}' is not allowed for '%{}'",
                flag.escape_ascii(),
                conv.escape_ascii()
            ),
            FormatErrorKind::WidthTooLarge => {
                write!(f, "field width or precision exceeds {MAX_FIELD_WIDTH}")
            }
            FormatErrorKind::TrailingBackslash => write!(f, "string ends with a backslash"),
            FormatErrorKind::OctalEscapeOutOfRange => {
                write!(f, "octal escape value exceeds \\377")
            }
            FormatErrorKind::MissingHexDigits => write!(f, "\\x escape has no hex digits"),
            FormatErrorKind::MissingArgument => {
                write!(f, "missing argument for format specification")
            }
        }
    }
}

impl std::error::Error for FormatError {}

/// 幅・精度の上限 (これより大きいものは誤り。実行時に巨大な出力を作らないため)。
pub const MAX_FIELD_WIDTH: u32 = 1 << 20;

// ---------------------------------------------------------------------------------------------
// エスケープ
// ---------------------------------------------------------------------------------------------

/// 文字列リテラルの中身 (引用符の内側、生のバイト列) のエスケープを処理する (§5.9.1 表 5-1)。
///
/// `\n \t \\ \" \v \f \a \ddd` (8 進 1〜3 桁、`\377` まで) と `\xhh` (16 進 1〜2 桁)。行末の `\`
/// (行の継続、`\` + 改行) は何も出さない。それ以外の `\c` は `c` そのもの (未検証)。
///
/// 戻り値は (バイト列, 各バイトの元の位置)。
pub fn unescape(raw: &[u8]) -> Result<(Vec<u8>, Vec<u32>), FormatError> {
    let mut out = Vec::with_capacity(raw.len());
    let mut pos = Vec::with_capacity(raw.len());
    let err = |p: usize, kind| FormatError {
        arg: 0,
        pos: p as u32,
        kind,
    };
    let mut i = 0;
    while i < raw.len() {
        let c = raw[i];
        if c != b'\\' {
            out.push(c);
            pos.push(i as u32);
            i += 1;
            continue;
        }
        let start = i;
        let Some(&e) = raw.get(i + 1) else {
            return Err(err(start, FormatErrorKind::TrailingBackslash));
        };
        i += 2;
        let v = match e {
            b'n' => b'\n',
            b't' => b'\t',
            b'\\' => b'\\',
            b'"' => b'"',
            b'v' => 0x0b,
            b'f' => 0x0c,
            b'a' => 0x07,
            b'\n' => continue,
            b'\r' => {
                if raw.get(i) == Some(&b'\n') {
                    i += 1;
                }
                continue;
            }
            b'0'..=b'7' => {
                let mut v: u32 = u32::from(e - b'0');
                let mut n = 1;
                while n < 3 {
                    match raw.get(i) {
                        Some(&d @ b'0'..=b'7') => {
                            v = v * 8 + u32::from(d - b'0');
                            i += 1;
                            n += 1;
                        }
                        _ => break,
                    }
                }
                u8::try_from(v).map_err(|_| err(start, FormatErrorKind::OctalEscapeOutOfRange))?
            }
            b'x' => {
                let mut v: u32 = 0;
                let mut n = 0;
                while n < 2 {
                    match raw.get(i).and_then(|d| (*d as char).to_digit(16)) {
                        Some(d) => {
                            v = v * 16 + d;
                            i += 1;
                            n += 1;
                        }
                        None => break,
                    }
                }
                if n == 0 {
                    return Err(err(start, FormatErrorKind::MissingHexDigits));
                }
                v as u8
            }
            other => other,
        };
        out.push(v);
        pos.push(start as u32);
    }
    Ok((out, pos))
}

// ---------------------------------------------------------------------------------------------
// 変換指定
// ---------------------------------------------------------------------------------------------

/// 変換の種類 (§21.2.1.2 表 21-2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FmtConv {
    /// `%b`。
    Bin,
    /// `%o`。
    Oct,
    /// `%d`。
    Dec,
    /// `%h`、`%x`。
    Hex,
    /// `%c`。
    Char,
    /// `%s`。
    Str,
    /// `%t`。
    Time,
    /// `%e`。
    Exp,
    /// `%f`。
    Float,
    /// `%g`。
    General,
    /// `%m` (引数を使わない)。
    Module,
    /// `%v` (M2)。
    Strength,
    /// `%u` (M3)。
    Unformatted2,
    /// `%z` (M3)。
    Unformatted4,
    /// `%l` (引数を使わない。M3)。
    Library,
    /// `%p` (M3)。
    Pattern,
}

impl FmtConv {
    /// 変換文字 (大文字も可) から。`(種類, 大文字か)`。
    pub fn from_letter(c: u8) -> Option<(FmtConv, bool)> {
        let upper = c.is_ascii_uppercase();
        let k = match c.to_ascii_lowercase() {
            b'b' => FmtConv::Bin,
            b'o' => FmtConv::Oct,
            b'd' => FmtConv::Dec,
            b'h' | b'x' => FmtConv::Hex,
            b'c' => FmtConv::Char,
            b's' => FmtConv::Str,
            b't' => FmtConv::Time,
            b'e' => FmtConv::Exp,
            b'f' => FmtConv::Float,
            b'g' => FmtConv::General,
            b'm' => FmtConv::Module,
            b'v' => FmtConv::Strength,
            b'u' => FmtConv::Unformatted2,
            b'z' => FmtConv::Unformatted4,
            b'l' => FmtConv::Library,
            b'p' => FmtConv::Pattern,
            _ => return None,
        };
        Some((k, upper))
    }

    /// 小文字の代表の変換文字 (表示用)。
    pub const fn letter(self) -> char {
        match self {
            FmtConv::Bin => 'b',
            FmtConv::Oct => 'o',
            FmtConv::Dec => 'd',
            FmtConv::Hex => 'h',
            FmtConv::Char => 'c',
            FmtConv::Str => 's',
            FmtConv::Time => 't',
            FmtConv::Exp => 'e',
            FmtConv::Float => 'f',
            FmtConv::General => 'g',
            FmtConv::Module => 'm',
            FmtConv::Strength => 'v',
            FmtConv::Unformatted2 => 'u',
            FmtConv::Unformatted4 => 'z',
            FmtConv::Library => 'l',
            FmtConv::Pattern => 'p',
        }
    }

    /// 引数を 1 つ使うか (`%m`、`%l` は使わない)。
    pub const fn takes_arg(self) -> bool {
        !matches!(self, FmtConv::Module | FmtConv::Library)
    }

    /// 実数の変換 (`%e %f %g`) か。
    pub const fn is_real(self) -> bool {
        matches!(self, FmtConv::Exp | FmtConv::Float | FmtConv::General)
    }

    /// 整数の基数の変換なら基数 (`%b %o %d %h`)。
    pub const fn radix(self) -> Option<FmtRadix> {
        match self {
            FmtConv::Bin => Some(FmtRadix::Bin),
            FmtConv::Oct => Some(FmtRadix::Oct),
            FmtConv::Dec => Some(FmtRadix::Dec),
            FmtConv::Hex => Some(FmtRadix::Hex),
            _ => None,
        }
    }

    /// M1 で実行するか (`false` のものは sema が `UN` 診断にする。plan.md §1.3、§6.4)。
    pub const fn m1_supported(self) -> bool {
        !matches!(
            self,
            FmtConv::Strength
                | FmtConv::Unformatted2
                | FmtConv::Unformatted4
                | FmtConv::Library
                | FmtConv::Pattern
        )
    }
}

/// 変換指定 1 個 (`%-08.3f` 等)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ConvSpec {
    /// 種類。
    pub conv: FmtConv,
    /// 変換文字が大文字か (`%E` 等)。
    pub upper: bool,
    /// 幅 (`None` は既定の自動幅)。`%0d` は `Some(0)`。
    pub width: Option<u32>,
    /// `0` 旗 (`%05d`)。
    pub zero_pad: bool,
    /// `-` 旗 (左寄せ)。
    pub left: bool,
    /// `+` 旗 (実数だけ)。
    pub plus: bool,
    /// 空白の旗 (実数だけ)。
    pub space: bool,
    /// `#` 旗 (実数だけ)。
    pub alt: bool,
    /// 精度 (実数だけ。`None` は既定の 6)。
    pub precision: Option<u32>,
    /// 書式の文字列の中の `%` の位置 (リテラルなら生の文字列の中の位置)。
    pub pos: u32,
}

impl ConvSpec {
    /// 整数の変換 (`%b %o %d %h`) の幅を svsim-logic の [`FieldWidth`] にする (M0 §3.9 の規則)。
    pub fn field_width(&self) -> FieldWidth {
        match self.width {
            None => FieldWidth::Auto,
            Some(width) => FieldWidth::Min {
                width,
                zero_pad: self.zero_pad,
            },
        }
    }
}

/// 1 つの書式文字列の中の部品。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FmtPiece {
    /// 文字列 ([`ParsedFormat::text`] の `[start, start + len)`。`%%` は `%` 1 文字になる)。
    Text {
        /// 先頭。
        start: u32,
        /// 長さ。
        len: u32,
    },
    /// 変換指定。
    Conv(ConvSpec),
}

/// [`parse_format`] の結果。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ParsedFormat {
    /// 文字列の部品のバイト列 (エスケープ処理後)。
    pub text: Vec<u8>,
    /// 部品の列。
    pub pieces: Vec<FmtPiece>,
}

/// 書式の文字列の種類。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FmtSyntax {
    /// 文字列リテラルの中身 (生のバイト列。エスケープを処理する)。
    Literal,
    /// 実行時の文字列の値 (エスケープを処理しない)。
    Runtime,
}

/// 1 つの書式文字列を解析する (§21.2.1)。誤りの位置は `src` の中のバイト位置。
pub fn parse_format(src: &[u8], syntax: FmtSyntax) -> Result<ParsedFormat, FormatError> {
    let (bytes, posmap) = match syntax {
        FmtSyntax::Literal => unescape(src)?,
        FmtSyntax::Runtime => (src.to_vec(), (0..src.len() as u32).collect()),
    };
    let at = |i: usize| -> u32 {
        // 終端 (i == len) は元の文字列の長さ。
        posmap.get(i).copied().unwrap_or(src.len() as u32)
    };
    let err = |i: usize, kind| FormatError {
        arg: 0,
        pos: at(i),
        kind,
    };

    let mut out = ParsedFormat::default();
    let mut text_start: Option<u32> = None;
    let push_text = |out: &mut ParsedFormat, start: &mut Option<u32>| {
        if let Some(s) = start.take() {
            let len = out.text.len() as u32 - s;
            if len > 0 {
                out.pieces.push(FmtPiece::Text { start: s, len });
            }
        }
    };

    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c != b'%' {
            if text_start.is_none() {
                text_start = Some(out.text.len() as u32);
            }
            out.text.push(c);
            i += 1;
            continue;
        }
        let pct = i;
        i += 1;
        // %%
        if bytes.get(i) == Some(&b'%') {
            if text_start.is_none() {
                text_start = Some(out.text.len() as u32);
            }
            out.text.push(b'%');
            i += 1;
            continue;
        }
        // 旗
        let (mut left, mut plus, mut space, mut alt, mut zero_pad) =
            (false, false, false, false, false);
        let mut flags: Vec<(u8, usize)> = Vec::new();
        loop {
            match bytes.get(i) {
                Some(&b'-') => left = true,
                Some(&b'+') => plus = true,
                Some(&b' ') => space = true,
                Some(&b'#') => alt = true,
                // `0` の後に数字が続くときだけ旗 (`%05d`)。`%0d` の `0` は幅 0。
                Some(&b'0') if bytes.get(i + 1).is_some_and(u8::is_ascii_digit) => zero_pad = true,
                _ => break,
            }
            flags.push((bytes[i], i));
            i += 1;
        }
        // 幅
        let width =
            parse_num(&bytes, &mut i).map_err(|()| err(pct, FormatErrorKind::WidthTooLarge))?;
        // 精度
        let mut precision = None;
        let mut prec_at = None;
        if bytes.get(i) == Some(&b'.') {
            prec_at = Some(i);
            i += 1;
            precision = Some(
                parse_num(&bytes, &mut i)
                    .map_err(|()| err(pct, FormatErrorKind::WidthTooLarge))?
                    .unwrap_or(0),
            );
        }
        let Some(&letter) = bytes.get(i) else {
            return Err(err(pct, FormatErrorKind::IncompleteSpec));
        };
        let Some((conv, upper)) = FmtConv::from_letter(letter) else {
            return Err(err(i, FormatErrorKind::UnknownConversion(letter)));
        };
        i += 1;
        if let Some(p) = prec_at
            && !conv.is_real()
        {
            return Err(err(p, FormatErrorKind::PrecisionNotAllowed(letter)));
        }
        if !conv.is_real()
            && let Some(&(f, fi)) = flags.iter().find(|(f, _)| matches!(f, b'+' | b' ' | b'#'))
        {
            return Err(err(
                fi,
                FormatErrorKind::FlagNotAllowed {
                    flag: f,
                    conv: letter,
                },
            ));
        }
        push_text(&mut out, &mut text_start);
        out.pieces.push(FmtPiece::Conv(ConvSpec {
            conv,
            upper,
            width,
            zero_pad,
            left,
            plus,
            space,
            alt,
            precision,
            pos: at(pct),
        }));
    }
    push_text(&mut out, &mut text_start);
    Ok(out)
}

/// 10 進の数字の列を読む (無ければ `None`)。[`MAX_FIELD_WIDTH`] を超えたら `Err`。
fn parse_num(b: &[u8], i: &mut usize) -> Result<Option<u32>, ()> {
    let mut v: Option<u32> = None;
    while let Some(&d) = b.get(*i) {
        if !d.is_ascii_digit() {
            break;
        }
        let n = v.unwrap_or(0) * 10 + u32::from(d - b'0');
        if n > MAX_FIELD_WIDTH {
            return Err(());
        }
        v = Some(n);
        *i += 1;
    }
    Ok(v)
}

// ---------------------------------------------------------------------------------------------
// 呼び出し全体の書式
// ---------------------------------------------------------------------------------------------

/// システムタスクの引数 1 個の種類 ([`FormatSpec::from_args`] の入力)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FmtArg<'a> {
    /// 文字列リテラル (引用符の内側の生のバイト列)。前の変換指定に使われなければ書式として解析する。
    Literal(&'a [u8]),
    /// 書式として扱う実行時の文字列 (エスケープを処理しない)。
    RuntimeFormat(&'a [u8]),
    /// 式の値。
    Value,
    /// 空の引数 (`$display(a,,b)`)。
    Empty,
}

/// 書式化の項目。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FmtItem {
    /// 文字列 ([`FormatSpec::text`] の `[start, start + len)`)。
    Text {
        /// 先頭。
        start: u32,
        /// 長さ。
        len: u32,
    },
    /// 変換指定。`arg` は使う引数の番号 (`%m`、`%l` は `None`)。
    Conv {
        /// 変換指定。
        spec: ConvSpec,
        /// 引数の番号。
        arg: Option<u32>,
    },
    /// 書式の無い引数: 既定の基数 ([`FormatSpec::default_radix`]) で自動幅 (§21.2.1、[要VCS確認 V-23])。
    /// 文字列リテラルの引数で書式として使わなかったものは無い (リテラルは常に書式になる)。
    Arg {
        /// 引数の番号。
        arg: u32,
    },
    /// 空の引数: 空白 1 文字 (§21.2.1、未検証)。
    Empty {
        /// 引数の番号。
        arg: u32,
    },
}

/// システムタスクの呼び出し 1 回分の書式 (`MirDesign.formats` の要素)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FormatSpec {
    /// 書式の無い引数の既定の基数 (`$display` は 10 進、`$displayb` は 2 進 …)。
    pub default_radix: FmtRadix,
    /// 文字列の項目のバイト列。
    pub text: Vec<u8>,
    /// 項目の列 (表示の順)。
    pub items: Vec<FmtItem>,
    /// 引数の数。
    pub n_args: u32,
}

impl FormatSpec {
    /// 引数の列から作る (§21.2.1)。
    ///
    /// 引数を先頭から見て、前の書式の変換指定で使う引数が残っていればそれに充て、残っていなければ
    /// 文字列リテラル ([`FmtArg::Literal`]、[`FmtArg::RuntimeFormat`]) は書式として解析し、それ以外は
    /// [`FmtItem::Arg`] (空なら [`FmtItem::Empty`]) にする。最後に、変換指定で使う引数が足りなければ
    /// `MissingArgument` (位置はその変換指定、`arg` はその書式の引数の番号)。
    pub fn from_args(args: &[FmtArg<'_>], default_radix: FmtRadix) -> Result<Self, FormatError> {
        let mut spec = FormatSpec {
            default_radix,
            text: Vec::new(),
            items: Vec::new(),
            n_args: args.len() as u32,
        };
        // 引数を待っている変換指定 (items の番号、書式の引数の番号)。
        let mut pending: std::collections::VecDeque<(usize, u32)> = Default::default();
        for (ai, a) in args.iter().enumerate() {
            let ai = ai as u32;
            if let Some((item, _)) = pending.pop_front() {
                if let FmtItem::Conv { arg, .. } = &mut spec.items[item] {
                    *arg = Some(ai);
                }
                continue;
            }
            let parsed = match a {
                FmtArg::Literal(s) => parse_format(s, FmtSyntax::Literal),
                FmtArg::RuntimeFormat(s) => parse_format(s, FmtSyntax::Runtime),
                FmtArg::Value => {
                    spec.items.push(FmtItem::Arg { arg: ai });
                    continue;
                }
                FmtArg::Empty => {
                    spec.items.push(FmtItem::Empty { arg: ai });
                    continue;
                }
            }
            .map_err(|e| FormatError { arg: ai, ..e })?;
            let base = spec.text.len() as u32;
            spec.text.extend_from_slice(&parsed.text);
            for p in parsed.pieces {
                match p {
                    FmtPiece::Text { start, len } => spec.items.push(FmtItem::Text {
                        start: base + start,
                        len,
                    }),
                    FmtPiece::Conv(c) => {
                        if c.conv.takes_arg() {
                            pending.push_back((spec.items.len(), ai));
                        }
                        spec.items.push(FmtItem::Conv { spec: c, arg: None });
                    }
                }
            }
        }
        if let Some((item, fa)) = pending.pop_front() {
            let FmtItem::Conv { spec: c, .. } = spec.items[item] else {
                unreachable!()
            };
            return Err(FormatError {
                arg: fa,
                pos: c.pos,
                kind: FormatErrorKind::MissingArgument,
            });
        }
        Ok(spec)
    }

    /// 文字列の項目のバイト列。
    pub fn text_of(&self, start: u32, len: u32) -> &[u8] {
        &self.text[start as usize..(start + len) as usize]
    }

    /// 引数 `arg` を使う変換指定 (書式の無い引数なら `None`)。sema の引数の種類の検査に使う。
    pub fn conv_for_arg(&self, arg: u32) -> Option<&ConvSpec> {
        self.items.iter().find_map(|it| match it {
            FmtItem::Conv { spec, arg: Some(a) } if *a == arg => Some(spec),
            _ => None,
        })
    }

    /// M1 で実行しない変換指定 (`%v %u %z %l %p`) の最初のもの。
    pub fn first_unsupported(&self) -> Option<&ConvSpec> {
        self.items.iter().find_map(|it| match it {
            FmtItem::Conv { spec, .. } if !spec.conv.m1_supported() => Some(spec),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_percent_and_text() {
        let p = parse_format(b"a%%b", FmtSyntax::Literal).unwrap();
        assert_eq!(p.text, b"a%b");
        assert_eq!(p.pieces, vec![FmtPiece::Text { start: 0, len: 3 }]);
    }

    #[test]
    fn zero_is_width_unless_followed_by_digit() {
        let p = parse_format(b"%0d%05d", FmtSyntax::Literal).unwrap();
        let FmtPiece::Conv(a) = p.pieces[0] else {
            panic!()
        };
        let FmtPiece::Conv(b) = p.pieces[1] else {
            panic!()
        };
        assert_eq!((a.width, a.zero_pad), (Some(0), false));
        assert_eq!((b.width, b.zero_pad), (Some(5), true));
        assert_eq!(b.pos, 3);
    }
}
