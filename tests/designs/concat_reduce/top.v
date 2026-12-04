// concat_reduce -- 連結・複製 (入れ子、定数の複製、連結を左辺に使う)、リダクション演算子 (& ~& | ~| ^ ~^)、
// 論理・ビット単位・等価・関係の演算子、** (整数のべき乗)、?: の連鎖、ビット順を逆にする関数、
// 連結の中の式は自己決定の幅であること。
// IEEE 1800-2023: §11.4.12 (連結)、§11.4.12.1 (複製)、§11.4.9 (リダクション)、§11.4.3〜§11.4.8、
// §11.4.11 (条件演算子)、§11.6.1 (式のビット幅の規則)。
// 競合なし: プロセスは 1 つ。
`timescale 1ns/1ns

module top;
  reg  [7:0]  a, b;
  reg  [3:0]  n;
  reg  [15:0] w;
  reg  [3:0]  hi, lo;
  reg         c;
  reg  [23:0] rep;
  integer     i;

  function [7:0] reverse8(input [7:0] v);
    integer k;
    begin
      for (k = 0; k < 8; k = k + 1)
        reverse8[k] = v[7 - k];
    end
  endfunction

  initial begin
    #1;
    a = 8'b1100_1010; b = 8'h0f; n = 4'b1001;
    // 連結と複製
    w = {a, b};
    $display("{a,b}=%h {n,n}=%b {2{n}}=%b {3{2'b10}}=%b", w, {n, n}, {2{n}}, {3{2'b10}});
    rep = {3{a}};
    $display("{3{a}}=%h {a[3:0],{2{b[1:0]}},1'b1}=%b", rep, {a[3:0], {2{b[1:0]}}, 1'b1});
    $display("{{2{a[7]}},a[7:2]}=%b (sign extend by hand)", {{2{a[7]}}, a[7:2]});
    // 連結を左辺に使う
    {hi, lo} = a;
    $display("hi=%h lo=%h", hi, lo);
    {c, w[7:0]} = a + 8'hff;
    $display("c=%b sum=%h", c, w[7:0]);
    // 連結の中の a+b は 8 ビット (自己決定)
    $display("{a+b}=%b width-checked {1'b0,a}+{1'b0,b}=%b", {a + b}, {1'b0, a} + {1'b0, b});
    // リダクション
    $display("&a=%b ~&a=%b |a=%b ~|a=%b ^a=%b ~^a=%b", &a, ~&a, |a, ~|a, ^a, ~^a);
    $display("&8'hff=%b |8'h00=%b ^8'h07=%b", &8'hff, |8'h00, ^8'h07);
    // 論理・ビット単位
    $display("a&&b=%b a&&0=%b !a=%b ~a=%b a&b=%b a|b=%b a^b=%b a~^b=%b",
             a && b, a && 8'h00, !a, ~a, a & b, a | b, a ^ b, a ~^ b);
    // 等価・関係
    $display("a==202=%b a!=b=%b a>b=%b a<=b=%b a>=8'hca=%b", a == 8'd202, a != b, a > b, a <= b, a >= 8'hca);
    // べき乗
    $display("2**n=%0d 3**3=%0d n**2=%0d", 2 ** n, 3 ** 3, n ** 2);
    // ?: の連鎖
    for (i = 0; i < 4; i = i + 1)
      $display("i=%0d -> %s", i, (i == 0) ? "zero" : (i == 1) ? "one " : (i == 2) ? "two " : "many");
    // ビット順を逆にする
    $display("reverse8(a)=%b reverse8(8'h01)=%b", reverse8(a), reverse8(8'h01));
    $finish;
  end
endmodule
