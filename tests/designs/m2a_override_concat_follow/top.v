// m2a_override_concat_follow -- 連結の左辺への assign/force で右辺が信号のもの: 右辺の変化に追従する
// (m2a_assign_deassign から分けた。Icarus 12 の iverilog はこの形で異常終了する)。右辺が定数の形は m2a_override_concat。
// M2a 必須項目 (13)・(14) の補足。M2-TC32、TC33。
// IEEE 1800-2023: §10.6.1 (assign/deassign: 変数の連結)、§10.6.2 (force/release: ネットの連結)。
// 期待値は expected.svsim.txt。各行の根拠は docs/milestones/M2/plan.md §5.1 の「意味」の項:
//   F = 右辺が変われば追従する (V-93)、N = assign/force の間は手続きの代入・ドライバの変化が効かない、
//   K = deassign の後は値を保ち、次の手続きの代入で変わる、R = ネットの release でドライバの解決の値に戻る。
// 競合なし: 1 つの initial が操作し、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg ra, rb;
  reg [1:0] s2;
  reg a;
  reg [3:0] s4;
  reg [4:0] f5;
  wire w;
  wire [3:0] w4;
  assign w  = a;
  assign w4 = s4;

  initial begin
    ra = 1'b0; rb = 1'b0; s2 = 2'b00; a = 1'b0; s4 = 4'b0100; f5 = 5'b1_0101;
    #1;

    // 変数の連結への assign
    assign {ra, rb} = s2;
    s2 = 2'b10;
    #1 $display("%0t A ra=%b rb=%b", $time, ra, rb);          // 2: 1 0 (F)
    rb = 1'b1;
    #1 $display("%0t B ra=%b rb=%b", $time, ra, rb);          // 3: 1 0 (N)
    deassign {ra, rb};
    s2 = 2'b00;
    #1 $display("%0t C ra=%b rb=%b", $time, ra, rb);          // 4: 1 0 (K: s2 にはもう追従しない)
    rb = 1'b1;
    #1 $display("%0t D ra=%b rb=%b", $time, ra, rb);          // 5: 1 1 (K)

    // ネットの連結への force
    force {w, w4} = f5;
    #1 $display("%0t E w=%b w4=%b", $time, w, w4);            // 6: 1 0101 (force の値)
    f5 = 5'b0_1010;
    #1 $display("%0t F w=%b w4=%b", $time, w, w4);            // 7: 0 1010 (F)
    a = 1'b1; s4 = 4'b0011;
    #1 $display("%0t G w=%b w4=%b", $time, w, w4);            // 8: 0 1010 (N)
    release {w, w4};
    #1 $display("%0t H w=%b w4=%b", $time, w, w4);            // 9: 1 0011 (R)
    f5 = 5'b0_0000;
    #1 $display("%0t I w=%b w4=%b", $time, w, w4);            // 10: 1 0011 (R: f5 にはもう追従しない)
    #1 $finish;
  end
endmodule
