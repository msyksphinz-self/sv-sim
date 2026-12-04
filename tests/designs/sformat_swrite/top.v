// sformat_swrite -- 文字列への書式化: $sformat (書式は定数と変数)、$swrite / $swriteb / $swriteh / $swriteo
// (書式の文字列を引数に含める形)、書いた結果を %s で表示する。結果の長さは書き込む変数の幅と
// ちょうど同じにして、%s の先頭の 0 のバイト (V-34) と切り詰めを作らない。$write で 1 行を組み立てる。
// IEEE 1800-2023: §21.3.3 ($swrite と $sformat)、§21.2.1 (書式)、§21.2 ($write)。
// 避けるもの: 書式なしの数値の引数 (V-23)。
// 競合なし: プロセスは 1 つ。
`timescale 1ns/1ns

module top;
  reg [8*12:1] s12;
  reg [8*8:1]  s8;
  reg [8*6:1]  s6;
  reg [8*14:1] fmt;
  reg [7:0]    v;
  integer      i;

  initial begin
    #1;
    v = 8'ha5;
    $sformat(s12, "v=%h, d=%04d", v, v);         // 12 文字: "v=a5, d=0165"
    $display("[%s]", s12);
    $sformat(s8, "%b", v);                       // 8 文字
    $display("[%s]", s8);
    $swrite(s6, "<%h%h>", 8'h0d, 8'hef);         // 6 文字: "<0def>"
    $display("[%s]", s6);
    $swriteh(s6, "[%o..]", 6'o52);               // 6 文字: "[52..]"
    $display("[%s]", s6);
    $swriteb(s8, "%b-%b", 3'b101, 4'b0110);      // 8 文字: "101-0110"
    $display("[%s]", s8);
    $swriteo(s6, "o%5o", 12'o7654);              // 6 文字: "o 7654"
    $display("[%s]", s6);
    $swrite(s12, "%s%s", "abc", "defghijkl");    // 12 文字
    $display("[%s]", s12);
    // 書式を変数に入れる (実行時に解析する)。書式の変数も幅をちょうどにする (14 文字)
    fmt = "i=%02d sq=%04d";
    for (i = 3; i < 6; i = i + 1) begin
      $sformat(s12, fmt, i, i * i);              // 12 文字: "i=03 sq=0009"
      $display("[%s]", s12);
    end
    // $write で組み立てる
    for (i = 0; i < 4; i = i + 1)
      $write("%0d%s", i, (i < 3) ? "," : "\n");
    $write("%c%c%c", 8'h4f, 8'h4b, 8'h0a);
    $write("a\tb");
    $display;
    $finish;
  end
endmodule
