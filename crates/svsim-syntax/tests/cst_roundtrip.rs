//! CST のロスレスの往復テスト (plan.md §3.2, §3.4、受け入れ基準 S-3 の CST 部分、M1-T4)。
//!
//! - どんな入力でも [`parse_file`] は panic せず、全トークンがちょうど 1 回ずつ木に入り、
//!   根の [`SyntaxTree::text_of`] が元のバイト列に一致する。
//! - include したファイル・マクロ展開のトークンを含む列でも、ファイルごとの再構成が元に戻る
//!   (「F 由来で展開外のトークン」のトリビアと綴り、plan.md §3.2)。
//!
//! 乱数は決定的な xorshift (依存 crate を増やさない)。

use svsim_common::diag::DiagSink;
use svsim_common::source::{FileId, FileOrigin, SourceMap, Span};
use svsim_syntax::cst::{Element, SyntaxTree};
use svsim_syntax::keywords::KeywordVersion;
use svsim_syntax::lexer::lex_file;
use svsim_syntax::parser::{ParseOptions, PreprocessedTokens, parse_file, parse_with};
use svsim_syntax::syntax_kind::SyntaxKind;
use svsim_syntax::token::{ExpnId, Punct, TokenFlags, TokenKind, TokenStream};
use svsim_syntax::trivia::{Trivia, TriviaKind};

fn add(sm: &mut SourceMap, name: &str, text: &[u8]) -> FileId {
    sm.add_file(
        FileOrigin::Virtual {
            name: name.to_string(),
        },
        text.to_vec(),
    )
}

/// 木の不変条件: 全トークンがちょうど 1 回、入力の順に現れる。ノードのトークン範囲が子と整合する。
fn check_tree(t: &SyntaxTree) {
    let mut seen = Vec::new();
    // 前順にトークンを集める (再帰しない)。
    let mut stack = vec![(t.root_id(), 0usize)];
    while let Some((n, i)) = stack.pop() {
        let ch = t.children(n);
        if i == ch.len() {
            continue;
        }
        stack.push((n, i + 1));
        match ch[i] {
            Element::Token(tok) => seen.push(tok.as_u32() as usize),
            Element::Node(c) => stack.push((c, 0)),
        }
    }
    let expect: Vec<usize> = (0..t.tokens().len()).collect();
    assert_eq!(seen, expect, "tokens must appear once, in order");
    for n in t.root().descendants() {
        let r = t.token_range(n.id());
        let toks: Vec<usize> = n.tokens().map(|x| x.id().as_u32() as usize).collect();
        assert_eq!(toks, r.clone().collect::<Vec<_>>());
    }
    assert_eq!(t.root().kind(), SyntaxKind::SourceText);
}

fn parse_src(src: &[u8]) -> (SourceMap, SyntaxTree, usize) {
    let mut sm = SourceMap::new();
    let f = add(&mut sm, "t.v", src);
    let mut d = DiagSink::new();
    let ts = lex_file(src, f, Some(KeywordVersion::V1364_2005), &mut d);
    let lx = d.len();
    let tree = parse_file(
        PreprocessedTokens {
            file: f,
            tokens: &ts,
        },
        &ParseOptions::default(),
        &mut d,
    );
    (sm, tree, d.len() - lx)
}

#[test]
fn parse_file_is_lossless_on_samples() {
    let samples: &[&[u8]] = &[
        b"",
        b"\n",
        b"module m; endmodule\n",
        b"\xEF\xBB\xBFmodule m(input a); // c\r\n  assign b = a;\r\nendmodule",
        b"module m; initial begin $display(\"hi\\n\"); #5 a = 4'b10_10; end endmodule /* unterminated",
        b"`define X 1\nmodule `X ; endmodule",
        b"\"unterminated string\nmodule",
        b"\\esc+id  ;; ) ) ] } end endmodule",
        b"\x00\x01\xff garbage \x80",
    ];
    for &src in samples {
        let (sm, tree, _) = parse_src(src);
        check_tree(&tree);
        assert_eq!(tree.text_of(tree.root_id(), &sm), src, "{src:?}");
        // 文字列化も panic しない。
        let _ = tree.to_sexpr(tree.root_id());
        let _ = tree.dump(tree.root_id(), Some(&sm));
    }
}

/// `module::description` (M1-T6b) が空のモジュールを `ModuleDecl` にする (M1-T4 の段階ではスタブで
/// SY0001 と `Error` だった)。モジュールの文法の詳細は `tests/parse_module.rs`。
#[test]
fn description_parses_empty_module() {
    let (_sm, tree, n) = parse_src(b"module m; endmodule");
    assert_eq!(n, 0);
    assert_eq!(
        tree.to_sexpr(tree.root_id()),
        "(SourceText (ModuleDecl module Ident ';' endmodule) Eof)"
    );
}

struct XorShift(u64);
impl XorShift {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

const PIECES: &[&str] = &[
    "module",
    "endmodule",
    "begin",
    "end",
    "if",
    "else",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    ";",
    ",",
    "a",
    "b",
    "=",
    "<=",
    "+",
    "-",
    "*",
    "#",
    "@",
    "4'b1010",
    "12",
    "\"s\"",
    " ",
    "\n",
    "// c\n",
    "/* c */",
    "(*",
    "*)",
    "always_ff",
    "`x",
    "\\e ",
    "$display",
];

/// 乱数で組んだ入力を、`parse_file` と「ランダムに開閉・読み飛ばしをする文法」の両方で
/// パースし、木の不変条件とロスレスを確かめる。
#[test]
fn random_inputs_are_lossless() {
    let mut rng = XorShift(0x9E37_79B9_7F4A_7C15);
    for case in 0..300 {
        let n = (rng.next() % 60) as usize;
        let mut src = Vec::new();
        for _ in 0..n {
            let r = rng.next();
            if r.is_multiple_of(17) {
                src.push((r >> 8) as u8);
            } else {
                src.extend_from_slice(PIECES[(r >> 8) as usize % PIECES.len()].as_bytes());
            }
        }
        let (sm, tree, _) = parse_src(&src);
        check_tree(&tree);
        assert_eq!(tree.text_of(tree.root_id(), &sm), src, "case {case}");

        // ランダムな文法: start / bump / complete / abandon / precede / 回復を混ぜる。
        let mut sm2 = SourceMap::new();
        let f = add(&mut sm2, "r.v", &src);
        let mut d = DiagSink::new();
        let ts = lex_file(&src, f, Some(KeywordVersion::V1800_2023), &mut d);
        let seed = rng.next();
        let tree = parse_with(
            PreprocessedTokens {
                file: f,
                tokens: &ts,
            },
            &ParseOptions {
                max_errors_per_file: 5,
                ..ParseOptions::default()
            },
            &mut d,
            |p| {
                let mut r = XorShift(seed | 1);
                let mut open = Vec::new();
                let mut last = None;
                while !p.at_eof() {
                    match r.next() % 8 {
                        0 => open.push(p.start()),
                        1 => {
                            if let Some(m) = open.pop() {
                                last = Some(m.complete(p, SyntaxKind::Error));
                            }
                        }
                        2 => {
                            if let Some(m) = open.pop() {
                                m.abandon(p);
                            }
                        }
                        3 => {
                            // 閉じたノードを包む (開いているものが無いときだけ。順序を壊さない)。
                            if let (Some(cm), true) = (last.take(), open.is_empty()) {
                                let m = cm.precede(p);
                                last = Some(m.complete(p, SyntaxKind::ParenExpr));
                            }
                        }
                        4 => {
                            p.expect_punct(Punct::Semi);
                        }
                        5 => {
                            let _ = p.err_recover(
                                "x",
                                svsim_syntax::parser::sync::BLOCK_END,
                                svsim_syntax::parser::sync::SEMI,
                            );
                            p.bump();
                        }
                        _ => {
                            p.bump();
                            last = None;
                        }
                    }
                }
                while let Some(m) = open.pop() {
                    m.complete(p, SyntaxKind::Error);
                }
            },
        );
        check_tree(&tree);
        assert_eq!(
            tree.text_of(tree.root_id(), &sm2),
            src,
            "case {case} (grammar)"
        );
    }
}

/// include したファイルとマクロ展開のトークンを含む列 (プリプロセッサの出力を手で組んだもの) で、
/// ファイルごとの再構成が元に戻る (plan.md §3.2 の規則)。
#[test]
fn include_and_expansion_reconstruction() {
    // a.v: "x `M ;\n`include \"b.v\"\nEND"   (M は "+ 1" に展開、b.v は "y")
    let a = b"x `M ;\n`include \"b.v\"\nz";
    let b = b"y\n";
    let mut sm = SourceMap::new();
    let fa = add(&mut sm, "a.v", a);
    let fb = add(&mut sm, "b.v", b);
    // マクロ本体の綴りは定義の位置 (ここでは仮想ファイル) にある。
    let fm = add(&mut sm, "macro-def", b"+ 1");
    let e = ExpnId::from_u32(0);
    let sp = |f, lo, hi| Span::new(f, lo, hi);
    let ws = |f, lo, hi| Trivia::new(TriviaKind::Whitespace, sp(f, lo, hi));
    let mut ts = TokenStream::new();
    // x
    ts.push(
        TokenKind::Ident,
        sp(fa, 0, 1),
        ExpnId::NONE,
        TokenFlags::NONE,
        &[],
    );
    // `M の使用はトリビア、展開されたトークン `+` `1` は展開 ID 付き。
    ts.push(
        TokenKind::Punct(Punct::Plus),
        sp(fm, 0, 1),
        e,
        TokenFlags::FROM_EXPANSION,
        &[
            ws(fa, 1, 2),
            Trivia::new(TriviaKind::MacroUsage, sp(fa, 2, 4)),
        ],
    );
    ts.push(
        TokenKind::UnsizedDecimal,
        sp(fm, 2, 3),
        e,
        TokenFlags::FROM_EXPANSION,
        &[Trivia {
            kind: TriviaKind::Whitespace,
            span: sp(fm, 1, 2),
            expn: e,
        }],
    );
    // ;
    ts.push(
        TokenKind::Punct(Punct::Semi),
        sp(fa, 5, 6),
        ExpnId::NONE,
        TokenFlags::NONE,
        &[ws(fa, 4, 5)],
    );
    // `include の行はトリビア、b.v の y
    ts.push(
        TokenKind::Ident,
        sp(fb, 0, 1),
        ExpnId::NONE,
        TokenFlags::FROM_INCLUDE,
        &[
            Trivia::new(TriviaKind::Newline, sp(fa, 6, 7)),
            Trivia::new(TriviaKind::Directive, sp(fa, 7, 21)),
        ],
    );
    // z (b.v の末尾の改行は z の先行トリビア)
    ts.push(
        TokenKind::Ident,
        sp(fa, 22, 23),
        ExpnId::NONE,
        TokenFlags::NONE,
        &[
            Trivia::new(TriviaKind::Newline, sp(fb, 1, 2)),
            Trivia::new(TriviaKind::Newline, sp(fa, 21, 22)),
        ],
    );
    ts.push(
        TokenKind::Eof,
        sp(fa, 23, 23),
        ExpnId::NONE,
        TokenFlags::NONE,
        &[],
    );
    let mut d = DiagSink::new();
    let tree = parse_file(
        PreprocessedTokens {
            file: fa,
            tokens: &ts,
        },
        &ParseOptions::default(),
        &mut d,
    );
    check_tree(&tree);
    assert_eq!(tree.text_of(tree.root_id(), &sm), a);
    assert_eq!(tree.text_of_in(tree.root_id(), fb, &sm), b);
    // TokenId は TokenStream の添字と同じ。
    assert_eq!(tree.tokens(), ts.tokens());
}
