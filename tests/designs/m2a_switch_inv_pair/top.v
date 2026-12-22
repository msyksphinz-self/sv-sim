// m2a_switch_inv_pair -- 電源を共有する、tranif の CMOS インバータ 2 個。片方の入力の x が、電源を通って
// もう片方の出力に影響しないことを見る。plan §4.9.7 (B-1d)、V-127。IEEE 1800-2023 §28.8、§28.13。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg i1, i2;
  supply1 vdd; supply0 gnd;
  wire o1, o2;
  tranif0 (vdd, o1, i1); tranif1 (gnd, o1, i1);
  tranif0 (vdd, o2, i2); tranif1 (gnd, o2, i2);

  task show;
    begin
      $display("%0t B i1=%b i2=%b o1=%b o2=%b vdd=%b gnd=%b", $time, i1, i2, o1, o2, vdd, gnd);
      $display("%0t V i1=%b i2=%b o1=%v o2=%v vdd=%v gnd=%v", $time, i1, i2, o1, o2, vdd, gnd);
    end
  endtask

  initial begin
    i1 = 1'b0; i2 = 1'b0; #1; show;
    i1 = 1'b0; i2 = 1'b1; #1; show;
    i1 = 1'b0; i2 = 1'bx; #1; show;
    i1 = 1'b0; i2 = 1'bz; #1; show;
    i1 = 1'b1; i2 = 1'b0; #1; show;
    i1 = 1'b1; i2 = 1'b1; #1; show;
    i1 = 1'b1; i2 = 1'bx; #1; show;
    i1 = 1'b1; i2 = 1'bz; #1; show;
    i1 = 1'bx; i2 = 1'b0; #1; show;
    i1 = 1'bx; i2 = 1'b1; #1; show;
    i1 = 1'bx; i2 = 1'bx; #1; show;
    i1 = 1'bx; i2 = 1'bz; #1; show;
    i1 = 1'bz; i2 = 1'b0; #1; show;
    i1 = 1'bz; i2 = 1'b1; #1; show;
    i1 = 1'bz; i2 = 1'bx; #1; show;
    i1 = 1'bz; i2 = 1'bz; #1; show;
    #1; $finish;
  end
endmodule
