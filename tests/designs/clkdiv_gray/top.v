// clkdiv_gray -- 3 分周のイネーブルパルスで進むグレイコードカウンタと、グレイ → 2 進の変換関数
// (for ループ)。派生クロックは使わず、イネーブルで分周する。VCD を比べる。
// IEEE 1800-2023: §11.4.10 (シフト)、§11.4.8 (XOR)、§13.4 (関数)、§12.7.1 (for)、§21.7 (VCD)。
// 競合なし: 刺激と表示は立ち下がり、DUT は立ち上がりで NBA。
`timescale 1ns/1ns

module divgray #(parameter N = 4, parameter DIV = 3) (
  input              clk,
  input              rst,
  output reg [N-1:0] gray,
  output reg         tick
);
  reg [1:0]   div_cnt;
  reg [N-1:0] bin;

  always @(posedge clk)
    if (rst) begin
      div_cnt <= 2'd0;
      tick    <= 1'b0;
      bin     <= {N{1'b0}};
      gray    <= {N{1'b0}};
    end else begin
      if (div_cnt == DIV - 1) begin
        div_cnt <= 2'd0;
        tick    <= 1'b1;
        bin     <= bin + 1'b1;
        gray    <= (bin + 1'b1) ^ ((bin + 1'b1) >> 1);
      end else begin
        div_cnt <= div_cnt + 2'd1;
        tick    <= 1'b0;
      end
    end
endmodule

module top;
  reg        clk;
  reg        rst;
  wire [3:0] gray;
  wire       tick;
  reg  [3:0] prev;
  reg  [5:0] cyc;

  divgray #(4, 3) u_dg (.clk(clk), .rst(rst), .gray(gray), .tick(tick));

  function [3:0] gray2bin(input [3:0] g);
    integer i;
    begin
      gray2bin[3] = g[3];
      for (i = 2; i >= 0; i = i - 1)
        gray2bin[i] = gray2bin[i + 1] ^ g[i];
    end
  endfunction

  function [2:0] popcount4(input [3:0] v);
    integer i;
    begin
      popcount4 = 3'd0;
      for (i = 0; i < 4; i = i + 1)
        popcount4 = popcount4 + v[i];
    end
  endfunction

  initial clk = 1'b0;
  always #5 clk = ~clk;

  initial begin
    $dumpfile("dump.vcd");
    $dumpvars(1, top);
  end

  initial begin
    rst = 1'b1;
    #1;
    @(negedge clk);
    rst = 1'b0;
    prev = 4'd0;
    for (cyc = 0; cyc < 50; cyc = cyc + 1) begin
      @(negedge clk);
      if (tick)
        $display("%0d gray=%b bin=%0d changed_bits=%0d", $time, gray, gray2bin(gray), popcount4(gray ^ prev));
      prev = gray;
    end
    $finish;
  end
endmodule
