//! 字句解析のロスレスの往復テスト (plan.md §3.1, §3.2、受け入れ基準 S-3 の字句部分、M1-T2)。
//!
//! どんなバイト列でも:
//! 1. panic しない。
//! 2. トリビアとトークンの span が先頭から隙間なく並び、入力の全バイトを 1 回ずつ覆う。
//! 3. トークン + トリビアを連結すると入力のバイト列に一致する ([`TokenStream::reconstruct`])。
//!
//! 乱数は決定的な xorshift (依存 crate を増やさない。STATUS の決定事項 2026-11-27)。

use svsim_common::diag::DiagSink;
use svsim_common::source::{FileId, FileOrigin, SourceMap};
use svsim_syntax::keywords::KeywordVersion;
use svsim_syntax::lexer::lex_file;
use svsim_syntax::token::{TokenKind, TokenStream};

fn file(src: &[u8]) -> (SourceMap, FileId) {
    let mut sm = SourceMap::new();
    let f = sm.add_file(
        FileOrigin::Virtual {
            name: "rt.v".into(),
        },
        src.to_vec(),
    );
    (sm, f)
}

/// 往復と span の連続性を検査する。
fn check(src: &[u8]) -> TokenStream {
    let (_sm, f) = file(src);
    let mut diags = DiagSink::new();
    let ts = lex_file(src, f, Some(KeywordVersion::V1800_2023), &mut diags);
    let mut pos = 0u32;
    for tok in ts.tokens() {
        for t in ts.leading(tok) {
            assert_eq!(t.span.file, f);
            assert_eq!(t.span.lo, pos, "trivia gap at {pos} in {src:?}");
            assert!(t.span.hi > t.span.lo, "empty trivia at {pos}");
            pos = t.span.hi;
        }
        assert_eq!(tok.span.lo, pos, "token gap at {pos} in {src:?}");
        if tok.kind == TokenKind::Eof {
            assert_eq!(tok.span.hi, pos);
        } else {
            assert!(tok.span.hi > tok.span.lo, "empty token at {pos}");
        }
        pos = tok.span.hi;
    }
    assert_eq!(pos as usize, src.len());
    assert_eq!(ts.tokens().last().unwrap().kind, TokenKind::Eof);
    assert_eq!(
        ts.tokens()
            .iter()
            .filter(|t| t.kind == TokenKind::Eof)
            .count(),
        1
    );
    assert_eq!(ts.reconstruct(f, src), src);
    // 診断の位置は入力の範囲内。
    for d in diags.diagnostics() {
        let sp = d
            .primary_span()
            .expect("LX diagnostics have a primary span");
        assert!(sp.lo <= sp.hi && sp.hi as usize <= src.len());
        assert!(d.code.is_some());
    }
    ts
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
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const SAMPLE: &str = r#"// sample Verilog with every token class
`timescale 1ns / 1ps
`define WIDTH 8
`define ADD(a, b) ((a) + (b)) \
  /* continued */
module \top$1 (input wire [`WIDTH-1:0] a, output reg [7:0] y);
  (* full_case, parallel_case *)
  real r = 1.5e-3;
  initial begin
    y = 8'hF_F; y = 4 'b10_xz; y = 'sd 15; y = '1;
    #2.5ns $display("v=%d \"q\" \\ done", y);
    @(*) y <= a ** 2 >>> 1;
    y = a[3 +: 2] ? {2{a}} : 'h0;
  end
endmodule
"#;

#[test]
fn sample_roundtrip() {
    let ts = check(SAMPLE.as_bytes());
    assert!(ts.len() > 100);
    // CRLF 版と BOM 付き版 (R-15)。
    let crlf = SAMPLE.replace('\n', "\r\n");
    check(crlf.as_bytes());
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend_from_slice(crlf.as_bytes());
    check(&bom);
}

#[test]
fn every_prefix_of_sample_roundtrips() {
    // 途中で終わる入力 (閉じていない注釈・文字列、基数だけの数値など)。
    let s = SAMPLE.as_bytes();
    for n in 0..=s.len() {
        check(&s[..n]);
    }
}

#[test]
fn edge_cases_roundtrip() {
    let cases: &[&[u8]] = &[
        b"",
        b"\n",
        b"\r",
        b"\r\n",
        b"\\",
        b"\\\n",
        b"\\\r",
        b"`",
        b"``",
        b"`\\",
        b"`\\`",
        b"'",
        b"'s",
        b"'sh",
        b"4'",
        b"\"",
        b"\"\"\"",
        b"\"\"\"\"",
        b"/*",
        b"/*/",
        b"//",
        b"\xEF\xBB",
        b"\xEF\xBB\xBF",
        b"1.",
        b"1e",
        b"1e+",
        b"$",
        b"#-",
        b"<<<",
        b"\x00",
        b"\xff\xfe",
    ];
    for c in cases {
        check(c);
    }
}

/// 字句の断片をランダムに並べた入力。
#[test]
fn random_fragment_soup() {
    const FRAGS: &[&str] = &[
        " ", "\t", "\n", "\r\n", "\r", "\\\n", "a", "_x$", "\\esc", "$sys", "$", "1", "4'b", "'h",
        "'s", "'", "'{", "1.5", "e3", "ns", "\"s", "\"", "\\", "\"\"\"", "//", "/*", "*/", "`",
        "`define", "`\"", "``", "`\\`\"", "(*", "*)", "<<<=", "->>", "|=>", ":/", "#-#",
        "\u{FEFF}", "§", "\x00", "?", "x", "z", "_",
    ];
    let mut rng = XorShift(0x9E37_79B9_7F4A_7C15);
    for _ in 0..3000 {
        let n = rng.below(40);
        let mut s = Vec::new();
        for _ in 0..n {
            s.extend_from_slice(FRAGS[rng.below(FRAGS.len())].as_bytes());
        }
        check(&s);
    }
}

/// 任意のバイト列。
#[test]
fn random_bytes() {
    let mut rng = XorShift(0x1234_5678_9ABC_DEF1);
    for _ in 0..3000 {
        let n = rng.below(64);
        let s: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
        check(&s);
        // 印字可能な ASCII に寄せたもの (トークンの境界の組み合わせを多く通す)。
        let s: Vec<u8> = (0..n).map(|_| 32 + (rng.next() % 96) as u8).collect();
        check(&s);
    }
}
