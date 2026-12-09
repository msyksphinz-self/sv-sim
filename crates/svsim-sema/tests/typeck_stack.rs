//! 型検査・定数評価に要るスタックの実測と、上限ちょうどの深い式のテスト (M1-T11、plan.md §3.5 N-5、R-7)。
//!
//! パースと lowering は大きなスタックのスレッドで行い、型検査 (`typeck_module`。定数評価を含む) だけを
//! 決まった大きさのスタックのスレッドで実行する。
//!
//! # 実測値 (debug ビルド、x86_64 Linux、M1-T11)
//! `measure_typeck_stack` (無視するテスト) を `SVSIM_TY_STACK` (バイト) と `SVSIM_TY_CASE` (0〜3) で
//! 別プロセスとして起動し、二分探索 (16 KiB 刻み) で求めた最小値:
//!
//! | ケース | 内容 | 必要なスタック |
//! |---|---|---|
//! | 0 | 連続代入の右辺の `a + a + …` (深さ 2048) | 717 KiB |
//! | 1 | `always @* r = a ? a : …` | 860 KiB |
//! | 2 | `localparam P = 1 + 1 + …` (型検査 + 定数評価) | 892 KiB |
//! | 3 | `localparam real P = 1.5 * 1.5 * …` | 892 KiB |
//! | 4 | `assign w = a == a == …` | 1068 KiB |
//! | 5 | `assign w = a && a && …` | 1147 KiB |
//! | 6 | `assign w = a[a[…]]` (選択の入れ子 510 段) | 717 KiB |
//! | 7 | `localparam P = 1 == 1 == …` (型検査 + 定数評価) | 1084 KiB |
//! | 8 | 再帰の定数関数の本体に 1000 項の式 (SM0109 で止まる) | 1323 KiB |
//! | 9 | 再帰の定数関数の本体に 480 段の `begin` (SM0109 で止まる) | 1115 KiB |
//!
//! (数値はスレッドの起動分を含む。lowering 単体は `lower_stack.rs` の 952 KiB。型検査は lowering の後に
//! 別に走るので、フロントエンド全体の必要量は大きい方で決まる。定数評価の入れ子の上限
//! `TyOptions::max_eval_depth` (既定 3072。式 1 段 = 1、文 1 段 = 2 と数え、定数関数の呼び出しを
//! またいで合計) はケース 8 で約 1.3 MiB に収まるように決めた。定数関数の再帰の深さ 256 (`fact`) は
//! `consteval.rs` の `measure_consteval_stack` で 1323 KiB。)
//!
//! 再測定の手順: `cargo test -p svsim-sema --test typeck_stack --no-run` で得た実行ファイルを、ケースごとに
//! `SVSIM_TY_STACK=<bytes> SVSIM_TY_CASE=<k> <bin> --ignored --exact measure_typeck_stack` で起動し、
//! 成功する最小値を二分探索する。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;

/// 式の木の深さの上限 (svsim_syntax の `ParseOptions::DEFAULT_MAX_EXPR_DEPTH`)。
const MAX_EXPR_DEPTH: usize = 2048;

/// テストで型検査に与えるスタック (実測の最大値 1323 KiB の約 1.5 倍)。
const STACK: usize = 2 << 20;

/// 選択の入れ子の上限 (svsim_syntax の `ParseOptions::DEFAULT_MAX_NESTING`)。
const MAX_NESTING: usize = 512;

/// ケースの数。
const CASES: usize = 10;

/// ケース `k` のソース。0〜7 はどれも上限ちょうどの深さ (式の木は `MAX_EXPR_DEPTH`、選択の入れ子は
/// パーサが受け付ける最大)。8 と 9 は定数評価の入れ子の上限を超える形で、`SM0109` になる。
fn case_src(k: usize) -> String {
    let n = MAX_EXPR_DEPTH - 1;
    let chain = |op: &str, leaf: &str| {
        let mut e = String::from(leaf);
        for _ in 0..n {
            e.push_str(op);
            e.push_str(leaf);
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
    let sel_nest = |depth: usize| {
        let mut e = String::new();
        for _ in 0..depth {
            e.push_str("a[");
        }
        e.push('a');
        for _ in 0..depth {
            e.push(']');
        }
        e
    };
    match k {
        // 0: 連続代入の右辺の左結合の連鎖 (型検査)
        0 => format!(
            "module m; reg a; wire [31:0] w; assign w = {};\nendmodule\n",
            chain(" + ", "a")
        ),
        // 1: ?: の右結合の連鎖
        1 => format!(
            "module m; reg a; reg [31:0] r; always @* r = {};\nendmodule\n",
            cond_chain()
        ),
        // 2: パラメータの値 (型検査 + 定数評価)
        2 => format!(
            "module m; localparam P = {};\nendmodule\n",
            chain(" + ", "1")
        ),
        // 3: 実数のパラメータの値 (型検査 + 定数評価)
        3 => format!(
            "module m; localparam real P = {};\nendmodule\n",
            chain(" * ", "1.5")
        ),
        // 4: 比較の連鎖
        4 => format!(
            "module m; reg a; wire w; assign w = {};\nendmodule\n",
            chain(" == ", "a")
        ),
        // 5: 論理演算の連鎖
        5 => format!(
            "module m; reg a; wire w; assign w = {};\nendmodule\n",
            chain(" && ", "a")
        ),
        // 6: 選択の入れ子 a[a[…]] (パーサの入れ子の上限まで)
        6 => format!(
            "module m; reg [31:0] a; wire w; assign w = {};\nendmodule\n",
            sel_nest(MAX_NESTING - 2)
        ),
        // 7: パラメータの比較の連鎖 (型検査 + 定数評価)
        7 => format!(
            "module m; localparam P = {};\nendmodule\n",
            chain(" == ", "1")
        ),
        // 9: 再帰の定数関数の本体に深い begin の入れ子 (480 段)。呼び出し × 文の入れ子が上限を超えて SM0109
        9 => {
            let mut body = String::from("if (n <= 0) f = 0; else f = f(n - 1) + 1;");
            for _ in 0..480 {
                body = format!("begin {body} end");
            }
            format!(
                "module m; function automatic integer f(input integer n); {body} endfunction\n\
                 localparam P = f(256);\nendmodule\n"
            )
        }
        // 8: 再帰の定数関数の本体に深い式 (1000 項)。呼び出し × 式の入れ子が上限を超えて SM0109
        _ => {
            let mut body = String::from("f(n - 1)");
            for _ in 0..1000 {
                body.push_str(" + 1");
            }
            format!(
                "module m; function automatic integer f(input integer n); \
                 if (n <= 0) f = 0; else f = {body}; endfunction\n\
                 localparam P = f(256);\nendmodule\n"
            )
        }
    }
}

/// ケース `k` で期待する型検査の診断。
fn expected(k: usize) -> Vec<&'static str> {
    if k >= 8 { vec!["SM0109"] } else { vec![] }
}

fn lower_case(k: usize) -> Lowered {
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || lower(&case_src(k)))
        .unwrap()
        .join()
        .unwrap()
}

/// `stack` バイトのスレッドでケース `k` を型付けし、型検査の診断のコードを返す。
fn typeck_with_stack(k: usize, stack: usize) -> Vec<&'static str> {
    let l = lower_case(k);
    l.assert_clean();
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || with_typeck(&l, "m", |cx| ty_codes(cx)))
        .unwrap()
        .join()
        .unwrap()
}

/// 上限ちょうどの式が [`STACK`] で型検査・定数評価できる。
#[test]
fn deep_expressions_at_limit() {
    for k in 0..CASES {
        let c = typeck_with_stack(k, STACK);
        assert_eq!(c, expected(k), "case {k}");
    }
}

/// 実測用。`SVSIM_TY_STACK` のスタックで `SVSIM_TY_CASE` を型付けする。溢れたらプロセスが落ちる。
#[test]
#[ignore]
fn measure_typeck_stack() {
    let stack: usize = std::env::var("SVSIM_TY_STACK")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(STACK);
    let k: usize = std::env::var("SVSIM_TY_CASE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let c = typeck_with_stack(k, stack);
    assert_eq!(c, expected(k));
}
