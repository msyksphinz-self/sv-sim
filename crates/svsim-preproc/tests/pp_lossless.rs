//! ロスレス: ファイルごとに元のバイト列に戻る (plan.md §3.2、受け入れ基準 S-3)。どんな入力でも panic しない。
//!
//! 乱数は決定的な xorshift (依存 crate を増やさない。STATUS の決定事項 2026-11-27)。

mod common;
use common::*;

use svsim_preproc::PreprocOptions;
use svsim_syntax::trivia::TriviaKind;

/// R-15: `\r\n` と BOM。
#[test]
fn crlf_and_bom() {
    let r =
        pp("\u{feff}`define A 1\r\nmodule m;\r\n`ifdef A\r\n  x = `A;\r\n`endif\r\nendmodule\r\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "module m ; x = 1 ; endmodule");
    r.assert_lossless();
}

/// 指令・マクロの使用・無効テキストはトリビアになる。
#[test]
fn trivia_kinds() {
    let r = pp("`define A(x) x\n`A(1)\n`ifdef NO\nzz\n`endif\n");
    r.assert_lossless();
    let kinds: Vec<TriviaKind> = r.outs[0]
        .tokens
        .trivia()
        .iter()
        .filter(|t| t.expn.is_none())
        .map(|t| t.kind)
        .collect();
    assert!(kinds.contains(&TriviaKind::Directive));
    assert!(kinds.contains(&TriviaKind::MacroUsage));
    assert!(kinds.contains(&TriviaKind::DisabledText));
    // マクロの使用は 1 個のトリビア (`A(1)` 全体)
    let mu: Vec<_> = r.outs[0]
        .tokens
        .trivia()
        .iter()
        .filter(|t| t.kind == TriviaKind::MacroUsage)
        .collect();
    assert_eq!(mu.len(), 1);
    assert_eq!(r.sm.snippet(mu[0].span), b"`A(1)");
}

/// 決定的な xorshift。
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[(self.next() % v.len() as u64) as usize]
    }
}

const FRAGMENTS: &[&str] = &[
    "`define A 1\n",
    "`define F(x,y=2) x+y\n",
    "`define S(x) `\"x`\"\n",
    "`define C(a,b) a``b\n",
    "`define R `R\n",
    "`define D `ifdef A 1 `else 0 `endif\n",
    "`define ",
    "`undef A\n",
    "`undefineall\n",
    "`A",
    "`F(",
    "`F(1)",
    "`F(1,2)",
    "`S(q w)",
    "`C(p,q)",
    "`R",
    "`D",
    "`ifdef A\n",
    "`ifndef A\n",
    "`elsif B\n",
    "`else\n",
    "`endif\n",
    "`ifdef (A && B)\n",
    "`include \"nope.vh\"\n",
    "`include ",
    "`timescale 1ns/1ps\n",
    "`timescale 9ns\n",
    "`resetall\n",
    "`line 10 \"x.v\" 0\n",
    "`line ",
    "`pragma p a=1\n",
    "`begin_keywords \"1364-2005\"\n",
    "`end_keywords\n",
    "`default_nettype none\n",
    "`__LINE__",
    "`__FILE__",
    "`",
    "``",
    "`\"",
    "module m;",
    "endmodule",
    " ",
    "\n",
    "\r\n",
    "\\\n",
    "// c\n",
    "/* c */",
    "/* open",
    "\"str\"",
    "\"open",
    "(",
    ")",
    ",",
    "a",
    "logic",
    "4'b1010",
    "'h",
    "\\esc ",
    "\u{feff}",
    "\x01",
    "\u{3042}",
];

#[test]
fn random_inputs_are_lossless_and_never_panic() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let opts = PreprocOptions {
        fuel: 20_000,
        max_expansion_depth: 50,
        ..PreprocOptions::default()
    };
    let (mut toks, mut errs) = (0usize, 0usize);
    for _ in 0..3000 {
        let n = (rng.next() % 40) as usize;
        let mut src = String::new();
        for _ in 0..n {
            src.push_str(rng.pick(FRAGMENTS));
        }
        let r = run_files_with(&[("t.sv", &src)], opts.clone());
        r.assert_lossless();
        toks += r.outs[0].tokens.len();
        errs += r.errors().len();
        // 診断の位置は登録済みのファイルの範囲内
        for d in &r.diags {
            for l in &d.labels {
                assert!(l.span.hi <= r.sm.file(l.span.file).len());
            }
        }
    }
    // 入力が実際に出力と診断を作っている (検査が空振りしていない)
    assert!(toks > 10_000 && errs > 1_000, "toks {toks} errs {errs}");
}

/// 生のバイト列 (全バイト値) でも panic せずロスレス。
#[test]
fn random_bytes_are_lossless() {
    let mut rng = Rng(12345);
    let alphabet: &[u8] = b"`\"\\/*\n\r ()[]{},=ab1'_$#";
    for _ in 0..3000 {
        let n = (rng.next() % 60) as usize;
        let src: Vec<u8> = (0..n)
            .map(|_| {
                if rng.next().is_multiple_of(10) {
                    (rng.next() % 256) as u8
                } else {
                    alphabet[(rng.next() % alphabet.len() as u64) as usize]
                }
            })
            .collect();
        let src = String::from_utf8_lossy(&src).into_owned();
        let r = run_files_with(
            &[("t.sv", &src)],
            PreprocOptions {
                fuel: 20_000,
                ..PreprocOptions::default()
            },
        );
        r.assert_lossless();
    }
}
