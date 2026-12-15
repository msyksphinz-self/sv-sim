// m2a_unconnected_drive -- `unconnected_drive pull1 / pull0 と `nounconnected_drive: 指令の間で定義したモジュールの
// 未接続の入力ポート (名前の接続で省略、.a() で明示、位置の接続で空) は pull の値 (pull1 → 1、pull0 → 0)。
// 接続した入力は接続した値。指令の外のモジュールの未接続の入力は z。値は %b だけで見る。
// 未接続の inout (u1.z) は V-109 の候補 (下のコメント)。
// M2a 必須項目 (15)。M2-TC39。
// IEEE 1800-2023: §22.9 (`unconnected_drive / `nounconnected_drive)、§23.3.2 (未接続のポート)。
// 競合なし: 表示は top の 1 つの initial からだけ (階層名で読む)。
`timescale 1ns/1ns

`unconnected_drive pull1
module m_pull1(input a, input b, output y, inout z);
  assign y = a & b;
endmodule
`nounconnected_drive

`unconnected_drive pull0
module m_pull0(input a, input b, output y);
  assign y = a | b;
endmodule
`nounconnected_drive

module m_none(input a, output y);
  assign y = a;
endmodule

module top;
  reg  b;
  wire y1, y2, y3, y4, y5, y6;

  m_pull1 u1 (.b(b), .y(y1));            // a、z を省略
  m_pull1 u2 (.a(), .b(b), .y(y2));      // a を明示的に未接続
  m_pull1 u3 (, b, y3, );                // 位置の接続で a と z が空
  m_pull1 u6 (.a(b), .b(b), .y(y6));     // 全部接続 (pull は効かない)
  m_pull0 u4 (.b(b), .y(y4));            // a を省略: 0
  m_none  u5 (.y(y5));                   // 指令の外: a は z

  initial begin
    b = 1'b1;
    #1 $display("%0t b=%b | u1.a=%b y1=%b u2.a=%b y2=%b u3.a=%b y3=%b u6.a=%b y6=%b u4.a=%b y4=%b u5.a=%b y5=%b",
                $time, b, u1.a, y1, u2.a, y2, u3.a, y3, u6.a, y6, u4.a, y4, u5.a, y5);
    b = 1'b0;
    #1 $display("%0t b=%b | u1.a=%b y1=%b u2.a=%b y2=%b u3.a=%b y3=%b u6.a=%b y6=%b u4.a=%b y4=%b u5.a=%b y5=%b",
                $time, b, u1.a, y1, u2.a, y2, u3.a, y3, u6.a, y6, u4.a, y4, u5.a, y5);
    #1 $display("%0t inout u1.z=%b u3.z=%b", $time, u1.z, u3.z);   // V-109 の候補: 暫定は z (inout は対象外)
    #1 $finish;
  end
endmodule
