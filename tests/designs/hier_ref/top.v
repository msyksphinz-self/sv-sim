// hier_ref -- 下向きの階層参照: 下位の変数・ネット・メモリを読む、下位の変数に書く、
// 階層名で下位のタスクと関数を呼ぶ (`u_dut.load(...)`、`top.u_dut.u_sub.peek(...)`)、
// 下位の名前付きイベントを起こす。
// IEEE 1800-2023: §23.6 (階層名)、§23.8 (上位から下位への参照)、§13.3 / §13.4 (タスク・関数の呼び出し)。
// 上向きの参照は M1 では使わない (M2)。
// 競合なし: TB は立ち下がりで書き・呼び、DUT は立ち上がりで NBA。読むのも立ち下がり。
`timescale 1ns/1ns

module sub;
  reg [7:0] r;
  reg [7:0] mem [0:3];
  event     kick;
  integer   kicks;

  function [7:0] peek(input [1:0] i);
    peek = mem[i];
  endfunction

  initial kicks = 0;
  always @(kick) begin
    kicks = kicks + 1;
    #1 $display("%0t %m kicked %0d", $time, kicks);
  end
endmodule

module dut (
  input clk
);
  reg  [7:0] cnt;
  wire [7:0] cnt_x2 = cnt << 1;

  sub u_sub ();

  always @(posedge clk)
    cnt <= cnt + 8'd1;

  task load(input [7:0] v);
    begin
      cnt = v;
      u_sub.r = v ^ 8'hff;
    end
  endtask

  function [7:0] twice(input [7:0] v);
    twice = v * 2;
  endfunction
endmodule

module top;
  reg     clk;
  integer i;

  dut u_dut (.clk(clk));

  initial clk = 1'b0;
  always #5 clk = ~clk;

  initial begin
    #1;
    @(negedge clk);
    u_dut.cnt = 8'h10;                       // 下位の変数に書く
    for (i = 0; i < 4; i = i + 1)
      top.u_dut.u_sub.mem[i] = 8'ha0 + i;    // 完全な階層名で下位のメモリに書く
    @(negedge clk);
    $display("%0t cnt=%h cnt_x2=%h", $time, u_dut.cnt, u_dut.cnt_x2);
    u_dut.load(8'h40);                       // 階層名でタスクを呼ぶ
    $display("%0t after load cnt=%h sub.r=%h", $time, u_dut.cnt, u_dut.u_sub.r);
    @(negedge clk);
    $display("%0t cnt=%h twice=%h peek2=%h", $time, top.u_dut.cnt,
             u_dut.twice(u_dut.cnt), top.u_dut.u_sub.peek(2'd2));
    -> u_dut.u_sub.kick;                     // 下位のイベントを起こす
    @(negedge clk);
    -> top.u_dut.u_sub.kick;
    @(negedge clk);
    $display("%0t kicks=%0d mem3=%h", $time, u_dut.u_sub.kicks, u_dut.u_sub.mem[3]);
    $finish;
  end
endmodule
