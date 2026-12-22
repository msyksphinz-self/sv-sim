//! 型検査の診断・選択・`effects`・文の検査 (M1-T11、test-plan TC46、TC61、IEEE 1800-2023 §5.7.1、
//! §11.5.1、§12.5、§21.2.1)。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;

/// `decls` と initial の中の `stmts` のモジュールを型付けし、(右辺の木、型検査の診断) を返す。
fn run(decls: &str, stmts: &str) -> (Vec<String>, Vec<&'static str>) {
    let src = format!("module m; {decls}\ninitial begin {stmts} end\nendmodule\n");
    let l = lower(&src);
    assert!(l.errors().is_empty(), "{}", l.dump_diags());
    with_typeck(&l, "m", |cx| {
        let v = stmt_roots(cx)
            .into_iter()
            .map(|id| texpr_str(cx, &l.interner, id))
            .collect();
        (v, ty_codes(cx))
    })
}

fn codes(decls: &str, stmts: &str) -> Vec<&'static str> {
    run(decls, stmts).1
}

// ---- リテラル (§5.7.1、V-11、V-18、MAX_WIDTH) ----

/// サイズ付きリテラルの切り詰めは警告 SM0120 (暫定 [V-18])。0 だけが落ちるものは警告しない。
#[test]
fn literal_truncation_v18() {
    assert_eq!(codes("reg [7:0] a;", "a = 4'hff;"), vec!["SM0120"]);
    assert!(codes("reg [7:0] a;", "a = 4'o17; a = 8'h0ff;").is_empty());
}

/// サイズなしリテラルが 32 ビットを超えたら警告 SM0121 (暫定 [V-11])。
#[test]
fn unsized_wide_v11() {
    let (v, c) = run("reg [63:0] a;", "a = 'h1_0000_0000;");
    assert_eq!(c, vec!["SM0121"]);
    assert_eq!(v, vec!["zext:u64(c:u33)"]);
}

/// 幅 > MAX_WIDTH (2^24) のリテラル、サイズ 0 は SM0106 (持ち越し作業)。
#[test]
fn literal_too_wide() {
    assert_eq!(codes("reg a;", "a = 16777217'h0;"), vec!["SM0106"]);
    assert_eq!(codes("reg a;", "a = 0'h0;"), vec!["SM0106"]);
    assert!(codes("reg a;", "a = 16777216'h0;").is_empty());
}

/// 宣言の幅 > MAX_WIDTH は SM0106。
#[test]
fn decl_too_wide() {
    assert_eq!(codes("reg [16777216:0] a;", ""), vec!["SM0106"]);
}

/// §11.5.1: スカラのビット選択・部分選択は誤り (読みも書きも。配列の要素がスカラのときも)。実数 (§6.12) も同じ。
/// 範囲 `[0:0]` のベクタ、`integer`・`time`、型の無いパラメータ (§6.20.2) は選択できる。
#[test]
fn scalar_select_11_5_1() {
    let d = "reg s, t; reg sa [1:0]; reg [0:0] v; integer i; time tm; real x; real xa [1:0]; \
             parameter P = 1'b1; wire w;";
    for bad in [
        "t = s[0];",
        "t = s[0:0];",
        "t = s[0+:1];",
        "t = s[0-:1];",
        "t = s[i];",
        "t = w[0];",
        "s[0] = t;",
        "s[0:0] = t;",
        "s[i] <= t;",
        "t = sa[0][0];",
        "sa[1][0+:1] = t;",
        "t = x[0];",
        "t = x[1:0];",
        "x[0] = t;",
        "t = xa[0][1];",
        "xa[0][1] = t;",
    ] {
        assert_eq!(codes(d, bad), vec!["SM0104"], "{bad}");
    }
    for ok in [
        "t = v[0];",
        "v[0:0] = t;",
        "t = sa[1];",
        "t = i[3];",
        "t = tm[63];",
        "t = P[0];",
        "x = xa[1];",
    ] {
        assert!(codes(d, ok).is_empty(), "{ok}");
    }
    // 宣言が誤りなら、選択の誤りは重ねない。
    assert_eq!(
        codes("reg [16777216:0] a; reg b;", "b = a[0];"),
        vec!["SM0106"]
    );
}

/// 最左が x/z のサイズなしリテラルは文脈の幅まで x/z で広がる (§5.7.1)。
#[test]
fn unsized_xz_extends() {
    use svsim_sema::consteval::{ConstValue, eval_const};
    let l = lower("module m; reg [39:0] a; initial a = 'hx; endmodule");
    with_typeck(&l, "m", |cx| {
        let r = stmt_roots(cx)[0];
        match eval_const(cx, r).unwrap() {
            ConstValue::Int { v, .. } => assert_eq!(v.to_bits_string(), "x".repeat(40)),
            o => panic!("{o:?}"),
        }
    });
}

// ---- 実数・イベントの誤り (§11.4 表 11-1、§6.12、§9.4.2) ----

#[test]
fn real_operator_errors() {
    let d = "real r; reg [7:0] a;";
    assert_eq!(codes(d, "a = r % 2;"), vec!["SM0101"]);
    assert_eq!(codes(d, "a = r & a;"), vec!["SM0101"]);
    assert_eq!(codes(d, "a = r << 1;"), vec!["SM0101"]);
    assert_eq!(codes(d, "a = ~r;"), vec!["SM0101"]);
    assert_eq!(codes(d, "a = &r;"), vec!["SM0101"]);
    assert_eq!(codes(d, "a = {r};"), vec!["SM0101"]);
    assert_eq!(codes(d, "a = r === 1.0;"), vec!["SM0101"]);
    assert!(
        codes(
            d,
            "a = r == 1.0; a = r < 2; a = !r; a = r && a; r = r ** 2;"
        )
        .is_empty()
    );
}

/// 実数のビット選択 (sv-tests `6.12--real_bit_select*`)、実数のエッジ (`6.12--real_edge`)。
#[test]
fn real_select_and_edge() {
    assert_eq!(codes("real r; reg a;", "a = r[0];"), vec!["SM0104"]);
    assert_eq!(
        codes("real r; reg a;", "@(posedge r) a = 1;"),
        vec!["SM0112"]
    );
    assert!(codes("real r; reg a;", "@(r) a = 1;").is_empty());
}

#[test]
fn event_misuse() {
    assert_eq!(codes("event e; reg [7:0] a;", "a = e + 1;"), vec!["SM0102"]);
    assert_eq!(
        codes("event e; reg a;", "@(posedge e) a = 1;"),
        vec!["SM0112"]
    );
    assert!(codes("event e; reg a;", "@(e) a = 1; -> e;").is_empty());
}

#[test]
fn array_needs_index() {
    assert_eq!(
        codes("reg [7:0] mem [0:3]; reg [7:0] a;", "a = mem;"),
        vec!["SM0102"]
    );
    assert!(
        codes(
            "reg [7:0] mem [0:3]; reg [7:0] a;",
            "a = mem[1]; $readmemh(\"f\", mem);"
        )
        .is_empty()
    );
    assert_eq!(
        codes("reg [7:0] a;", "$readmemh(\"f\", a);"),
        vec!["SM0102"]
    );
}

// ---- 選択 (§11.5.1) ----

/// ビット位置は LSB を 0 に正規化する。
#[test]
fn selects_normalized() {
    let d = "reg [7:0] d; reg [0:7] u; reg [10:3] o; reg [7:0] mem [1:4]; integer i; reg [3:0] r4; reg r1;";
    let (v, c) = run(
        d,
        "r1 = d[3]; r1 = u[3]; r1 = o[3]; r4 = d[5:2]; r4 = u[2:5]; r4 = o[6:3]; \
         r4 = d[2+:4]; r4 = u[2+:4]; r4 = d[5-:4]; r4 = u[5-:4]; r1 = mem[2][7];",
    );
    assert!(c.is_empty(), "{c:?}");
    assert_eq!(
        v,
        vec![
            "sel3+1:u1(d:u8)",
            "sel4+1:u1(u:u8)",
            "sel0+1:u1(o:u8)",
            "sel2+4:u4(d:u8)",
            "sel2+4:u4(u:u8)",
            "sel0+4:u4(o:u8)",
            "sel2+4:u4(d:u8)",
            "sel2+4:u4(u:u8)",
            "sel2+4:u4(d:u8)",
            "sel2+4:u4(u:u8)",
            "sel7+1:u1(elem:u8(mem:u8, c:s32))",
        ]
    );
}

/// 動的な添字: 降順で右が 0 なら添字そのもの、それ以外は符号付きで位置を計算する。
#[test]
fn dynamic_selects() {
    let d = "reg [7:0] d; reg [0:7] u; reg [10:3] o; reg [2:0] i; reg r1; reg [3:0] r4;";
    let (v, c) = run(d, "r1 = d[i]; r1 = u[i]; r1 = o[i]; r4 = d[i+:4];");
    assert!(c.is_empty(), "{c:?}");
    assert_eq!(
        v,
        vec![
            "dsel+1:u1(d:u8, i:u3)",
            "dsel+1:u1(u:u8, sub:s66(c:s66, zext:s66(i:u3)))",
            "dsel+1:u1(o:u8, add:s66(zext:s66(i:u3), c:s66))",
            "dsel+4:u4(d:u8, i:u3)",
        ]
    );
}

#[test]
fn select_errors() {
    let d = "reg [7:0] d; reg [0:7] u; reg [3:0] r4; integer i; reg r1;";
    assert_eq!(codes(d, "r4 = d[2:5];"), vec!["SM0104"]);
    assert_eq!(codes(d, "r4 = u[5:2];"), vec!["SM0104"]);
    assert_eq!(codes(d, "r4 = d[i:0];"), vec!["SM0104"]);
    assert_eq!(codes(d, "r4 = d[0+:i];"), vec!["SM0104"]);
    assert_eq!(codes(d, "r1 = d[1][0];"), vec!["SM0104"]);
    assert_eq!(codes(d, "r4 = d[1'bx:0];"), vec!["SM0108"]);
}

// ---- effects (N-3、TC46) ----

#[test]
fn effects_flag() {
    let src = "module m; reg [31:0] y; integer s; reg c;
        function integer f(input integer x); f = x; endfunction
        initial begin y = c ? $random(s) : 0; y = $time; y = c ? f(1) : 0; y = c ? 1 : 2;
        y = c && $random; end endmodule";
    let l = lower(src);
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let e: Vec<bool> = stmt_roots(cx)
            .iter()
            .map(|r| cx.texpr(*r).effects)
            .collect();
        // 先頭は関数の本体の `f = x`。
        assert_eq!(e, vec![false, true, false, true, false, true]);
    });
}

// ---- 呼び出し (§13.5) ----

#[test]
fn call_arg_count() {
    let d = "reg [7:0] a; function [7:0] f(input [7:0] x, input [7:0] y); f = x; endfunction \
             task t(input [7:0] x); a = x; endtask";
    assert_eq!(codes(d, "a = f(1);"), vec!["SM0103"]);
    assert_eq!(codes(d, "t(1, 2);"), vec!["SM0103"]);
    let (v, c) = run(d, "a = f(a, 4'd1);");
    assert!(c.is_empty(), "{c:?}");
    // 先頭の 2 つは関数・タスクの本体の代入。
    assert_eq!(v[2], "call:u8(a:u8, zext:u8(c:u4))");
}

// ---- 文 (§12.5、§21.2.1、§23.2.2.1) ----

/// case の式と項目は最大の幅に揃える (§12.5)。
#[test]
fn case_unified_width() {
    let src = "module m; reg [3:0] s; reg [7:0] y; initial case (s) 8'd1: y = 0; 2'd2: y = 1; endcase endmodule";
    let l = lower(src);
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let m = cx.module;
        let (sel, labels) = m
            .stmts
            .iter()
            .find_map(|s| match &s.kind {
                svsim_sema::hir::StmtKind::Case { sel, items, .. } => Some((
                    *sel,
                    items
                        .iter()
                        .flat_map(|i| i.labels.clone())
                        .collect::<Vec<_>>(),
                )),
                _ => None,
            })
            .unwrap();
        let p = |e| texpr_str(cx, &l.interner, cx.root(e).unwrap());
        assert_eq!(p(sel), "zext:u8(s:u4)");
        assert_eq!(p(labels[0]), "c:u8");
        assert_eq!(p(labels[1]), "zext:u8(c:u2)");
    });
}

/// 書式と引数の不一致は SM0113 (暫定でエラー)、まだ実行しない変換は UN0218。`%v` (§21.2.1.5) は
/// M2 で実行するので UN0218 にしない (M2-T5、m-23、M2 test-plan TC43 #18)。
#[test]
fn format_checks() {
    let d = "reg [7:0] a; reg [8*8:1] s;";
    assert_eq!(codes(d, "$display(\"%d %d\", a);"), vec!["SM0113"]);
    assert_eq!(codes(d, "$display(\"%q\", a);"), vec!["SM0113"]);
    assert!(codes(d, "$display(\"%v\", a);").is_empty());
    assert_eq!(codes(d, "$display(\"%u\", a);"), vec!["UN0218"]);
    assert_eq!(codes(d, "$display(\"%v %z\", a, a);"), vec!["UN0218"]);
    assert!(
        codes(
            d,
            "$display(\"%d %h\", a, a); $display(a); $sformat(s, \"%d\", a); $sformat(s, s, a);"
        )
        .is_empty()
    );
}

/// 非 ANSI のポートとネット・変数の宣言の範囲の違い (§23.2.2.1)。
#[test]
fn port_range_mismatch() {
    let l = lower("module m(q); output [7:0] q; reg [3:0] q; endmodule");
    with_typeck(&l, "m", |cx| assert_eq!(ty_codes(cx), vec!["SM0111"]));
    let l = lower("module m(q); output [7:0] q; reg [7:0] q; endmodule");
    with_typeck(&l, "m", |cx| assert!(ty_codes(cx).is_empty()));
    // 片方だけの範囲はその範囲 (暫定)。
    let l = lower("module m(q); output [7:0] q; reg q; endmodule");
    with_typeck(&l, "m", |cx| {
        let (d, _) = l.decl(l.module("m"), "q");
        assert_eq!(cx.decl_type(d).vtype.width(), Some(8));
    });
}

/// 連続代入と宣言の初期値・ネット宣言の代入 (§10.3)。
#[test]
fn module_level_assigns() {
    let l = lower(
        "module m; reg [3:0] a; wire [7:0] w; assign w = a + 1; wire [3:0] v = a; reg [7:0] r = 8'hff; endmodule",
    );
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        assert!(ty_codes(cx).is_empty());
        let m = cx.module;
        let rhs = m.cont_assigns[0].rhs;
        assert_eq!(
            texpr_str(cx, &l.interner, cx.root(rhs).unwrap()),
            "trunc:u8(add:u32(zext:u32(a:u4), c:s32))"
        );
    });
}

/// 親の側のポート接続 (§23.3.3): 入力は代入と同じ変換、幅の違いは警告 SM0123 (サイズなしのリテラルは除く)。
#[test]
fn port_connection_helper() {
    use svsim_mir::VType;
    use svsim_sema::hir::{Conns, PortDir};
    use svsim_sema::typeck::typeck_port_conn;
    let l = lower(
        "module s(input [7:0] x, input [7:0] y, output [7:0] z); assign z = x; endmodule
         module m; reg [3:0] a; wire [15:0] w; s u(a, 0, w); endmodule",
    );
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let Conns::Ordered(c) = cx.module.instances[0].ports.clone() else {
            panic!()
        };
        let p8 = VType::int(8, false, true);
        let x = typeck_port_conn(cx, c[0].unwrap(), p8, PortDir::Input);
        let y = typeck_port_conn(cx, c[1].unwrap(), p8, PortDir::Input);
        let z = typeck_port_conn(cx, c[2].unwrap(), p8, PortDir::Output);
        assert_eq!(texpr_str(cx, &l.interner, x), "zext:u8(a:u4)");
        assert_eq!(texpr_str(cx, &l.interner, y), "trunc:s8(c:s32)");
        assert_eq!(texpr_str(cx, &l.interner, z), "w:u16");
        assert_eq!(ty_codes(cx), vec!["SM0123", "SM0123"]);
    });
}
