// m2a_assign_deassign -- 手続きの連続代入 assign/deassign: assign の間は手続きの代入が効かず右辺に追従する、
// force が assign より優先し、release で assign の値に戻る、deassign の後は値を保つ、assign の上書き、
// 2 回の deassign、非同期のクリア/プリセットつき D フリップフロップ (assign/deassign の典型の使い方)。
// M2a 必須項目 (14)。M2-TC33。連結の左辺は m2a_override_concat (右辺が定数) と m2a_override_concat_follow (右辺が信号) に分けた。
// IEEE 1800-2023: §10.6.1 (assign/deassign)、§10.6.2 (force が assign より優先)。
// 競合なし: 1 つの initial が操作し、#1 後に表示する。フリップフロップのクロックの立ち上がり (5, 15, ...) と
// クリア/プリセットの変化・表示の時刻を分ける。
`timescale 1ns/1ns

module dff_cp(input clk, input d, input clr_n, input pre_n, output reg q);
  always @(posedge clk)
    q = d;
  always @(clr_n or pre_n)
    if (!clr_n)
      assign q = 1'b0;
    else if (!pre_n)
      assign q = 1'b1;
    else
      deassign q;
endmodule

module top;
  reg [3:0] r4, s4;
  reg clk, d, clr_n, pre_n;
  wire q;

  dff_cp u_ff (.clk(clk), .d(d), .clr_n(clr_n), .pre_n(pre_n), .q(q));

  initial clk = 1'b0;
  always #5 clk = ~clk;

  initial begin
    r4 = 4'h0; s4 = 4'h2;
    d = 1'b0; clr_n = 1'b1; pre_n = 1'b1;
    #1;
    assign r4 = s4;
    #1 $display("%0t A r4=%h", $time, r4);         // 2
    r4 = 4'h7;
    #1 $display("%0t B r4=%h", $time, r4);         // 2 (手続きの代入は効かない)
    s4 = 4'h5;
    #1 $display("%0t C r4=%h", $time, r4);         // 5 (追従)
    force r4 = 4'hF;
    #1 $display("%0t D r4=%h", $time, r4);         // f (force が優先)
    s4 = 4'h4;
    #1 $display("%0t E r4=%h", $time, r4);         // f
    release r4;
    #1 $display("%0t F r4=%h", $time, r4);         // 4 (assign の値に戻る)
    deassign r4;
    s4 = 4'h6;
    #1 $display("%0t G r4=%h", $time, r4);         // 4 (値を保つ)
    r4 = 4'h1;
    #1 $display("%0t H r4=%h", $time, r4);         // 1
    assign r4 = 4'hA;
    assign r4 = 4'hB;                              // 2 回目が置き換える
    #1 $display("%0t I r4=%h", $time, r4);         // b
    deassign r4;
    deassign r4;                                   // 2 回目は何もしない
    #1 $display("%0t J r4=%h", $time, r4);         // b
    r4 = 4'h3;
    #1 $display("%0t K r4=%h", $time, r4);         // 3

    // D フリップフロップ: 時刻 20 から。クロックの立ち上がりは 25, 35, ...
    #8;                                            // 12 → 20
    d = 1'b1;                                      // 20
    #6 $display("%0t FF q=%b", $time, q);          // 26: 1 (25 で d を取り込む)
    d = 1'b0; clr_n = 1'b0;                        // 26: クリア
    #1 $display("%0t FF clr q=%b", $time, q);      // 27: 0
    #10 $display("%0t FF clr q=%b", $time, q);     // 37: 0 (35 の立ち上がりは効かない)
    d = 1'b1;
    #10 $display("%0t FF clr q=%b", $time, q);     // 47: 0
    clr_n = 1'b1;                                  // 47: deassign、値 0 を保つ
    #1 $display("%0t FF q=%b", $time, q);          // 48: 0
    #8 $display("%0t FF q=%b", $time, q);          // 56: 1 (55 で d = 1)
    d = 1'b0; pre_n = 1'b0;                        // 56: プリセット
    #1 $display("%0t FF pre q=%b", $time, q);      // 57: 1
    #10 $display("%0t FF pre q=%b", $time, q);     // 67: 1 (65 の立ち上がりは効かない)
    pre_n = 1'b1;                                  // 67: deassign
    #10 $display("%0t FF q=%b", $time, q);         // 77: 0 (75 で d = 0)
    #1 $finish;
  end
endmodule
