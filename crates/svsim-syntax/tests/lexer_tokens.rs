//! 字句解析の単体テスト (IEEE 1800-2023 §5、§22 の字句、plan.md §3.1、M1-T2)。
//!
//! 期待値は規格の条文 (と条の例) から書いた。条番号を各テストに付ける。

use svsim_common::diag::DiagSink;
use svsim_common::source::{FileOrigin, SourceMap};
use svsim_syntax::codes;
use svsim_syntax::keywords::{Keyword, KeywordVersion};
use svsim_syntax::lexer::{Lexer, lex_file};
use svsim_syntax::token::{Punct, TokenFlags, TokenKind, TokenStream};
use svsim_syntax::trivia::TriviaKind;

use TokenKind::*;

struct Lexed {
    ts: TokenStream,
    text: Vec<u8>,
    diags: DiagSink,
}

impl Lexed {
    /// Eof を除く (種類、綴り) の列。
    fn toks(&self) -> Vec<(TokenKind, String)> {
        self.ts
            .tokens()
            .iter()
            .filter(|t| t.kind != Eof)
            .map(|t| {
                (
                    t.kind,
                    String::from_utf8_lossy(&self.text[t.span.lo as usize..t.span.hi as usize])
                        .into_owned(),
                )
            })
            .collect()
    }

    fn kinds(&self) -> Vec<TokenKind> {
        self.toks().into_iter().map(|t| t.0).collect()
    }

    fn codes(&self) -> Vec<&'static str> {
        self.diags
            .diagnostics()
            .iter()
            .map(|d| d.code.map(|c| c.0).unwrap_or(""))
            .collect()
    }
}

fn lex_ver(src: &str, ver: Option<KeywordVersion>) -> Lexed {
    lex_bytes(src.as_bytes(), ver)
}

fn lex_bytes(src: &[u8], ver: Option<KeywordVersion>) -> Lexed {
    let mut sm = SourceMap::new();
    let f = sm.add_file(
        FileOrigin::Virtual {
            name: "t.sv".into(),
        },
        src.to_vec(),
    );
    let mut diags = DiagSink::new();
    let ts = lex_file(src, f, ver, &mut diags);
    // どの入力でもロスレス (plan.md §3.2)。
    assert_eq!(ts.reconstruct(f, src), src, "roundtrip failed");
    assert_eq!(ts.tokens().last().map(|t| t.kind), Some(Eof));
    Lexed {
        ts,
        text: src.to_vec(),
        diags,
    }
}

fn lex(src: &str) -> Lexed {
    lex_ver(src, None)
}

fn p(x: Punct) -> TokenKind {
    Punct(x)
}

fn pairs(v: &[(TokenKind, &str)]) -> Vec<(TokenKind, String)> {
    v.iter().map(|(k, s)| (*k, s.to_string())).collect()
}

// ---- §5.3 空白、R-15 改行と BOM ----

#[test]
fn s5_3_whitespace_kinds() {
    let l = lex("a \t\x0c b\nc\r\nd\re");
    assert_eq!(
        l.toks(),
        pairs(&[
            (Ident, "a"),
            (Ident, "b"),
            (Ident, "c"),
            (Ident, "d"),
            (Ident, "e")
        ])
    );
    let kinds: Vec<_> = l.ts.trivia().iter().map(|t| t.kind).collect();
    // 単独の `\r` は空白 (R-15)、`\r\n` は改行 1 つ。
    assert_eq!(
        kinds,
        vec![
            TriviaKind::Whitespace,
            TriviaKind::Newline,
            TriviaKind::Newline,
            TriviaKind::Whitespace
        ]
    );
    let nl2 = l.ts.trivia()[2];
    assert_eq!(nl2.span.hi - nl2.span.lo, 2);
    assert!(l.diags.is_empty());
}

#[test]
fn r15_bom_is_whitespace_trivia() {
    let l = lex_bytes(b"\xEF\xBB\xBFmodule", None);
    assert_eq!(l.toks(), pairs(&[(Ident, "module")]));
    let t = l.ts.trivia()[0];
    assert_eq!(t.kind, TriviaKind::Whitespace);
    assert_eq!((t.span.lo, t.span.hi), (0, 3));
    // BOM は先頭だけ。途中の EF BB BF は不正な文字 (§5.6)。
    let l = lex_bytes(b"a \xEF\xBB\xBF", None);
    assert_eq!(l.kinds(), vec![Ident, Unknown]);
    assert_eq!(l.codes(), vec!["LX0003"]);
}

#[test]
fn r15_crlf_line_flags() {
    let l = lex("a b\r\n  c\r\n");
    let toks = l.ts.tokens();
    assert!(toks[0].flags.contains(TokenFlags::AT_LINE_START));
    assert!(!toks[0].flags.contains(TokenFlags::SPACE_BEFORE));
    assert!(!toks[1].flags.contains(TokenFlags::AT_LINE_START));
    assert!(toks[1].flags.contains(TokenFlags::SPACE_BEFORE));
    assert!(toks[2].flags.contains(TokenFlags::AT_LINE_START));
    // Eof は末尾の改行を先行トリビアに持つ。
    let eof = toks[3];
    assert_eq!(eof.kind, Eof);
    assert_eq!(l.ts.leading(&eof)[0].kind, TriviaKind::Newline);
    assert!(eof.flags.contains(TokenFlags::AT_LINE_START));
}

#[test]
fn empty_input() {
    let l = lex("");
    assert_eq!(l.ts.len(), 1);
    assert!(l.diags.is_empty());
}

// ---- §5.4 注釈 ----

#[test]
fn s5_4_comments() {
    let l = lex("a // x /* y\nb /* // \n */ c /* /* */ d");
    assert_eq!(
        l.toks(),
        pairs(&[(Ident, "a"), (Ident, "b"), (Ident, "c"), (Ident, "d")])
    );
    let kinds: Vec<_> =
        l.ts.trivia()
            .iter()
            .map(|t| t.kind)
            .filter(|k| *k != TriviaKind::Whitespace)
            .collect();
    assert_eq!(
        kinds,
        vec![
            TriviaKind::LineComment,
            TriviaKind::Newline,
            TriviaKind::BlockComment,
            TriviaKind::BlockComment
        ]
    );
    assert!(l.diags.is_empty());
}

#[test]
fn s5_4_line_comment_excludes_crlf() {
    let l = lex("// c\r\nx");
    let t = l.ts.trivia();
    assert_eq!(t[0].kind, TriviaKind::LineComment);
    assert_eq!((t[0].span.lo, t[0].span.hi), (0, 4));
    assert_eq!(t[1].kind, TriviaKind::Newline);
}

#[test]
fn s5_4_unterminated_block_comment() {
    let l = lex("a /* never closed\n b");
    assert_eq!(l.toks(), pairs(&[(Ident, "a")]));
    assert_eq!(l.codes(), vec!["LX0001"]);
    let d = &l.diags.diagnostics()[0];
    let sp = d.primary_span().unwrap();
    assert_eq!((sp.lo, sp.hi), (2, 4));
}

// ---- §5.5 演算子 ----

#[test]
fn s5_5_every_punct_lexes_alone() {
    for &pc in Punct::ALL {
        let l = lex(pc.as_str());
        assert_eq!(l.toks(), pairs(&[(p(pc), pc.as_str())]), "{pc:?}");
        assert!(l.diags.is_empty(), "{pc:?}");
    }
}

#[test]
fn s5_5_longest_match() {
    use Punct::*;
    let l = lex("a<<<=b>>>=c<=d->>e<->f|->g|=>h!==i==?j!=?k&&&l");
    let ps: Vec<_> = l.kinds().into_iter().filter_map(|k| k.punct()).collect();
    assert_eq!(
        ps,
        vec![
            AShlEq,
            AShrEq,
            LtEq,
            MinusGtGt,
            LtMinusGt,
            PipeMinusGt,
            PipeEqGt,
            BangEqEq,
            EqEqQuestion,
            BangEqQuestion,
            AmpAmpAmp
        ]
    );
    // `a<-b` は `<` と `-` (`<-` という記号は無い)。
    let l = lex("a<-b");
    assert_eq!(l.kinds(), vec![Ident, p(Lt), p(Minus), Ident]);
    // `#-1` は `#` `-` `1` (`#-#` は 3 文字そろったときだけ)。
    let l = lex("#-1 ##1 #-# #=#");
    assert_eq!(
        l.kinds(),
        vec![
            p(Hash),
            p(Minus),
            UnsizedDecimal,
            p(HashHash),
            UnsizedDecimal,
            p(HashMinusHash),
            p(HashEqHash)
        ]
    );
    // §11.5.1 の部分選択。
    let l = lex("a[i+:4] b[j-:2]");
    assert!(l.kinds().contains(&p(PlusColon)));
    assert!(l.kinds().contains(&p(MinusColon)));
}

#[test]
fn s5_4_colon_before_comment() {
    // `:/` の直後が注釈の開始なら `:` と注釈。
    let l = lex("[7:/*msb*/0] [3://x\n0] a :/ b");
    assert_eq!(
        l.kinds(),
        vec![
            p(Punct::LBracket),
            UnsizedDecimal,
            p(Punct::Colon),
            UnsizedDecimal,
            p(Punct::RBracket),
            p(Punct::LBracket),
            UnsizedDecimal,
            p(Punct::Colon),
            UnsizedDecimal,
            p(Punct::RBracket),
            Ident,
            p(Punct::ColonSlash),
            Ident
        ]
    );
}

#[test]
fn s5_12_attribute_and_event_star_are_split() {
    // R-6: 属性の `(*` `*)` は 1 トークンにしない。`@(*)`・`@*` と衝突させないため。
    use Punct::*;
    let l = lex("(* full_case, parallel_case *)");
    assert_eq!(
        l.kinds(),
        vec![
            p(LParen),
            p(Star),
            Ident,
            p(Comma),
            Ident,
            p(Star),
            p(RParen)
        ]
    );
    let l = lex("@(*) @( * ) @*");
    assert_eq!(
        l.kinds(),
        vec![
            p(At),
            p(LParen),
            p(Star),
            p(RParen),
            p(At),
            p(LParen),
            p(Star),
            p(RParen),
            p(At),
            p(Star)
        ]
    );
    // `(*)` の `*` の前後に空白が無いことは SPACE_BEFORE で分かる。
    let l = lex("( *)");
    assert!(l.ts.tokens()[1].flags.contains(TokenFlags::SPACE_BEFORE));
}

// ---- §5.6 識別子 ----

#[test]
fn s5_6_identifiers() {
    let l = lex("shiftreg_a busa_index error_condition merge_ab _bus3 n$657");
    assert_eq!(l.kinds(), vec![Ident; 6]);
    assert_eq!(l.toks()[5].1, "n$657");
    // 数字や `$` で始まる単語は識別子ではない。
    let l = lex("$a 3a");
    assert_eq!(l.kinds(), vec![SystemIdent, UnsizedDecimal, Ident]);
}

#[test]
fn s5_6_1_escaped_identifiers() {
    // 条の例: \busa+index \-clock \***error-condition*** \net1/\net2 \{a,b} \a*(b+c)
    let l = lex("\\busa+index \\-clock \\***error-condition*** \\net1/\\net2 \\{a,b} \\a*(b+c)\n");
    assert_eq!(
        l.toks(),
        pairs(&[
            (EscapedIdent, "\\busa+index"),
            (EscapedIdent, "\\-clock"),
            (EscapedIdent, "\\***error-condition***"),
            (EscapedIdent, "\\net1/\\net2"),
            (EscapedIdent, "\\{a,b}"),
            (EscapedIdent, "\\a*(b+c)"),
        ])
    );
    assert!(l.diags.is_empty());
    // 終わりの空白は識別子に含まない。ファイル末尾でも終わる。
    let l = lex("\\cpu3");
    assert_eq!(l.toks(), pairs(&[(EscapedIdent, "\\cpu3")]));
    // `\` だけ (直後が空白) は LX0006。
    let l = lex("a \\ b");
    assert_eq!(l.kinds(), vec![Ident, Unknown, Ident]);
    assert_eq!(l.codes(), vec!["LX0006"]);
    assert!(l.ts.tokens()[1].flags.contains(TokenFlags::MALFORMED));
}

#[test]
fn s5_6_3_system_names() {
    let l = lex("$display $finish$ $root $unit $ [$]");
    assert_eq!(
        l.toks(),
        pairs(&[
            (SystemIdent, "$display"),
            (SystemIdent, "$finish$"),
            (SystemIdent, "$root"),
            (SystemIdent, "$unit"),
            (p(Punct::Dollar), "$"),
            (p(Punct::LBracket), "["),
            (p(Punct::Dollar), "$"),
            (p(Punct::RBracket), "]"),
        ])
    );
}

// ---- §5.7.1 整数 ----

#[test]
fn s5_7_1_unsized_and_sized() {
    // 条の例 5-1 〜 5-3 (の形)。サイズと `'` の間は空白 (改行を含む) を挟んでよいので、
    // `659 'h 837FF` は 1 つのサイズ付きの数値になる。別の数値として並べるため `;` で区切る。
    let l = lex("659; 'h 837FF 'o7460 4af");
    assert_eq!(
        l.toks(),
        pairs(&[
            (UnsizedDecimal, "659"),
            (p(Punct::Semi), ";"),
            (IntBase, "'h"),
            (IntDigits, "837FF"),
            (IntBase, "'o"),
            (IntDigits, "7460"),
            (UnsizedDecimal, "4"),
            (Ident, "af"),
        ])
    );
    let l = lex("4'b1001 5 'D 3 3'b01x 12'hx 16'hz");
    assert_eq!(
        l.toks(),
        pairs(&[
            (IntSize, "4"),
            (IntBase, "'b"),
            (IntDigits, "1001"),
            (IntSize, "5"),
            (IntBase, "'D"),
            (IntDigits, "3"),
            (IntSize, "3"),
            (IntBase, "'b"),
            (IntDigits, "01x"),
            (IntSize, "12"),
            (IntBase, "'h"),
            (IntDigits, "x"),
            (IntSize, "16"),
            (IntBase, "'h"),
            (IntDigits, "z"),
        ])
    );
    assert!(l.diags.is_empty());
}

#[test]
fn s5_7_1_signed_and_negative() {
    let l = lex("8 'd -6 4 'shf -4 'sd15 16'sd?");
    assert_eq!(
        l.toks(),
        pairs(&[
            (IntSize, "8"),
            (IntBase, "'d"),
            (p(Punct::Minus), "-"),
            (UnsizedDecimal, "6"),
            (IntSize, "4"),
            (IntBase, "'sh"),
            (IntDigits, "f"),
            (p(Punct::Minus), "-"),
            (IntSize, "4"),
            (IntBase, "'sd"),
            (IntDigits, "15"),
            (IntSize, "16"),
            (IntBase, "'sd"),
            (IntDigits, "?"),
        ])
    );
}

#[test]
fn s5_7_1_underscores_and_spaces() {
    let l = lex("27_195_000 16'b0011_0101_0001_1111 32 'h 12ab_f001 4'b\n1010");
    assert_eq!(
        l.kinds(),
        vec![
            UnsizedDecimal,
            IntSize,
            IntBase,
            IntDigits,
            IntSize,
            IntBase,
            IntDigits,
            IntSize,
            IntBase,
            IntDigits
        ]
    );
    assert!(l.diags.is_empty());
    // 基数の後の数字列は識別子にならない (`'h dead` の `dead`)。
    let l = lex("'h dead_beef 'hFF");
    assert_eq!(l.kinds(), vec![IntBase, IntDigits, IntBase, IntDigits]);
}

#[test]
fn s5_7_1_unbased_unsized() {
    let l = lex("'0 '1 'x 'X 'z 'Z");
    assert_eq!(l.kinds(), vec![UnbasedUnsized; 6]);
    // 後ろに識別子の文字が続くなら `'` だけ。
    let l = lex("'10");
    assert_eq!(l.kinds(), vec![p(Punct::Apostrophe), UnsizedDecimal]);
    // 代入パターンとキャスト (§10.9, §6.24)。
    let l = lex("'{a} int'(b)");
    assert_eq!(
        l.kinds(),
        vec![
            p(Punct::ApostropheLBrace),
            Ident,
            p(Punct::RBrace),
            Ident,
            p(Punct::Apostrophe),
            p(Punct::LParen),
            Ident,
            p(Punct::RParen)
        ]
    );
}

#[test]
fn s5_7_1_invalid_digits() {
    let l = lex("4'b102");
    assert_eq!(l.kinds(), vec![IntSize, IntBase, IntDigits]);
    assert_eq!(l.codes(), vec![codes::LX0004.0]);
    assert!(l.ts.tokens()[2].flags.contains(TokenFlags::MALFORMED));
    let l = lex("'o8 'hg 'd1x 'dx1");
    assert_eq!(l.codes(), vec!["LX0004"; 4]);
    // x/z/? 1 文字の後に `_` だけなら 10 進でもよい。
    let l = lex("'dx_ 'dZ 'd?__ 'd1_0");
    assert!(l.diags.is_empty());
    let l = lex("'h_ff");
    assert_eq!(l.codes(), vec![codes::LX0005.0]);
    // 基数の後に数字が無ければ数字列にしない (パーサが診断する)。
    let l = lex("'h ;");
    assert_eq!(l.kinds(), vec![IntBase, p(Punct::Semi)]);
    assert!(l.diags.is_empty());
}

// ---- §5.7.2 実数 ----

#[test]
fn s5_7_2_reals() {
    let l = lex("1.2 0.1 2394.26331 1.2E12 1.30e-2 0.1e-0 23E10 29E-2 236.123_763_e-12 1e+3");
    assert_eq!(l.kinds(), vec![RealLit; 10]);
    // 条の不正な例: .12 9. 4.E3 .2e-7 (実数にならない)。
    let l = lex(".12");
    assert_eq!(l.kinds(), vec![p(Punct::Dot), UnsizedDecimal]);
    let l = lex("9.");
    assert_eq!(l.kinds(), vec![UnsizedDecimal, p(Punct::Dot)]);
    let l = lex("4.E3");
    assert_eq!(l.kinds(), vec![UnsizedDecimal, p(Punct::Dot), Ident]);
    let l = lex(".2e-7");
    assert_eq!(l.kinds(), vec![p(Punct::Dot), RealLit]);
    // 指数の数字が無ければ指数にしない。
    let l = lex("2e");
    assert_eq!(l.kinds(), vec![UnsizedDecimal, Ident]);
}

// ---- §5.8 時間リテラル ----

#[test]
fn s5_8_time_literals() {
    let l = lex("2.1ns 40ps 1s 100fs 3ms 7us 1step 1_0ns");
    assert_eq!(l.kinds(), vec![TimeLit; 8]);
    // 単位との間に空白があれば時間リテラルではない。単位の後に識別子の文字が続いても違う。
    let l = lex("10 ns 10nsx 2step 1e3ns");
    assert_eq!(
        l.kinds(),
        vec![
            UnsizedDecimal,
            Ident,
            UnsizedDecimal,
            Ident,
            UnsizedDecimal,
            Ident,
            RealLit,
            Ident
        ]
    );
}

// ---- §5.9 文字列 ----

#[test]
fn s5_9_strings() {
    let l = lex(r#""hello" "a\"b" "a\\" "" "tab\there""#);
    assert_eq!(l.kinds(), vec![StringLit; 5]);
    assert_eq!(l.toks()[1].1, r#""a\"b""#);
    assert_eq!(l.toks()[2].1, r#""a\\""#);
    assert!(l.diags.is_empty());
    // 非 ASCII のバイトはそのまま通す。
    let l = lex("\"日本語\"");
    assert_eq!(l.kinds(), vec![StringLit]);
    assert!(l.diags.is_empty());
}

#[test]
fn s5_9_escaped_newline_continues_string() {
    let l = lex("\"abc\\\ndef\" x \"p\\\r\nq\"");
    assert_eq!(l.kinds(), vec![StringLit, Ident, StringLit]);
    assert!(l.diags.is_empty());
}

#[test]
fn s5_9_unterminated_string() {
    let l = lex("\"abc\nx");
    assert_eq!(l.toks(), pairs(&[(StringLit, "\"abc"), (Ident, "x")]));
    assert_eq!(l.codes(), vec!["LX0002"]);
    assert!(l.ts.tokens()[0].flags.contains(TokenFlags::MALFORMED));
    let l = lex("\"abc\r\nx");
    assert_eq!(l.toks(), pairs(&[(StringLit, "\"abc"), (Ident, "x")]));
    let l = lex("\"abc\\");
    assert_eq!(l.kinds(), vec![StringLit]);
    assert_eq!(l.codes(), vec!["LX0002"]);
}

#[test]
fn s5_9_triple_quoted() {
    // 1800-2023 §5.9: 三重引用符の文字列は改行と `"` を含んでよい。
    let l = lex("\"\"\"line1\n\"q\" line2\"\"\" x");
    assert_eq!(l.kinds(), vec![StringLit, Ident]);
    assert!(l.diags.is_empty());
    let l = lex("\"\"\"never");
    assert_eq!(l.codes(), vec!["LX0002"]);
}

// ---- §22 指令とマクロ ----

#[test]
fn s22_directives_and_macros() {
    let l = lex("`define FOO 1\n`FOO `ifdef `__LINE__ `__FILE__ `timescale `my_macro2");
    assert_eq!(
        l.toks(),
        pairs(&[
            (Directive, "`define"),
            (Ident, "FOO"),
            (UnsizedDecimal, "1"),
            (MacroUsage, "`FOO"),
            (Directive, "`ifdef"),
            (Directive, "`__LINE__"),
            (Directive, "`__FILE__"),
            (Directive, "`timescale"),
            (MacroUsage, "`my_macro2"),
        ])
    );
}

#[test]
fn s22_5_1_macro_body_punct() {
    // `" `\`" `` (§22.5.1)
    let l = lex("`\"a `\\`\"b`\\`\" c``d`\" `\\esc ");
    assert_eq!(
        l.toks(),
        pairs(&[
            (p(Punct::MacroQuote), "`\""),
            (Ident, "a"),
            (p(Punct::MacroEscapedQuote), "`\\`\""),
            (Ident, "b"),
            (p(Punct::MacroEscapedQuote), "`\\`\""),
            (Ident, "c"),
            (p(Punct::MacroPaste), "``"),
            (Ident, "d"),
            (p(Punct::MacroQuote), "`\""),
            (MacroUsage, "`\\esc"),
        ])
    );
    let l = lex("a ` b");
    assert_eq!(l.kinds(), vec![Ident, Unknown, Ident]);
    assert_eq!(l.codes(), vec!["LX0007"]);
}

#[test]
fn s22_5_1_line_continuation() {
    let l = lex("`define M a \\\n  b \\\r\n c\nd");
    let kinds: Vec<_> = l.ts.trivia().iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds
            .iter()
            .filter(|k| **k == TriviaKind::LineContinuation)
            .count(),
        2
    );
    // 継続の後のトークンは行頭ではない (指令の行が続く)。`d` は行頭。
    let toks = l.ts.tokens();
    let b = toks
        .iter()
        .find(|t| l.text[t.span.lo as usize] == b'b')
        .unwrap();
    assert!(!b.flags.contains(TokenFlags::AT_LINE_START));
    let d = toks
        .iter()
        .find(|t| l.text[t.span.lo as usize] == b'd')
        .unwrap();
    assert!(d.flags.contains(TokenFlags::AT_LINE_START));
}

// ---- 不正な文字 ----

#[test]
fn invalid_characters_grouped() {
    let l = lex_bytes(b"a \x00\x01\xff b \x7f", None);
    assert_eq!(l.kinds(), vec![Ident, Unknown, Ident, Unknown]);
    assert_eq!(l.codes(), vec!["LX0003", "LX0003"]);
    let l = lex("a § b");
    assert_eq!(l.kinds(), vec![Ident, Unknown, Ident]);
}

// ---- キーワード化 (§22.14) ----

#[test]
fn s22_14_keywordize_by_version() {
    let src = "module logic uwire config Module";
    let l = lex_ver(src, Some(KeywordVersion::V1364_2005));
    assert_eq!(
        l.kinds(),
        vec![
            Kw(Keyword::Module),
            Ident,
            Kw(Keyword::Uwire),
            Kw(Keyword::Config),
            Ident
        ]
    );
    let l = lex_ver(src, Some(KeywordVersion::V1364_2001NoConfig));
    assert_eq!(
        l.kinds(),
        vec![Kw(Keyword::Module), Ident, Ident, Ident, Ident]
    );
    let l = lex_ver(src, Some(KeywordVersion::V1800_2023));
    assert_eq!(l.kinds()[1], Kw(Keyword::Logic));
    // 字句解析器そのものはキーワードを決めない (Q-1)。
    let l = lex(src);
    assert_eq!(l.kinds(), vec![Ident; 5]);
    // エスケープ識別子はキーワードにならない (§5.6.1)。
    let l = lex_ver("\\module ", Some(KeywordVersion::V1800_2023));
    assert_eq!(l.kinds(), vec![EscapedIdent]);
}

#[test]
fn lexer_incremental_api() {
    let mut sm = SourceMap::new();
    let src = b"a /*c*/ b";
    let f = sm.add_file(FileOrigin::Virtual { name: "x".into() }, src.to_vec());
    let mut lx = Lexer::new(src, f);
    let mut d = DiagSink::new();
    let t = lx.next_raw(&mut d);
    assert_eq!(lx.spelling(t.span), b"a");
    assert!(lx.leading_trivia().is_empty());
    let t = lx.next_raw(&mut d);
    assert_eq!(lx.spelling(t.span), b"b");
    assert_eq!(lx.leading_trivia().len(), 3);
    assert_eq!(lx.next_raw(&mut d).kind, Eof);
    assert_eq!(lx.next_raw(&mut d).kind, Eof);
    assert_eq!(lx.pos(), src.len() as u32);
}

#[test]
fn verilog_module_smoke() {
    let src = "module m(input wire [3:0] a, output reg b);\n  always @(posedge a[0]) b <= #1 a == 4'hF;\nendmodule\n";
    let l = lex_ver(src, Some(KeywordVersion::V1364_2005));
    assert!(l.diags.is_empty());
    let k = l.kinds();
    assert_eq!(k[0], Kw(Keyword::Module));
    assert!(k.contains(&Kw(Keyword::Posedge)));
    assert!(k.contains(&p(Punct::LtEq)));
    assert!(k.contains(&IntSize));
    assert_eq!(*k.last().unwrap(), Kw(Keyword::Endmodule));
}

/// §22.5.1: マクロの本体は改行で終わるので、本体の最後の基数 (`'h`) は次の行の語を桁にしない。行の継続の先と、
/// 普通のテキストの改行の先 (§5.7.1) は桁。
#[test]
fn s22_5_1_base_at_the_end_of_a_define() {
    for src in ["`define B 'h\nface", "`define B 'h // c\r\nface"] {
        assert_eq!(
            lex(src).kinds(),
            [Directive, Ident, IntBase, Ident],
            "{src}"
        );
    }
    let l = lex("`define B 'h \\\nface");
    assert_eq!(l.kinds(), [Directive, Ident, IntBase, IntDigits]);
    assert_eq!(lex("8 'h\nface").kinds(), [IntSize, IntBase, IntDigits]);
}
