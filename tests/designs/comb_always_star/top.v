// comb_always_star -- @* の組合せ回路: 右辺の添字 (y = v[i])、左辺に変数の添字があるもの
// (o = 0; o[sel] = d;  左辺の添字の信号も感度に入る、plan R-27)、メモリの要素を読むもの、
// 関数を呼ぶもの、@(*) の書き方。NBA の左辺の動的な添字 (予約した時点の添字で書く、R-27)。
// IEEE 1800-2023: §9.4.2.2 (暗黙のイベント式 @*)、§10.4.2 (NBA の左辺は予約時に評価)、§11.5.1、§7.4。
// 競合なし: 入力は TB の 1 プロセスが変え、#1 後に読む (@* の入力は時刻 0 では変えない)。
// クロックの部分は、刺激を立ち下がり、DUT を立ち上がりの NBA にする。
`timescale 1ns/1ns

module top;
  reg  [7:0] v;
  reg  [2:0] i;
  reg        y;
  reg  [2:0] sel;
  reg        d;
  reg  [7:0] o;
  reg  [7:0] mem [0:3];
  reg  [1:0] ma;
  reg  [7:0] mo;
  reg  [3:0] f_in;
  reg  [2:0] f_out;
  reg        clk;
  reg  [1:0] wp;
  reg        we;
  reg  [7:0] din;
  reg  [7:0] buf_ [0:3];
  reg  [3:0] bits;
  integer    k;

  function [2:0] ones(input [3:0] x);
    ones = x[0] + x[1] + x[2] + x[3];
  endfunction

  always @* y = v[i];

  always @* begin
    o = 8'b0;
    o[sel] = d;
  end

  always @(*) mo = mem[ma] ^ 8'h0f;

  always @* f_out = ones(f_in);

  initial clk = 1'b0;
  always #5 clk = ~clk;

  // NBA の左辺の動的な添字
  always @(posedge clk)
    if (we) begin
      buf_[wp] <= din;
      wp <= wp + 2'd1;
    end

  initial begin
    #1;
    v = 8'b1010_0110; i = 3'd0; sel = 3'd0; d = 1'b1; ma = 2'd0; f_in = 4'b0000; we = 1'b0;
    for (k = 0; k < 4; k = k + 1) mem[k] = 8'h10 * (k + 1);
    #1 $display("y=%b o=%b mo=%h f_out=%0d", y, o, mo, f_out);
    // v だけ変える / i だけ変える
    v = 8'b1010_0111;
    #1 $display("v changed: y=%b", y);
    i = 3'd2;
    #1 $display("i=2: y=%b", y);
    i = 3'd3;
    #1 $display("i=3: y=%b", y);
    // sel だけ変える (左辺の添字)、d だけ変える
    sel = 3'd5;
    #1 $display("sel=5: o=%b", o);
    sel = 3'd7;
    #1 $display("sel=7: o=%b", o);
    d = 1'b0;
    #1 $display("d=0: o=%b", o);
    // メモリの添字と要素
    ma = 2'd2;
    #1 $display("ma=2: mo=%h", mo);
    mem[2] = 8'hf0;
    #1 $display("mem[2]=f0: mo=%h", mo);
    // 関数を呼ぶ @*
    f_in = 4'b1011;
    #1 $display("f_in=1011: f_out=%0d", f_out);

    // NBA の左辺の動的な添字 (同じプロセスで添字を変えても、予約時の添字に書く)
    bits = 4'b0000;
    k = 0;
    bits[k] <= 1'b1;
    k = 2;
    bits[k] <= 1'b1;
    k = 3;
    #1 $display("bits=%b (expect 0101)", bits);

    // クロックで FIFO 風に書く
    wp = 2'd0;
    @(negedge clk);
    we = 1'b1;
    for (k = 0; k < 4; k = k + 1) begin
      din = 8'ha0 + k;
      @(negedge clk);
    end
    we = 1'b0;
    for (k = 0; k < 4; k = k + 1)
      $display("buf_[%0d]=%h", k, buf_[k]);
    $display("wp=%0d", wp);
    $finish;
  end
endmodule
