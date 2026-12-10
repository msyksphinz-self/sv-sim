//! 深い式・文の本体の生成が 2 MiB のスタックのスレッドで通ること (R-7、N-5、M1-T14c)。
//!
//! フロントエンド (パース・型検査・エラボ) は大きなスタックのスレッドで行い、本体の生成
//! (`generate_bodies`) だけを 2 MiB (`SVSIM_BODY_STACK_KB` で変えられる。実測用) のスレッドで行う。
//! 式は上限 (`max_expr_depth` 2048) の近くの深さ、文は `max_nesting` (512) の近くの入れ子。

mod design_util;

use design_util::*;

fn stack_bytes() -> usize {
    std::env::var("SVSIM_BODY_STACK_KB")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .map_or(2 << 20, |k| k << 10)
}

/// フロントエンドを大きなスタックで、本体の生成を小さなスタックで行い、検証器を通す。
fn deep(src: String) {
    let big = std::thread::Builder::new().stack_size(512 << 20);
    big.spawn(move || {
        let mut g = gen_src(&src);
        assert!(g.gen_.is_some(), "{}", g.dump());
        let n = stack_bytes();
        std::thread::scope(|s| {
            std::thread::Builder::new()
                .stack_size(n)
                .spawn_scoped(s, || {
                    let ds = g.gen_bodies().expect("bodies");
                    assert!(ds.is_empty(), "{ds:?}");
                })
                .unwrap()
                .join()
                .unwrap();
        });
        g.assert_verified();
    })
    .unwrap()
    .join()
    .unwrap();
}

fn module(body: &str) -> String {
    format!("module top;\n{body}\nendmodule\n")
}

/// 括弧・添字の入れ子は `max_nesting` (512) に数えられるので、その近くまで。
const N: usize = 500;

/// 左結合の連鎖は括弧なしで `max_expr_depth` (2048) の近くまで深くできる。
#[test]
fn deep_binary_expression() {
    let mut e = String::from("a");
    for k in 0..2000 {
        e.push_str(if k % 2 == 0 { " + a" } else { " * a" });
    }
    deep(module(&format!("integer a, r; initial r = {e};")));
}

#[test]
fn deep_conditional_with_calls() {
    // `?:` は右結合なので、偽の枝の連鎖は括弧なしで深くなる。
    let mut e = String::from("f(a)");
    for _ in 0..2000 {
        e = format!("c ? f(a) : {e}");
    }
    deep(module(&format!(
        "integer a, r; reg c; function integer f(input integer x); f = x; endfunction
         initial r = {e};"
    )));
}

#[test]
fn deep_logical_with_calls() {
    let mut e = String::from("f(a)");
    for _ in 0..N {
        e = format!("(c && {e})");
    }
    deep(module(&format!(
        "integer a; reg c, r; function f(input integer x); f = x; endfunction
         initial r = {e};"
    )));
}

#[test]
fn deep_index_expression() {
    let mut e = String::from("i");
    for _ in 0..N {
        e = format!("m[{e}]");
    }
    deep(module(&format!(
        "reg [3:0] m [0:15]; reg [3:0] i, r; initial r = {e};"
    )));
}

#[test]
fn deep_statement_nesting() {
    let d = 500;
    let mut s = String::from("r = r + 1;");
    for k in 0..d {
        s = match k % 4 {
            0 => format!("begin {s} end"),
            1 => format!("if (c) {s} else r = 0;"),
            2 => format!("while (c) {s}"),
            _ => format!("fork {s} join"),
        };
    }
    deep(module(&format!("integer r; reg c; initial {s}")));
}
