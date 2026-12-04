//! 書式の解析 (IEEE 1800-2023 §21.2.1、§5.9.1)。

use svsim_logic::fmt::{FieldWidth, FmtRadix};
use svsim_mir::fmt::*;

fn convs(p: &ParsedFormat) -> Vec<ConvSpec> {
    p.pieces
        .iter()
        .filter_map(|x| match x {
            FmtPiece::Conv(c) => Some(*c),
            _ => None,
        })
        .collect()
}

fn lit(s: &[u8]) -> ParsedFormat {
    parse_format(s, FmtSyntax::Literal).unwrap()
}

fn err(s: &[u8]) -> FormatError {
    parse_format(s, FmtSyntax::Literal).unwrap_err()
}

/// §21.2.1.2 表 21-2: 変換文字 (大文字も同じ)。
#[test]
fn all_conversion_letters() {
    let p = lit(b"%b%o%d%h%x%c%s%t%e%f%g%m%v%u%z%l%p");
    let k: Vec<FmtConv> = convs(&p).iter().map(|c| c.conv).collect();
    use FmtConv::*;
    assert_eq!(
        k,
        vec![
            Bin,
            Oct,
            Dec,
            Hex,
            Hex,
            Char,
            Str,
            Time,
            Exp,
            Float,
            General,
            Module,
            Strength,
            Unformatted2,
            Unformatted4,
            Library,
            Pattern
        ]
    );
    let up = lit(b"%B%O%D%H%X%C%S%T%E%F%G%M");
    assert!(convs(&up).iter().all(|c| c.upper));
    assert_eq!(convs(&up)[4].conv, Hex);
}

#[test]
fn m1_support_and_arg_use() {
    assert!(FmtConv::Dec.m1_supported() && FmtConv::Module.m1_supported());
    for k in [
        FmtConv::Strength,
        FmtConv::Unformatted2,
        FmtConv::Unformatted4,
        FmtConv::Library,
        FmtConv::Pattern,
    ] {
        assert!(!k.m1_supported());
    }
    assert!(!FmtConv::Module.takes_arg());
    assert!(!FmtConv::Library.takes_arg());
    assert!(FmtConv::Str.takes_arg());
    assert_eq!(FmtConv::Hex.radix(), Some(FmtRadix::Hex));
}

/// 幅指定: `%0d` は最小表示、`%5d`、`%05d`、`%10.3f`、`%-8s`。
#[test]
fn widths_and_precision() {
    let c = convs(&lit(b"%d %0d %5d %05d %10.3f %-8s %.2e %0h %00d"));
    assert_eq!(c[0].field_width(), FieldWidth::Auto);
    assert_eq!(
        c[1].field_width(),
        FieldWidth::Min {
            width: 0,
            zero_pad: false
        }
    );
    assert_eq!(
        c[2].field_width(),
        FieldWidth::Min {
            width: 5,
            zero_pad: false
        }
    );
    assert_eq!(
        c[3].field_width(),
        FieldWidth::Min {
            width: 5,
            zero_pad: true
        }
    );
    assert_eq!((c[4].width, c[4].precision), (Some(10), Some(3)));
    assert!(c[5].left && c[5].width == Some(8));
    assert_eq!((c[6].width, c[6].precision), (None, Some(2)));
    assert_eq!(c[7].width, Some(0));
    assert_eq!((c[8].width, c[8].zero_pad), (Some(0), true));
    let f = convs(&lit(b"%+e % f %#g"));
    assert!(f[0].plus && f[1].space && f[2].alt);
}

#[test]
fn percent_percent_and_positions() {
    let p = lit(b"x=%d%%y=%h");
    assert_eq!(p.text, b"x=%y=");
    assert_eq!(
        p.pieces,
        vec![
            FmtPiece::Text { start: 0, len: 2 },
            FmtPiece::Conv(convs(&p)[0]),
            FmtPiece::Text { start: 2, len: 3 },
            FmtPiece::Conv(convs(&p)[1]),
        ]
    );
    assert_eq!(convs(&p)[0].pos, 2);
    assert_eq!(convs(&p)[1].pos, 8);
}

/// §5.9.1 表 5-1 のエスケープ。
#[test]
fn escapes() {
    let (b, pos) = unescape(br#"a\n\t\\\"\v\f\a\101\7\x41\x9z"#).unwrap();
    assert_eq!(b, b"a\n\t\\\"\x0b\x0c\x07A\x07A\x09z");
    assert_eq!(pos[0], 0);
    assert_eq!(pos[1], 1); // \n の位置
    // 行の継続。
    assert_eq!(unescape(b"a\\\nb").unwrap().0, b"ab");
    assert_eq!(unescape(b"a\\\r\nb").unwrap().0, b"ab");
    // 未知のエスケープは文字そのもの。
    assert_eq!(unescape(b"\\q").unwrap().0, b"q");
}

#[test]
fn escape_errors_have_positions() {
    let e = unescape(b"ab\\").unwrap_err();
    assert_eq!((e.pos, e.kind), (2, FormatErrorKind::TrailingBackslash));
    let e = unescape(b"x\\400").unwrap_err();
    assert_eq!((e.pos, e.kind), (1, FormatErrorKind::OctalEscapeOutOfRange));
    let e = unescape(b"\\xg").unwrap_err();
    assert_eq!((e.pos, e.kind), (0, FormatErrorKind::MissingHexDigits));
}

/// エスケープで作った `%` も書式になる (エスケープ → 書式の順)。実行時の文字列はエスケープを処理しない。
#[test]
fn escape_then_format() {
    let c = convs(&lit(b"\\045d"));
    assert_eq!(c[0].conv, FmtConv::Dec);
    assert_eq!(c[0].pos, 0);
    let p = parse_format(b"a\\n%d", FmtSyntax::Runtime).unwrap();
    assert_eq!(p.text, b"a\\n");
    // エスケープの後ろの位置は元の文字列で数える。
    let c = convs(&lit(b"\\n\\t%d"));
    assert_eq!(c[0].pos, 4);
}

#[test]
fn format_errors_have_positions() {
    let e = err(b"abc%");
    assert_eq!((e.pos, e.kind), (3, FormatErrorKind::IncompleteSpec));
    let e = err(b"ab%5");
    assert_eq!((e.pos, e.kind), (2, FormatErrorKind::IncompleteSpec));
    let e = err(b"a%q");
    assert_eq!(
        (e.pos, e.kind),
        (2, FormatErrorKind::UnknownConversion(b'q'))
    );
    let e = err(b"%5.2d");
    assert_eq!(
        (e.pos, e.kind),
        (2, FormatErrorKind::PrecisionNotAllowed(b'd'))
    );
    let e = err(b"%+d");
    assert_eq!(
        (e.pos, e.kind),
        (
            1,
            FormatErrorKind::FlagNotAllowed {
                flag: b'+',
                conv: b'd'
            }
        )
    );
    let e = err(b"%99999999d");
    assert_eq!(e.kind, FormatErrorKind::WidthTooLarge);
    // エスケープの後ろの誤りの位置。
    let e = err(b"\\t\\t%y");
    assert_eq!(e.pos, 5);
    assert!(!e.to_string().is_empty());
}

/// §21.2.1: 引数の列全体。書式に使われなかった引数は既定の基数、空の引数は空白。
#[test]
fn from_args_assigns_arguments() {
    let args = [
        FmtArg::Literal(b"a=%d b=%s "),
        FmtArg::Value,
        FmtArg::Literal(b"lit"), // %s の引数 (書式ではない)
        FmtArg::Value,           // 書式なし
        FmtArg::Empty,
        FmtArg::Literal(b" %m %h"),
        FmtArg::Value,
    ];
    let f = FormatSpec::from_args(&args, FmtRadix::Bin).unwrap();
    assert_eq!(f.n_args, 7);
    assert_eq!(f.default_radix, FmtRadix::Bin);
    let shape: Vec<String> = f
        .items
        .iter()
        .map(|it| match it {
            FmtItem::Text { start, len } => {
                format!("T({})", String::from_utf8_lossy(f.text_of(*start, *len)))
            }
            FmtItem::Conv { spec, arg } => format!("%{}{:?}", spec.conv.letter(), arg),
            FmtItem::Arg { arg } => format!("A{arg}"),
            FmtItem::Empty { arg } => format!("E{arg}"),
        })
        .collect();
    assert_eq!(
        shape,
        vec![
            "T(a=)",
            "%dSome(1)",
            "T( b=)",
            "%sSome(2)",
            "T( )",
            "A3",
            "E4",
            "T( )",
            "%mNone",
            "T( )",
            "%hSome(6)"
        ]
    );
    assert_eq!(f.conv_for_arg(2).unwrap().conv, FmtConv::Str);
    assert!(f.conv_for_arg(3).is_none());
    assert!(f.first_unsupported().is_none());
}

#[test]
fn from_args_missing_argument() {
    let args = [FmtArg::Value, FmtArg::Literal(b"%d %d"), FmtArg::Value];
    let e = FormatSpec::from_args(&args, FmtRadix::Dec).unwrap_err();
    assert_eq!(e.kind, FormatErrorKind::MissingArgument);
    assert_eq!((e.arg, e.pos), (1, 3));
    // 書式の誤りは引数の番号付きで返る。
    let e =
        FormatSpec::from_args(&[FmtArg::Value, FmtArg::Literal(b"%q")], FmtRadix::Dec).unwrap_err();
    assert_eq!((e.arg, e.pos), (1, 1));
}

#[test]
fn from_args_runtime_format_and_unsupported() {
    let f = FormatSpec::from_args(
        &[FmtArg::RuntimeFormat(b"%v"), FmtArg::Value],
        FmtRadix::Dec,
    )
    .unwrap();
    assert_eq!(f.first_unsupported().unwrap().conv, FmtConv::Strength);
    // 引数なしの $display は項目なし。
    let f = FormatSpec::from_args(&[], FmtRadix::Dec).unwrap();
    assert!(f.items.is_empty());
}
