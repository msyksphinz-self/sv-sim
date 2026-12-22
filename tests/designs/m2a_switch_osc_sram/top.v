// m2a_switch_osc_sram -- 等化トランジスタのあるビット線の SRAM セルに、両側 0 を書いてからワード線を閉じる。
// 対称な競合: どちらに落ち着くかは実行順で変わるので q と qb の値は出さず、「落ち着いて逆の値になったか」(q ^ qb = 1) だけを出す。
// 網の全節点を同時に更新するシミュレータでは 0 遅延で発振し、時刻が進まない (制限時間で打ち切られる) ことがある。
// 時刻の上限の $finish では 0 遅延の発振は止められないので、他の設計と分けた。plan-review の R9-1、E-5。
// IEEE 1800-2023 §28.8、§28.14、§4.7。
`timescale 1ns/1ns

module top;
  reg eqb, we, dw, dwb, wl0;
  supply1 vdd; supply0 gnd;
  wire bl, blb;
  tranif0 (bl, blb, eqb);
  bufif1 (bl, dw, we); bufif1 (blb, dwb, we);
  wire q0, qb0;
  rtranif0 (vdd, q0, qb0); rtranif1 (gnd, q0, qb0);
  rtranif0 (vdd, qb0, q0); rtranif1 (gnd, qb0, q0);
  tranif1 (bl, q0, wl0); tranif1 (blb, qb0, wl0);
  // 時刻の上限 (下の initial が終わらない場合の備え。0 遅延の発振は止められない)
  initial #1000 $finish;

  initial begin
    eqb = 1'b1; we = 1'b1; dw = 1'b0; dwb = 1'b0; wl0 = 1'b1; #1;
    $display("%0t both 0 q0=%b qb0=%b", $time, q0, qb0);
    wl0 = 1'b0; #1;
    $display("%0t closed differ=%b", $time, q0 ^ qb0);
    dw = 1'b1; #1;
    wl0 = 1'b1; #1;
    $display("%0t written q0=%b qb0=%b", $time, q0, qb0);
    wl0 = 1'b0; #1;
    $display("%0t hold q0=%b qb0=%b", $time, q0, qb0);
    $finish;
  end
endmodule
