// shift_register -- 直列入力・並列出力 (SIPO) と、並列ロード・直列出力 (PISO) のシフトレジスタ、
// ノンブロッキング代入で書いた 3 段のパイプライン。VCD を比べる。
// IEEE 1800-2023: §10.4.2 (ノンブロッキング代入: 同じエッジで読んだ値は更新前)、§11.4.12 (連結)、
// §11.5.1 (ビット選択)、§21.7 (VCD)。
// 競合なし: 刺激と表示は立ち下がり、DUT は立ち上がりで NBA。
`timescale 1ns/1ns

module sipo #(parameter W = 8) (
  input              clk,
  input              sin,
  output reg [W-1:0] q
);
  always @(posedge clk)
    q <= {q[W-2:0], sin};
endmodule

module piso (
  input            clk,
  input            load,
  input      [7:0] d,
  output           sout
);
  reg [7:0] sr;
  assign sout = sr[7];
  always @(posedge clk)
    if (load) sr <= d;
    else      sr <= {sr[6:0], 1'b0};
endmodule

module top;
  reg        clk;
  reg        sin;
  reg        load;
  reg  [7:0] d;
  wire [7:0] q;
  wire       sout;
  reg        s1, s2, s3;
  reg [15:0] pattern;
  reg  [4:0] k;

  sipo #(8) u_sipo (.clk(clk), .sin(sin), .q(q));
  piso      u_piso (.clk(clk), .load(load), .d(d), .sout(sout));

  // ノンブロッキングの 3 段パイプライン (書く順を逆にしても結果は同じ)
  always @(posedge clk) begin
    s3 <= s2;
    s1 <= sin;
    s2 <= s1;
  end

  initial clk = 1'b0;
  always #5 clk = ~clk;

  initial begin
    $dumpfile("dump.vcd");
    $dumpvars(1, top);
  end

  initial begin
    pattern = 16'b1011_0010_1110_0101;
    sin = 1'b0; load = 1'b1; d = 8'hc5;
    #1;
    @(negedge clk);
    load = 1'b0;
    for (k = 0; k < 16; k = k + 1) begin
      sin = pattern[15 - k];
      @(negedge clk);
      $display("%0d sin=%b q=%b s=%b%b%b sout=%b", $time, sin, q, s1, s2, s3, sout);
    end
    $finish;
  end
endmodule
