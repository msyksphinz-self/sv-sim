// b1_cond_x_funcs -- B-1 必須設計 (5) (docs/milestones/M1/plan.md §9.2)。
// `?:` の条件が X (と Z) で、両方の枝に関数呼び出しがある。両方の枝を評価してビットごとに
// 合成し (同じビットはその値、違うビットは x)、両方の関数の副作用 (cnt の加算) が起きる。
// 条件が 0/1 のときは選ばれた枝だけを評価する。
// IEEE 1800-2023: §11.4.11 (条件演算子)、§13.4 (関数)。
// 期待値 (M1-TC42): c=x → y=1xx0, cnt +2。c=1 → 1100, cnt +1。c=0 → 1010, cnt +1。
// 両方の枝が z になる形 (V-8) は使わない。
// 競合なし: プロセスは 1 つ。
`timescale 1ns/1ns

module top;
  integer   cnt;
  integer   c1, c2;
  reg       c;
  reg       d;
  reg [1:0] cc;
  reg [3:0] y;
  reg [7:0] y8;

  function [3:0] f1(input dummy);
    begin
      cnt = cnt + 1;
      c1 = c1 + 1;
      f1 = 4'b1100;
    end
  endfunction

  function [3:0] f2(input dummy);
    begin
      cnt = cnt + 1;
      c2 = c2 + 1;
      f2 = 4'b1010;
    end
  endfunction

  function automatic [7:0] fa(input [7:0] v);
    begin
      cnt = cnt + 1;
      fa = v + 8'h01;
    end
  endfunction

  initial begin
    cnt = 0; c1 = 0; c2 = 0;
    #1;
    c = 1'bx;
    y = c ? f1(1'b0) : f2(1'b0);
    $display("c=%b y=%b cnt=%0d c1=%0d c2=%0d", c, y, cnt, c1, c2);
    c = 1'b1;
    y = c ? f1(1'b0) : f2(1'b0);
    $display("c=%b y=%b cnt=%0d c1=%0d c2=%0d", c, y, cnt, c1, c2);
    c = 1'b0;
    y = c ? f1(1'b0) : f2(1'b0);
    $display("c=%b y=%b cnt=%0d c1=%0d c2=%0d", c, y, cnt, c1, c2);
    c = 1'bz;
    y = c ? f1(1'b0) : f2(1'b0);
    $display("c=%b y=%b cnt=%0d c1=%0d c2=%0d", c, y, cnt, c1, c2);
    #1;
    // 8 ビット: 0e+1=0f と fe+1=ff の合成 → xxxx1111
    c = 1'bx;
    y8 = c ? fa(8'h0e) : fa(8'hfe);
    $display("c=%b y8=%b cnt=%0d", c, y8, cnt);
    // 入れ子: 外の条件が x、内の条件が 1
    d = 1'b1;
    y = c ? (d ? f1(1'b0) : f2(1'b0)) : 4'b0000;
    $display("c=%b d=%b y=%b cnt=%0d c1=%0d c2=%0d", c, d, y, cnt, c1, c2);
    // 条件が多ビットで一部 x: 1 のビットがあるので真 (§11.4.11、§12.4 と同じ真偽の規則)
    cc = 2'b1x;
    y = cc ? f1(1'b0) : f2(1'b0);
    $display("cc=%b y=%b cnt=%0d c1=%0d c2=%0d", cc, y, cnt, c1, c2);
    // 条件が 2'b0x: 真偽が不明 → 両方
    cc = 2'b0x;
    y = cc ? f1(1'b0) : f2(1'b0);
    $display("cc=%b y=%b cnt=%0d c1=%0d c2=%0d", cc, y, cnt, c1, c2);
    $finish;
  end
endmodule
