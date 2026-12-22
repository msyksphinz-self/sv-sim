// m2a_force_partial -- ネットの一部への force (右辺は定数): 定数の部分選択 (w4[1:0])、ビット選択 (w4[3])。
// force していないビットはドライバの値に従い、release で force したビットだけがドライバの値に戻る。
// 右辺が信号の部分 force は Icarus 12 が未対応なので m2a_force_partial_follow に、ネットの連結 ({w, w4}) は
// m2a_override_concat に分けた。(変数のビット選択への force は誤りなので書かない。§10.6.2)
// M2a 必須項目 (13) の補足。M2-TC32 の G〜I。
// IEEE 1800-2023: §10.6.2 (force の左辺: ネットの定数のビット選択・部分選択)。
// 競合なし: 1 つの initial が操作し、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg [3:0] s4;
  wire [3:0] w4;
  assign w4 = s4;

  initial begin
    s4 = 4'b0000;
    #1 $display("%0t init w4=%b", $time, w4);                 // 0000

    force w4[1:0] = 2'b11;
    #1 $display("%0t A w4=%b", $time, w4);                    // 0011
    s4 = 4'b1100;
    #1 $display("%0t B w4=%b", $time, w4);                    // 1111 (上位はドライバに従う)
    s4 = 4'b0100;
    #1 $display("%0t C w4=%b", $time, w4);                    // 0111
    release w4[1:0];
    #1 $display("%0t D w4=%b", $time, w4);                    // 0100

    // 2 つの範囲を別々に force し、別々に release する
    force w4[3] = 1'b1;
    #1 $display("%0t E w4=%b", $time, w4);                    // 1100
    force w4[1:0] = 2'b01;
    #1 $display("%0t F w4=%b", $time, w4);                    // 1101
    release w4[3];
    #1 $display("%0t G w4=%b", $time, w4);                    // 0101 (下位は force のまま)
    release w4[1:0];
    #1 $display("%0t H w4=%b", $time, w4);                    // 0100
    #1 $finish;
  end
endmodule
