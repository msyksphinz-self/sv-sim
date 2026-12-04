// lfsr -- 16 ビットのフィボナッチ型 LFSR (x^16+x^14+x^13+x^11+1) と 8 ビットのガロア型 LFSR。
// 種のロード付き。VCD を比べる。
// IEEE 1800-2023: §11.4.8 (ビット単位の演算子)、§11.4.9 (リダクション演算子)、§11.4.12 (連結)、
// §10.4.2 (ノンブロッキング代入)、§21.7 (VCD)。
// 競合なし: 刺激と表示は立ち下がり、DUT は立ち上がりで NBA。
`timescale 1ns/1ns

module lfsr16 (
  input             clk,
  input             load,
  input      [15:0] seed,
  output reg [15:0] r
);
  wire fb = r[15] ^ r[13] ^ r[12] ^ r[10];
  always @(posedge clk)
    if (load) r <= seed;
    else      r <= {r[14:0], fb};
endmodule

module lfsr8g #(parameter [7:0] TAPS = 8'hb8) (
  input            clk,
  input            load,
  input      [7:0] seed,
  output reg [7:0] r
);
  always @(posedge clk)
    if (load)      r <= seed;
    else if (r[0]) r <= (r >> 1) ^ TAPS;
    else           r <= r >> 1;
endmodule

module top;
  reg         clk;
  reg         load;
  reg  [15:0] seed16;
  reg  [7:0]  seed8;
  wire [15:0] r16;
  wire [7:0]  r8;
  wire        par16 = ^r16;
  reg  [5:0]  k;

  lfsr16 u_f (.clk(clk), .load(load), .seed(seed16), .r(r16));
  lfsr8g #(.TAPS(8'hb8)) u_g (.clk(clk), .load(load), .seed(seed8), .r(r8));

  initial clk = 1'b0;
  always #5 clk = ~clk;

  initial begin
    $dumpfile("dump.vcd");
    $dumpvars(1, top);
  end

  initial begin
    load = 1'b1; seed16 = 16'hace1; seed8 = 8'h01;
    #1;
    @(negedge clk);
    load = 1'b0;
    for (k = 0; k < 24; k = k + 1) begin
      @(negedge clk);
      $display("%0d r16=%h r8=%h par16=%b", $time, r16, r8, par16);
    end
    // 種を変えて再ロード
    load = 1'b1; seed16 = 16'h0001; seed8 = 8'hff;
    @(negedge clk);
    load = 1'b0;
    repeat (8) begin
      @(negedge clk);
      $display("%0d r16=%h r8=%h par16=%b", $time, r16, r8, par16);
    end
    $finish;
  end
endmodule
