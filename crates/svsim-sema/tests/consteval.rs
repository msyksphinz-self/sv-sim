//! 定数評価 (受け入れ基準 B-3、test-plan TC47。IEEE 1800-2023 §11.2.1、§6.20、§13.4.3、§20.8.1、
//! plan.md §4.2)。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;
use svsim_logic::LogicVec;
use svsim_sema::consteval::{ConstValue, eval_const};
use svsim_sema::typeck::{Ctx, TyCx, TyOptions, typeck_expr};

/// モジュール `m` のパラメータ `n` の値と型。
fn param(cx: &mut TyCx<'_>, l: &Lowered, n: &str) -> (ConstValue, svsim_mir::VType) {
    let (d, _) = l.decl(l.module("m"), n);
    let v = cx.param_value(d);
    (v, cx.decl_type(d).vtype)
}

fn int_of(v: &ConstValue) -> i64 {
    v.to_i64().expect("integer")
}

/// §6.20.2: 型の無いパラメータは値の型 (32 ビット符号付き)。
#[test]
fn param_arith() {
    let l = lower("module m; parameter W = 8; parameter D = W * 2 - 1; endmodule");
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let (v, t) = param(cx, &l, "D");
        assert_eq!(int_of(&v), 15);
        assert_eq!(t, svsim_mir::VType::INTEGER);
        assert!(cx.diagnostics().is_empty());
    });
}

/// §6.20.2: 範囲付きのパラメータはその範囲 (符号なし)。値を切り詰める。切り詰めの警告 (SM0122) は lint の
/// ときだけ。
#[test]
fn param_range_truncates() {
    let l = lower("module m; parameter [3:0] P = 5'h1f; endmodule");
    with_typeck(&l, "m", |cx| {
        let (v, t) = param(cx, &l, "P");
        assert_eq!(int_of(&v), 15);
        assert_eq!(t, svsim_mir::VType::int(4, false, true));
        assert!(ty_codes(cx).is_empty());
    });
    with_typeck_opts(&l, "m", lint_opts(), |cx| {
        assert_eq!(ty_codes(cx), vec!["SM0122"]);
    });
}

/// §6.20.2: `signed` だけのパラメータは値の幅で符号付き。上書きの値は型付きのパラメータの型に変換する。
#[test]
fn param_signed_and_override() {
    let l = lower(
        "module m; parameter signed S = 4'hf; parameter [7:0] Q = 1; parameter R = 1; endmodule",
    );
    let md = l.module("m");
    let mut cx = TyCx::new(
        md,
        &l.interner,
        &svsim_sema::typeck::NoHier,
        TyOptions::default(),
    );
    let (q, _) = l.decl(md, "Q");
    let (r, _) = l.decl(md, "R");
    cx.set_param_override(q, ConstValue::int(LogicVec::from_u64(16, 0x1234), false));
    cx.set_param_override(r, ConstValue::Real(1.5));
    let (s, _) = l.decl(md, "S");
    assert_eq!(cx.decl_type(s).vtype, svsim_mir::VType::int(4, true, true));
    assert_eq!(int_of(&cx.param_value(s)), -1);
    assert_eq!(int_of(&cx.param_value(q)), 0x34);
    assert_eq!(cx.param_value(r), ConstValue::Real(1.5));
    assert_eq!(cx.decl_type(r).vtype, svsim_mir::VType::Real);
}

/// $clog2 (§20.8.1、V-10: `$clog2(0) = 0`)。
#[test]
fn clog2_values() {
    let l = lower(
        "module m; localparam L = $clog2(0), L1 = $clog2(1), L2 = $clog2(2), L3 = $clog2(3), \
         L256 = $clog2(256), L257 = $clog2(257); endmodule",
    );
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let got: Vec<i64> = ["L", "L1", "L2", "L3", "L256", "L257"]
            .iter()
            .map(|n| int_of(&param(cx, &l, n).0))
            .collect();
        assert_eq!(got, vec![0, 0, 1, 2, 8, 9]);
    });
}

/// $clog2 の引数に X/Z (§20.8.1 は結果を決めていない。暫定 [V-10]、VCS 確認 c10a): 定数式では
/// 警告 SM0124 を出して値は X。範囲に使えば別に SM0108。定数関数のループの中で何度評価しても
/// 警告は 1 個。実行時の式 (`initial` の中) は畳み込まないので警告しない (実行時は X)。
#[test]
fn clog2_unknown_v10() {
    let l = lower(
        "module m; localparam W = $clog2(8'bx), U = $clog2(4'b1z0), K = $clog2(8);\n\
         reg [7:0] r; initial r = $clog2(8'bx); endmodule",
    );
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let (w, _) = param(cx, &l, "W");
        assert!(w.as_logic().unwrap().0.has_unknown());
        let (u, _) = param(cx, &l, "U");
        assert!(u.as_logic().unwrap().0.has_unknown());
        assert_eq!(int_of(&param(cx, &l, "K").0), 3);
        assert_eq!(ty_codes(cx), vec!["SM0124", "SM0124"]);
        assert!(
            cx.diagnostics()
                .iter()
                .all(|d| d.severity == svsim_common::diag::Severity::Warning)
        );
    });
    let l = lower("module m; reg [$clog2(4'bx):0] q; endmodule");
    with_typeck(&l, "m", |cx| {
        assert_eq!(ty_codes(cx), vec!["SM0124", "SM0108"]);
    });
    let l = lower(
        "module m; function integer f(input integer n); integer i; begin f = 0;\n\
         for (i = 0; i < n; i = i + 1) f = $clog2(4'bx); end endfunction\n\
         localparam V = f(5); endmodule",
    );
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let _ = param(cx, &l, "V");
        assert_eq!(ty_codes(cx), vec!["SM0124"]);
    });
}

/// 範囲の式 (§7.4): `reg [W-1:0] r` は幅 8。X を含む範囲は SM0108。
#[test]
fn ranges() {
    let l = lower("module m; parameter W = 8; reg [W-1:0] r; reg [1'bx:0] q; endmodule");
    with_typeck(&l, "m", |cx| {
        let (d, _) = l.decl(l.module("m"), "r");
        assert_eq!(cx.decl_type(d).vtype.width(), Some(8));
        assert_eq!(ty_codes(cx), vec!["SM0108"]);
    });
}

/// 範囲は定数式でなければならない (§11.2.1)。
#[test]
fn range_not_constant() {
    let l = lower("module m; reg [3:0] a; reg [a:0] q; endmodule");
    with_typeck(&l, "m", |cx| assert_eq!(ty_codes(cx), vec!["SM0107"]));
}

const CLOG2F: &str = "function integer clog2f(input integer v); integer k; begin clog2f = 0; \
for (k = v - 1; k > 0; k = k >> 1) clog2f = clog2f + 1; end endfunction";

/// 定数関数 (§13.4.3)。
#[test]
fn constant_function_loop() {
    let l = lower(&format!(
        "module m; {CLOG2F} parameter C = clog2f(1000); endmodule"
    ));
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        assert_eq!(int_of(&param(cx, &l, "C").0), 10);
        assert!(cx.diagnostics().is_empty(), "{:?}", ty_codes(cx));
    });
}

const FACT: &str = "function automatic integer fact(input integer n); begin if (n <= 1) fact = 1; \
else fact = n * fact(n - 1); end endfunction";

/// 再帰の定数関数。
#[test]
fn constant_function_recursion() {
    let l = lower(&format!(
        "module m; {FACT} parameter F = fact(10); endmodule"
    ));
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        assert_eq!(int_of(&param(cx, &l, "F").0), 3628800)
    });
}

/// case・while・repeat・部分選択への代入・連結への代入 (§13.4.3)。
#[test]
fn constant_function_statements() {
    let src = "module m;
      function [7:0] f(input [3:0] x);
        reg [3:0] hi; integer n;
        begin
          case (x) 4'd1: f = 8'h11; 4'd2, 4'd3: f = 8'h23; default: f = 0; endcase
          n = 0; while (n < 3) n = n + 1;
          repeat (2) n = n + 10;
          if (x == 4'd9) begin f[7:4] = 4'ha; f[3:0] = n[3:0]; end
          if (x == 4'd8) {hi, f[3:0]} = 8'h5c;
          if (x == 4'd8) f[7:4] = hi;
        end
      endfunction
      localparam A = f(1), B = f(3), C = f(5), D = f(9), E = f(8);
      endmodule";
    let l = lower(src);
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let got: Vec<i64> = ["A", "B", "C", "D", "E"]
            .iter()
            .map(|n| int_of(&param(cx, &l, n).0))
            .collect();
        // D: n = 23 → n[3:0] = 7。E: 下位 0x0 (default) に連結の代入。
        assert_eq!(got, vec![0x11, 0x23, 0, 0xa7, 0x5c]);
        assert!(cx.diagnostics().is_empty(), "{:?}", ty_codes(cx));
    });
}

/// 無限ループは燃料で SM0110。
#[test]
fn fuel() {
    let l = lower(
        "module m; function integer f(input integer x); begin f = 0; while (1) f = f + 1; end \
         endfunction parameter P = f(0); endmodule",
    );
    with_typeck_opts(
        &l,
        "m",
        TyOptions {
            const_fuel: 10_000,
            ..TyOptions::default()
        },
        |cx| assert_eq!(ty_codes(cx), vec!["SM0110"]),
    );
}

/// 定数関数で使えない文 (タイミング制御は T10 が SM0016、モジュールの変数への代入は SM0108)。
#[test]
fn constant_function_non_local() {
    let l = lower(
        "module m; reg [3:0] g; function integer f(input integer x); begin g = 1; f = x; end \
         endfunction parameter P = f(0); endmodule",
    );
    with_typeck(&l, "m", |cx| assert_eq!(ty_codes(cx), vec!["SM0108"]));
}

/// 信号を読む関数は定数でない (SM0107)。
#[test]
fn constant_function_reads_signal() {
    let l = lower(
        "module m; reg [3:0] g; function integer f(input integer x); f = x + g; endfunction \
         parameter P = f(0); endmodule",
    );
    with_typeck(&l, "m", |cx| assert_eq!(ty_codes(cx), vec!["SM0107"]));
}

fn fact_depth_src(n: u32) -> String {
    format!("module m; {FACT} parameter F = fact({n}); endmodule")
}

/// `stack` バイトのスレッドで、深さ `n` の再帰の定数関数を型付け・評価する (lowering は別のスレッド)。
fn fact_depth(n: u32, stack: usize) -> Vec<&'static str> {
    let l = lower(&fact_depth_src(n));
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || {
            with_typeck(&l, "m", |cx| {
                let _ = param(cx, &l, "F");
                ty_codes(cx)
            })
        })
        .unwrap()
        .join()
        .unwrap()
}

/// 呼び出しの深さ: 上限ちょうど (既定 256) は 2 MiB のスレッドで通り、上限 + 1 は SM0109
/// (plan.md §4.2、R-7、Q-7、TC47)。
#[test]
fn call_depth_limit() {
    assert!(fact_depth(256, 2 << 20).is_empty());
    assert_eq!(fact_depth(257, 2 << 20), vec!["SM0109"]);
}

/// 実測用: `SVSIM_CE_STACK` バイトのスレッドで深さ 256 を評価する (溢れたらプロセスが落ちる)。
#[test]
#[ignore]
fn measure_consteval_stack() {
    let stack: usize = std::env::var("SVSIM_CE_STACK")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2 << 20);
    assert!(fact_depth(256, stack).is_empty());
}

/// consteval と svsim-logic の層 3 の照合 (TC47 の性質テスト): 決定的な乱数で作った 2 項演算の定数式
/// 1000 件。
#[test]
fn matches_logic_layer3() {
    let ops = ["+", "-", "*", "/", "%", "&", "|", "^", "<<", ">>"];
    let mut seed: u64 = 0x1234_5678_9abc_def0;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut decls = String::new();
    let mut want = Vec::new();
    for k in 0..1000 {
        let w1 = (next() % 70 + 1) as u32;
        let w2 = (next() % 70 + 1) as u32;
        let a = next() & if w1 >= 64 { u64::MAX } else { (1 << w1) - 1 };
        let b = next() & if w2 >= 64 { u64::MAX } else { (1 << w2) - 1 };
        let op = ops[(next() % ops.len() as u64) as usize];
        decls.push_str(&format!("localparam P{k} = {w1}'d{a} {op} {w2}'d{b};\n"));
        let x = LogicVec::from_u64(w1, a);
        let y = LogicVec::from_u64(w2, b);
        let r = match op {
            "<<" => x.shl(&y),
            ">>" => x.shr(&y),
            _ => {
                let w = w1.max(w2);
                let (x, y) = (x.resize(w, false), y.resize(w, false));
                match op {
                    "+" => x.add(&y),
                    "-" => x.sub(&y),
                    "*" => x.mul(&y),
                    "/" => x.div(&y, false),
                    "%" => x.rem(&y, false),
                    "&" => x.and(&y),
                    "|" => x.or(&y),
                    _ => x.xor(&y),
                }
            }
        };
        want.push(r);
    }
    let l = lower(&format!("module m;\n{decls}endmodule\n"));
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        for (k, w) in want.iter().enumerate() {
            let (v, _) = param(cx, &l, &format!("P{k}"));
            assert_eq!(v.as_logic().unwrap().0, *w, "P{k}");
        }
    });
}

/// TC47 の性質テストの拡張: 符号付き ('sb)、X/Z を含むオペランド、比較、`>>>`、`**` (§11.4、§11.8.1、
/// §11.8.2)。期待値は svsim-logic の層 3 で、規則どおりの幅・符号に揃えてから計算する。
#[test]
fn matches_logic_layer3_signed_xz() {
    let ops = ["+", "*", "&", "<", "==", "===", ">=", ">>>", "**", "/"];
    let mut seed: u64 = 0x0bad_cafe_1234_5678;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut decls = String::new();
    let mut want = Vec::new();
    for k in 0..1000 {
        let operand = |next: &mut dyn FnMut() -> u64| {
            let w = (next() % 40 + 1) as u32;
            let signed = next().is_multiple_of(2);
            let xz = next().is_multiple_of(4);
            let bits: String = (0..w)
                .map(|_| match next() % 16 {
                    0 if xz => 'x',
                    1 if xz => 'z',
                    n if n % 2 == 0 => '0',
                    _ => '1',
                })
                .collect();
            let lit = format!("{w}'{}b{bits}", if signed { "s" } else { "" });
            (lit, LogicVec::from_bits_str(&bits).unwrap(), signed)
        };
        let (la, a, sa) = operand(&mut next);
        let (lb, b, sb) = operand(&mut next);
        let op = ops[(next() % ops.len() as u64) as usize];
        decls.push_str(&format!("localparam P{k} = {la} {op} {lb};\n"));
        let (w1, w2) = (a.width(), b.width());
        let both = sa && sb;
        let r = match op {
            ">>>" => a.ashr(&b, sa),
            "**" => a.pow(sa, &b, sb),
            _ => {
                let w = w1.max(w2);
                let (x, y) = (a.resize(w, both), b.resize(w, both));
                match op {
                    "+" => x.add(&y),
                    "*" => x.mul(&y),
                    "&" => x.and(&y),
                    "/" => x.div(&y, both),
                    "<" => LogicVec::from(x.lt(&y, both)),
                    "==" => LogicVec::from(x.logic_eq(&y)),
                    "===" => LogicVec::from(svsim_logic::Logic::from(x.case_eq(&y))),
                    _ => LogicVec::from(x.ge(&y, both)),
                }
            }
        };
        want.push(r);
    }
    let l = lower(&format!("module m;\n{decls}endmodule\n"));
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        assert!(ty_codes(cx).is_empty(), "{:?}", ty_codes(cx));
        for (k, w) in want.iter().enumerate() {
            let (v, _) = param(cx, &l, &format!("P{k}"));
            assert_eq!(v.as_logic().unwrap().0, *w, "P{k}");
        }
    });
}

/// typeck_expr + eval_const を直接使う (エラボのパラメータの上書きの式と同じ使い方)。
#[test]
fn eval_expression_directly() {
    let l = lower("module m; parameter A = 3; initial $display(A ** 2 + 'sd1); endmodule");
    with_typeck(&l, "m", |cx| {
        let m = cx.module;
        let e = m
            .stmts
            .iter()
            .find_map(|s| match &s.kind {
                svsim_sema::hir::StmtKind::SysTask { args, .. } => args[0],
                _ => None,
            })
            .unwrap();
        let id = typeck_expr(cx, e, Ctx::SelfDetermined);
        assert_eq!(int_of(&eval_const(cx, id).unwrap()), 10);
    });
}

/// §5.7.1: 桁がマクロで分かれた数値は、つないだ綴りの値。桁として使えない部品はエラー (SM0036) で、
/// 黙って捨てない。
#[test]
fn split_based_literal_values_5_7_1() {
    for (src, want) in [
        (
            "`define W 8\nmodule m; parameter P = `W'hff; endmodule",
            255,
        ),
        (
            "`define V 1f\nmodule m; parameter P = 8'h`V; endmodule",
            0x1f,
        ),
        (
            "`define V 2e3\nmodule m; parameter P = 16'h`V; endmodule",
            0x2e3,
        ),
        (
            "`define B 'sh\nmodule m; parameter P = 8`B fe; endmodule",
            -2,
        ),
    ] {
        let l = lower(src);
        l.assert_clean();
        with_typeck(&l, "m", |cx| {
            assert_eq!(int_of(&param(cx, &l, "P").0), want, "{src}");
        });
    }
    lower("`define V 12\nmodule m; parameter P = 8'b`V; endmodule").assert_has("SM0036");
}

/// §11.7、§11.8.1: `$signed`/`$unsigned` の符号は定数でも残る。`?:` の結果の符号は選んだ枝でなく式の型。
#[test]
fn constant_signedness_11_8_1() {
    let l = lower(
        "module m; parameter [7:0] U = 8'hfe; parameter signed [7:0] S = 8'hfe;
         parameter integer A = $signed(U); parameter integer B = $unsigned(S);
         parameter integer C = 1 ? $signed(U) : U; parameter integer D = 1 ? $signed(U) : S;
         endmodule",
    );
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        for (n, want) in [("A", -2), ("B", 254), ("C", 254), ("D", -2)] {
            assert_eq!(int_of(&param(cx, &l, n).0), want, "{n}");
        }
    });
}
