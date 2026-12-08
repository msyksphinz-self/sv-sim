//! lowering に要るスタックの実測と、上限ちょうどの深い式のテスト (M1-T10-fix、plan.md §3.5 N-5、R-7)。
//!
//! パース (preproc + parse) は大きなスタックのスレッドで行い、lowering (`lower_design`) だけを
//! 決まった大きさのスタックのスレッドで実行する。
//!
//! # 実測値 (debug ビルド、x86_64 Linux、M1-T10-fix)
//! `measure_lowering_stack` (無視するテスト) を環境変数 `SVSIM_LOWER_STACK` (バイト) と
//! `SVSIM_LOWER_CASE` (0〜3) で別プロセスとして起動し、二分探索 (4 KiB 刻み) で求めた最小値:
//!
//! | ケース | 内容 | 必要なスタック |
//! |---|---|---|
//! | 0 | 連続代入の右辺の `a + a + …` (深さ 2048) | 952 KiB |
//! | 1 | 連続代入の右辺の `a ? a : a ? a : …` (深さ 2048) | 888 KiB |
//! | 2 | `always @* r = a + a + …` | 952 KiB |
//! | 3 | automatic のタスクの中の `@* r = a ? a : …` | 892 KiB |
//!
//! (1 段あたり約 0.46 KiB。修正前 (M1-T10) は式の `match` の腕が 1 つの関数にあり、同じ測り方で約
//! 4020 KiB (約 2 KiB/段) だった。数値はスレッドの起動分を含む。)
//!
//! 再測定の手順: `cargo test -p svsim-sema --test lower_stack --no-run` で得たテストの実行ファイルを、
//! ケースごとに `SVSIM_LOWER_STACK=<bytes> SVSIM_LOWER_CASE=<k> <bin> --ignored --exact
//! measure_lowering_stack` で起動し、成功する最小値を二分探索する。
//!
//! [`deep_expressions_at_limit`] は、最大の実測値に余裕を持たせた [`STACK`] で全ケースを通す。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;

/// 式の木の深さの上限 (svsim_syntax の `ParseOptions::DEFAULT_MAX_EXPR_DEPTH`)。
const MAX_EXPR_DEPTH: usize = 2048;

/// テストで lowering に与えるスタック (実測の最大値 952 KiB の約 2.1 倍)。
const STACK: usize = 2 << 20;

/// ケース `k` のソース。どれも式の木の深さがちょうど `MAX_EXPR_DEPTH`。
fn case_src(k: usize) -> String {
    // 葉 1 段 + 2 項演算 (または ?:) が depth - 1 段。
    let n = MAX_EXPR_DEPTH - 1;
    let add_chain = || {
        let mut e = String::from("a");
        for _ in 0..n {
            e.push_str(" + a");
        }
        e
    };
    let cond_chain = || {
        let mut e = String::new();
        for _ in 0..n {
            e.push_str("a ? a : ");
        }
        e.push('a');
        e
    };
    match k {
        // 連続代入の右辺の左結合の連鎖
        0 => format!(
            "module m; reg a; wire [31:0] w; assign w = {};\nendmodule\n",
            add_chain()
        ),
        // ?: の右結合の連鎖
        1 => format!(
            "module m; reg a; wire [31:0] w; assign w = {};\nendmodule\n",
            cond_chain()
        ),
        // always @* (@* の対象を調べる automatic の検査が式をたどる) の中の連鎖
        2 => format!(
            "module m; reg a; reg [31:0] r; always @* r = {};\nendmodule\n",
            add_chain()
        ),
        // automatic のタスクの中の @* と ?: の連鎖
        _ => format!(
            "module m; reg a; reg [31:0] r; task automatic t; @* r = {}; endtask\nendmodule\n",
            cond_chain()
        ),
    }
}

/// ケース `k` をパースする (大きなスタックで)。
fn parse_case(k: usize) -> Parsed {
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || parse_files(&[("t.v", &case_src(k))]))
        .unwrap()
        .join()
        .unwrap()
}

/// `stack` バイトのスレッドでケース `k` を lowering する。
fn lower_with_stack(k: usize, stack: usize) -> Lowered {
    let p = parse_case(k);
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || p.lower())
        .unwrap()
        .join()
        .unwrap()
}

/// 上限ちょうどの式が [`STACK`] で lowering でき、上限を 1 超えるとパーサが `SY0004` を出す。
#[test]
fn deep_expressions_at_limit() {
    for k in 0..4 {
        let l = lower_with_stack(k, STACK);
        l.assert_clean();
        assert!(l.module("m").exprs.len() >= MAX_EXPR_DEPTH, "case {k}");
    }
    // 上限 + 1 はパーサが診断する (このテストが本当に上限ちょうどを測っていることの確認)。
    let src = case_src(0).replace("= a +", "= a + a +");
    let l = std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || lower(&src))
        .unwrap()
        .join()
        .unwrap();
    l.assert_has("SY0004");
}

/// 実測用 (`cargo test -p svsim-sema --test lower_stack -- --ignored --exact measure_lowering_stack`)。
/// `SVSIM_LOWER_STACK` のスタックで `SVSIM_LOWER_CASE` を lowering する。溢れたらプロセスが落ちる。
#[test]
#[ignore]
fn measure_lowering_stack() {
    let stack: usize = std::env::var("SVSIM_LOWER_STACK")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(STACK);
    let k: usize = std::env::var("SVSIM_LOWER_CASE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let l = lower_with_stack(k, stack);
    l.assert_clean();
}
