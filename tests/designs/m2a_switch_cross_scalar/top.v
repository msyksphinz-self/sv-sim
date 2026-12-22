// m2a_switch_cross_scalar -- 電源を共有する tranif のインバータ 2 個のたすき掛け。q と qb は別々のスカラ。
// 同じ回路を m2a_switch_cross_vector でもう一方の書き方にし、4 値 (B の行) が同じになることを見る。
// 書き込みは q の側だけに supply の強さで行うので、q と qb が同時に反転する競合は起きない (競合の形は m2a_switch_osc_*)。
// 最後に、強さの足りない (strong の) 書き込みで x になり、x のまま残ることも見る (plan-review の m9-6)。
// plan §4.9、plan-review の R9-1。IEEE 1800-2023 §28.8、§28.13、§28.6。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg we, d, wl, bl;
  supply1 vdd; supply0 gnd;
  wire q, qb;
  tranif0 (vdd, q, qb); tranif1 (gnd, q, qb);
  tranif0 (vdd, qb, q); tranif1 (gnd, qb, q);
  bufif1 (supply0, supply1) (q, d, we);   // 強い書き込み
  wire bln; assign bln = bl;
  tranif1 (bln, q, wl);                   // strong の書き込み (インバータと同じ強さ)

  task show;
    begin
      $display("%0t B we=%b d=%b wl=%b bl=%b q=%b qb=%b", $time, we, d, wl, bl, q, qb);
      $display("%0t V we=%b d=%b wl=%b bl=%b q=%v qb=%v", $time, we, d, wl, bl, q, qb);
    end
  endtask

  // 時刻の上限 (下の initial が終わらない場合の備え。0 遅延の発振は止められない)
  initial #1000 $finish;

  initial begin
    we = 1'b0; d = 1'b1; wl = 1'b0; bl = 1'b1; #1; show;
    we = 1'b1; #1; show;
    we = 1'b0; #1; show;
    d = 1'b0; #1; show;
    we = 1'b1; #1; show;
    we = 1'b0; #1; show;
    d = 1'b1; #1; show;
    wl = 1'b1; #1; show;
    wl = 1'b0; #1; show;
    we = 1'b1; #1; show;
    we = 1'b0; #1; show;
    #1; $finish;
  end
endmodule
