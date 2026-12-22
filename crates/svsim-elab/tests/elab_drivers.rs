//! ドライバ表と多重ドライバ (plan.md §5.6、IEEE 1800-2023 §10.3、§23.3.3)、timescale (§3.14、§22.7)。

mod common;

use common::*;
use svsim_elab::{DriverKind, ElabOptions, NetClass, PortLinkKind};
use svsim_mir::{TimeExp, Timescale};

/// 連続代入・ネット宣言の代入・ポートの接続・手続きの書き込みが表に載る。
#[test]
fn driver_table_contents() {
    let e = elab(
        "module m (input a, output y); assign y = ~a; endmodule\n\
         module top; reg r; wire w = r; wire o; integer i;\n\
           m u (.a(w), .y(o));\n\
           initial begin r = 0; i = 1; end\n\
         endmodule\n",
    );
    let d = e.assert_clean();
    let top = e.inst("top");
    let u = e.inst("top.u");
    let kinds = |inst, n: &str| -> Vec<DriverKind> {
        d.drivers
            .of(inst, e.decl(inst, n))
            .iter()
            .map(|x| x.kind)
            .collect()
    };
    assert_eq!(kinds(top, "w"), [DriverKind::NetDeclAssign]);
    assert_eq!(kinds(top, "r"), [DriverKind::Proc(0)]);
    assert_eq!(kinds(top, "i"), [DriverKind::Proc(0)]);
    assert_eq!(kinds(top, "o"), [DriverKind::PortOut { child: u, port: 1 }]);
    assert_eq!(kinds(u, "a"), [DriverKind::PortIn { child: u, port: 0 }]);
    assert_eq!(kinds(u, "y"), [DriverKind::ContAssign(0)]);
    // 名前全体同士の接続はポートコラプスの候補。
    assert!(d.drivers.of(u, e.decl(u, "a"))[0].whole_port);
    // 表は (インスタンス, 宣言) の順。
    assert!(
        d.drivers
            .drivers
            .windows(2)
            .all(|w| (w[0].inst, w[0].decl) <= (w[1].inst, w[1].decl))
    );
}

/// 多重ドライバの組の (幅, ドライバの数) (M2 plan.md §4.2 の 1)。
fn multi(e: &Elab) -> Vec<(u32, usize)> {
    let d = e.assert_clean();
    let n = |c: &NetClass| (c.width, d.drivers.drivers_of_class(c).len());
    d.drivers
        .classes
        .iter()
        .map(n)
        .filter(|x| x.1 > 1)
        .collect()
}

/// §6.6、§28.12: 同じネットに `assign` 2 つは診断なしで、2 ドライバの組になる (M1 の `UN0302` は出ない。
/// M2-TC38 の 8)。
#[test]
fn two_assigns_are_one_class() {
    let e = elab("module top; wire w; assign w = 1'b0; assign w = 1'b1; endmodule\n");
    assert_eq!(multi(&e), [(1, 2)]);
    // ネット宣言の代入 + assign も。
    let e = elab("module top; wire w = 1'b0; assign w = 1'b1; endmodule\n");
    assert_eq!(multi(&e), [(1, 2)]);
}

/// ビットの範囲が重ならない部分選択・ビット選択のドライバは多重ドライバではない。
#[test]
fn disjoint_parts_are_fine() {
    let e = elab(
        "module top; wire [7:0] b; assign b[0] = 1'b0; assign b[1] = 1'b1; assign b[7:2] = 6'h0; endmodule\n",
    );
    assert_eq!(multi(&e), []);
    // 重なる 1 ビットだけが多重。
    let e =
        elab("module top; wire [7:0] b; assign b[3:0] = 4'h0; assign b[4:3] = 2'h0; endmodule\n");
    assert_eq!(multi(&e), [(1, 2)]);
    // 連結の左辺。
    let e = elab(
        "module top; wire [3:0] a; wire [3:0] c; assign {a[1:0], c} = 0; assign a[3:2] = 0; endmodule\n",
    );
    assert_eq!(multi(&e), []);
    // ネットの配列の定数の要素。
    let e = elab("module top; wire [7:0] m [0:1]; assign m[0] = 0; assign m[1] = 1; endmodule\n");
    assert_eq!(multi(&e), []);
}

/// 子の出力 2 つを別々の部分につなぐのは単独、同じネットにつなぐと 2 ドライバ (§23.3.3)。
#[test]
fn port_outputs() {
    let m = "module m (output [3:0] y); assign y = 4'h5; endmodule\n";
    let e = elab(&format!(
        "{m}module top; wire [7:0] b; m u1 (.y(b[3:0])); m u2 (.y(b[7:4])); endmodule\n"
    ));
    assert_eq!(multi(&e), []);
    let e = elab(&format!(
        "{m}module top; wire [3:0] b; m u1 (.y(b)); m u2 (.y(b)); endmodule\n"
    ));
    assert_eq!(multi(&e), [(4, 2)]);
    // 子の出力 + 親の assign。
    let e = elab(&format!(
        "{m}module top; wire [3:0] b; m u1 (.y(b)); assign b = 0; endmodule\n"
    ));
    assert_eq!(multi(&e), [(4, 2)]);
}

/// 入力ポート: 親の変数 (手続きで書く) をつなぐのは 1 ドライバ。子が自分の入力ポートにも assign すると、
/// 子のネットが 2 ドライバ (変数の接続は 1 つの連続のドライバ。R-4)。変数はエラーにならない。
#[test]
fn port_inputs() {
    let e = elab(
        "module m (input a); endmodule\n\
         module top; reg r; m u (.a(r)); initial r = 0; always #1 r = ~r; endmodule\n",
    );
    assert_eq!(multi(&e), []);
    let e = elab(
        "module m (input a); assign a = 1'b0; endmodule\n\
         module top; reg r; m u (.a(r)); initial r = 0; endmodule\n",
    );
    assert_eq!(multi(&e), [(1, 2)]);
}

/// 変数を複数の手続きで書くのは多重ドライバではない (§6.5 の変数)。
#[test]
fn variables_with_many_writers_are_fine() {
    let e = elab(
        "module top; reg r; initial r = 0; always #1 r = ~r; task t; r = 1; endtask endmodule\n",
    );
    let d = e.assert_clean();
    let top = e.inst("top");
    assert_eq!(d.drivers.of(top, e.decl(top, "r")).len(), 3);
}

/// 階層名の書き込みは相手のインスタンスの宣言のドライバになる。
#[test]
fn hier_writes() {
    let e = elab(
        "module leaf; reg q; wire w; endmodule\n\
         module top; leaf u(); initial u.q = 1; assign u.w = 1'b1; endmodule\n",
    );
    let d = e.assert_clean();
    let top = e.inst("top");
    let u = e.inst("top.u");
    let q = d.drivers.of(u, e.decl(u, "q"));
    assert_eq!(q.len(), 1);
    assert_eq!(q[0].writer, top);
    assert_eq!(q[0].kind, DriverKind::Proc(0));
    let w = d.drivers.of(u, e.decl(u, "w"));
    assert_eq!(w[0].kind, DriverKind::ContAssign(0));
}

/// §3.14.2.3: 全体の精度は全モジュールの精度の最小 (TC44: 1ns/1ps と 1us/10ns → 1ps)。
#[test]
fn time_precision_is_minimum() {
    let e = elab(
        "`timescale 1us/10ns\nmodule slow; endmodule\n\
         `timescale 1ns/1ps\nmodule top; slow s(); endmodule\n",
    );
    let d = e.assert_clean();
    assert_eq!(d.time_precision, TimeExp::PS);
    let s = d.spec_of(e.inst("top.s"));
    assert_eq!(s.timescale.unit, TimeExp::US);
    assert_eq!(s.timescale.precision, TimeExp(-8));
}

/// §22.7: 一部のモジュールにだけ `` `timescale`` があれば警告 `EL0011` (暫定 [V-19]。既定 1s/1s)。
#[test]
fn partial_timescale_warns() {
    let e = elab(
        "module plain; endmodule\n\
         `timescale 1ns/1ps\nmodule top; plain p(); endmodule\n",
    );
    e.assert_has("EL0011");
    let d = e.d();
    let p = d.spec_of(e.inst("top.p"));
    assert!(!p.has_timescale);
    assert_eq!(p.timescale, svsim_elab::DEFAULT_TIMESCALE);
    assert_eq!(d.time_precision, TimeExp::PS);
    // `--timescale` があれば警告しない (その値を使う)。
    let ts = Timescale {
        unit: TimeExp::NS,
        precision: TimeExp::NS,
    };
    let e = elab_opts(
        "module plain; endmodule\n`timescale 1ns/1ps\nmodule top; plain p(); endmodule\n",
        &ElabOptions {
            default_timescale: Some(ts),
            ..ElabOptions::default()
        },
    );
    let d = e.assert_clean();
    assert_eq!(d.spec_of(e.inst("top.p")).timescale, ts);
    // どこにも無ければ 1s/1s で警告しない。
    let e = elab("module top; endmodule\n");
    let d = e.assert_clean();
    assert_eq!(d.time_precision, TimeExp::S);
}

/// M-2: 定数式の添字 (`m[I-1]`) の配列要素への連続代入は、型検査が添字を定数に畳むので、要素ごとに
/// 区別され多重ドライバにならない。
#[test]
fn const_expr_index_elements_are_distinct() {
    let e = elab(
        "module top; localparam I = 1; wire [7:0] m [0:1];\n\
           assign m[I-1] = 8'h0; assign m[I] = 8'h1;\n\
         endmodule\n",
    );
    let d = e.assert_clean();
    let top = e.inst("top");
    let elems: Vec<Option<u64>> = d
        .drivers
        .of(top, e.decl(top, "m"))
        .iter()
        .map(|x| x.elem)
        .collect();
    assert_eq!(elems, [Some(0), Some(1)]);
    // 同じ要素なら 2 ドライバ。
    let e = elab(
        "module top; localparam I = 1; wire [7:0] m [0:1];\n\
           assign m[I-1] = 8'h0; assign m[0] = 8'h1;\n\
         endmodule\n",
    );
    assert_eq!(multi(&e), [(8, 2)]);
}

/// 幅の違うネット同士の出力ポートの接続は、接続先の全体を駆動する連続代入 (§23.3.3、M2 plan.md §4.5 の
/// v1.4)。親の上位のビットへの代入とは重なる (多重ドライバ) [要VCS確認 V-89]。
#[test]
fn width_mismatched_whole_port_and_partial_assign() {
    let e = elab(
        "module m (output [3:0] y); assign y = 4'h5; endmodule\n\
         module top; wire [7:0] b; m u (.y(b)); assign b[7:4] = 4'h0; endmodule\n",
    );
    assert_eq!(e.codes(), ["SM0123"], "{}", e.dump());
    let t = &e.d().drivers;
    assert_eq!(t.links[0].kind, PortLinkKind::Conn);
    assert_eq!(t.links[0].widths, (8, 4));
    let mut got: Vec<_> = t
        .classes
        .iter()
        .map(|c| (c.width, c.drivers.len()))
        .collect();
    got.sort_unstable();
    assert_eq!(got, [(4, 1), (4, 1), (4, 2)]);
}
