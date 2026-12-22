// m2a_trireg_strength -- trireg の強度を %v と %b で見る (m2a_strength_ambiguous の (B) を分けた。Icarus 12 は trireg に未対応)。
// 駆動の状態では駆動の強度、保持の状態では電荷強度 (small/medium/large。既定は medium)。
// 最後に、制御 x の bufif1 で駆動した trireg (駆動の範囲が HiZ を含むので電荷も見える)。
// M2a 必須項目 (6)・(7) の補足。M2-TC46 の 5、TC49。
// IEEE 1800-2023: §6.6.4 (trireg)、§28.15.2 (電荷保持の強度)、§28.11 (強度)、§28.6 (bufif1)、§21.2.1.5 (%v)。
// 期待値は expected.svsim.txt。各行の根拠 (docs/milestones/M2/plan.md の節番号) は表示の文の上のコメント。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg cx, en, d;

  trireg         trm; assign trm = en ? d : 1'bz;
  trireg (small) trs; assign trs = en ? d : 1'bz;
  trireg (large) trl; assign trl = en ? ~d : 1'bz;
  trireg         trx; bufif1 (trx, 1'b1, cx);          // cx は常に x

  initial begin
    cx = 1'bx; en = 1'b1; d = 1'b1;
    // 1: plan §4.7 の 1 (d が HiZ を含まない → 値は d)。ドライバは既定の strong (§3.1): trm = trs = St1、trl = ~1 = St0
    #1 $display("%0t driven trm=%b %v trs=%b %v trl=%b %v", $time, trm, trm, trs, trs, trl, trl);
    en = 1'b0;
    // 2: plan §4.7 の 2 (d = HiZ → 直前の値を電荷強度で)。§3.1 の強度: medium の 1 = Me1、small の 1 = Sm1、large の 0 = La0
    #1 $display("%0t held   trm=%b %v trs=%b %v trl=%b %v", $time, trm, trm, trs, trs, trl, trl);
    // 3: plan §3.6 で bufif1 (data 1、制御 x) = StH = [HiZ, St1]。§4.7 の初期値 x の電荷 c = MeX = [Me0, Me1]。
    //    §4.7 の 3: hull(d の HiZ 以外の点 [Sm1, St1], c) = [Me0, St1]。§3.1 で 4 値は x、
    //    §3.7 で %v は両端の強さの数字 (Me = 2、St = 6) と X = 26X (V-84、書式は V-80)
    #1 $display("%0t trx=%b %v", $time, trx, trx);
    #1 $finish;
  end
endmodule
