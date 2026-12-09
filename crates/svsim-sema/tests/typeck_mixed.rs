//! 2 値 × 4 値の混在の型検査 (受け入れ基準 B-2、test-plan TC76、M1-TP Q-6。M0 plan §3.5.1、
//! IEEE 1800-2023 §6.11.2、§11.6.1、§11.8.2)。
//!
//! M1 の Verilog の型はすべて 4 値なので、宣言の型を [`TyCx::set_decl_type`] で 2 値に置き換えてから
//! 型付けする。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;
use svsim_mir::VType;
use svsim_sema::consteval::{ConstValue, eval_const};
use svsim_sema::typeck::{NoHier, TyCx, TyOptions, typeck_module};
use svsim_sema::types::DeclType;

/// `b8` = 2 値 8 ビット符号なし、`l8` = 4 値 8 ビット、`b16` = 2 値 16 ビット、`sb8` = 2 値 8 ビット符号付き、
/// `c` = 2 値 1 ビット、`rv` = 実数。
fn rows(stmts: &str) -> Vec<String> {
    let src = format!(
        "module m; reg [7:0] b8, l8; reg [15:0] b16; reg signed [7:0] sb8; reg c; real rv;\n\
         initial begin {stmts} end\nendmodule\n"
    );
    let l = lower(&src);
    l.assert_clean();
    let md = l.module("m");
    let mut cx = TyCx::new(md, &l.interner, &NoHier, TyOptions::default());
    for (n, t) in [
        ("b8", VType::int(8, false, false)),
        ("b16", VType::int(16, false, false)),
        ("sb8", VType::int(8, true, false)),
        ("c", VType::int(1, false, false)),
    ] {
        let (d, _) = l.decl(md, n);
        cx.set_decl_type(d, DeclType::scalar(t));
    }
    typeck_module(&mut cx);
    assert!(cx.diagnostics().is_empty(), "{:?}", ty_codes(&cx));
    stmt_roots(&cx)
        .into_iter()
        .map(|id| texpr_str(&cx, &l.interner, id))
        .collect()
}

fn check(stmt: &str, want: &str) {
    assert_eq!(rows(stmt), vec![want.to_owned()], "{stmt}");
}

/// M1: 2 値どうしは 2 値のまま (ToFourState なし)。
#[test]
fn m1_two_state_only() {
    check(
        "$display(b8 + b16);",
        "add:u16'(zext:u16'(b8:u8'), b16:u16')",
    );
}

/// M2: 4 値のオペランドがあれば 4 値で評価する (plan §4.3 手順 7)。
#[test]
fn m2_mixed_add_is_four_state() {
    check("$display(b8 + l8);", "add:u8(to4:u8(b8:u8'), l8:u8)");
}

/// M3: 4 値のシフト量で結果も 4 値 (M0 §3.5.1、V-9)。
#[test]
fn m3_shift_amount_four_state() {
    check(
        "$display(b8 << l8[2:0]);",
        "shl:u8(to4:u8(b8:u8'), sel0+3:u3(l8:u8))",
    );
}

/// M4: 選択の結果は元の値の 2/4 値 (2 値を X の添字で読むと 0。§11.5.1)。
#[test]
fn m4_select_keeps_two_state() {
    check(
        "$display(b8[l8[2:0]]);",
        "dsel+1:u1'(b8:u8', sel0+3:u3(l8:u8))",
    );
}

/// M5: 比較の中で 4 値 (§11.4.5)。
#[test]
fn m5_compare() {
    check("$display(b8 == l8);", "eq.u:u1(to4:u8(b8:u8'), l8:u8)");
}

/// M6: 2 値の左辺への代入で ToTwoState (§6.11.2)。
#[test]
fn m6_assign_to_two_state() {
    check("b8 = l8;", "to2:u8'(l8:u8)");
}

/// M7、M8: 伝わってきた型の符号で拡張 (plan v2.2 §4.3 手順 3)。
#[test]
fn m7_m8_extension_sign() {
    check(
        "b16 = sb8 + b8;",
        "add:u16'(zext:u16'(sb8:s8'), zext:u16'(b8:u8'))",
    );
    check("b16 = sb8;", "sext:s16'(sb8:s8')");
}

/// M9: `?:` の腕に 4 値があれば 4 値。
#[test]
fn m9_cond() {
    check(
        "$display(c ? b8 : l8);",
        "cond:u8(c:u1', to4:u8(b8:u8'), l8:u8)",
    );
}

/// M10: 実数との混在 (§11.8.2)。
#[test]
fn m10_real() {
    check(
        "$display(rv + b8);",
        "add:real(rv:real, u2real:real(b8:u8'))",
    );
}

/// M2 の値: `l8 = 8'bx` なら `b8 + l8` は全ビット X (4 値で評価する)。
#[test]
fn m2_value_all_x() {
    let l = lower(
        "module m; localparam [7:0] L = 8'bx; reg [7:0] b8; initial $display(b8 + L); endmodule",
    );
    let md = l.module("m");
    let mut cx = TyCx::new(md, &l.interner, &NoHier, TyOptions::default());
    let (d, _) = l.decl(md, "b8");
    cx.set_decl_type(d, DeclType::scalar(VType::int(8, false, false)));
    typeck_module(&mut cx);
    let r = stmt_roots(&cx)[0];
    assert_eq!(
        texpr_str(&cx, &l.interner, r),
        "add:u8(to4:u8(b8:u8'), c:u8)"
    );
    // b8 は信号なので定数ではない。同じ形の式を定数だけで作って値を確かめる。
    let l = lower(
        "module m; localparam [7:0] L = 8'bx, B = 8'd3; reg [7:0] y; initial y = B + L; endmodule",
    );
    let md = l.module("m");
    let mut cx = TyCx::new(md, &l.interner, &NoHier, TyOptions::default());
    typeck_module(&mut cx);
    let r = stmt_roots(&cx)[0];
    match eval_const(&cx, r).unwrap() {
        ConstValue::Int { v, .. } => assert_eq!(v.to_bits_string(), "xxxxxxxx"),
        o => panic!("{o:?}"),
    }
}

/// 値: X は ToTwoState で 0 になる (M6 の `l8 = 8'b1x0z_1100` → `8'b1000_1100`)。
#[test]
fn to_two_state_value() {
    let l = lower(
        "module m; localparam [7:0] L = 8'b1x0z_1100; reg [7:0] b8; initial b8 = L; endmodule",
    );
    let md = l.module("m");
    let mut cx = TyCx::new(md, &l.interner, &NoHier, TyOptions::default());
    let (d, _) = l.decl(md, "b8");
    cx.set_decl_type(d, DeclType::scalar(VType::int(8, false, false)));
    typeck_module(&mut cx);
    let r = stmt_roots(&cx)[0];
    match eval_const(&cx, r).unwrap() {
        ConstValue::Int { v, .. } => assert_eq!(v.to_bits_string(), "10001100"),
        o => panic!("{o:?}"),
    }
}
