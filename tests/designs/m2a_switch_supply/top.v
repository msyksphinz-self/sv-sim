// m2a_switch_supply -- 電源の節点をはさむ静的なスイッチ網。電源で負けた値が反対側へ届かないことを見る。
// plan §4.9.1、§4.9.7 (B-1a、B-1b、B-1c)、V-126。IEEE 1800-2023 §28.8、§28.13、§28.14、§28.12。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg k, m, sv;

  // (1) St1 -tran- supply0 -tran- c
  wire a1, c1; supply0 g1;
  assign a1 = 1'b1;
  tran (a1, g1); tran (g1, c1);

  // (2) supply1 -tran- supply0 -tran- c
  supply1 p2; supply0 g2; wire c2;
  tran (p2, g2); tran (g2, c2);

  // (3) St1 -rtran- supply0 -rtran- c
  wire a3, c3; supply0 g3;
  assign a3 = 1'b1;
  rtran (a3, g3); rtran (g3, c3);

  // (4) (1) の 0 と 1 を入れ替えた形: St0 -tran- supply1 -tran- c
  wire a4, c4; supply1 p4;
  assign a4 = 1'b0;
  tran (a4, p4); tran (p4, c4);

  // (5) (1) の先をもう 1 段延ばし、端に pullup を付ける
  wire a5, c5, d5; supply0 g5;
  assign a5 = 1'b1;
  tran (a5, g5); tran (g5, c5); tran (c5, d5);
  pullup (d5);

  // (6) 制御つき: St1 -tranif1(k)- supply0 -tranif1(m)- c
  wire a6, c6; supply0 g6;
  assign a6 = 1'b1;
  tranif1 (a6, g6, k); tranif1 (g6, c6, m);

  // (7) 電源のネットでなく、supply の強さのドライバを持つ wire: St1 -tran- n7 -tran- c
  wire a7, n7, c7;
  assign a7 = 1'b1;
  assign (supply0, supply1) n7 = sv;
  tran (a7, n7); tran (n7, c7);

  task show6;
    begin
      $display("%0t B6 k=%b m=%b a6=%b g6=%b c6=%b", $time, k, m, a6, g6, c6);
      $display("%0t V6 k=%b m=%b a6=%v g6=%v c6=%v", $time, k, m, a6, g6, c6);
    end
  endtask

  task show7;
    begin
      $display("%0t B7 sv=%b a7=%b n7=%b c7=%b", $time, sv, a7, n7, c7);
      $display("%0t V7 sv=%b a7=%v n7=%v c7=%v", $time, sv, a7, n7, c7);
    end
  endtask

  initial begin
    k = 1'b0; m = 1'b1; sv = 1'b0;
    #1;
    $display("%0t B1 a1=%b g1=%b c1=%b", $time, a1, g1, c1);
    $display("%0t V1 a1=%v g1=%v c1=%v", $time, a1, g1, c1);
    $display("%0t B2 p2=%b g2=%b c2=%b", $time, p2, g2, c2);
    $display("%0t V2 p2=%v g2=%v c2=%v", $time, p2, g2, c2);
    $display("%0t B3 a3=%b g3=%b c3=%b", $time, a3, g3, c3);
    $display("%0t V3 a3=%v g3=%v c3=%v", $time, a3, g3, c3);
    $display("%0t B4 a4=%b p4=%b c4=%b", $time, a4, p4, c4);
    $display("%0t V4 a4=%v p4=%v c4=%v", $time, a4, p4, c4);
    $display("%0t B5 a5=%b g5=%b c5=%b d5=%b", $time, a5, g5, c5, d5);
    $display("%0t V5 a5=%v g5=%v c5=%v d5=%v", $time, a5, g5, c5, d5);

    show6;
    k = 1'b1; #1; show6;
    k = 1'bx; #1; show6;
    m = 1'bx; #1; show6;
    k = 1'b1; #1; show6;
    m = 1'b0; #1; show6;

    show7;
    sv = 1'b1; #1; show7;
    sv = 1'b0; #1; show7;
    sv = 1'bz; #1; show7;
    sv = 1'bx; #1; show7;
    #1; $finish;
  end
endmodule
