//! 条件コンパイル `` `ifdef``/`` `ifndef``/`` `elsif``/`` `else``/`` `endif`` (IEEE 1800-2023 §22.6)。

mod common;
use common::*;

use svsim_syntax::trivia::TriviaKind;

/// §22.6: `` `ifdef A x `elsif B y `else z `endif`` の 4 通り。
#[test]
fn ifdef_elsif_else_22_6() {
    let body = "`ifdef A x `elsif B y `else z `endif\n";
    assert_eq!(ok(&format!("`define A\n`define B\n{body}")), "x");
    assert_eq!(ok(&format!("`define A\n{body}")), "x");
    assert_eq!(ok(&format!("`define B\n{body}")), "y");
    assert_eq!(ok(body), "z");
}

/// §22.6: `` `ifndef``。
#[test]
fn ifndef_22_6() {
    let body = "`ifndef A x `else y `endif\n";
    assert_eq!(ok(body), "x");
    assert_eq!(ok(&format!("`define A\n{body}")), "y");
    assert_eq!(ok("`ifndef A a `elsif B b `else c `endif\n"), "a");
}

/// §22.6: 入れ子 (sv-tests 22.6--ifdef-chained-nested、22.6--ifdef-nested)。外側が偽なら内側の
/// `` `define`` も無効。
#[test]
fn nested_22_6() {
    let src = "`ifdef first_block\n  `ifndef second_nest\n    a1\n  `else\n    a2\n  `endif\n\
               `elsif second_block\n  b\n`else\n  `ifndef last_result\n    c1\n  `elsif real_last\n    c2\n  `else\n    c3\n  `endif\n`endif\n";
    assert_eq!(ok(src), "c1");
    assert_eq!(ok(&format!("`define first_block\n{src}")), "a1");
    assert_eq!(
        ok(&format!("`define first_block\n`define second_nest\n{src}")),
        "a2"
    );
    assert_eq!(ok(&format!("`define second_block\n{src}")), "b");
    assert_eq!(
        ok(&format!("`define last_result\n`define real_last\n{src}")),
        "c2"
    );
    assert_eq!(ok(&format!("`define last_result\n{src}")), "c3");
    // 偽の区間の `define は処理しない
    assert_eq!(
        ok("`ifdef NO\n`define X 1\n`endif\n`ifdef X yes `else no `endif\n"),
        "no"
    );
    // 3 段
    assert_eq!(
        ok("`define A\n`define B\n`ifdef A `ifdef B `ifdef C x `else y `endif `endif `endif\n"),
        "y"
    );
}

/// §22.6: 偽の区間の中の未定義のマクロや不正なトークンは診断しない。無効テキストのトリビアになる。
#[test]
fn disabled_text_22_6() {
    let r = pp("`ifdef NO\n  `UNDEFINED junk ' \" # \x01\n`endif\nok\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "ok");
    r.assert_lossless();
    let ts = &r.outs[0].tokens;
    assert!(
        ts.trivia()
            .iter()
            .any(|t| t.kind == TriviaKind::DisabledText)
    );
    // 無効テキストは 1 個にまとまる
    assert_eq!(
        ts.trivia()
            .iter()
            .filter(|t| t.kind == TriviaKind::DisabledText)
            .count(),
        1
    );
}

/// §22.6: `` `endif`` の不足 (位置は対応する `` `ifdef``)、余分な `` `endif``、`` `else`` の後の `` `elsif``。
#[test]
fn unbalanced_22_6() {
    let r = pp("x\n`ifdef A\ny\n");
    assert_eq!(r.errors(), ["PP0012"]);
    let sp = r.diags[0].primary_span().unwrap();
    assert_eq!(r.sm.snippet(sp), b"`ifdef");
    r.assert_lossless();
    assert_eq!(pp("`endif\n").errors(), ["PP0011"]);
    assert_eq!(pp("`else\n").errors(), ["PP0011"]);
    assert_eq!(pp("`elsif A\n").errors(), ["PP0011"]);
    assert_eq!(pp("`ifdef A `else `elsif B `endif\n").errors(), ["PP0013"]);
    assert_eq!(pp("`ifdef A `else `else `endif\n").errors(), ["PP0013"]);
    assert_eq!(pp("`ifdef\n`endif\n").errors(), ["PP0014"]);
    // 偽の区間の中の不正な入れ子は、外側の区間が有効な場合だけ診断する
    assert!(
        pp("`ifdef A `ifdef B `else `else `endif `endif\n")
            .codes()
            .is_empty()
    );
}

/// §22.6 (1800-2023): 括弧付きの式は構文だけ読み、`UN` 診断を出して偽として扱う (plan.md R-15)。
#[test]
fn ifdef_expression_unsupported_22_6() {
    let r = pp("`define A\n`define B\n`ifdef (A && B) x `else y `endif\n");
    assert_eq!(r.errors(), ["UN0100"]);
    assert_eq!(r.out(), "y");
    r.assert_lossless();
    let r = pp("`ifdef (!A || (B -> C) <-> D) x `elsif (A) y `endif z\n");
    assert_eq!(r.errors(), ["UN0100", "UN0100"]);
    assert_eq!(r.out(), "z");
    // 形の誤り
    assert_eq!(pp("`ifdef (A &&) x `endif\n").errors(), ["PP0014"]);
    assert_eq!(pp("`ifdef (A x `endif\n").errors()[0], "PP0014");
    // 偽の区間の中の式は診断しない
    assert!(
        pp("`ifdef NO `ifdef (A && B) x `endif `endif\n")
            .codes()
            .is_empty()
    );
}

/// §22.6: マクロの使用は条件の名前にならない (名前は展開しない)。
#[test]
fn ifdef_name_not_expanded_22_6() {
    assert_eq!(ok("`define N X\n`ifdef N a `else b `endif\n"), "a");
}
