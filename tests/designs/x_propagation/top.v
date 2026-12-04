// x_propagation -- X/Z の伝搬: 未初期化の変数 (x)、駆動されないネット (z)、算術演算 (オペランドに x/z が
// あれば全ビット x)、ビット単位の演算 (0&x=0, 1|x=1)、== と === の違い、論理演算 (&&, ||, !)、
// リダクション、if の条件が x (else 側)、case の式が x (=== で照合)、?: の条件が x (定数の枝の合成)、
// 比較演算、x を含むカウンタ (リセットなし)、z を入力にした演算。
// IEEE 1800-2023: §6.4 (4 値)、§6.8 (変数の初期値 x)、§6.6 (駆動されないネットは z)、§11.4 (演算子と x)、
// §11.4.5 (等価演算子)、§11.4.7 (論理演算子)、§11.4.11 (条件演算子)、§12.4 (if)、§12.5 (case)。
// 避けるもの: 条件が x で両方の枝が z (V-8)。
// 競合なし: TB の 1 プロセス (と立ち上がりで NBA のカウンタ)。カウンタは立ち下がりで読む。
`timescale 1ns/1ns

module top;
  reg  [7:0] ux;          // 未初期化
  reg  [7:0] a, b;
  reg  [3:0] p;
  reg        c;
  wire [7:0] undriven;    // 駆動されない
  wire [7:0] wz = 8'bzzzz_0101;
  reg  [3:0] cnt;         // リセットなしのカウンタ (ずっと x)
  reg        clk;
  integer    i;

  initial clk = 1'b0;
  always #5 clk = ~clk;
  always @(posedge clk) cnt <= cnt + 4'd1;

  initial begin
    #1;
    $display("ux=%b undriven=%b wz=%b", ux, undriven, wz);
    a = 8'b0000_1111; b = 8'b01xz_01xz;
    $display("a+b=%b a-b=%b a*b=%b", a + b, a - b, a * b);
    $display("a&b=%b a|b=%b a^b=%b ~b=%b", a & b, a | b, a ^ b, ~b);
    $display("a+wz=%b wz&a=%b wz|8'hf0=%b", a + wz, wz & a, wz | 8'hf0);
    $display("a==b=%b a!=b=%b a===b=%b b===b=%b b!==8'b01xz_01xz=%b",
             a == b, a != b, a === b, b === b, b !== 8'b01xz_01xz);
    $display("8'h0f==8'h1x=%b (a known differing bit gives 0)", 8'h0f == 8'h1x);
    $display("&b=%b |b=%b ^b=%b &8'b0x=%b |8'b1x=%b", &b, |b, ^b, &8'b0000_000x, |8'b0000_001x);
    $display("!x=%b 0&&x=%b 1&&x=%b 1||x=%b 0||x=%b", !1'bx, 1'b0 && 1'bx, 1'b1 && 1'bx, 1'b1 || 1'bx, 1'b0 || 1'bx);
    $display("a<b=%b a>=ux=%b", a < b, a >= ux);
    $display("ux<<1=%b ux>>1=%b 1<<x=%b", ux << 1, ux >> 1, 8'd1 << 1'bx);

    // if の条件が x / z: else 側
    c = 1'bx;
    if (c) $display("if(x): then"); else $display("if(x): else");
    c = 1'bz;
    if (c) $display("if(z): then"); else $display("if(z): else");
    p = 4'b00x1;   // 1 のビットがあるので真
    if (p) $display("if(4'b00x1): then"); else $display("if(4'b00x1): else");
    p = 4'b00x0;   // 真偽不明 → else
    if (p) $display("if(4'b00x0): then"); else $display("if(4'b00x0): else");

    // case の式に x: === で照合する
    for (i = 0; i < 3; i = i + 1) begin
      case (i)
        0: p = 4'b10x0;
        1: p = 4'bxxxx;
        default: p = 4'b1000;
      endcase
      case (p)
        4'b1000: $display("case p=%b -> 1000", p);
        4'b10x0: $display("case p=%b -> 10x0", p);
        4'bxxxx: $display("case p=%b -> xxxx", p);
        default: $display("case p=%b -> default", p);
      endcase
    end

    // ?: の条件が x: 同じビットはその値、違うビットは x
    c = 1'bx;
    $display("x?1100:1010=%b x?8'hff:8'h0f=%b x?a:a=%b", c ? 4'b1100 : 4'b1010, c ? 8'hff : 8'h0f, c ? a : a);
    $display("x?1x:10=%b", c ? 2'b1x : 2'b10);

    // リセットなしのカウンタ
    repeat (2) begin
      @(negedge clk);
      $display("%0t cnt=%b cnt+1=%b", $time, cnt, cnt + 4'd1);
    end
    $finish;
  end
endmodule
