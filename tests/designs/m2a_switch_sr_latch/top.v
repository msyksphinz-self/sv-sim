// m2a_switch_sr_latch -- tranif で組んだ NAND 2 個の SR ラッチ (負論理)。直列のトランジスタの間の節点 m1/m2 は浮くことがある。
// sn と rn は 1 つずつ変える (同時に戻すと競合になる)。plan §4.9、plan-review の R9-1。IEEE 1800-2023 §28.8、§28.13。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg sn, rn;
  supply1 vdd; supply0 gnd;
  wire q, qb, m1, m2;
  // q = ~(sn & qb)
  tranif0 (vdd, q, sn); tranif0 (vdd, q, qb);
  tranif1 (q, m1, sn);  tranif1 (m1, gnd, qb);
  // qb = ~(rn & q)
  tranif0 (vdd, qb, rn); tranif0 (vdd, qb, q);
  tranif1 (qb, m2, rn);  tranif1 (m2, gnd, q);

  task show;
    begin
      $display("%0t B sn=%b rn=%b q=%b qb=%b m1=%b m2=%b", $time, sn, rn, q, qb, m1, m2);
      $display("%0t V sn=%b rn=%b q=%v qb=%v m1=%v m2=%v", $time, sn, rn, q, qb, m1, m2);
    end
  endtask

  // 時刻の上限 (下の initial が終わらない場合の備え。0 遅延の発振は止められない)
  initial #1000 $finish;

  initial begin
    sn = 1'b1; rn = 1'b1; #1; show;    // 電源投入時の x
    sn = 1'b0; #1; show;               // set
    sn = 1'b1; #1; show;               // hold 1
    rn = 1'b0; #1; show;               // reset
    rn = 1'b1; #1; show;               // hold 0
    sn = 1'b0; #1; show;               // set
    rn = 1'b0; #1; show;               // 両方: q = qb = 1
    rn = 1'b1; #1; show;               // rn だけ戻す: q = 1
    sn = 1'b1; #1; show;               // hold 1
    #1; $finish;
  end
endmodule
