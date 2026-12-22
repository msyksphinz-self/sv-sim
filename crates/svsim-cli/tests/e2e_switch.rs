//! 双方向のスイッチ (IEEE 1800-2023 §28.8) を、Verilog のソースから `svsim run` で確かめる (M2-T14b)。
//! 期待値は規格と M2 plan.md §4.9 から手で求めた。乱数の照合は `svsim-mirgen` の `switch_random.rs`、
//! 強度の表示 (`%v`) を使うものは設計集の `m2a_switch_*`。

use std::process::Command;

/// 3 つの実行順で動かし、同じ標準出力になることを確かめて、行 (`$finish` を除く) を返す。
fn run(src: &str) -> Vec<String> {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("t.v"), src).unwrap();
    let outs = ["fifo", "reverse", "shuffle:7"].map(|order| {
        let o = Command::new(env!("CARGO_BIN_EXE_svsim"))
            .current_dir(d.path())
            .args(["run", "-top", "top", "t.v", "--sched-order", order])
            .output()
            .expect("run svsim");
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(0), "{order}: {src}\n{err}");
        String::from_utf8(o.stdout).unwrap()
    });
    assert_eq!(outs[0], outs[1], "{src}");
    assert_eq!(outs[0], outs[2], "{src}");
    outs[0]
        .lines()
        .filter(|l| !l.starts_with("$finish"))
        .map(str::to_owned)
        .collect()
}

/// §28.8: 6 種類のスイッチの両方向と、制御 0 1 x z。制御 x/z では、片側だけに届く値は x (§28.13)。
#[test]
fn every_switch_conducts_both_ways() {
    let table = |inst: &str| {
        run(&format!(
            "module top; reg da, db, e; wire a, b; reg [3:0] v; integer i;\n\
             assign a = da; assign b = db; {inst};\n\
             initial begin v = 4'bzx10; for (i = 0; i < 4; i = i + 1) begin e = v[i];\n\
               da = 1; db = 1'bz; #1 $write(\"%b%b \", a, b);\n\
               da = 1'bz; db = 0; #1 $display(\"%b%b\", a, b); end end endmodule\n"
        ))
    };
    let (on, off, unk) = ("11 00", "1z z0", "1x x0");
    assert_eq!(table("tran (a, b)"), [on; 4]);
    assert_eq!(table("rtran (a, b)"), [on; 4]);
    for r in ["", "r"] {
        assert_eq!(table(&format!("{r}tranif1 (a, b, e)")), [off, on, unk, unk]);
        assert_eq!(table(&format!("{r}tranif0 (a, b, e)")), [on, off, unk, unk]);
    }
}

/// §28.14: 抵抗スイッチは strong を pull に落とすので、`pullup` と引き分け、`tran` は勝つ。
#[test]
fn resistive_switches_reduce_the_strength() {
    let l = run("module top; wire a, b, c; assign a = 0;\n\
                 rtran (a, b); tran (a, c); pullup (b); pullup (c);\n\
                 initial #1 $display(\"%b%b%b\", a, b, c); endmodule\n");
    assert_eq!(l, ["0x0"]);
}

/// 階層と、部分選択・連結のポートをまたぐ転送ゲートのバス。
#[test]
fn a_transmission_gate_bus_through_ports() {
    let l = run(
        "module tg(inout a, inout b, input en); tranif1 (a, b, en); tranif0 (a, b, ~en); endmodule\n\
         module sw2(inout [1:0] x, inout [1:0] y, input en);\n\
           tg g0(x[0], y[0], en); tg g1(x[1], y[1], en); endmodule\n\
         module top; wire [3:0] l; wire r3, r2, r1, r0; reg [3:0] d; reg [1:0] en; reg dir;\n\
           assign l = dir ? d : 4'bz; assign {r3, r2, r1, r0} = dir ? 4'bz : d;\n\
           sw2 u0(l[1:0], {r1, r0}, en[0]); sw2 u1(l[3:2], {r3, r2}, en[1]);\n\
           initial begin d = 4'b1010; dir = 1; en = 2'b11; #1 $display(\"%b %b\", l, {r3, r2, r1, r0});\n\
             en = 2'b01; #1 $display(\"%b %b\", l, {r3, r2, r1, r0});\n\
             dir = 0; d = 4'b0110; #1 $display(\"%b %b\", l, {r3, r2, r1, r0});\n\
             en = 2'b10; #1 $display(\"%b %b\", l, {r3, r2, r1, r0}); end endmodule\n",
    );
    assert_eq!(l, ["1010 1010", "1010 zz10", "zz10 0110", "01zz 0110"]);
}

/// 電源を共有する CMOS のゲートを並べた、4 ビットの加算器の全数。
#[test]
fn a_cmos_ripple_adder_from_bidirectional_switches() {
    let l = run(
        "module nd(inout v, inout g, input a, input b, output y); wire m;\n\
           tranif0 (v, y, a); tranif0 (v, y, b); tranif1 (y, m, a); tranif1 (m, g, b); endmodule\n\
         module fa(inout v, inout g, input a, input b, input ci, output s, output co);\n\
           wire t, p, q, h, w, x, z;\n\
           nd n1(v, g, a, b, t); nd n2(v, g, a, t, p); nd n3(v, g, b, t, q); nd n4(v, g, p, q, h);\n\
           nd n5(v, g, h, ci, w); nd n6(v, g, h, w, x); nd n7(v, g, ci, w, z); nd n8(v, g, x, z, s);\n\
           nd n9(v, g, w, t, co); endmodule\n\
         module top; supply1 v; supply0 g; reg [3:0] a, b; reg ci; wire [3:0] s; wire [4:0] c;\n\
           assign c[0] = ci; integer i, bad;\n\
           fa f0(v, g, a[0], b[0], c[0], s[0], c[1]);\n\
           fa f1(v, g, a[1], b[1], c[1], s[1], c[2]);\n\
           fa f2(v, g, a[2], b[2], c[2], s[2], c[3]);\n\
           fa f3(v, g, a[3], b[3], c[3], s[3], c[4]);\n\
           initial begin bad = 0; for (i = 0; i < 512; i = i + 1) begin {ci, a, b} = i;\n\
             #1 if ({c[4], s} !== a + b + ci) bad = bad + 1; end\n\
             $display(\"bad %0d\", bad); end endmodule\n",
    );
    assert_eq!(l, ["bad 0"]);
}

/// §10.6.2: 網の中のネットへの `force` は相手にも伝わり、`release` で元に戻る。
#[test]
fn force_and_release_inside_a_network() {
    let l = run("module top; wire a, b; reg d; assign a = d; tran (a, b);\n\
                 initial begin d = 0; #1 $display(\"%b%b\", a, b); force b = 1; #1 $display(\"%b%b\", a, b);\n\
                   d = 1; #1 $display(\"%b%b\", a, b); d = 0; release b; #1 $display(\"%b%b\", a, b); end endmodule\n");
    assert_eq!(l, ["00", "x1", "11", "00"]);
}

/// §6.6.4: `trireg` は、スイッチが切れた後も値を保つ。
#[test]
fn a_dynamic_node_holds_its_charge() {
    let l = run(
        "module top; trireg n; wire bl; reg d, wl; assign bl = d; tranif1 (bl, n, wl);\n\
                 initial begin d = 1; wl = 1; #1 wl = 0; #1 d = 0; #1 $display(\"%b%b\", bl, n);\n\
                   wl = 1; #1 wl = 0; #1 d = 1'bz; #1 $display(\"%b%b\", bl, n); end endmodule\n",
    );
    assert_eq!(l, ["01", "z0"]);
}

/// 自分の入力を反転する輪: 電源投入の x は落ち着いた値で、0/1 を与えて放すと落ち着かない。診断 `RT0002` で止まる
/// (無限に回らない。M2 plan.md §4.9.5)。
#[test]
fn a_ring_oscillator_stops_with_a_diagnostic() {
    let d = tempfile::tempdir().unwrap();
    let src = "module top; supply1 v; supply0 g; wire n;\n\
               tranif0 (v, n, n); tranif1 (g, n, n);\n\
               initial begin #1 $display(\"%b\", n); force n = 1; #1 release n;\n\
                 #1 $display(\"settled %b\", n); end endmodule\n";
    std::fs::write(d.path().join("t.v"), src).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_svsim"))
        .current_dir(d.path())
        .args(["run", "t.v", "--max-delta", "1000"])
        .output()
        .expect("run svsim");
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(3), "{err}\n{:?}", o.stdout);
    assert_eq!(String::from_utf8_lossy(&o.stdout), "x\n");
    assert!(err.contains("RT0002"), "{err}");
}
