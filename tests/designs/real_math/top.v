// real_math -- 実数の演算と変換、%f %e %g の表示。
// 整数の割り算の後に実数を足す `(i/j)+2.0` (オペランドは整数のまま割る、plan R-13)、整数と実数の混在、
// 実数から整数への代入の丸め (0.5 は 0 から遠い方)、$rtoi (切り捨て)、$itor、$realtobits/$bitstoreal、
// 実数の比較と ?:、実数を返す関数、** (べき乗)、realtime 型の変数。
// IEEE 1800-2023: §6.12 (real)、§6.12.1 (変換と丸め)、§11.8.2 (式の型)、§20.5 (変換関数)、
// §11.4.1 (算術演算子)、§21.2.1 (%f %e %g)。
// 避けるもの: -0.0、無限大・NaN、0.5 未満の境界の表示 (V-26)。
// 競合なし: プロセスは 1 つ。
`timescale 1ns/1ns

module top;
  integer   i, j, k;
  real      r, s, t;
  realtime  rt;
  reg [7:0] r8;
  reg [63:0] bits;

  function real avg3(input real a, input real b, input real c);
    avg3 = (a + b + c) / 3.0;
  endfunction

  function real poly(input real x);
    poly = 2.0 * x * x - 3.0 * x + 1.0;
  endfunction

  initial begin
    #1;
    i = 7; j = 2;
    r = (i / j) + 2.0;
    $display("(i/j)+2.0 = %f", r);
    r = i / 2.0;
    $display("i/2.0 = %f", r);
    r = i / j * 1.0;
    $display("i/j*1.0 = %f", r);
    s = 1.0 / 3.0;
    $display("1/3: f=%f e=%e g=%g", s, s, s);
    t = 6.02e23;
    $display("6.02e23: e=%e g=%g", t, t);
    t = 1.5e-5;
    $display("1.5e-5: f=%f e=%e g=%g", t, t, t);
    // 整数への代入の丸め
    k = 2.5;   $display("k=2.5 -> %0d", k);
    k = -2.5;  $display("k=-2.5 -> %0d", k);
    k = 3.49;  $display("k=3.49 -> %0d", k);
    k = -7.6;  $display("k=-7.6 -> %0d", k);
    r8 = 300.7;
    $display("r8=300.7 -> %0d", r8);
    // 変換関数
    $display("rtoi(2.9)=%0d rtoi(-2.9)=%0d itor(5)=%f", $rtoi(2.9), $rtoi(-2.9), $itor(5));
    bits = $realtobits(1.5);
    $display("realtobits(1.5)=%h", bits);
    r = $bitstoreal(64'h4024000000000000);
    $display("bitstoreal(4024...)=%f", r);
    // 比較と ?:
    r = 2.5; s = 2.25;
    $display("r>s=%b r==s=%b r!=s=%b max=%f", r > s, r == s, r != s, (r > s) ? r : s);
    $display("mixed: r+i=%f i*s=%f", r + i, i * s);
    // 関数
    $display("avg3=%f poly(1.5)=%f poly(-2)=%f", avg3(1.0, 2.0, 4.5), poly(1.5), poly(-2));
    // べき乗
    r = 2.0 ** 10;
    $display("2.0**10=%f 1.5**2=%f 2**0.5=%f", r, 1.5 ** 2, 2.0 ** 0.5);
    // 累積
    r = 0.0;
    for (i = 1; i <= 10; i = i + 1)
      r = r + 1.0 / i;
    $display("harmonic(10)=%f %e %g", r, r, r);
    // 幅指定
    $display("[%10.4f] [%12.3e] [%8.2f]", s, s, 1234.5678);
    // realtime の変数と $realtime
    #2.6;
    rt = $realtime;
    $display("rt=%f realtime=%f time=%0d", rt, $realtime, $time);
    $finish;
  end
endmodule
