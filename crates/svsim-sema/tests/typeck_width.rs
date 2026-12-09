//! 幅・符号のゴールド (受け入れ基準 B-2、test-plan TC45、IEEE 1800-2023 §11.6.1、§11.8.1、§11.8.2)。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;

const DECLS: &str = "reg [7:0] a, u8; reg [15:0] b; reg [3:0] c4; reg signed [7:0] sa; \
reg signed [3:0] sb; reg c; integer i, j; real r; reg [31:0] w32; reg signed [15:0] s16; \
reg [8:0] w9;";

/// 文 `stmts` (initial の中) の右辺・$display の引数を型付けして文字列にする。
fn rows(stmts: &str) -> (Vec<String>, Vec<&'static str>) {
    let src = format!("module m; {DECLS}\ninitial begin {stmts} end\nendmodule\n");
    let l = lower(&src);
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let v = stmt_roots(cx)
            .into_iter()
            .map(|id| texpr_str(cx, &l.interner, id))
            .collect();
        (v, ty_codes(cx))
    })
}

/// 1 行の検査: 文 `stmt` の (右辺・$display の引数の) 型付きの木が `want`。
fn check(stmt: &str, want: &str) {
    let (v, c) = rows(stmt);
    assert_eq!(v.len(), 1, "{stmt}");
    assert_eq!(v[0], want, "{stmt}");
    assert!(c.is_empty(), "{stmt}: {c:?}");
}

/// W1、W2: `+` は max(L(i), L(j))、代入では左辺の幅も入る (§11.6.1、§11.8.2)。
#[test]
fn w1_w2_add_width() {
    check("$display(a + b);", "add:u16(zext:u16(a:u8), b:u16)");
    check("w32 = a + b;", "add:u32(zext:u32(a:u8), zext:u32(b:u16))");
}

/// W3〜W5: 符号は文脈決定のオペランドがすべて符号付きのときだけ (§11.8.1)。拡張は伝わってきた型の符号
/// (§11.8.2、M1-TP Q-5)。
#[test]
fn w3_w5_sign_and_extension() {
    check(
        "s16 = sa + sb;",
        "add:s16(sext:s16(sa:s8), sext:s16(sb:s4))",
    );
    check("$display(sa + a);", "add:u8(sa:s8, a:u8)");
    check("s16 = sb + a;", "add:u16(zext:u16(sb:s4), zext:u16(a:u8))");
}

/// W6: 単項 `-`、`~` は L(i) (§11.6.1)。
#[test]
fn w6_unary() {
    check("$display(-a);", "minus:u8(a:u8)");
    check("$display(~a);", "bitnot:u8(a:u8)");
}

/// W7〜W12: 比較は 1 ビット符号なし。オペランドの拡張は比較の中だけ。両方が符号付きのときだけ符号付き
/// (§11.6.1、§11.8.1、§5.7.1)。
#[test]
fn w7_w12_compare() {
    check("$display(a == b);", "eq.u:u1(zext:u16(a:u8), b:u16)");
    check("u8 = a == b;", "zext:u8(eq.u:u1(zext:u16(a:u8), b:u16))");
    check("$display(sa < sb);", "lt.s:u1(sa:s8, sext:s8(sb:s4))");
    check("$display(sa < a);", "lt.u:u1(sa:s8, a:u8)");
    check("$display(sa < 0);", "lt.s:u1(sext:s32(sa:s8), c:s32)");
    check("$display(sa < 8'd0);", "lt.u:u1(sa:s8, c:u8)");
}

/// W13: `&&`、`!`、縮約のオペランドは自己決定 (§11.6.1)。
#[test]
fn w13_logical_reduction() {
    check("$display(a && b);", "land:u1(a:u8, b:u16)");
    check("$display(!a);", "lnot:u1(a:u8)");
    check("$display(&a);", "rand:u1(a:u8)");
}

/// W14: シフトとべきの右は自己決定、左は文脈決定 (§11.6.1、§11.4.10)。
#[test]
fn w14_shift_pow() {
    check("b = a << sb;", "shl:u16(zext:u16(a:u8), sb:s4)");
    check("b = a ** sb;", "pow:u16(zext:u16(a:u8), sb:s4)");
    check("b = sa >>> c4;", "ashr:s16(sext:s16(sa:s8), c4:u4)");
}

/// W15: `?:` の条件は自己決定 (§11.6.1)。
#[test]
fn w15_cond() {
    check(
        "$display(c ? a : b);",
        "cond:u16(c:u1, zext:u16(a:u8), b:u16)",
    );
}

/// W16〜W18: 連結・複製の要素は自己決定、結果は符号なし。回数 0 の複製は連結の中で無視
/// (§11.4.12、§11.4.12.1、R-32)。
#[test]
fn w16_w18_concat_repl() {
    check("w32 = {a, sb};", "zext:u32(cat:u12(a:u8, sb:s4))");
    check("$display({2{a, c4}});", "rep2:u24(a:u8, c4:u4)");
    check("$display({b, {0{a}}});", "cat:u16(b:u16)");
}

/// W19: 回数 0 の複製の単独使用、連結全体が幅 0、負の回数、X の回数は SM0105 (§11.4.12.1、R-32)。
#[test]
fn w19_bad_replication() {
    for (stmt, code) in [
        ("$display({0{a}});", "SM0105"),
        ("$display({ {0{a}} });", "SM0105"),
        ("$display({-1{a}});", "SM0105"),
        ("$display({1'bx{a}});", "SM0105"),
        ("$display({i{a}});", "SM0107"),
        ("$display(a + {0{a}});", "SM0105"),
    ] {
        let (_, c) = rows(stmt);
        assert_eq!(c, vec![code], "{stmt}");
    }
}

/// W20〜W23: サイズなしの 10 進は 32 ビット符号付き、基数付きサイズなしは符号なし 32 (§5.7.1)。
#[test]
fn w20_w23_literals() {
    check("$display(a + 1);", "add:u32(zext:u32(a:u8), c:s32)");
    check("$display(sa + 1);", "add:s32(sext:s32(sa:s8), c:s32)");
    check("$display(sa + 1'b1);", "add:u8(sa:s8, zext:u8(c:u1))");
    check("$display(a + 'hF);", "add:u32(zext:u32(a:u8), c:u32)");
}

/// W24: `$signed`/`$unsigned` (§11.7)。
#[test]
fn w24_signed_unsigned() {
    check("$display($signed(a));", "$signed:s8(a:u8)");
    check("$display($unsigned(sa));", "$unsigned:u8(sa:s8)");
}

/// W25〜W28: 実数の混在。整数の部分木は自己決定で評価してから実数へ (§11.8.2 の例外、R-13)。
#[test]
fn w25_w28_real_exception() {
    check("$display(i / j);", "div:s32(i:s32, j:s32)");
    check(
        "$display((i / j) + 2.0);",
        "add:real(s2real:real(div:s32(i:s32, j:s32)), c:real)",
    );
    check(
        "$display((a + u8) * 2.0);",
        "mul:real(u2real:real(add:u8(a:u8, u8:u8)), c:real)",
    );
    check(
        "$display(a + u8 * 2.0);",
        "add:real(u2real:real(a:u8), mul:real(u2real:real(u8:u8), c:real))",
    );
}

/// W29、W30: 実数と整数の代入 (§6.12.1)。
#[test]
fn w29_w30_real_assign() {
    check("i = r;", "real2int:s32(r:real)");
    check("r = a;", "u2real:real(a:u8)");
    check("r = sa;", "s2real:real(sa:s8)");
}

/// W31〜W34: 代入の左辺の幅で加算・シフトの幅が決まる (§11.6.1)。符号の拡張 (§11.8.2、Q-5)。
#[test]
fn w31_w34_assign_context() {
    check("u8 = a + a;", "add:u8(a:u8, a:u8)");
    check("w9 = a + a;", "add:u9(zext:u9(a:u8), zext:u9(a:u8))");
    check("w32 = a + a;", "add:u32(zext:u32(a:u8), zext:u32(a:u8))");
    check("u8 = (a + a) >> 1;", "shr:u8(add:u8(a:u8, a:u8), c:s32)");
    check(
        "w9 = (a + a) >> 1;",
        "shr:u9(add:u9(zext:u9(a:u8), zext:u9(a:u8)), c:s32)",
    );
    check("b = sa;", "sext:s16(sa:s8)");
    check("b = sa + u8;", "add:u16(zext:u16(sa:s8), zext:u16(u8:u8))");
    check("b = {sa};", "zext:u16(cat:u8(sa:s8))");
}

/// 代入の切り詰めは `trunc` (§11.6.1、手順 5)。警告 SM0122 は lint のときだけ (VCS 互換)。
#[test]
fn assign_truncation_node() {
    let (v, c) = rows("c4 = a;");
    assert_eq!(v, vec!["trunc:u4(a:u8)"]);
    assert!(c.is_empty(), "{c:?}");
    let lint = |stmt: &str| {
        let l = lower(&format!(
            "module m; {DECLS}\ninitial begin {stmt} end\nendmodule\n"
        ));
        with_typeck_opts(&l, "m", lint_opts(), |cx| ty_codes(cx))
    };
    assert_eq!(lint("c4 = a;"), vec!["SM0122"]);
    // 演算を含む右辺は警告しない (暫定)。
    assert!(lint("c4 = c4 + 1;").is_empty());
}

/// W29〜W34 の値 (定数で同じ式を作り、consteval で評価する)。
#[test]
fn w29_w34_values() {
    use svsim_sema::consteval::{ConstValue, eval_const};
    let src = "module m;
        localparam [7:0] A = 8'hff; localparam signed [7:0] SA = -1; localparam [7:0] U = 0;
        localparam real R = 2.5; localparam real RN = -2.5;
        reg [7:0] u8; reg [8:0] w9; reg [31:0] w32; reg [15:0] b; integer i;
        initial begin
          u8 = A + A; w9 = A + A; w32 = A + A; u8 = (A + A) >> 1; w9 = (A + A) >> 1;
          b = SA; b = SA + U; b = {SA}; i = R; i = RN;
        end
        endmodule";
    let l = lower(src);
    l.assert_clean();
    let want = [
        "11111110",
        "111111110",
        "00000000000000000000000111111110",
        "01111111",
        "011111111",
        "1111111111111111",
        "0000000011111111",
        "0000000011111111",
        "00000000000000000000000000000011",
        "11111111111111111111111111111101",
    ];
    with_typeck(&l, "m", |cx| {
        let roots = stmt_roots(cx);
        assert_eq!(roots.len(), want.len());
        for (r, w) in roots.iter().zip(want) {
            match eval_const(cx, *r).unwrap() {
                ConstValue::Int { v, .. } => assert_eq!(v.to_bits_string(), w),
                other => panic!("{other:?}"),
            }
        }
    });
}
