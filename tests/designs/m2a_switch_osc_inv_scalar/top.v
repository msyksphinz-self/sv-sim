// m2a_switch_osc_inv_scalar -- たすき掛けの tranif のインバータ (スカラの書き方) を、q = qb = 0 に駆動してから同時に放す。
// 対称な競合: どちらに落ち着くかは実行順で変わるので q と qb の値は出さず、「落ち着いて逆の値になったか」(q ^ qb = 1) だけを出す。
// 網の全節点を同時に更新するシミュレータでは 0 遅延で発振し、時刻が進まない (制限時間で打ち切られる) ことがある。
// 時刻の上限の $finish では 0 遅延の発振は止められないので、他の設計と分けた。plan-review の R9-1、E-5。
// IEEE 1800-2023 §28.8、§4.7。
`timescale 1ns/1ns

module top;
  reg we, d, db;
  supply1 vdd; supply0 gnd;
  wire q, qb;
  tranif0 (vdd, q, qb); tranif1 (gnd, q, qb);
  tranif0 (vdd, qb, q); tranif1 (gnd, qb, q);
  bufif1 (supply0, supply1) (q, d, we);
  bufif1 (supply0, supply1) (qb, db, we);

  // 時刻の上限 (下の initial が終わらない場合の備え。0 遅延の発振は止められない)
  initial #1000 $finish;

  initial begin
    we = 1'b1; d = 1'b1; db = 1'b0; #1;
    $display("%0t written q=%b qb=%b", $time, q, qb);
    d = 1'b0; #1;
    $display("%0t both 0 q=%b qb=%b", $time, q, qb);
    we = 1'b0; #1;
    $display("%0t released differ=%b", $time, q ^ qb);
    d = 1'b0; db = 1'b1; #1;
    we = 1'b1; #1;
    $display("%0t written q=%b qb=%b", $time, q, qb);
    we = 1'b0; #1;
    $display("%0t hold q=%b qb=%b", $time, q, qb);
    $finish;
  end
endmodule
