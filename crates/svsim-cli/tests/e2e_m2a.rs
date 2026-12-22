//! M2a の解決 (多重ドライバ、ネットの型、強度、遅延、ポートの別名) を、Verilog のソースから `svsim run` で
//! 確かめる (M2-T14a。M2-TC29・TC38・TC39・TC41・TC48 など)。期待値は規格の表と M2 plan.md から手で求めた。
//! ゲート・`inout`・`force` は M2-T14b。`%v` を使う項目は M2-T16a (書式は暫定 V-80)。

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
    // 書き込み先が配線論理で、もとの側の種別が違う (表 6-3・6-4): 1 つのネットなら 0001 に決まるのに x が渡る。
    for src in [
        "module c(output [3:0] q); assign q = 4'b0011; assign q = 4'b0101; endmodule\n\
         module top; wand [7:0] a; c u(a); endmodule\n",
        "module c(q); input [3:0] q; wand [3:0] q; endmodule\n\
         module top; wire [7:0] a; assign a = 8'b0011; assign a = 8'b0101; c u(a); endmodule\n",
        // もとの側のドライバが 1 つでも止める (その先に別の接続がありうる)。
        "module c(q); input [3:0] q; trior [3:0] q; endmodule\n\
         module top; wand [7:0] a; assign a = 8'b0011; c u(a); endmodule\n",
    ] {
        fails(src, &["UN0499"]);
    }
    // 同じ種別、変数、拡張されたビットだけなら通す。
    let l = run(
        "module c(q); input [3:0] q; wand [3:0] q; initial #1 $display(\"%b\", q); endmodule\n\
         module r(output reg [3:0] o); initial o = 4'b0110; endmodule\n\
         module top; triand [7:0] a; assign a = 8'b0011; assign a = 8'b0101; c u(a);\n\
           wand [7:0] w; r v(w); initial #2 $display(\"%b\", w); endmodule\n",
    );
    assert_eq!(l, ["0001", "00000110"]);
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

/// M2-TC45 (§23.3.3、§28.6): 2 段の `inout` のバスを `assign` と `bufif1` で駆動する。
#[test]
fn tc45_bidirectional_bus() {
    let l = run(r#"// M2-TC45  §23.3.3, §28.6
module dev(inout [7:0] bus, input oe, input [7:0] d, output [7:0] q);
  assign bus = oe ? d : 8'bz;
  assign q = bus;
endmodule
module mid(inout [7:0] bus, input oe, input [7:0] d, output [7:0] q);
  dev u(.bus(bus), .oe(oe), .d(d), .q(q));
endmodule
module top;
  wire [7:0] bus; reg oeA, oeB, oeC, dC; reg [7:0] dA, dB; wire [7:0] qA, qB;
  mid a(.bus(bus), .oe(oeA), .d(dA), .q(qA));
  mid b(.bus(bus), .oe(oeB), .d(dB), .q(qB));
  bufif1 (bus[0], dC, oeC);
  initial begin
    oeA = 0; oeB = 0; oeC = 0; dA = 8'h0F; dB = 8'hFF; dC = 1;
    #1 $display("%0t %b %b %b", $time, bus, qA, qB);
    oeA = 1;
    #1 $display("%0t %b %b %b", $time, bus, qA, qB);
    oeA = 0; oeB = 1;
    #1 $display("%0t %b %b %b", $time, bus, qA, qB);
    oeA = 1;
    #1 $display("%0t %b", $time, bus);
    oeA = 0; oeB = 0; oeC = 1;
    #1 $display("%0t %b %v", $time, bus, bus[0]);
    oeC = 1'bx;
    #1 $display("%0t %b %v", $time, bus, bus[0]);
    oeA = 1; dA = 8'h00;
    #1 $display("%0t %b %v", $time, bus, bus[0]);
  end
endmodule
"#);
    assert_eq!(
        l,
        [
            "1 zzzzzzzz zzzzzzzz zzzzzzzz",
            "2 00001111 00001111 00001111",
            "3 11111111 11111111 11111111",
            "4 xxxx1111",
            "5 zzzzzzz1 St1",
            "6 zzzzzzzx StH",
            "7 0000000x StX",
        ]
    );
}

/// M2-TC48 (§28.16、Table 28-9、§10.3.3、暫定 V-99〜V-101・V-115): ゲートと連続代入の慣性遅延。
#[test]
fn tc48_gate_and_assign_delays() {
    let l = run(
        r#"// M2-TC48  §28.16 Table 28-9, §10.3.3。暫定 [V-99, V-100, V-101, V-115]
module top;
  reg a, b, p, q, d, en, x1, x2; reg [3:0] s;
  wire y, y2, y3, yo; wire [3:0] v; wire #3 nd;
  and    #(2,3)   g1(y,  a, b);
  buf    #4       g2(y2, p);
  bufif1 #(1,2,3) g3(y3, d, en);
  assign #5 yo = x1 | x2;
  assign #(2,3,4) v = s;
  assign #2 nd = q;
  always @(y)  $display("%0t y=%b",  $time, y);
  always @(y2) $display("%0t y2=%b", $time, y2);
  always @(y3) $display("%0t y3=%b", $time, y3);
  always @(yo) $display("%0t yo=%b", $time, yo);
  always @(v)  $display("%0t v=%b",  $time, v);
  always @(nd) $display("%0t nd=%b", $time, nd);
  initial begin
    a = 0; b = 0; p = 0; q = 0; d = 1; en = 0; x1 = 0; x2 = 0; s = 4'b0000;
    #10 a = 1; b = 1;                 // 10
    #10 b = 0;                        // 20
    #10 b = 1'bx;                     // 30
    #10 b = 0;                        // 40
    #10 p = 1; #2 p = 0;              // 50, 52: 幅 2 < 4
    #8  p = 1; #5 p = 0;              // 60, 65: 幅 5 > 4
    #15 q = 1; #10 q = 0;             // 80, 90
    #10 en = 1;                       // 100
    #10 en = 0;                       // 110
    #10 en = 1'bx;                    // 120
    #10 x1 = 1;                       // 130
    #2  x2 = 1;                       // 132
    #8  x1 = 0; x2 = 0;               // 140
    #2  x1 = 1;                       // 142
    #18 s = 4'b0001;                  // 160
    #10 s = 4'b0000;                  // 170
    #10 s = 4'bzzzz;                  // 180
    #10 s = 4'b0x01;                  // 190
    #20 $finish;                      // 210
  end
endmodule
"#,
    );
    let (init, rest) = l.split_at(l.iter().position(|x| x.starts_with("12 ")).unwrap());
    let mut init = init.to_vec();
    init.sort();
    assert_eq!(
        init,
        ["3 v=0000", "3 y3=z", "3 y=0", "4 y2=0", "5 nd=0", "5 yo=0"]
    );
    assert_eq!(
        rest,
        [
            "12 y=1",
            "23 y=0",
            "32 y=x",
            "43 y=0",
            "64 y2=1",
            "69 y2=0",
            "85 nd=1",
            "95 nd=0",
            "101 y3=1",
            "113 y3=z",
            "121 y3=x",
            "135 yo=1",
            "162 v=0001",
            "173 v=0000",
            "184 v=zzzz",
            "192 v=0x01",
        ]
    );
}

/// §10.3.3、plan §4.11 (M2-T11e): ベクタのネットの遅延は、1 ビットずつ駆動しても、旧値と新値の**全体**で選ぶ
/// (全ビット 0 へは fall、全ビット z へは turnoff、ほかは rise)。4 値の単位 (`Res4`) と強度の単位 (`Strength`) の両方。
#[test]
fn net_delay_looks_at_the_whole_vector() {
    for gate in ["", "(weak0,pull1) "] {
        let bits: String = (0..70)
            .map(|i| format!("bufif1 {gate}(y[{i}], a[{i}], en[{i}]);\n"))
            .collect();
        let l = run(&format!(
            "module top; reg [69:0] a, en; wire [69:0] #(2, 5, 9) y;\n{bits}\
             always @(y) $display(\"%0t %h\", $time, y);\n\
             initial begin a = 0; en = ~70'b0;\n\
               #100 a = 70'h3;\n\
               #100 a[0] = 0;\n\
               #100 a[1] = 0;\n\
               #100 a[69] = 1; #1 a[0] = 1;\n\
               #100 en[69:1] = 0;\n\
               #100 en[0] = 0;\n\
               #100 a[69] = 0; en[69] = 1;\n\
             end endmodule\n"
        ));
        assert_eq!(
            l,
            [
                "5 000000000000000000", // 全ビット x から全ビット 0 へ
                "102 000000000000000003",
                "202 000000000000000002",
                "305 000000000000000000",
                "403 200000000000000001",
                "503 zzzzzzzzzzzzzzzzzZ",
                "610 zzzzzzzzzzzzzzzzzz",
                "703 Zzzzzzzzzzzzzzzzzz",
            ],
            "{gate}"
        );
    }
}

/// §4.4.2、§6.6.4、§28.15.2: `trireg` の電荷は、駆動が切れる直前の値。ブロッキング代入で変わったデータは、同じ時刻の
/// NBA で制御が切れる前に伝わる (M2-T11e で、乱数の設計の食い違いを追って確かめた形)。別の時刻に一瞬だけ駆動した値と、
/// `force` の最後の値 (V-125) も残る。
#[test]
fn trireg_keeps_the_last_drive_between_samples() {
    let l = run(r#"
module top; reg d, off; trireg t; pmos (t, d, off);
  initial begin
    d = 0; off = 0; #1 $display("%b %v", t, t);
    d = 1; off <= 1; #1 $display("%b %v", t, t);
    off = 0; d = 0; #1 off = 1; #1 d = 1; #1 $display("%b %v", t, t);
    force t = 1; #1 release t; #1 $display("%b %v", t, t);
  end endmodule
"#);
    assert_eq!(l, ["0 St0", "1 Me1", "0 Me0", "1 Me1"]);
}

/// 2 入力ゲートの表 (Table 28-3) と、`buf`/`not` (Table 28-4)、3 状態のゲート・MOS (Table 28-5・28-7。L/H は x)。
#[test]
fn gate_truth_tables() {
    let two = |k: &str| table(&format!("wire w; {k} g(w, a, b);"), "w");
    let inv = |t: [&str; 4]| t.map(|r| r.replace('0', "t").replace('1', "0").replace('t', "1"));
    let and = ["0000", "01xx", "0xxx", "0xxx"];
    let or = ["01xx", "1111", "x1xx", "x1xx"];
    let xor = ["01xx", "10xx", "xxxx", "xxxx"];
    assert_eq!(two("and"), and);
    assert_eq!(two("nand"), inv(and));
    assert_eq!(two("or"), or);
    assert_eq!(two("nor"), inv(or));
    assert_eq!(two("xor"), xor);
    assert_eq!(two("xnor"), inv(xor));
    // 行がデータ、列が制御。
    let hi = ["z0xx", "z1xx", "zxxx", "zxxx"];
    let lo = ["0zxx", "1zxx", "xzxx", "xzxx"];
    assert_eq!(two("bufif1"), hi);
    assert_eq!(two("bufif0"), lo);
    assert_eq!(two("notif1"), inv(hi));
    assert_eq!(two("notif0"), inv(lo));
    // MOS は z を通す (§28.7)。
    let (nmos, pmos) = (
        ["z0xx", "z1xx", "zxxx", "zzzz"],
        ["0zxx", "1zxx", "xzxx", "zzzz"],
    );
    for (n, p) in [("nmos", "pmos"), ("rnmos", "rpmos")] {
        assert_eq!(two(n), nmos);
        assert_eq!(two(p), pmos);
    }
    // cmos は nmos と pmos の並列 (§28.9)。
    assert_eq!(
        table("wire w; cmos g(w, a, b, 1'b1);", "w"),
        nmos,
        "only the n side conducts"
    );
    assert_eq!(
        table("wire w, u; buf g(w, a); not h(u, a);", "{w ^ b, u}"),
        table("wire w, u; assign w = a, u = ~a;", "{w ^ b, u}")
    );
}

/// §28.3、§10.3.4、V-120: 端子の形。式・広い信号・配列の要素・階層名・定数の入力、複数の出力、部分選択・要素・階層名・
/// 範囲外の出力。
#[test]
fn gate_terminals_of_every_form() {
    let l = run(
        r#"module sub(output [1:0] s); wire k; reg [3:0] r; assign s = {k, r[1]};
           initial r = 4'b0010; endmodule
         module top; reg [3:0] v; reg [1:0] m [1:4]; integer i; wire [1:0] s;
           wire [7:0] o; wire [3:0] e [0:1]; sub u(s);
           function f(input x); f = ~x; endfunction
           and (o[0], v[3], v);              // v の最下位
           and (o[1], v[3] & v[1], 1'b1);    // 式と定数
           or  (o[2], m[3][1], 1'b0);        // 配列の要素
           buf (o[3], o[4], u.r[1]);         // 出力 2 つ、階層名
           xor (u.k, f(v[0]), v[i]);         // 階層名の出力、関数、動的な選択
           not (e[1][2], v[9]);              // 範囲外の読みは x
           not (o[9], v[0]);                 // 範囲外の出力
           nand (o[7], {v[0], v[1]}, v[3:2], ^v);
           initial begin v = 4'b1011; m[3] = 2'b10; i = 1;
             #1 $display("%b %b %b %b", o, s, e[0], e[1]);
             v = 4'b1110; m[3] = 0; i = 0; u.r = 0; #1 $display("%b %b", o, s); end endmodule"#,
    );
    // 1: o[0]=1&1, o[1]=1&1, o[2]=1, o[4:3]=11, u.k = ~1 ^ 1 = 1, o[7] = ~(1 & 0 & 1) = 1。
    // 2: o[0]=1&0, o[1]=1, o[2]=0, o[4:3]=00, u.k = ~0 ^ 0 = 1, o[7] = ~(1 & 1 & 1) = 0。
    assert_eq!(l, ["1zz11111 11 zzzz zxzz", "0zz00010 10"]);
}

/// 組み合わせの帰還 (§28.4): NAND 2 つのラッチと、奇数個の反転の発振を遅延で止めない形。
#[test]
fn gate_feedback() {
    let l = run(
        r#"module top; reg sn, rn; wire q, qn; nand (q, sn, qn), (qn, rn, q);
           reg en; wire o; nand #5 (o, en, o); integer n; always @(o) n = n + 1;
           initial begin n = 0; en = 0; sn = 0; rn = 1; #20 $display("%b%b", q, qn);
             sn = 1; #1 $display("%b%b", q, qn); rn = 0; #1 $display("%b%b", q, qn);
             n = 0; en = 1; #51 $display("%0d", n); $finish; end endmodule"#,
    );
    assert_eq!(l, ["10", "10", "01", "10"]);
}

/// M2-TC32 (§10.6.2、暫定 V-90〜V-93): `force`/`release` (ネット、変数、部分選択、連結、階層名)。
#[test]
fn tc32_force_release() {
    let l = run(
        r#"// M2-TC32  IEEE 1800-2023 §10.6.2 (推定)。暫定 [V-90〜V-93]
module child(input i, output o); wire n; assign n = i; assign o = n; endmodule
module top;
  reg a, b; wire w; reg [3:0] r4, s4; wire [3:0] w4; wire ci, co;
  assign w = a;
  assign w4 = s4;
  child u(.i(ci), .o(co));
  assign ci = a;
  initial begin
    a = 0; b = 0; r4 = 4'h5; s4 = 4'h0;
    #1 force w = 1'b1;     $display("A %b", w);        // A 1   すぐに効く [V-93]
    a = 1; a = 0;
    #1 $display("B %b", w);                            // B 1
    release w;             $display("C %b", w);        // C 0   ネットはすぐドライバの値 (a=0)
    force r4 = 4'h3; r4 = 4'h7; $display("D %h", r4);  // D 3   手続きの代入は効かない
    release r4;            $display("E %h", r4);        // E 3   変数は値を保つ [V-91]
    r4 = 4'h9;             $display("F %h", r4);        // F 9
    force w4[1:0] = 2'b11; $display("G %b", w4);        // G 0011 [V-92]
    s4 = 4'b1100;
    #1 $display("H %b", w4);                           // H 1111
    release w4[1:0];       $display("I %b", w4);        // I 1100
    force w = b;           $display("J %b", w);         // J 0
    b = 1;
    #1 $display("K %b", w);                            // K 1   右辺に追従 [V-93]
    release w;
    force top.u.n = 1'b1;
    #1 $display("L %b %b", co, u.n);                   // L 1 1   階層名
    release top.u.n;
    #1 $display("M %b", co);                           // M 0   (a=0)
    force {w, w4} = 5'b1_0101;                         // ネットの連結
    #1 $display("N %b %b", w, w4);                     // N 1 0101
    release {w, w4};
    #1 $display("O %b %b", w, w4);                     // O 0 1100   (a=0, s4=1100)
  end
endmodule"#,
    );
    assert_eq!(
        l,
        [
            "A 1", "B 1", "C 0", "D 3", "E 3", "F 9", "G 0011", "H 1111", "I 1100", "J 0", "K 1",
            "L 1 1", "M 0", "N 1 0101", "O 0 1100",
        ]
    );
}

/// M2-TC33 (§10.6.1、暫定 V-91): 手続きの `assign`/`deassign` と `force` の優先。
#[test]
fn tc33_procedural_assign() {
    let l = run(r#"module top; reg [3:0] r4, s4;
           initial begin
             s4 = 2; assign r4 = s4; $display("%h", r4);
             r4 = 7; $display("%h", r4);
             s4 = 5; #1 $display("%h", r4);
             force r4 = 4'hF; $display("%h", r4);
             release r4; $display("%h", r4);
             deassign r4; s4 = 6; #1 $display("%h", r4);
             r4 = 1; $display("%h", r4);
             assign r4 = 4'hA; assign r4 = 4'hB; $display("%h", r4);
             deassign r4; deassign r4; r4 = 3; $display("%h", r4);
           end endmodule"#);
    assert_eq!(l, ["2", "2", "5", "f", "5", "5", "1", "b", "3"]);
}

/// M2-TC35 の 3・5 (§10.6.2、暫定 V-90): 置き換えられた `force` は古い右辺を追わない。コラプスしたポートの子の名前への
/// `force` は親にも見える。automatic のタスク・fork の子の中の `force` と、関数を呼ぶ右辺。
#[test]
fn tc35_followers() {
    let l = run(r#"module c(inout p); endmodule
           module top; wire w, n; reg a, b; c u(n);
           function f(input x); f = ~x; endfunction
           task automatic t(input d); begin #1 force w = f(a); end endtask
           initial begin a = 0; b = 0;
             force w = a; force w = b; a = 1; #1 $display("%b", w);
             b = 1; #1 $display("%b", w);
             force u.p = b; #1 $display("%b", n); b = 0; #1 $display("%b", n); release n;
             $display("%b %b", n, u.p);
             fork t(1); #3 a = 0; join #1 $display("%b", w); a = 1; #1 $display("%b", w);
           end endmodule"#);
    assert_eq!(l, ["0", "1", "1", "0", "z z", "1", "0"]);
}

/// M2-TC44 (§28.11、§28.12、§28.10): open-drain のバスと pullup。行 5 は暫定 V-81。
#[test]
fn tc44_open_drain() {
    let l = run(r#"module top;
  wire sda; reg d0, d1, d2;
  assign (strong0, highz1) sda = d0;
  assign (strong0, highz1) sda = d1;
  assign (strong0, highz1) sda = d2;
  pullup (sda);
  initial begin
    d0 = 1; d1 = 1; d2 = 1;
    #1 $display("%0t %b %v", $time, sda, sda);
    d1 = 0;
    #1 $display("%0t %b %v", $time, sda, sda);
    d0 = 0;
    #1 $display("%0t %b %v", $time, sda, sda);
    d0 = 1; d1 = 1;
    #1 $display("%0t %b %v", $time, sda, sda);
    d2 = 1'bx;
    #1 $display("%0t %b %v", $time, sda, sda);
    d2 = 1'bz;
    #1 $display("%0t %b %v", $time, sda, sda);
  end
endmodule
"#);
    let want = [
        "1 1 Pu1", "2 0 St0", "3 0 St0", "4 1 Pu1", "5 x 65X", "6 1 Pu1",
    ];
    assert_eq!(l, want);
}

/// M2-TC46 の 2〜5 (§6.6、§28.12.4、§28.15。暫定 V-82〜V-84・V-111): 配線論理・tri0/tri1・supply・trireg の強度。
#[test]
fn tc46_net_type_strengths() {
    let l = run(r#"module top; reg en, d;
           wand wa; assign (weak0, weak1) wa = 1'b0; assign wa = 1'b1;
           wor wo; assign (weak0, weak1) wo = 1'b1; assign wo = 1'b0;
           tri0 t0, u0; assign (weak0, weak1) t0 = 1'b1; tri1 t1, u1; assign (weak0, weak1) t1 = 1'b0;
           supply0 s0; assign s0 = 1'b1; supply1 s1;
           trireg tr; assign tr = en ? d : 1'bz;
           initial begin en = 1; d = 1;
             #1 $display("%b %v %b %v", wa, wa, wo, wo);
             $display("%b %v %b %v %v %v", t0, t0, t1, t1, u0, u1);
             $display("%b %v %v", s0, s0, s1);
             $display("%b %v", tr, tr); en = 0; #1 $display("%b %v", tr, tr);
             d = 0; en = 1; #1 $display("%b %v", tr, tr); en = 0; #1 $display("%b %v", tr, tr);
           end endmodule"#);
    let want = [
        "1 St1 0 St0",
        "0 Pu0 1 Pu1 Pu0 Pu1",
        "0 Su0 Su1",
        "1 St1",
        "1 Me1",
        "0 St0",
        "0 Me0",
    ];
    assert_eq!(l, want);
}

/// M2-TC49 (§21.2.1.5、Table 21-4〜21-6 記憶。暫定 V-80・V-113・V-114): `%v` の表の全行。
#[test]
fn tc49_percent_v() {
    let l = run(r#"module sub; wire n; pullup (n); endmodule
           module top; reg r1, rz, rx, cx, a, b, en; sub u();
           wire un, w0, p, q, s; supply1 s1; tri0 t0; wire [3:0] b4;
           assign (weak0, weak1) w0 = 1'b0;
           pullup (p); bufif1 (p, 1'b0, cx);
           pullup (q); bufif1 (pull0, pull1) (q, 1'b0, cx);
           pulldown (s); bufif1 (s, 1'b0, cx); bufif1 (weak0, weak1) (s, 1'b1, cx);
           trireg (small) tr; assign tr = en ? 1'b1 : 1'bz;
           assign b4 = 4'b01zx;
           initial begin r1 = 1; rz = 1'bz; rx = 1'bx; cx = 1'bx; a = 1; b = 1; en = 1; #1 en = 0;
             #1 $display("%v %v %v %v", r1, rz, rx, un);
             $display("%v %v %v", s1, t0, w0);
             $display("%v %v %v %b", p, q, s, s);
             $display("%v %v %v %v", tr, a & b, u.n, b4);
           end endmodule"#);
    let want = [
        "St1 HiZ StX HiZ",
        "Su1 Pu0 We0",
        "65X PuX 650 0",
        "Sm1 St1 Pu1 St0 St1 HiZ StX",
    ];
    assert_eq!(l, want);
}

/// §21.2.1.5、§11.5.1、§7.4.6: ベクタ・配列の選択、範囲外 (x)、配列の要素や部分選択につないだポート、幅。
#[test]
fn percent_v_selects_and_ports() {
    let l = run(r#"module leaf(inout io, input [1:0] i);
             initial #1 $display("%v|%v|%v", io, i, i[0]); endmodule
           module top; reg [3:0] mem [0:3]; wire [3:0] n; wire [3:0] na [1:2]; wire [2:5] up;
           assign (pull0, pull1) n = 4'b01zx; assign (weak0, weak1) na[1] = 4'b10zx;
           pullup (na[2][1]); assign (supply0, supply1) up[2:3] = 2'b01;
           leaf l(na[2][1], na[1][3:2]);
           initial begin mem[1] = 4'b0011;
             #2 $display("%v|%v|%v", n, n[2:1], n[3]);
             $display("%v|%v", n[5:2], n[9]);
             $display("%v|%v|%v|%v", na[1], na[2], na[1][3:2], na[7]);
             $display("%v|%v", mem[1], mem[1][1]);
             $display("%v|%v|%5v|%-5v|", up, up[3], n[3], n[3]);
           end endmodule"#);
    let want = [
        "Pu1|We1 We0|We0",
        "Pu0 Pu1 HiZ PuX|Pu1 HiZ|Pu0",
        "StX StX Pu0 Pu1|StX",
        "We1 We0 HiZ WeX|HiZ HiZ Pu1 HiZ|We1 We0|StX StX StX StX",
        "St0 St0 St1 St1|St1",
        "Su0 Su1 HiZ HiZ|Su1|  Pu0|Pu0  |",
    ];
    assert_eq!(l, want);
}

/// §21.2.2、§21.2.3: `$strobe` は時刻の終わりの強度。`$monitor` は `%v` の引数の 4 値の変化で表示し、強度だけの変化
/// (時刻 2) では表示しない (暫定 V-116)。§10.6.2: force 中は strong。`$swrite`/`$sformat` (§21.3.3)。
#[test]
fn percent_v_strobe_monitor_and_strings() {
    let l = run(r#"module top; reg a, en; reg [23:0] s; wire n; pullup (n);
           assign n = en ? a : 1'bz;
           initial begin en = 0; a = 0; $monitor("%0t mon %v", $time, n);
             #1 en = 1; $strobe("%0t st %v", $time, n);
             #1 en = 0; #1 en = 1; a = 1; #1 en = 0;
             #1 force n = 1'b0; #1 $sformat(s, "%v", n); $display("%s", s);
             release n; $swrite(s, "%v", n); $display("%s", s);
           end endmodule"#);
    let want = [
        "0 mon Pu1",
        "1 st St0",
        "1 mon St0",
        "2 mon Pu1",
        "5 mon St0",
        "St0",
        "Pu1",
        "6 mon Pu1",
    ];
    assert_eq!(l, want);
}

/// §13.4.3、§28.16、§6.7、§28.16.2: ネット・ゲート・`trireg` の減衰の遅延に、パラメータを渡した定数関数を使う。
#[test]
fn constant_functions_in_static_delays() {
    let l = run(r#"module m #(parameter P = 1)(input a);
             function integer f(input integer n); integer i;
               begin f = 0; for (i = 0; i < n; i = i + 1) f = f + 2; end endfunction
             wire #(f(P)) w; assign w = a; wire q; and #(f(P) + 1, f(2)) (q, a, a);
             trireg #(0, 0, f(3)) t; assign t = a ? 1'b1 : 1'bz;
             always @(w) if ($time > 9) $display("%0t w%0d", $time, P);
             always @(q) if ($time > 9) $display("%0t q%0d", $time, P);
             always @(t) if ($time > 9 && P == 1) $display("%0t t=%b", $time, t); endmodule
           module top; reg a; m #(1) u1(a); m #(4) u2(a);
             initial begin a = 0; #20 a = 1; #20 a = 0; #20 $finish; end endmodule"#);
    let want = [
        "20 t=1", "22 w1", "23 q1", "28 w4", "29 q4", "42 w1", "44 q1", "44 q4", "46 t=x", "48 w4",
    ];
    assert_eq!(l, want);
}

/// §21.3.3: 書式が変数の `$sformat` の `%v` は未対応 (引数の強度が分からないので、黙って strong と表示しない)。
#[test]
fn percent_v_in_a_runtime_format_is_unsupported() {
    fails(
        r#"module top; reg [15:0] f; reg [23:0] s; wire n; pullup (n);
           initial begin f = "%v"; #1 $sformat(s, f, n); $display("%s", s); end endmodule"#,
        &["UN5001"],
    );
}

/// §23.2.2.4: `inout` ポートの既定値は誤り。
#[test]
fn inout_port_default_is_rejected() {
    fails(
        "module m(inout [3:0] x, y = 1); endmodule\n\
         module top; wire [3:0] a, b; m u(a, b); endmodule\n",
        &["SM0035"],
    );
}

/// §6.10: 連結の中の未宣言の名前も暗黙のネットになり、インスタンスとゲートの間をつなぐ。
#[test]
fn implicit_nets_in_concatenations() {
    let l = run(r#"
module inv(input a, output y); assign y = ~a; endmodule
module top;
  reg [1:0] a; wire y;
  assign {n1, n2} = a;
  inv i1({n1}, {n3});
  and g(y, n3, {n2});
  initial begin
    a = 2'b01; #1 $display("%b %b", y, n3);
    a = 2'b11; #1 $display("%b %b", y, n3);
  end
endmodule
"#);
    assert_eq!(l, ["1 1", "0 0"]);
}
