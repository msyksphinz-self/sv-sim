// m2a_switch_osc_nand_scalar -- tranif で組んだ NAND の SR ラッチ (スカラの書き方) で、sn = rn = 0 から両方を同時に 1 に戻す。
// 対称な競合: どちらに落ち着くかは実行順で変わるので q と qb の値は出さず、「落ち着いて逆の値になったか」(q ^ qb = 1) だけを出す。
// 網の全節点を同時に更新するシミュレータでは 0 遅延で発振し、時刻が進まない (制限時間で打ち切られる) ことがある。
// 時刻の上限の $finish では 0 遅延の発振は止められないので、他の設計と分けた。plan-review の R9-1、E-5。
// IEEE 1800-2023 §28.8、§4.7。
`timescale 1ns/1ns

module top;
  reg sn, rn;
  supply1 vdd; supply0 gnd;
  wire q, qb;
  wire m1, m2;
  // q = ~(sn & qb)
  tranif0 (vdd, q, sn); tranif0 (vdd, q, qb);
  tranif1 (q, m1, sn);  tranif1 (m1, gnd, qb);
  // qb = ~(rn & q)
  tranif0 (vdd, qb, rn); tranif0 (vdd, qb, q);
  tranif1 (qb, m2, rn);  tranif1 (m2, gnd, q);

  // 時刻の上限 (下の initial が終わらない場合の備え。0 遅延の発振は止められない)
  initial #1000 $finish;

  initial begin
    sn = 1'b0; rn = 1'b0; #1;
    $display("%0t both on q=%b qb=%b", $time, q, qb);
    {sn, rn} = 2'b11; #1;
    $display("%0t released differ=%b", $time, q ^ qb);
    rn = 1'b0; #1;
    $display("%0t reset q=%b qb=%b", $time, q, qb);
    rn = 1'b1; #1;
    $display("%0t hold q=%b qb=%b", $time, q, qb);
    $finish;
  end
endmodule
