//! 上限 (再帰マクロ、燃料)、展開表と仮想ファイル (R-16)、診断の抑制と注記 (R-31、plan.md §3.3)。

mod common;
use common::*;

use svsim_common::diag::{MAX_EXPANSION_NOTES, Severity};
use svsim_common::source::FileOrigin;
use svsim_preproc::{PreprocOptions, render_text};
use svsim_syntax::token::{ExpnId, TokenFlags};

fn macro_files(r: &Run) -> usize {
    (0..r.sm.len())
        .filter(|&i| {
            r.outs[0]
                .tokens
                .tokens()
                .iter()
                .any(|t| t.span.file.index() == i)
                && matches!(
                    r.sm.file(
                        r.outs[0]
                            .tokens
                            .tokens()
                            .iter()
                            .find(|t| t.span.file.index() == i)
                            .unwrap()
                            .span
                            .file
                    )
                    .origin(),
                    FileOrigin::MacroExpansion { .. }
                )
        })
        .count()
}

/// 再帰マクロは `max_expansion_depth` で PP0006 が 1 件出て止まる (明示的なスタックなので溢れない。R-7)。
#[test]
fn recursive_macro_stops() {
    let r = pp("`define R `R\na `R b\n");
    assert_eq!(r.errors(), ["PP0006"]);
    assert_eq!(r.out(), "a b");
    r.assert_lossless();
    // 相互再帰
    let r = pp("`define P `Q\n`define Q `P\n`P\n");
    assert_eq!(r.errors(), ["PP0006"]);
    // 2 倍に増える再帰も 1 件で止まる
    let r = pp("`define R x `R `R\n`R\n");
    assert_eq!(r.errors(), ["PP0006"]);
    // 引数付きの再帰
    let r = pp("`define F(a) `F(a+1)\n`F(0)\n");
    assert_eq!(r.errors(), ["PP0006"]);
}

/// 上限ちょうどの深さは通る。
#[test]
fn depth_limit_boundary() {
    let mut src = String::new();
    for i in 0..10 {
        src.push_str(&format!("`define M{i} `M{}\n", i + 1));
    }
    src.push_str("`define M10 end\n`M0\n");
    // M0..M10 で 11 段
    let opts = |d| PreprocOptions {
        max_expansion_depth: d,
        ..PreprocOptions::default()
    };
    let r = run_files_with(&[("t.sv", &src)], opts(11));
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "end");
    let r = run_files_with(&[("t.sv", &src)], opts(10));
    assert_eq!(r.errors(), ["PP0006"]);
}

/// 長い末尾の展開の連鎖 (各マクロが次を呼ぶだけ) でもスタックは伸びない。
#[test]
fn long_chain_no_stack_growth() {
    let mut src = String::new();
    let n = 900;
    for i in 0..n {
        src.push_str(&format!("`define C{i} `C{}\n", i + 1));
    }
    src.push_str(&format!("`define C{n} done\n`C0\n"));
    assert_eq!(ok(&src), "done");
}

/// 燃料: 指数的な展開は PP0007 で止まる。同じ燃料なら同じ位置で止まる (決定的)。
#[test]
fn fuel_exhaustion() {
    let mut src = String::from("`define A0 x x\n");
    for i in 1..=30 {
        src.push_str(&format!("`define A{i} `A{} `A{}\n", i - 1, i - 1));
    }
    src.push_str("`A30\ntail\n");
    let opts = PreprocOptions {
        fuel: 10_000,
        ..PreprocOptions::default()
    };
    let r1 = run_files_with(&[("t.sv", &src)], opts.clone());
    assert_eq!(r1.errors(), ["PP0007"]);
    assert!(r1.outs[0].fuel_exhausted);
    r1.assert_lossless();
    let r2 = run_files_with(&[("t.sv", &src)], opts);
    assert_eq!(r1.out(), r2.out());
    assert_eq!(
        render_text(&r1.sm, &r1.outs[0]),
        render_text(&r2.sm, &r2.outs[0])
    );
    // 出力の無い指数的な展開も止まる
    let mut src = String::from("`define A0\n");
    for i in 1..=40 {
        src.push_str(&format!("`define A{i} `A{} `A{}\n", i - 1, i - 1));
    }
    src.push_str("`A40\n");
    let opts = PreprocOptions {
        fuel: 100_000,
        ..PreprocOptions::default()
    };
    let r = run_files_with(&[("t.sv", &src)], opts);
    assert_eq!(r.errors(), ["PP0007"]);
}

/// R-16: 連結・文字列化の結果は、最上位の展開 1 回につき 1 個の仮想ファイルに書く。
#[test]
fn one_virtual_file_per_top_level_expansion_r16() {
    let mut body = String::new();
    for i in 0..50 {
        body.push_str(&format!("a``{i} `\"s{i}`\" "));
    }
    let src = format!("`define BIG {body}\n`define OUT `BIG\n`OUT\n");
    let r = pp(&src);
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(macro_files(&r), 1);
    let before = r.sm.len();
    let r2 = pp(&format!("{src}`OUT\n"));
    assert_eq!(macro_files(&r2), 2);
    assert_eq!(r2.sm.len(), before + 1);
    // 連結の無い展開は仮想ファイルを作らない
    // (ファイルは入力と、§20.14 の定義済みマクロの仮想ファイル `<built-in>` の 2 個)
    let r = pp("`define A x\n`A `A `A\n");
    assert_eq!(r.sm.len(), 2);
}

/// R-16: 1 万回使われるマクロでも仮想ファイルは最上位の展開の数以下。
#[test]
fn many_uses_r16() {
    let mut src = String::from("`define C(a) a``_x\n");
    for _ in 0..10_000 {
        src.push_str("`C(q) ");
    }
    src.push('\n');
    let r = pp(&src);
    assert!(r.codes().is_empty());
    // 入力 + `<built-in>` (§20.14 の定義済みマクロ) + 展開ごとの仮想ファイル
    assert_eq!(r.sm.len(), 2 + 10_000);
    let total: usize = (2..r.sm.len())
        .map(|i| {
            let id = r.outs[0]
                .tokens
                .tokens()
                .iter()
                .find(|t| t.span.file.index() == i)
                .unwrap()
                .span
                .file;
            r.sm.file(id).len() as usize
        })
        .sum();
    // 行の表の合計は入力に比例 ("q_x\n" が 1 万個)
    assert_eq!(total, 4 * 10_000);
}

/// R-31: 同じ未定義マクロは 1 ファイルにつき 1 件 + 件数の注記。
#[test]
fn undefined_macro_suppression_r31() {
    let src = "`U\n".repeat(100);
    let r = pp(&src);
    assert_eq!(r.errors(), ["PP0001"]);
    assert!(
        r.diags[0].notes.iter().any(|n| n.contains("99 more times")),
        "{:?}",
        r.diags[0].notes
    );
    // 違う名前は別々に出す
    assert_eq!(pp("`U `V `U\n").errors(), ["PP0001", "PP0001"]);
    // ファイルが変われば、また出す
    let r = run_files(&[("a.sv", "`U\n"), ("b.sv", "`U\n")]);
    assert_eq!(r.errors(), ["PP0001", "PP0001"]);
}

/// plan.md §3.3: 展開の中の誤りの診断には、展開の入れ子の注記を内側から付ける (最大 8 段 + 省略)。
#[test]
fn expansion_notes_in_diagnostics() {
    let r = pp("`define A `NOPE\n`define B `A\n`define C `B\n`C\n");
    assert_eq!(r.errors(), ["PP0001"]);
    let notes = &r.diags[0].notes;
    assert_eq!(notes.len(), 3, "{notes:?}");
    assert!(notes[0].contains("`A`"), "{}", notes[0]);
    assert!(notes[1].contains("`B`"));
    assert!(notes[2].contains("`C`"));
    assert!(notes[2].contains("used at t.sv:4:1"), "{}", notes[2]);
    // 10 段なら 8 段 + 省略 1 件
    let mut src = String::from("`define M0 `NOPE\n");
    for i in 1..10 {
        src.push_str(&format!("`define M{i} `M{}\n", i - 1));
    }
    src.push_str("`M9\n");
    let r = pp(&src);
    let notes = &r.diags[0].notes;
    assert_eq!(notes.len(), MAX_EXPANSION_NOTES + 1);
    assert!(notes[MAX_EXPANSION_NOTES].contains("2 more macro expansions"));
    assert_eq!(r.diags[0].severity, Severity::Error);
}

/// 展開表: 親をたどると最上位で `ExpnId::NONE`。展開のトークンには FROM_EXPANSION。
#[test]
fn expansion_table_parents() {
    let r = pp("`define IN(a) [a]\n`define OUT `IN(1) `IN(2)\nx `OUT\n");
    assert!(r.codes().is_empty());
    let out = &r.outs[0];
    assert_eq!(out.expansions.len(), 3);
    for t in out.tokens.tokens() {
        if t.expn.is_none() {
            assert!(!t.flags.contains(TokenFlags::FROM_EXPANSION));
            continue;
        }
        assert!(t.flags.contains(TokenFlags::FROM_EXPANSION));
        let mut e = t.expn;
        let mut steps = 0;
        while !e.is_none() {
            e = out.expansions[e].parent;
            steps += 1;
        }
        assert_eq!(e, ExpnId::NONE);
        assert!(steps <= 2);
    }
    let top = &out.expansions[ExpnId::from_u32(0)];
    assert_eq!(r.sm.snippet(top.call_site), b"`OUT");
    assert_eq!(r.sm.snippet(top.macro_name), b"OUT");
    assert_eq!(r.sm.snippet(top.def_site), b"`define OUT `IN(1) `IN(2)");
    let inner = &out.expansions[ExpnId::from_u32(1)];
    assert_eq!(inner.parent, ExpnId::from_u32(0));
    assert_eq!(r.sm.snippet(inner.call_site), b"`IN(1)");
    // 公開の注記関数
    let notes = svsim_preproc::expansion_notes(&r.sm, &out.expansions, ExpnId::from_u32(1));
    assert_eq!(notes.len(), 2);
}

/// 出力のテキストは同じ入力で毎回同じ。行の区切りを保つ。
#[test]
fn render_text_format() {
    let src = "`define W 8\nmodule m;\n  reg [`W-1:0] r;\n`ifdef X\n  junk\n`endif\nendmodule\n";
    let r1 = pp(src);
    let r2 = pp(src);
    let t1 = render_text(&r1.sm, &r1.outs[0]);
    assert_eq!(t1, render_text(&r2.sm, &r2.outs[0]));
    assert_eq!(t1, "module m;\nreg [8-1:0] r;\nendmodule\n");
}
