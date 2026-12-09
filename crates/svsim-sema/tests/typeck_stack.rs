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
//! | 0 | 連続代入の右辺の `a + a + …` (深さ 2048) | 730 KiB |
//! | 1 | `always @* r = a ? a : …` | 857 KiB |
//! | 2 | `localparam P = 1 + 1 + …` (型検査 + 定数評価) | 1207 KiB |
//! | 3 | `localparam real P = 1.5 * 1.5 * …` | 1207 KiB |
//!
//! (数値はスレッドの起動分を含む。lowering 単体は `lower_stack.rs` の 952 KiB。型検査は lowering の後に
//! 別に走るので、フロントエンド全体の必要量は大きい方で決まる。定数関数の再帰の深さ 256 は
//! `consteval.rs` の `measure_consteval_stack` で 1096 KiB。)
//!
//! 再測定の手順: `cargo test -p svsim-sema --test typeck_stack --no-run` で得た実行ファイルを、ケースごとに
//! `SVSIM_TY_STACK=<bytes> SVSIM_TY_CASE=<k> <bin> --ignored --exact measure_typeck_stack` で起動し、
//! 成功する最小値を二分探索する。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;

/// 式の木の深さの上限 (svsim_syntax の `ParseOptions::DEFAULT_MAX_EXPR_DEPTH`)。
const MAX_EXPR_DEPTH: usize = 2048;

/// テストで型検査に与えるスタック (実測の最大値 1207 KiB の約 1.7 倍)。
const STACK: usize = 2 << 20;

/// ケース `k` のソース。どれも式の木の深さがちょうど `MAX_EXPR_DEPTH`。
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
        _ => format!(
            "module m; localparam real P = {};\nendmodule\n",
            chain(" * ", "1.5")
        ),
    }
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
    for k in 0..4 {
        let c = typeck_with_stack(k, STACK);
        assert!(c.is_empty(), "case {k}: {c:?}");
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
    assert!(c.is_empty(), "{c:?}");
}
