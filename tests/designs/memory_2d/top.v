// memory_2d -- unpacked 配列: 多次元 (2 次元の行列と 3 次元)、integer の配列、real の配列、
// 降順の添字の配列、配列要素のビット選択・部分選択、範囲外の添字 (読むと x、書くと無視)、
// 2 次元の配列の行列積、同期書き込み・非同期読み出しのメモリ。
// IEEE 1800-2023: §7.4 (packed と unpacked の配列)、§7.4.6 (配列の添字の範囲外)、§11.5.2 (配列の要素)、
// §11.5.1 (要素のビット選択)。
// 避けるもの: VCD にメモリ配列を出すこと。
// 競合なし: 書き込みは立ち上がりで NBA、アドレスとデータは立ち下がり、表示は立ち下がり。
`timescale 1ns/1ns

module ram #(parameter AW = 3, parameter DW = 8) (
  input           clk,
  input           we,
  input  [AW-1:0] addr,
  input  [DW-1:0] wd,
  output [DW-1:0] rd
);
  reg [DW-1:0] m [(1<<AW)-1:0];
  assign rd = m[addr];
  always @(posedge clk)
    if (we) m[addr] <= wd;
endmodule

module top;
  reg  [7:0] ma [0:2][0:2];
  reg  [7:0] mb [0:2][0:2];
  reg [15:0] mc [0:2][0:2];
  reg  [3:0] cube [0:1][0:1][0:1];
  integer    iarr [1:4];
  real       rarr [0:2];
  reg  [7:0] down [7:4];
  integer    i, j, k;
  reg  [3:0] bad;

  reg        clk;
  reg        we;
  reg  [2:0] addr;
  reg  [7:0] wd;
  wire [7:0] rd;

  ram #(.AW(3), .DW(8)) u_ram (.clk(clk), .we(we), .addr(addr), .wd(wd), .rd(rd));

  initial clk = 1'b0;
  always #5 clk = ~clk;

  initial begin
    #1;
    // 行列積 mc = ma * mb
    for (i = 0; i < 3; i = i + 1)
      for (j = 0; j < 3; j = j + 1) begin
        ma[i][j] = i * 3 + j + 1;
        mb[i][j] = (i == j) ? 8'd2 : 8'd1;
      end
    for (i = 0; i < 3; i = i + 1)
      for (j = 0; j < 3; j = j + 1) begin
        mc[i][j] = 0;
        for (k = 0; k < 3; k = k + 1)
          mc[i][j] = mc[i][j] + ma[i][k] * mb[k][j];
      end
    for (i = 0; i < 3; i = i + 1)
      $display("mc[%0d] = %3d %3d %3d", i, mc[i][0], mc[i][1], mc[i][2]);
    // 3 次元
    for (i = 0; i < 2; i = i + 1)
      for (j = 0; j < 2; j = j + 1)
        for (k = 0; k < 2; k = k + 1)
          cube[i][j][k] = i * 4 + j * 2 + k;
    $display("cube[1][0][1]=%0d cube[0][1][1]=%0d", cube[1][0][1], cube[0][1][1]);
    // 要素のビット選択・部分選択
    $display("ma[2][2]=%b ma[2][2][3]=%b ma[2][2][7:4]=%b ma[1][0][2 +: 3]=%b",
             ma[2][2], ma[2][2][3], ma[2][2][7:4], ma[1][0][2 +: 3]);
    ma[0][0][7:4] = 4'ha;
    ma[0][1][0] = 1'b0;
    $display("ma[0][0]=%h ma[0][1]=%h", ma[0][0], ma[0][1]);
    // integer と real の配列
    for (i = 1; i <= 4; i = i + 1) iarr[i] = -i * 100;
    $display("iarr: %0d %0d %0d %0d", iarr[1], iarr[2], iarr[3], iarr[4]);
    rarr[0] = 0.5; rarr[1] = rarr[0] * 3.0; rarr[2] = rarr[1] + rarr[0];
    $display("rarr: %f %f %f", rarr[0], rarr[1], rarr[2]);
    // 降順の添字
    for (i = 4; i <= 7; i = i + 1) down[i] = 8'h10 * i;
    $display("down[7]=%h down[4]=%h", down[7], down[4]);
    // 範囲外の添字: 読むと x、書くと無視
    bad = 4'd9;
    $display("down[9]=%h ma[3][0]=%h iarr[bad]=%0d", down[bad], ma[bad - 4'd6][0], iarr[bad]);
    down[bad] = 8'hee;
    bad = 4'bxx00;
    $display("down[x]=%h", down[bad]);
    down[bad] = 8'hdd;
    $display("down after ignored writes: %h %h %h %h", down[4], down[5], down[6], down[7]);

    // 同期書き込み・非同期読み出しのメモリ
    we = 1'b0; addr = 3'd0; wd = 8'h00;
    @(negedge clk);
    we = 1'b1;
    for (i = 0; i < 8; i = i + 1) begin
      addr = i; wd = 8'hc0 + i * 3;
      @(negedge clk);
    end
    we = 1'b0;
    for (i = 7; i >= 0; i = i - 2) begin
      addr = i;
      #1 $display("%0t ram[%0d]=%h", $time, addr, rd);
    end
    $finish;
  end
endmodule
