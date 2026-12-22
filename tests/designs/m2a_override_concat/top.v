// m2a_override_concat -- 連結の左辺への force/release と assign/deassign のうち、右辺が定数のもの
// (m2a_force_partial と m2a_assign_deassign から分けた)。Icarus 12 のコード生成は、右辺が信号で左辺が連結のとき
// 異常終了する (vvp_process.c の force_link_rval) ので、右辺が信号の形は m2a_override_concat_follow に置く。
// M2a 必須項目 (13)・(14) の補足。M2-TC32 の N・O、TC33。
// IEEE 1800-2023: §10.6.1 (assign/deassign: 変数の連結)、§10.6.2 (force/release: ネットの連結、変数の連結)。
// 競合なし: 1 つの initial が操作し、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg a;
  reg [3:0] s4;
  wire w;
  wire [3:0] w4;
  assign w  = a;
  assign w4 = s4;

  reg ra, rb;
  reg [1:0] rv;

  initial begin
    a = 1'b0; s4 = 4'b0100; ra = 1'b0; rb = 1'b0; rv = 2'b00;
    #1 $display("%0t init w=%b w4=%b ra=%b rb=%b rv=%b", $time, w, w4, ra, rb, rv);   // 0 0100 0 0 00

    // ネットの連結: force の間はドライバが変わっても force の値、release でドライバの値に戻る
    force {w, w4} = 5'b1_0101;
    #1 $display("%0t A w=%b w4=%b", $time, w, w4);            // 1 0101
    s4 = 4'b1111;
    #1 $display("%0t B w=%b w4=%b", $time, w, w4);            // 1 0101
    release {w, w4};
    #1 $display("%0t C w=%b w4=%b", $time, w, w4);            // 0 1111

    // 変数の連結: assign の間は手続きの代入が効かない、deassign の後は値を保つ
    assign {ra, rv} = 3'b1_10;
    #1 $display("%0t D ra=%b rv=%b", $time, ra, rv);          // 1 10
    ra = 1'b0; rv = 2'b01;
    #1 $display("%0t E ra=%b rv=%b", $time, ra, rv);          // 1 10
    deassign {ra, rv};
    #1 $display("%0t F ra=%b rv=%b", $time, ra, rv);          // 1 10
    rv = 2'b01;
    #1 $display("%0t G ra=%b rv=%b", $time, ra, rv);          // 1 01

    // 変数の連結への force: release の後は値を保つ
    force {ra, rb} = 2'b01;
    #1 $display("%0t H ra=%b rb=%b", $time, ra, rb);          // 0 1
    ra = 1'b1; rb = 1'b0;
    #1 $display("%0t I ra=%b rb=%b", $time, ra, rb);          // 0 1
    release {ra, rb};
    #1 $display("%0t J ra=%b rb=%b", $time, ra, rb);          // 0 1
    ra = 1'b1;
    #1 $display("%0t K ra=%b rb=%b", $time, ra, rb);          // 1 1
    #1 $finish;
  end
endmodule
