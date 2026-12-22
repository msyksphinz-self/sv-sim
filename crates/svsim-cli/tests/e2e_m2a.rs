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
