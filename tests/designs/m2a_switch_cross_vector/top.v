// m2a_switch_cross_vector -- 電源を共有する tranif のインバータ 2 個のたすき掛け。q と qb を 1 本のベクタの 2 ビットで書く。
// 同じ回路を m2a_switch_cross_scalar でもう一方の書き方にし、4 値 (B の行) が同じになることを見る。
// 書き込みは q の側だけに supply の強さで行うので、q と qb が同時に反転する競合は起きない (競合の形は m2a_switch_osc_*)。
// 最後に、強さの足りない (strong の) 書き込みで x になり、x のまま残ることも見る (plan-review の m9-6)。
// plan §4.9、plan-review の R9-1。IEEE 1800-2023 §28.8、§28.13、§28.6。
// 表示は 4 値 (%b) だけ (強度は m2a_switch_cross_scalar で見る)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg we, d, wl, bl;
  supply1 vdd; supply0 gnd;
  wire [1:0] n;   // n[0] = q、n[1] = qb
  tranif0 (vdd, n[0], n[1]); tranif1 (gnd, n[0], n[1]);
  tranif0 (vdd, n[1], n[0]); tranif1 (gnd, n[1], n[0]);
  bufif1 (supply0, supply1) (n[0], d, we);   // 強い書き込み
  wire bln; assign bln = bl;
  tranif1 (bln, n[0], wl);                   // strong の書き込み (インバータと同じ強さ)

  // (B) 1 本のベクタの各ビットで書いた 3 段の鎖
  reg in;
  wire [2:0] c;
  tranif0 (vdd, c[0], in);   tranif1 (gnd, c[0], in);
  tranif0 (vdd, c[1], c[0]); tranif1 (gnd, c[1], c[0]);
  tranif0 (vdd, c[2], c[1]); tranif1 (gnd, c[2], c[1]);

  task show;
    begin
      $display("%0t B we=%b d=%b wl=%b bl=%b q=%b qb=%b", $time, we, d, wl, bl, n[0], n[1]);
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
    in = 1'bx; #1; $display("%0t C in=%b c0=%b c1=%b c2=%b", $time, in, c[0], c[1], c[2]);
    in = 1'b0; #1; $display("%0t C in=%b c0=%b c1=%b c2=%b", $time, in, c[0], c[1], c[2]);
    in = 1'b1; #1; $display("%0t C in=%b c0=%b c1=%b c2=%b", $time, in, c[0], c[1], c[2]);
    in = 1'b0; #1; $display("%0t C in=%b c0=%b c1=%b c2=%b", $time, in, c[0], c[1], c[2]);
    #1; $finish;
  end
endmodule
