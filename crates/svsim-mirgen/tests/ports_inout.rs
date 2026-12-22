//! M2-TC36・TC42 (M2-T14b): `inout` のコラプスと静的な別名、両側がネットの入力・出力の別名 (U-5 の案 (a))
//! (IEEE 1800-2023 §23.3.3、M2 plan.md §4.5)。期待値は test-plan の表から。

mod design_util;

use design_util::*;
use svsim_common::diag::Severity;

fn first_lines(src: &str, n: usize) -> Vec<String> {
    let g = gen_full(src);
    g.assert_verified();
    let (out, _) = run_design(&g, &[]);
    out.lines().take(n).map(str::to_owned).collect()
}

/// どの段階かによらず、エラーのコード。
fn codes(src: &str) -> Vec<&'static str> {
    let g = gen_src(src);
    assert!(g.gen_.is_none(), "{src}");
    g.front_diags
        .iter()
        .chain(&g.gen_diags)
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.code.map_or("-", |c| c.0))
        .collect()
}

/// TC36 の 1・8: 同じ形の単純な名前は 2 段の階層でも 1 つの格納にまとまる。どの階層のドライバも全員に見える。
#[test]
fn tc36_1_8_simple_names_collapse_through_the_hierarchy() {
    let src = "module dev(inout [7:0] d); assign d = 8'bzzzz_zz01; endmodule\n\
               module mid(inout [7:0] m); dev x(.d(m)); assign m = 8'bzz10_zzzz; endmodule\n\
               module top; wire [7:0] bus; assign bus = 8'b11zz_zzzz; mid u(.m(bus));\n\
                 initial #1 $display(\"%b %b %b\", bus, u.m, u.x.d); endmodule\n";
    let g = gen_full(src);
    g.assert_verified();
    let s = g.sig("top", "bus");
    assert_eq!(s, g.sig("top.u", "m"));
    assert_eq!(s, g.sig("top.u.x", "d"));
    assert_eq!(g.d().signals[s].aliases.len(), 2);
    assert_eq!(first_lines(src, 1), ["1110zz01 1110zz01 1110zz01"]);
}

/// TC36 の 2: `.sda(bus[0])` は静的な別名 (1 つの単位の 2 つのメンバ)。子の pullup はプルアップの強さのまま届く。
#[test]
fn tc36_2_open_drain_through_a_bit_select() {
    let src = "module dev(inout sda); pullup (sda); endmodule\n\
               module top; wire [1:0] bus; reg d; dev u(.sda(bus[0]));\n\
                 assign (strong0, highz1) bus[0] = d;\n\
                 initial begin d = 1; #1 $display(\"%b %b\", bus, u.sda);\n\
                   d = 0; #1 $display(\"%b %b\", bus, u.sda); end endmodule\n";
    let g = gen_full(src);
    let (a, b) = (g.sig("top", "bus"), g.sig("top.u", "sda"));
    assert_ne!(a, b);
    let t = &g.d().nets;
    let u = t.units.iter().next().unwrap();
    let mut m: Vec<_> = t.members[u.members.start as usize..u.members.end as usize]
        .iter()
        .map(|m| (m.sig, m.bit_lo))
        .collect();
    m.sort_unstable();
    let mut want = vec![(a, 0), (b, 0)];
    want.sort_unstable();
    assert_eq!(m, want);
    assert_eq!(first_lines(src, 2), ["z1 1", "z0 0"]);
}

/// TC36 の 3・4: 連結の実引数と、連結のポート式。
#[test]
fn tc36_3_4_concatenations() {
    let src = "module c(inout [4:0] d); assign d = 5'b1_0011; endmodule\n\
               module p(.p({x, y})); inout x; inout [1:0] y; assign x = 1'b1, y = 2'b0z; endmodule\n\
               module top; wire a, q; wire [7:0] b; wire [1:0] r;\n\
                 c u(.d({a, b[3:0]})); p v(.p({r, q})); assign q = 1'b1;\n\
                 initial #1 $display(\"%b %b %b %b %b%b\", a, b, r, q, v.x, v.y); endmodule\n";
    assert_eq!(first_lines(src, 1), ["1 zzzz0011 10 1 101"]);
}

/// TC36 の 5: 幅が違えば下位の揃うビットだけつながる [要VCS確認 V-88]。
#[test]
fn tc36_5_mismatched_widths_join_the_low_bits() {
    let src = "module c(inout [7:0] io); assign io = 8'h5a; endmodule\n\
               module d(inout [1:0] io); assign io = 2'b01; endmodule\n\
               module top; wire [3:0] n, k; c u(n); assign n[0] = 1'b1; d v(k); assign k[3] = 1'b0;\n\
                 initial #1 $display(\"%b %b %b %b\", n, u.io, k, v.io); endmodule\n";
    assert_eq!(first_lines(src, 1), ["101x 0101101x 0z01 01"]);
}

/// TC36 の 6・7 と、定数でない選択。定数関数を含む選択は elab が畳み込む (§11.2.1、§13.4.3)。
#[test]
fn tc36_6_7_illegal_actuals_and_constant_functions() {
    let m = "module c(inout p); assign p = 1'b0; endmodule\n";
    let top = |s: &str| format!("{m}module top; {s} endmodule\n");
    assert_eq!(codes(&top("wire a, b; c u(.p(a & b));")), ["SM0018"]);
    assert_eq!(codes(&top("reg r; c u(.p(r));")), ["SM0125"]);
    assert_eq!(
        codes(&top("wire [3:0] w; integer i; c u(.p(w[i]));")),
        ["UN0223"]
    );
    let f = "wire [3:0] w; reg [1:0] s;";
    let fd = |e: &str| format!("function integer f(input integer i); f = {e}; endfunction");
    assert_eq!(
        codes(&top(&format!("{f} {} c u(.p(w[f(2)]));", fd("i + s")))),
        ["EL0407"]
    );
    let src = top(&format!(
        "{f} {} c u(.p(w[f(2)])); initial #1 $display(\"%b\", w);",
        fd("i + 1")
    ));
    assert_eq!(first_lines(&src, 1), ["0zzz"]);
}

/// TC42 の案 (a) (強度の表示を除く): 部分選択でつないだ入力・出力も 1 つのネット (§23.3.3)。
#[test]
fn tc42_part_selected_inputs_and_outputs_are_aliases() {
    let src = "module pu(output p); pullup (p); endmodule\n\
               module drv_in(input i); assign i = 1'b0; endmodule\n\
               module top; wire [1:0] bus; reg d; pu u1(.p(bus[0])); drv_in u2(.i(bus[1]));\n\
                 assign (strong0, highz1) bus[0] = d; assign bus[1] = 1'b1;\n\
                 initial begin d = 1; #1 $display(\"A %b | %b\", bus[0], u1.p);\n\
                   d = 0; #1 $display(\"B %b | %b\", bus[0], u1.p);\n\
                   $display(\"C %b %b\", bus[1], u2.i); end endmodule\n";
    assert_eq!(first_lines(src, 3), ["A 1 | 1", "B 0 | 0", "C x x"]);
}
