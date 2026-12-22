// m2a_switch_wired -- wand/wor の節点を含む静的なスイッチ網。同じ強さの引き分けで負けた側が先へ出ないことを見る。
// 強度の違うドライバの wand/wor (V-82) は使わない。(6) だけは減衰で pull/weak になる。
// plan §4.9.1 (P2)、§4.9.7、§13.3 (W-20〜W-22)、plan-review の E-2、V-130。IEEE 1800-2023 §28.12.4 (推定)、§28.8。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg one, zero, ex;

  // (1) St1 -tran- wand -tran- St0、wand -tran- c
  wire a1, b1, c1; wand m1;
  assign a1 = one; assign b1 = zero;
  tran (a1, m1); tran (m1, b1); tran (m1, c1);
  // (2) (1) の wand を wor に
  wire a2, b2, c2; wor m2;
  assign a2 = one; assign b2 = zero;
  tran (a2, m2); tran (m2, b2); tran (m2, c2);
  // (3) St0 -tran- wand -tran- wor -tran- St1
  wire a3, b3; wand m3; wor o3;
  assign a3 = zero; assign b3 = one;
  tran (a3, m3); tran (m3, o3); tran (o3, b3);
  // (4) (3) の両端を入れ替えた形
  wire a4, b4; wand m4; wor o4;
  assign a4 = one; assign b4 = zero;
  tran (a4, m4); tran (m4, o4); tran (o4, b4);
  // (5) wire で St1 と St0 が出会い、その先が wand。(5b) は StX のドライバの先が wand
  wire a5, m5, b5; wand c5;
  assign a5 = one; assign b5 = zero;
  tran (a5, m5); tran (m5, b5); tran (m5, c5);
  wire s5; wand t5;
  assign s5 = ex; tran (s5, t5);
  // (6) Pu1 -tran- Pu0 -rtran- wand (E-2)
  wire a6, b6; wand c6;
  pullup (a6); pulldown (b6);
  tran (a6, b6); rtran (b6, c6);
  // (7) wand だけの網と、同じドライバの 1 本の wand
  wand a7, b7, ref7;
  assign a7 = one; assign b7 = zero; tran (a7, b7);
  assign ref7 = one; assign ref7 = zero;

  initial begin
    one = 1'b1; zero = 1'b0; ex = 1'bx;
    #1;
    $display("%0t B1 wand a=%b m=%b b=%b c=%b", $time, a1, m1, b1, c1);
    $display("%0t V1 wand a=%v m=%v b=%v c=%v", $time, a1, m1, b1, c1);
    $display("%0t B2 wor a=%b m=%b b=%b c=%b", $time, a2, m2, b2, c2);
    $display("%0t V2 wor a=%v m=%v b=%v c=%v", $time, a2, m2, b2, c2);
    $display("%0t B3 0-wand-wor-1 %b%b%b%b", $time, a3, m3, o3, b3);
    $display("%0t V3 0-wand-wor-1 %v %v %v %v", $time, a3, m3, o3, b3);
    $display("%0t B4 1-wand-wor-0 %b%b%b%b", $time, a4, m4, o4, b4);
    $display("%0t V4 1-wand-wor-0 %v %v %v %v", $time, a4, m4, o4, b4);
    $display("%0t B5 a=%b m=%b b=%b wand=%b x=%b wand=%b", $time, a5, m5, b5, c5, s5, t5);
    $display("%0t V5 a=%v m=%v b=%v wand=%v x=%v wand=%v", $time, a5, m5, b5, c5, s5, t5);
    $display("%0t B6 a=%b b=%b wand=%b", $time, a6, b6, c6);
    $display("%0t V6 a=%v b=%v wand=%v", $time, a6, b6, c6);
    $display("%0t B7 a=%b b=%b ref=%b", $time, a7, b7, ref7);
    $display("%0t V7 a=%v b=%v ref=%v", $time, a7, b7, ref7);
    #1; $finish;
  end
endmodule
