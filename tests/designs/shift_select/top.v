// shift_select -- シフト (<<, >>, <<<, >>>、シフト量が変数・大きすぎる・x)、部分選択とインデックス付きの
// 部分選択 (+:, -:)、範囲外のビット選択・部分選択 (読むと x、書くと無視)、添字が x の読み書き、
// 0 による割り算と剰余 (x)、repeat の回数が x/z (0 回) と 0、降順でない範囲 [0:7] のベクタ。
// IEEE 1800-2023: §11.4.10 (シフト)、§11.5.1 (ベクタのビット選択と部分選択、範囲外)、
// §11.4.2 (0 除算は x)、§12.7.2 (repeat の回数が x/z なら 0 回)。
// 避けるもの: repeat の回数が負 (計画 E-10 は 0 回だが、ここでは使わない)。
// 競合なし: プロセスは 1 つ。
`timescale 1ns/1ns

module top;
  reg  [7:0]  v;
  reg  [0:7]  asc;
  reg  [15:0] w;
  reg  [3:0]  ix;
  reg  [2:0]  sh;
  reg  [7:0]  q;
  integer     i;
  integer     n;

  initial begin
    #1;
    v = 8'b1011_0110;
    // シフト
    for (i = 0; i < 10; i = i + 3) begin
      sh = i;
      $display("i=%0d v<<i=%b v>>i=%b v<<sh=%b", i, v << i, v >> i, v << sh);
    end
    $display("v<<x=%b v>>4'bz=%b", v << 1'bx, v >> 4'bz000);
    $display("1<<40 (32-bit)=%h 64'd1<<40=%h", 1 << 40, 64'd1 << 40);

    // 部分選択
    w = 16'hbeef;
    $display("w[11:4]=%h w[3:0]=%h w[15]=%b", w[11:4], w[3:0], w[15]);
    for (i = 0; i < 16; i = i + 4)
      $display("w[%0d +: 4]=%h w[%0d -: 4]=%h", i, w[i +: 4], i + 3, w[i + 3 -: 4]);
    asc = 8'b1100_0101;
    $display("asc[0]=%b asc[0:3]=%b asc[2 +: 3]=%b asc[7 -: 2]=%b", asc[0], asc[0:3], asc[2 +: 3], asc[7 -: 2]);

    // 範囲外の読み出し: 範囲外のビットは x
    v = 8'hff;
    ix = 4'd9;
    $display("v[9]=%b v[ix=9]=%b v[9:6]=%b v[ix -: 4]=%b v[6 +: 4]=%b", v[9], v[ix], v[9:6], v[ix -: 4], v[6 +: 4]);
    ix = 4'bx;
    $display("v[x]=%b", v[ix]);
    // 範囲外・添字 x の書き込みは無視
    v[ix] = 1'b0;
    ix = 4'd12;
    v[ix] = 1'b0;
    v[ix -: 2] = 2'b00;
    $display("after ignored writes v=%h", v);
    // 一部だけ範囲内の部分選択の書き込み: 範囲内のビットだけ書く (§11.5.1)
    v[9 -: 4] = 4'b0000;
    $display("after partial write v[9-:4] v=%b", v);

    // 0 による割り算と剰余
    q = 8'd5;
    $display("5/0=%b 5%%0=%b 5/x=%b", q / 8'd0, q % 8'd0, q / 8'bx);
    n = 0;
    $display("int 7/n=%0d 7%%n=%0d", 7 / n, 7 % n);

    // repeat の回数
    n = 0;
    repeat (1'bx) n = n + 1;
    $display("repeat(x) ran %0d times", n);
    repeat (4'bz) n = n + 1;
    $display("repeat(z) ran %0d times", n);
    repeat (0) n = n + 1;
    $display("repeat(0) ran %0d times", n);
    ix = 4'd3;
    repeat (ix + 1) n = n + 1;
    $display("repeat(ix+1) ran %0d times", n);
    $finish;
  end
endmodule
