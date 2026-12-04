// display_formats -- 表示の書式の網羅: %b %o %d %h %x %c %s %m %t %e %f %g %%、大文字の書式 (%B %H %D)、
// 幅指定 (%0d %5d %05d %10.3f %.2f)、エスケープ (\n \t \\ \" \ddd)、符号付きの %d、x/z を含む値の表示、
// $write と $display の組み合わせ、%t と $timeformat。
// IEEE 1800-2023: §21.2.1 (表示の書式)、§21.2.1.1 (エスケープ)、§21.2.1.3 (x/z の表示)、
// §21.2.1.6 (%m)、§20.4.2 ($timeformat)、§21.2.1.2 (幅)。
// 避けるもの (plan §12): 書式なしの引数 (V-23)、%s の先頭の 0 のバイト (V-34)、$timeformat なしの %t (V-20)、
// -0.0 など実数の境界 (V-26)。
// 競合なし: プロセスは 1 つ。
`timescale 1ns/1ps

module top;
  reg        [7:0]  u8;
  reg signed [7:0]  s8;
  reg        [11:0] h12;
  reg        [8:0]  o9;
  reg        [15:0] xz;
  reg        [8*5:1] str;
  reg        [15:0] word;
  integer           i;
  real              r;

  task show_scope;
    $display("task scope: %m");
  endtask

  initial begin
    u8 = 8'd5; s8 = -8'sd5; h12 = 12'habc; o9 = 9'o751;
    xz = 16'b0000_1x01_zzzz_xxxx;
    str = "hello";
    word = "AB";
    r = 3.14159;
    #1;
    // 2/8/10/16 進と幅
    $display("b=%b o=%o d=%d h=%h x=%x", u8, u8, u8, u8, u8);
    $display("B=%B H=%H D=%D", h12, h12, h12);
    $display("h12=%h o9=%o o9b=%b", h12, o9, o9);
    $display("[%0d] [%5d] [%05d] [%3d] [%0h] [%0b] [%0o]", u8, u8, u8, u8, h12, u8, o9);
    // 符号付きの %d (自動幅は符号を含む)
    $display("s8: [%d] [%0d] [%5d] [%h] [%b]", s8, s8, s8, s8, s8);
    $display("int: [%d] [%0d] [%d]", -123, 456, 32'sd7);
    // x/z を含む値: 全部 x/z なら小文字、一部なら大文字
    $display("xz: b=%b h=%h o=%o", xz, xz, xz);
    $display("allx: h=%h d=%d dz=%d", 8'hxx, 8'hxx, 8'hzz);
    $display("partx: d=%d", 8'b0000_00x1);
    // 文字と文字列
    $display("c=%c%c%c s=%s word=%s", 8'h41, 8'h42, 8'h43, str, word);
    $display("literal=%s", "a string");
    // エスケープ
    $display("tab[\t] backslash[\\] quote[\"] octal[\101\102] percent[%%]");
    $display("two\nlines");
    // 実数
    $display("f=%f e=%e g=%g", r, r, r);
    $display("w=[%10.3f] p=[%.2f] e3=[%.3e] g=[%g] [%g] [%g]", r, r, 12345.678, 0.0001, 1.0e10, 100.0);
    // %m
    $display("module scope: %m");
    begin : named_blk
      $display("block scope: %m");
    end
    show_scope;
    // $write はそれだけでは改行しない
    $write("w1 ");
    $write("w2=%0d ", 42);
    $write("\n");
    $write("w3");
    $display(" end");
    // %t と $timeformat
    $timeformat(-9, 3, " ns", 12);
    #1.3;
    $display("t=[%t] rt=[%t] time=%0d", $time, $realtime, $time);
    $timeformat(-12, 0, " ps", 0);
    $display("t=[%t] rt=[%t]", $time, $realtime);
    $timeformat(-9, 1, "", 8);
    $display("t=[%t] rt=[%t]", $time, $realtime);
    // 複数の書式と引数の対応
    for (i = 0; i < 4; i = i + 1)
      $display("i=%0d sq=%3d hex=%2h bin=%3b", i, i * i, i * 17, i);
    $finish;
  end
endmodule
