// signed_arith -- 符号付き演算と幅の拡張の規則。
// §11.8.2 の例: `s` (signed [3:0] = -1) と `u` (unsigned [7:0] = 0) の和は、式全体が符号なしなので
// s を 0 拡張して 15。$signed/$unsigned、符号付きの比較と符号なしとの混在、整数の割り算・剰余の符号、
// >>> と >>、符号付きのリテラル ('sd)、integer と reg の混在、代入の文脈の幅 (8 ビットの和の桁上がり)。
// IEEE 1800-2023: §11.8.1 (符号の規則)、§11.8.2 (式の評価の手順)、§11.6 (式のビット幅)、§11.7 ($signed)、
// §11.4.2 (算術演算子: 割り算は 0 方向への切り捨て、剰余の符号は左オペランド)、§11.4.10 (シフト)。
// 避けるもの: case の式と項目の符号付き・符号なしの混在 (V-29)。
// 競合なし: プロセスは 1 つ。
`timescale 1ns/1ns

module top;
  reg signed [3:0]  s;
  reg        [7:0]  u;
  reg        [7:0]  r;
  reg signed [7:0]  sr;
  reg signed [7:0]  sa, sb;
  reg        [7:0]  ua, ub;
  reg signed [15:0] w;
  reg        [8:0]  sum9;
  integer           i, j;

  initial begin
    #1;
    s = -1; u = 0;
    r = s + u;
    $display("s+u=%0d (s=%0d u=%0d)", r, s, u);
    sr = s + u;
    $display("sr=s+u=%0d", sr);
    r = $signed(s) + $signed(u);
    $display("signed(s)+signed(u)=%0d", r);
    sr = s;
    $display("sr=s (sign extend)=%0d %b", sr, sr);
    r = s;
    $display("r=s (sign extend, then unsigned)=%0d %b", r, r);
    sr = s + 4'sd0;
    $display("s+4'sd0=%0d", sr);
    sr = $unsigned(s);
    $display("unsigned(s)=%0d", sr);

    // 比較
    sa = -8'sd3; sb = 8'sd2;
    ua = 8'd253; ub = 8'd2;
    $display("sa<sb=%b ua<ub=%b sa<ub=%b sa<$signed(ub)=%b", sa < sb, ua < ub, sa < ub, sa < $signed(ub));
    $display("-1<1'b1=%b -1<0=%b", -1 < 1'b1, -1 < 0);

    // 割り算と剰余
    i = -7; j = 2;
    $display("-7/2=%0d -7%%2=%0d 7/-2=%0d 7%%-2=%0d", i / j, i % j, 7 / -2, 7 % -2);
    $display("sa/sb=%0d sa%%sb=%0d ua/ub=%0d", sa / sb, sa % sb, ua / ub);
    $display("-7/2 as unsigned 8-bit: %0d", 8'd249 / 8'd2);

    // シフト
    sa = -8'sd16;
    $display("sa>>>2=%0d sa>>2=%0d sa<<<1=%0d", sa >>> 2, sa >> 2, sa <<< 1);
    ua = 8'hf0;
    $display("ua>>>2=%b (unsigned: logical)", ua >>> 2);
    $display("$signed(ua)>>>2=%b", $signed(ua) >>> 2);

    // 拡張の文脈
    w = sa;
    $display("w=sa=%0d %h", w, w);
    w = sa + ua;
    $display("w=sa+ua=%0d %h (unsigned context)", w, w);
    w = sa + $signed(ua);
    $display("w=sa+signed(ua)=%0d %h", w, w);
    ua = 8'd200; ub = 8'd100;
    sum9 = ua + ub;
    r = ua + ub;
    $display("sum9=%0d r=%0d (ua+ub)>>1 self-determined=%0d", sum9, r, (ua + ub) >> 1);
    sum9 = (ua + ub) >> 1;   // 9 ビットの文脈で足すので桁上がりが残る
    $display("sum9=(ua+ub)>>1=%0d", sum9);
    $display("{ua+ub}>>1=%0d (self-determined in concat)", {ua + ub} >> 1);

    // 単項マイナスと符号付きリテラル
    $display("-ua=%0d -sb=%0d 4'sb1000=%0d 'sd5-'sd8=%0d", -ua, -sb, 4'sb1000, 'sd5 - 'sd8);
    $display("integer mix: %0d %0d", i * 3 + u, i + 8'd10);
    $display("power: %0d %0d %0d", 2 ** 10, (-2) ** 3, 3 ** 0);
    $finish;
  end
endmodule
