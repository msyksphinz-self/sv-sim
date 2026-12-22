// m2a_switch_inv_chain -- 電源を共有する tranif の CMOS インバータの 3 段の鎖。入力 x -> 0 -> 1 -> 0 -> x -> 1。
// 出力が次の段の制御になるので、1 段ずつ値が決まっていく。plan §4.9.7 (B-1e)、V-128。IEEE 1800-2023 §28.8、§28.13。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg in;
  supply1 vdd; supply0 gnd;
  wire o1, o2, o3;
  tranif0 (vdd, o1, in); tranif1 (gnd, o1, in);
  tranif0 (vdd, o2, o1); tranif1 (gnd, o2, o1);
  tranif0 (vdd, o3, o2); tranif1 (gnd, o3, o2);

  task show;
    begin
      $display("%0t B in=%b o1=%b o2=%b o3=%b", $time, in, o1, o2, o3);
      $display("%0t V in=%b o1=%v o2=%v o3=%v", $time, in, o1, o2, o3);
    end
  endtask

  // 時刻の上限 (下の initial が終わらない場合の備え。0 遅延の発振は止められない)
  initial #1000 $finish;

  initial begin
    in = 1'bx; #1; show;
    in = 1'b0; #1; show;
    in = 1'b1; #1; show;
    in = 1'b0; #1; show;
    in = 1'bx; #1; show;
    in = 1'b1; #1; show;
    #1; $finish;
  end
endmodule
