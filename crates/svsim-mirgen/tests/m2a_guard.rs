//! M2-T5-fix (m-5): 一時的なガード `UN0499` (`design.rs` の `m2a_not_wired_guard`)。
//! sema が通す M2a の構文のうち、まだ実行しないものを mirgen が止めること。`%v` (強度の表示、
//! IEEE 1800-2023 §21.2.1.5) は sema では診断なしで、mirgen で `UN0499` になる (T3a/T14b/T16a で
//! `%v` を実装したらこのテストの期待を変える)。

mod design_util;

use design_util::*;
use svsim_common::diag::Severity;

fn errors(ds: &[svsim_common::diag::Diagnostic]) -> Vec<&'static str> {
    ds.iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.code.map_or("-", |c| c.0))
        .collect()
}

/// `%v` は sema・エラボを通り、mirgen のガードで UN0499 (§21.2.1.5)。
#[test]
fn percent_v_is_guarded() {
    for src in [
        "module top; wire w; initial $display(\"%v\", w); endmodule\n",
        "module top; wire [1:0] w; initial $strobe(\"x=%b %v\", w, w); endmodule\n",
        "module top; wire w; initial $monitor(\"%V\", w); endmodule\n",
    ] {
        let g = gen_src(src);
        assert!(errors(&g.front_diags).is_empty(), "{src}\n{}", g.dump());
        assert!(g.gen_.is_none(), "{src}");
        assert_eq!(errors(&g.gen_diags), vec!["UN0499"], "{src}\n{}", g.dump());
    }
}

/// `%v` の無い書式・`%%v` (文字の `%v`)・書式でない引数は止めない。
#[test]
fn no_percent_v_passes() {
    for src in [
        "module top; wire w; initial $display(\"%b\", w); endmodule\n",
        "module top; initial $display(\"100%%v\"); endmodule\n",
        "module top; reg [8*4:1] s; initial begin s = \"%v\"; $display(s); end endmodule\n",
    ] {
        let g = gen_src(src);
        assert!(errors(&g.front_diags).is_empty(), "{src}\n{}", g.dump());
        assert!(errors(&g.gen_diags).is_empty(), "{src}\n{}", g.dump());
        assert!(g.gen_.is_some(), "{src}");
    }
}

/// 別名 (部分選択などの接続) とコラプスした親と子に分かれた重なりは、1 つのネットとして解決する (§23.3.3、
/// M2 plan.md §4.5)。M2-T14a までは UN0499 で止めていた形。
#[test]
fn overlap_across_collapsed_ports_resolves() {
    for (src, want) in [
        // 孫の出力が p[0] に、親が n (= p) の全体に書く。
        (
            "module lo(output q); endmodule\n\
             module mid(output [1:0] p); lo g0(.q(p[0])); endmodule\n\
             module top; wire [1:0] n; mid m(.p(n)); assign n = 2'b11;\n\
               initial #1 $display(\"%b\", n); endmodule\n",
            "11",
        ),
        // 孫が入力ポートを駆動する (ポートの強制)。
        (
            "module b(input i); assign i = 1'b1; endmodule\n\
             module a(input i); b x(.i(i)); endmodule\n\
             module top; wire [1:0] n; a u(.i(n[0]));\n\
               initial #1 $display(\"%b\", n); endmodule\n",
            "z1",
        ),
        // 同じネットの 2 つのポートで親のネットどうしがつながる。
        (
            "module c(.a(x),.b(x)); input x; endmodule\n\
             module top; wire a,b; assign a=1'b1; c u(.a(a),.b(b));\n\
               initial #1 $display(\"%b%b\", a, b); endmodule\n",
            "11",
        ),
        // 幅の違う出力 (連続代入) と親の代入の重なり: 0000_0101 と 0000_zzzz。
        (
            "module m(output [3:0] y); assign y = 4'h5; endmodule\n\
             module top; wire [7:0] b; m u(.y(b)); assign b[7:4] = 4'h0;\n\
               initial #1 $display(\"%b\", b); endmodule\n",
            "00000101",
        ),
    ] {
        let g = gen_full(src);
        g.assert_verified();
        let (out, _) = run_design(&g, &[]);
        assert_eq!(out.lines().next(), Some(want), "{src}");
    }
}

/// 幅の違う (= 一方向の連続代入の) 接続で、逆向きにも値が伝わるはずの形は UN0499 のまま (§23.3.3。M2-T14b)。
/// 止めなければ、1 つ目は親の a が、2 つ目は子の o が誤った値になる。
#[test]
fn bidirectional_mismatched_ports_are_guarded() {
    for src in [
        "module c(input [1:0] i, output o); assign i = 2'b01; assign o = i[0]; endmodule\n\
         module top; wire a, o; c u(a, o); endmodule\n",
        "module c(output [1:0] o, output r); assign r = o[0]; endmodule\n\
         module top; wire a, r; assign a = 1'b1; c u(a, r); endmodule\n",
    ] {
        let g = gen_src(src);
        assert!(errors(&g.front_diags).is_empty(), "{src}\n{}", g.dump());
        assert!(g.gen_.is_none(), "{src}");
        assert_eq!(errors(&g.gen_diags), vec!["UN0499"], "{src}\n{}", g.dump());
    }
    // 親の側が変数なら、子の値が見える先は無い。
    let g = gen_src(
        "module c(input [1:0] i); pullup (i[0]); endmodule\n\
         module top; reg a; c u(a); endmodule\n",
    );
    assert!(errors(&g.gen_diags).is_empty(), "{}", g.dump());
    g.assert_verified();
}

/// 重ならない接続は、コラプスと別名が混ざっていても止めない。
#[test]
fn disjoint_drivers_across_collapsed_ports_pass() {
    let g = gen_full(
        "module lo(output q); assign q = 1'b1; endmodule\n\
         module mid(output [2:0] p); lo g0(.q(p[0])); lo g1(.q(p[2])); endmodule\n\
         module top; wire [2:0] n; mid m(.p(n)); assign n[1] = 1'b0;\n\
           initial #1 $display(\"%b %b\", n, m.p); endmodule\n",
    );
    g.assert_verified();
    let (out, _) = run_design(&g, &[]);
    assert_eq!(out.lines().next(), Some("101 101"));
}

/// §23.3.3、§10.7: 幅の違う入力・出力ポートは代入と同じ拡張・切り捨て (M1 と同じ。[要VCS確認 V-89])。
#[test]
fn mismatched_port_widths_extend() {
    let g = gen_full(
        "module m(input [7:0] i, output [3:0] o, output signed [3:0] s);\n\
           assign o = 4'h9; assign s = 4'h9;\n\
           initial #1 $display(\"%b\", i); endmodule\n\
         module top; wire [3:0] a; wire [7:0] y, z; assign a = 4'h9;\n\
           m u(.i(a), .o(y), .s(z)); initial #2 $display(\"%b %b\", y, z); endmodule\n",
    );
    g.assert_verified();
    let (out, _) = run_design(&g, &[]);
    let got: Vec<&str> = out.lines().take(2).collect();
    assert_eq!(got, ["00001001", "00001001 11111001"]);
}

/// §6.5、§11.5.3: 出力ポートが駆動する要素と、別の要素への定数でない添字の書き込み。
#[test]
fn array_elements_with_mixed_drivers_run() {
    let d = "module d(output [7:0] y); assign y=8'd1; endmodule\n";
    for (body, want) in [
        (
            "reg [7:0] m[0:3]; integer i; d u(.y(m[0]));\n\
             initial begin for(i=0;i<8;i=i+1) m[2][i]=1'b1;\n\
               #1 $display(\"%h %h\", m[0], m[2]); end",
            "01 ff",
        ),
        (
            "reg [7:0] m[0:1][0:3]; integer i; d u(.y(m[0][0]));\n\
             initial begin for(i=0;i<4;i=i+1) m[1][i]=8'hf0+i;\n\
               #1 $display(\"%h %h %h\", m[0][0], m[1][0], m[1][3]); end",
            "01 f0 f3",
        ),
    ] {
        let g = gen_full(&format!("{d}module top; {body} endmodule\n"));
        g.assert_verified();
        let (out, _) = run_design(&g, &[]);
        assert_eq!(out.lines().next(), Some(want), "{body}");
    }
}
