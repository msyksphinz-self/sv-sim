// m2a_switch_ctl_x -- 制御 x の tranif を含む、電源の無い静的な網。オンとオフの両方の場合を合わせた値になるはず。
// plan §4.9.7 (W-3、W-9、W-10)、§13.3 (W-23、W-24)、V-87、V-131。IEEE 1800-2023 §28.8、§28.12。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg c;

  // (1) W-3: St1 -tranif1(c)- Pu0
  wire a1, b1; assign a1 = 1'b1; pulldown (b1); tranif1 (a1, b1, c);
  // (2) W-9: St1 -tranif1(c)- b -tranif1(c)- We0
  wire a2, b2, c2; assign a2 = 1'b1; assign (weak0, weak1) c2 = 1'b0;
  tranif1 (a2, b2, c); tranif1 (b2, c2, c);
  // (3) W-23: St0 -tran- Pu1 -tranif1(c)- Pu0。負けた Pu1 は c3 に届かないので、c3 は強度だけ曖昧な 0
  wire a3, b3, c3; assign a3 = 1'b0; pullup (b3); pulldown (c3);
  tran (a3, b3); tranif1 (b3, c3, c);
  // (4) W-24: 値 1 の 2 つのネットを、c と逆の向きのスイッチで 1 つの出力につなぐ
  wire a4, b4, y4; assign a4 = 1'b1; assign b4 = 1'b1;
  tranif1 (a4, y4, c); tranif0 (b4, y4, c);
  // (5) W-10: StL (bufif1 の制御 x) -tran- Pu1
  wire a5, b5; bufif1 (a5, 1'b0, c); pullup (b5); tran (a5, b5);
  // (6) 何も無い節点への rtranif1
  wire a6, b6; assign a6 = 1'b1; rtranif1 (a6, b6, c);

  task show;
    begin
      $display("%0t B c=%b 1=%b%b 2=%b%b%b 3=%b%b%b 4=%b%b%b 5=%b%b 6=%b%b", $time, c,
               a1, b1, a2, b2, c2, a3, b3, c3, a4, b4, y4, a5, b5, a6, b6);
      $display("%0t V123 c=%b 1=%v %v 2=%v %v %v 3=%v %v %v", $time, c, a1, b1, a2, b2, c2, a3, b3, c3);
      $display("%0t V456 c=%b 4=%v %v %v 5=%v %v 6=%v %v", $time, c, a4, b4, y4, a5, b5, a6, b6);
    end
  endtask

  initial begin
    c = 1'b0; #1; show;
    c = 1'b1; #1; show;
    c = 1'bx; #1; show;
    c = 1'bz; #1; show;
    c = 1'b0; #1; show;
    #1; $finish;
  end
endmodule
