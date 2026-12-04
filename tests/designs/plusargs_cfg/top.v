// plusargs_cfg -- 実行時の引数 (meta.toml の plusargs) で設定を変える:
// $test$plusargs (前方一致)、$value$plusargs の %d / %h / %b / %s、無い引数 (0 を返し、変数は変えない)。
// 引数で決めた回数だけカウンタを回す。
// IEEE 1800-2023: §21.6 ($test$plusargs と $value$plusargs)。
// 避けるもの: %s で読んだ文字列を %s で表示すること (先頭の 0 のバイト、V-34)。比較と %h で確かめる。
// 競合なし: 刺激と表示は立ち下がり、DUT は立ち上がりで NBA。
`timescale 1ns/1ns

module top;
  reg         clk;
  reg  [7:0]  cnt;
  integer     cycles;
  reg  [15:0] mask;
  reg  [3:0]  bits;
  reg  [8*8:1] name;
  integer     missing;
  integer     ok_d, ok_h, ok_b, ok_s, ok_m;

  initial clk = 1'b0;
  always #5 clk = ~clk;

  always @(posedge clk)
    cnt <= cnt + 8'd1;

  initial begin
    missing = 99;
    cnt = 8'd0;
    $display("trace=%0d tra(prefix)=%0d nope=%0d", $test$plusargs("trace"), $test$plusargs("tra"), $test$plusargs("nope"));
    ok_d = $value$plusargs("cycles=%d", cycles);
    ok_h = $value$plusargs("mask=%h", mask);
    ok_b = $value$plusargs("bits=%b", bits);
    ok_s = $value$plusargs("name=%s", name);
    ok_m = $value$plusargs("missing=%d", missing);
    $display("ok: d=%0d h=%0d b=%0d s=%0d m=%0d", ok_d, ok_h, ok_b, ok_s, ok_m);
    $display("cycles=%0d mask=%h bits=%b missing=%0d", cycles, mask, bits, missing);
    $display("name==\"svsim\" -> %b, name=%h", name == "svsim", name);
    #1;
    repeat (cycles) @(negedge clk);
    $display("%0t cnt=%0d masked=%h", $time, cnt, {8'h00, cnt} & mask);
    $finish;
  end
endmodule
