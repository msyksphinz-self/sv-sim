//! M2a の解決 (多重ドライバ、ネットの型、強度、遅延、ポートの別名) を、Verilog のソースから `svsim run` で
//! 確かめる (M2-T14a。M2-TC29・TC38・TC39・TC41・TC48 など)。期待値は規格の表と M2 plan.md から手で求めた。
//! ゲート・`inout`・`force`・`%v` を使う項目は M2-T14b/T16a。

use std::process::Command;

/// `top` を実行した標準出力の行 (`$finish` の行を除く)。
fn run(src: &str) -> Vec<String> {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("t.v"), src).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_svsim"))
        .current_dir(d.path())
        .args(["run", "t.v"])
        .output()
        .expect("run svsim");
    assert_eq!(
        o.status.code(),
        Some(0),
        "{src}\n{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let s = String::from_utf8(o.stdout).unwrap();
    s.lines()
        .filter(|l| !l.starts_with("$finish"))
        .map(str::to_owned)
        .collect()
}

/// a, b に 4 値の全組を入れたときの `net` の値 (a が行、b が列。0 1 x z の順)。
fn table(decl: &str, net: &str) -> Vec<String> {
    let l = run(&format!(
        "module top; reg a, b; {decl}\n\
         reg [3:0] v; reg [3:0] r; integer i, j;\n\
         initial begin v = 4'bzx10;\n\
           for (i = 0; i < 4; i = i + 1) begin\n\
             for (j = 0; j < 4; j = j + 1) begin\n\
               a = v[i]; b = v[j]; #1 r[3 - j] = {net}; end\n\
             $display(\"%b\", r); end end endmodule\n"
    ));
    assert_eq!(l.len(), 4, "{l:?}");
    l
}

/// §6.6.1〜§6.6.3、表 6-2〜6-6、§28.12: 同じ強度の 2 つのドライバ。
#[test]
fn two_drivers_follow_the_net_type_tables() {
    let two = |k: &str| table(&format!("{k} w; assign w = a; assign w = b;"), "w");
    for k in ["wire", "tri"] {
        assert_eq!(two(k), ["0xx0", "x1x1", "xxxx", "01xz"], "{k}");
    }
    for k in ["wand", "triand"] {
        assert_eq!(two(k), ["0000", "01x1", "0xxx", "01xz"], "{k}");
    }
    for k in ["wor", "trior"] {
        assert_eq!(two(k), ["01x0", "1111", "x1xx", "01xz"], "{k}");
    }
    assert_eq!(two("tri0"), ["0xx0", "x1x1", "xxxx", "01x0"]);
    assert_eq!(two("tri1"), ["0xx0", "x1x1", "xxxx", "01x1"]);
    // §6.6.5: supply はどのドライバにも勝つ。
    assert_eq!(two("supply0"), ["0000"; 4]);
    assert_eq!(two("supply1"), ["1111"; 4]);
}

/// §10.3.4、§28.11、§28.12.1: 強い方が勝つ。`highz` は z。
#[test]
fn stronger_driver_wins() {
    assert_eq!(
        table(
            "wire w; assign (weak0, weak1) w = a; assign (pull0, pull1) w = b;",
            "w"
        ),
        ["01x0", "01x1", "01xx", "01xz"]
    );
    // オープンドレイン 2 つと pullup (§28.10)。
    assert_eq!(
        table(
            "wire w; pullup (w); assign (strong0, highz1) w = a; assign (strong0, highz1) w = b;",
            "w"
        ),
        ["0000", "01x1", "0xxx", "01x1"]
    );
    // ネット宣言の代入の強度 (§10.3.4)。
    assert_eq!(
        table("wire (pull0, pull1) w = a; assign w = b;", "w"),
        ["01x0", "01x1", "01xx", "01xz"]
    );
}

/// §6.6.4: `trireg` は全ドライバが z になると値を保つ。§28.16.2: 減衰時間の後は x。
#[test]
fn trireg_holds_and_decays() {
    let l = run(
        "module top; reg d; trireg t; trireg #(0, 0, 5) u; assign t = d; assign u = d;\n\
         initial begin $monitor(\"%0t %b%b\", $time, t, u); d = 1; #2 d = 1'bz; #10 d = 0;\n\
           #1 d = 1'bz; #2 $finish; end endmodule\n",
    );
    assert_eq!(l, ["0 11", "7 1x", "12 00"]);
}

/// §4.5 (部分駆動)・§6.6 (ドライバの無いビットは z)・§10.3.2 (連結、配列の要素)。
#[test]
fn parts_concats_and_array_elements() {
    let l = run(
        "module top; wire [7:0] v; wire x, y; wire [3:0] m [0:3]; wire [7:0] lo;\n\
           assign v[5:0] = 6'b01_1010; assign v[7:4] = 4'b1z00; assign lo[3:0] = 4'h5;\n\
           assign {x, y} = 2'b10; assign y = 1'b1;\n\
           assign m[2] = 4'b0011; assign m[2] = 4'b0z1z; assign m[1][1:0] = 2'b10;\n\
           initial #1 $display(\"%b %b %b%b %b %b %b %b\", v, lo, x, y, m[0], m[1], m[2], m[3]);\n\
         endmodule\n",
    );
    // v[5:4] は 01 と 00。
    assert_eq!(l, ["1z0x1010 zzzz0101 1x zzzz zz10 0011 zzzz"]);
}

/// §10.3.3、§28.16: ドライバの遅延とネットの遅延は足される (暫定 V-100)。慣性遅延で短いパルスは消える。
#[test]
fn driver_and_net_delays() {
    let l = run(
        "module top; reg a; wire #3 n; assign #2 n = a; wire #(2, 4) r; assign r = a;\n\
         initial begin a = 0; #10 $monitor(\"%0t n%b r%b\", $time, n, r);\n\
           #10 a = 1; #10 a = 0; #10 a = 1; #1 a = 0; #10 $finish; end endmodule\n",
    );
    assert_eq!(
        l,
        ["10 n0 r0", "22 n0 r1", "25 n1 r1", "34 n1 r0", "35 n0 r0"]
    );
}

/// §4.4、§6.5、M2-TC29 の 1・2 (暫定 V-118): `tri0`・`supply1`・`pullup` の値は時刻 0 の前に入る。
#[test]
fn initial_values_make_no_event() {
    let l = run(
        "module top; tri1 n; tri0 t0; supply1 s1; wire p; pullup (p);\n\
           always @(posedge n) $display(\"n\"); always @(posedge p) $display(\"p\");\n\
           initial $display(\"%b%b%b%b\", t0, n, s1, p); endmodule\n",
    );
    assert_eq!(l, ["0111"]);
}

/// 解決したネットの変化はイベント制御と連続代入を起こす。値の変わらない再評価は起こさない (§9.4.2)。
#[test]
fn resolved_changes_wake_readers() {
    let l = run(
        "module top; reg a, b; wire w, i; integer n; assign w = a; assign w = b; assign i = ~w;\n\
           always @(w) n = n + 1;\n\
           initial begin n = 0; a = 0; b = 1'bz; #1 n = 0; b = 0; #1 $display(\"%0d %b\", n, i);\n\
             b = 1; #1 $display(\"%0d %b\", n, i); a = 1; #1 $display(\"%0d %b\", n, i); end\n\
         endmodule\n",
    );
    assert_eq!(l, ["0 1", "1 x", "2 0"]);
}

/// §23.3.3: 部分選択の接続は 1 つのネット。子の中で駆動した入力も、親の駆動した出力も、両側に見える。
#[test]
fn ports_are_the_same_net() {
    let l = run(
        "module c(input [1:0] i, output [1:0] o, output r); assign i[0] = 1'b1; assign o[1] = 1'b0;\n\
           assign r = o[0]; endmodule\n\
         module top; wire [7:0] n; wire r; c u(.i(n[7:6]), .o(n[1:0]), .r(r));\n\
           assign n[7] = 1'b0; assign n[0] = 1'b1;\n\
           initial #1 $display(\"%b %b %b %b\", n, u.i, u.o, r); endmodule\n",
    );
    assert_eq!(l, ["01zzzz01 01 01 1"]);
}

/// M2-TC38 の 6・7 (R-4、§4.5): 変数とつながるポートで、ネットの側に別のドライバがある。
#[test]
fn variable_ports_with_a_second_driver() {
    let l = run("module c(input in); pullup (in); endmodule\n\
         module q1(output reg q); initial q = 1; endmodule\n\
         module top; reg r; c u(.in(r)); wire n, m; q1 v(n); assign n = 1'bz; q1 w(m); assign m = 0;\n\
           initial begin r = 0; #1 $display(\"%b %b%b\", u.in, n, m);\n\
             r = 1'bz; #1 $display(\"%b %b\", u.in, r); end endmodule\n");
    assert_eq!(l, ["0 1x", "1 z"]);
}

/// M2-TC39 (§22.9。暫定 V-109): `unconnected_drive` の下の未接続の入力は pull。接続した入力は対象外。
#[test]
fn unconnected_drive() {
    let l = run("`unconnected_drive pull1\n\
         module h(input a, input b); initial #1 $display(\"%m %b%b\", a, b); endmodule\n\
         `unconnected_drive pull0\n\
         module l(input a, input b); initial #2 $display(\"%m %b%b\", a, b); endmodule\n\
         `nounconnected_drive\n\
         module z(input a, input b); initial #3 $display(\"%m %b%b\", a, b); endmodule\n\
         module top; reg b; h u1(.b(b)); l u2(.b(b)); z u3(.b(b)); initial b = 1; endmodule\n");
    assert_eq!(l, ["top.u1 11", "top.u2 01", "top.u3 z1"]);
}

/// `src` は実行できず、エラーのコードは (出た数だけ) `want` になる。
fn fails(src: &str, want: &[&str]) {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("t.v"), src).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_svsim"))
        .current_dir(d.path())
        .args(["run", "t.v"])
        .output()
        .expect("run svsim");
    let e = String::from_utf8_lossy(&o.stderr);
    assert_ne!(o.status.code(), Some(0), "{src}");
    let got: Vec<&str> = e
        .lines()
        .filter_map(|l| Some(l.split_once("error[")?.1.split_once(']')?.0))
        .collect();
    assert_eq!(got, want, "{src}\n{e}");
}

/// §10.3.3: `wire #5 w = a;` の遅延はその代入だけのもの。ほかのドライバ `b` はすぐに効く。同じ宣言文の代入の
/// 無い `y` ではネットの遅延 (§6.7)。
#[test]
fn net_declaration_assignment_delay_is_the_drivers() {
    let l = run(
        "module top; reg a, b; wire #5 w = a, y; assign w = b; assign y = b;\n\
         initial begin a = 0; b = 1'bz; #10 $monitor(\"%0t w%b y%b\", $time, w, y);\n\
           #10 a = 1; #10 b = 0; #10 b = 1'bz; #10 a = 0; #10 $finish; end endmodule\n",
    );
    assert_eq!(
        l,
        [
            "10 w0 yz", "25 w1 yz", "30 wx yz", "35 wx y0", "40 w1 y0", "45 w1 yz", "55 w0 yz"
        ]
    );
}

/// §10.3.3: ベクタの宣言の代入の rise/fall は右辺の全体で選ぶ (0 になるときだけ fall)。ビットには当てはめない。
/// `v[3]` に別のドライバがあっても (解決の単位が分かれても) 変わらない。
#[test]
fn net_declaration_assignment_delay_is_chosen_for_the_vector() {
    for other in ["", "assign v[3] = 1'bz;"] {
        let l = run(&format!(
            "module top; reg [3:0] r; wire [3:0] #(2, 4) v = r; {other}\n\
             initial begin r = 4'b1100; #10 $monitor(\"%0t %b\", $time, v);\n\
               #10 r = 4'b0100; #10 r = 4'b0000; #10 r = 4'b0001; #10 $finish; end endmodule\n"
        ));
        assert_eq!(l, ["10 1100", "22 0100", "34 0000", "42 0001"], "{other}");
    }
}

/// §28.16.2、§6.6.4: `trireg` の宣言の 3 番目は減衰時間。代入が z になる遅延ではない (min(1, 2) を使う)。
#[test]
fn trireg_declaration_assignment_keeps_the_decay() {
    let l = run("module top; reg a; trireg #(1, 2, 10) t = a;\n\
         initial begin a = 0; #10 $monitor(\"%0t %b\", $time, t);\n\
           #10 a = 1; #10 a = 1'bz; #20 $finish; end endmodule\n");
    assert_eq!(l, ["10 0", "21 1", "41 x"]);
}

/// 暫定 V-122: 外側の宣言にネットの遅延が無ければ内側のものを使う。代入のある宣言の遅延は数えない。
#[test]
fn declaration_assignment_delay_is_not_an_inner_or_outer_net_delay() {
    let run1 = |inner: &str, outer: &str| {
        run(&format!(
            "module c(i); input i; {inner} endmodule\n\
             module top; reg a; {outer} c u(w);\n\
             initial begin a = 0; #20 $monitor(\"%0t %b\", $time, w);\n\
               #10 a = 1; #20 $finish; end endmodule\n"
        ))
    };
    assert_eq!(run1("wire #3 i;", "wire #5 w = a;"), ["20 0", "38 1"]);
    assert_eq!(
        run1("wire #3 i;", "wire #5 w; assign w = a;"),
        ["20 0", "35 1"]
    );
    assert_eq!(
        run1("wire #3 i = 1'bz;", "wire w; assign w = a;"),
        ["20 0", "30 1"]
    );
}

/// 天井関数の log2 (Verilog-2001 の定数関数。§13.4.3)。`clog2(W)` = 3、`clog2(4)` = 2。
const CLOG2: &str = "parameter W = 8;\n\
    function integer clog2(input integer n); begin n = n - 1;\n\
      for (clog2 = 0; n > 0; clog2 = clog2 + 1) n = n >> 1; end endfunction\n";

/// §10.3.2 (表 10-1)、§11.2.1: 左辺の添字は定数関数を呼べる。駆動するのはそのビット・要素だけ。
#[test]
fn constant_functions_in_driven_selects() {
    for (body, net, want) in [
        (
            "wire v [0:4]; assign v[clog2(W)] = 1;",
            "{v[2], v[3]}",
            "z1",
        ),
        (
            "wire [7:0] v; assign v[clog2(W)] = 1; assign v[clog2(4)] = 0;",
            "v",
            "zzzz10zz",
        ),
        ("wire [7:0] v; assign v[clog2(W)] = 1;", "v", "zzzz1zzz"),
        // 昇順の範囲と、0 で始まらない範囲。
        ("wire [1:8] v; assign v[clog2(W)] = 1;", "v", "zz1zzzzz"),
        ("wire [9:2] v; assign #1 v[clog2(W)] = 1;", "v", "zzzzzz1z"),
        // 出力ポートの接続 (§23.3.3) と、幅の違う接続。
        (
            "wire [7:0] v; one u(.o(v[clog2(W)])); assign v[clog2(4)] = 0;",
            "v",
            "zzzz10zz",
        ),
        (
            "wire [7:0] v; one u(.o(v[clog2(W) +: 2])); assign v[0] = 1;",
            "v",
            "zzz01zz1",
        ),
        // 入力ポートの接続は同じネット。
        ("wire [7:0] v; drv u(.i(v[clog2(W)]));", "v", "zzzz1zzz"),
        // 部分選択の両端と幅 (§11.5.1)。
        (
            "wire [7:0] v; assign v[clog2(W):0] = 4'b0101; assign v[5 +: clog2(W)] = 3'b110;",
            "v",
            "110z0101",
        ),
        // pullup の端子 (§28.10)。
        ("wire [7:0] v; pullup (v[clog2(W)]);", "v", "zzzz1zzz"),
        // 範囲外・X の位置には何も書かない (§11.5.1)。
        (
            "wire [3:0] v; assign v[clog2(99)] = 1; assign v[1'bx] = 1; assign v[0] = 0;",
            "v",
            "zzz0",
        ),
    ] {
        let l = run(&format!(
            "module one(output o); assign o = 1'b1; endmodule\n\
             module drv(input i); assign i = 1'b1; endmodule\n\
             module top; {CLOG2} {body}\n\
               initial #2 $display(\"%b\", {net}); endmodule\n"
        ));
        assert_eq!(l, [want], "{body}");
    }
}

/// §10.3.2: 定数でない添字は、ドライバが 1 つでも `EL0407`。同じ位置は 1 回だけ (特殊化が 2 つあっても)。
#[test]
fn variable_selects_are_rejected_once() {
    for body in [
        "assign v[i] = 1;",
        "assign v[i] = 1; assign v = 8'hz;",
        "assign v[i +: 2] = 1;",
        "assign v[f(0)] = 1;",
        "one u(.o(v[i]));",
        "pullup (v[i]);",
    ] {
        fails(
            &format!(
                "module one(output o); assign o = 1'b1; endmodule\n\
                 module m; parameter P = 0; wire [7:0] v; integer i;\n\
                   function integer f(input integer n); f = n + i; endfunction\n\
                   {body} endmodule\n\
                 module top; m #(1) a(); m #(2) b(); endmodule\n"
            ),
            &["EL0407"],
        );
    }
}

/// 幅の違うネットどうしの接続 (§23.3.3) で、つながるビットに別の (暗黙の) ドライバがあれば止める。
#[test]
fn mismatched_ports_with_another_driver_are_guarded() {
    for src in [
        // 孫が部分選択を通して読む。
        "module g(input i, output r); assign r = i; endmodule\n\
         module c(output [3:0] o, output r); g x(.i(o[0]), .r(r)); endmodule\n\
         module top; wire [7:0] b; wire r; c u(b, r); assign b[0] = 1'b1; endmodule\n",
        // 階層名で読む。
        "module c(output [3:0] o); endmodule\n\
         module top; wire [7:0] b; c u(b); assign b[0] = 1'b1; initial #1 $display(\"%b\", u.o);\n\
         endmodule\n",
        // 誰も読まない (読みは調べない)。
        "module c(output [3:0] o); endmodule\n\
         module top; wire [7:0] b; c u(b); assign b[4:3] = 2'b11; endmodule\n",
        // 暗黙のドライバ。
        "module c(output [3:0] o); endmodule\nmodule top; tri0 [7:0] b; c u(b); endmodule\n",
        "module c(output [3:0] o); endmodule\nmodule top; tri1 [7:0] b; c u(b); endmodule\n",
        "module c(output [3:0] o); endmodule\nmodule top; supply1 [7:0] b; c u(b); endmodule\n",
        // trireg の電荷も相手から見えるはずの値。
        "module c(output [3:0] o); endmodule\nmodule top; trireg [7:0] b; c u(b); endmodule\n",
        "module c(i); input [7:0] i; tri1 [7:0] i; endmodule\n\
         module top; wire [3:0] b; c u(b); endmodule\n",
    ] {
        fails(src, &["UN0499"]);
    }
    // 拡張されたビットだけの重なり、片側が変数の接続は通す。
    let l = run("module c(output [3:0] o); assign o = 4'h5; endmodule\n\
         module d(input [7:0] i); assign i[7:4] = 4'h0; initial #1 $display(\"%b\", i); endmodule\n\
         module r(output reg [3:0] o); initial o = 4'bz01z; endmodule\n\
         module top; wire [7:0] b; c u(b); assign b[7:4] = 4'h0;\n\
           wire [3:0] n; assign n = 4'h9; d v(n); tri1 [7:0] t; r w(t);\n\
           initial #2 $display(\"%b %b\", b, t); endmodule\n");
    assert_eq!(l, ["00001001", "00000101 00001011"]);
}

/// §4.3 の規則 (5)、M2-TC41: 同じ特殊化のインスタンスで、`u1` は枠、`u2` は直接、`u3` はその逆の組に書く。
#[test]
fn one_specialization_drives_slots_and_nets() {
    let l = run(
        "module leaf(output o, output [1:0] p, input a); wire m [0:1];\n\
           assign o = a; assign #1 p[1] = a; assign p[0] = ~a; assign m[1] = o; assign m[0] = p[1];\n\
           initial #5 $display(\"%m %b%b\", m[1], m[0]); endmodule\n\
         module top; reg a; wire [2:0] o; wire [1:0] p1, p2, p3;\n\
           leaf u1(o[0], p1, a); leaf u2(o[1], p2, a); leaf u3(o[2], p3, a);\n\
           assign o[0] = 1'b0; assign p3 = 2'b00;\n\
           initial begin a = 1; #6 $display(\"%b %b %b %b\", o, p1, p2, p3);\n\
             a = 0; #2 $display(\"%b %b %b %b\", o, p1, p2, p3); end endmodule\n",
    );
    assert_eq!(
        l,
        [
            "top.u1 x1",
            "top.u2 11",
            "top.u3 1x",
            "11x 10 10 x0",
            "000 01 01 0x"
        ]
    );
}

/// §10.3、§6.6、M2-T14a-slot: 1 本のバスを分けて駆動するインスタンスと、一部のビットの多重ドライバ・強度・遅延・
/// 連結・範囲外 (§11.5.1)・負の向きの範囲。枠は駆動するビットだけを持つ。
#[test]
fn drivers_of_parts_of_a_bus() {
    let l = run(
        "module d(input e, input [3:0] v, output [3:0] y); assign y = e ? v : 4'bz; endmodule\n\
         module ff(input c, output reg [3:0] q); initial q = 4'h3; always @(posedge c) q <= q + 1;\n\
         endmodule\n\
         module top; reg e, c; reg [3:0] v; wire [15:0] n; wire [0:7] r; wire [7:0] s, t;\n\
           wire [7:0] #3 k;\n\
           d a0(e, v, n[3:0]); d a1(e, 4'h9, n[7:4]); d b1(~e, 4'h6, n[7:4]);\n\
           ff f0(c, n[11:8]); ff f1(c, n[15:12]); assign n[12] = 1'b1;\n\
           assign r[2:5] = v; assign r[4:7] = 4'b1zz0;\n\
           assign {s[9:6], s[1]} = {v, e}; assign s[7:5] = 3'bz1z;\n\
           assign (weak0, weak1) t[5:2] = v; assign (pull0, pull1) t[4:3] = 2'b0z;\n\
           assign #2 k[3:0] = v; assign k[7:2] = 6'bzz01zz;\n\
           initial begin c = 0; e = 1; v = 4'b0110;\n\
             #1 $display(\"%b %b %b %b\", n, r, s, t);\n\
             c = 1; e = 0; #1 $display(\"%b %b\", n, s);\n\
             #8 $display(\"%b\", k); v = 4'b1001; #1 $display(\"%b %b %b\", r, s, t);\n\
             #9 $display(\"%b\", k); end endmodule\n",
    );
    assert_eq!(
        l,
        [
            // f1 の 0011 と n[12] = 1。r[4] = 1 と 1、r[5] = 0 と z。s[7] = 1 と z、s[6] = 0 と 1。
            // t[4]: pull の 0 が weak の 1 に勝つ (§28.12.1)。
            "0011001110010110 zz0110z0 1xzzzz1z zz0010zz",
            // f1 = 0100 と n[12] = 1。a0 と a1 は z、b1 が 0110。s[1] = e = 0。
            "010x01000110zzzz 1xzzzz0z",
            "zz010110",
            "zz10x1z0 01zzzz0z zz1001zz",
            "zz011001",
        ]
    );
}
