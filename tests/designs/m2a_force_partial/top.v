// m2a_force_partial -- ネットの一部への force: 定数の部分選択 (w4[1:0])、ビット選択 (w4[3])、ネットの連結 ({w, w4})。
// force していないビットはドライバの値に従い、release で force したビットだけがドライバの値に戻る。
// (変数のビット選択への force は誤りなので書かない。§10.6.2)
// M2a 必須項目 (13) の補足。M2-TC32 の G〜I・N・O。
// IEEE 1800-2023: §10.6.2 (force の左辺: ネットの定数のビット選択・部分選択、それらの連結)。
// 競合なし: 1 つの initial が操作し、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg a;
  reg [3:0] s4;
  reg [1:0] f2;
  wire w;
  wire [3:0] w4;
  assign w  = a;
  assign w4 = s4;

  initial begin
    a = 1'b0; s4 = 4'b0000; f2 = 2'b11;
    #1 $display("%0t init w=%b w4=%b", $time, w, w4);         // 0 0000

    force w4[1:0] = 2'b11;
    #1 $display("%0t A w4=%b", $time, w4);                    // 0011
    s4 = 4'b1100;
    #1 $display("%0t B w4=%b", $time, w4);                    // 1111 (上位はドライバに従う)
    s4 = 4'b0100;
    #1 $display("%0t C w4=%b", $time, w4);                    // 0111
    release w4[1:0];
    #1 $display("%0t D w4=%b", $time, w4);                    // 0100

    force w4[3] = 1'b1;
    #1 $display("%0t E w4=%b", $time, w4);                    // 1100
    force w4[1:0] = f2;                                       // 右辺が変数の部分 force
    #1 $display("%0t F w4=%b", $time, w4);                    // 1111
    f2 = 2'b01;
    #1 $display("%0t G w4=%b", $time, w4);                    // 1101 (追従)
    release w4[3];
    #1 $display("%0t H w4=%b", $time, w4);                    // 0101
    release w4[1:0];
    #1 $display("%0t I w4=%b", $time, w4);                    // 0100

    force {w, w4} = 5'b1_0101;
    #1 $display("%0t J w=%b w4=%b", $time, w, w4);            // 1 0101
    a = 1'b0; s4 = 4'b1111;
    #1 $display("%0t K w=%b w4=%b", $time, w, w4);            // 1 0101
    release {w, w4};
    #1 $display("%0t L w=%b w4=%b", $time, w, w4);            // 0 1111
    #1 $finish;
  end
endmodule
