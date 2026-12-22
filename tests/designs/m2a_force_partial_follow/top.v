// m2a_force_partial_follow -- 右辺が信号の、ネットの部分選択への force: 右辺の変化に追従する
// (m2a_force_partial から分けた。Icarus 12 はこの形に未対応)。
// M2a 必須項目 (13) の補足。M2-TC32 の G〜K を組み合わせた形。
// IEEE 1800-2023: §10.6.2 (force の左辺: ネットの定数の部分選択。右辺の変化への追従)。
// 期待値は expected.svsim.txt。各行の根拠は docs/milestones/M2/plan.md §5.1 の「意味」と「runtime」の項:
//   P = force したビットだけが force の値 (上書きの持ち主はビットごと、V-92)、D = force していないビットはドライバの値、
//   F = 右辺が変われば追従する (V-93)、R = ネットの release でそのビットだけドライバの値に戻る (V-92)。
// 競合なし: 1 つの initial が操作し、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg [3:0] s4;
  reg [1:0] f2;
  wire [3:0] w4;
  assign w4 = s4;

  initial begin
    s4 = 4'b0100; f2 = 2'b11;
    #1 $display("%0t init w4=%b", $time, w4);                 // 0100 (D)

    force w4[1:0] = f2;
    #1 $display("%0t A w4=%b", $time, w4);                    // 0111 (上位 D、下位 P)
    f2 = 2'b01;
    #1 $display("%0t B w4=%b", $time, w4);                    // 0101 (下位は F)
    s4 = 4'b1010;
    #1 $display("%0t C w4=%b", $time, w4);                    // 1001 (上位 D、下位は P のまま)
    f2 = 2'b11;
    #1 $display("%0t D w4=%b", $time, w4);                    // 1011 (下位は F)
    release w4[1:0];
    #1 $display("%0t E w4=%b", $time, w4);                    // 1010 (下位は R)
    f2 = 2'b00;
    #1 $display("%0t F w4=%b", $time, w4);                    // 1010 (R の後は右辺に追従しない)
    #1 $finish;
  end
endmodule
