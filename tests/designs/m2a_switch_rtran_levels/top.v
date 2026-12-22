// m2a_switch_rtran_levels -- rtran の多段の減衰。Table 28-8 (記憶): supply->pull、strong->pull、pull->weak、
// weak->medium、medium->small、small->small。強さの違う 2 つの値が、減衰の後に同じ強さになる組がある。
// plan §4.9.1、§4.9.7 (B-1f と同じ形)、V-86、V-129。IEEE 1800-2023 §28.8、§28.13、§28.14。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg v, nv, lv;

  // (1) 減衰の全段: Su -r- Pu -r- We -r- Me -r- Sm -r- Sm
  wire n0, n1, n2, n3, n4, n5;
  assign (supply0, supply1) n0 = v;
  rtran (n0, n1); rtran (n1, n2); rtran (n2, n3); rtran (n3, n4); rtran (n4, n5);

  // (2) St(~v) -tran- Su(v) -rtran- c。b2 で負けた strong は、減衰後の supply と同じ pull になる
  wire a2, b2, c2;
  assign a2 = nv; assign (supply0, supply1) b2 = v;
  tran (a2, b2); rtran (b2, c2);

  // (3) We(v) -r- m、We(~v) -r- p -r- m、m -r- c -r- d。m で Me(v) が Sm(~v) に勝ち、c では両方 small になりうる
  wire w0, w1, p3, m3, c3, d3;
  assign (weak0, weak1) w0 = v; assign (weak0, weak1) w1 = nv;
  rtran (w0, m3); rtran (w1, p3); rtran (p3, m3); rtran (m3, c3); rtran (c3, d3);

  // (4) We(v) -r- -r- -r- -r- -r- We(~v)。中央の 2 節点は両側から small が届く
  wire e0, e1, e2, e3, e4, e5;
  assign (weak0, weak1) e0 = v; assign (weak0, weak1) e5 = nv;
  rtran (e0, e1); rtran (e1, e2); rtran (e2, e3); rtran (e3, e4); rtran (e4, e5);

  // (5) 輪: rtran 3 個の輪を weak で駆動してから離す。small は減衰しても small のままなので、
  //     自分の値が輪を回って残る誤りがあれば見える
  wire l0, l1, l2;
  assign (weak0, weak1) l0 = lv;
  rtran (l0, l1); rtran (l1, l2); rtran (l2, l0);
  // (6) small まで減衰した先の輪
  wire q0, q1, q2, q3, q4;
  assign (weak0, weak1) q0 = lv;
  rtran (q0, q1); rtran (q1, q2); rtran (q2, q3); rtran (q3, q4); rtran (q4, q2);

  task show;
    begin
      $display("%0t B1 v=%b n=%b%b%b%b%b%b", $time, v, n0, n1, n2, n3, n4, n5);
      $display("%0t V1 v=%b n=%v %v %v %v %v %v", $time, v, n0, n1, n2, n3, n4, n5);
      $display("%0t B2 v=%b a2=%b b2=%b c2=%b", $time, v, a2, b2, c2);
      $display("%0t V2 v=%b a2=%v b2=%v c2=%v", $time, v, a2, b2, c2);
      $display("%0t B3 v=%b w0=%b w1=%b p3=%b m3=%b c3=%b d3=%b", $time, v, w0, w1, p3, m3, c3, d3);
      $display("%0t V3 v=%b w0=%v w1=%v p3=%v m3=%v c3=%v d3=%v", $time, v, w0, w1, p3, m3, c3, d3);
      $display("%0t B4 v=%b e=%b%b%b%b%b%b", $time, v, e0, e1, e2, e3, e4, e5);
      $display("%0t V4 v=%b e=%v %v %v %v %v %v", $time, v, e0, e1, e2, e3, e4, e5);
    end
  endtask

  task showl;
    begin
      $display("%0t B5 lv=%b l=%b%b%b", $time, lv, l0, l1, l2);
      $display("%0t V5 lv=%b l=%v %v %v", $time, lv, l0, l1, l2);
      $display("%0t B6 lv=%b q=%b%b%b%b%b", $time, lv, q0, q1, q2, q3, q4);
      $display("%0t V6 lv=%b q=%v %v %v %v %v", $time, lv, q0, q1, q2, q3, q4);
    end
  endtask

  initial begin
    v = 1'b0; nv = 1'b1; lv = 1'bz; #1; show; showl;
    v = 1'b1; nv = 1'b0; lv = 1'b1; #1; show; showl;
    v = 1'b0; nv = 1'b1; lv = 1'bz; #1; show; showl;
    lv = 1'b0; #1; showl;
    lv = 1'b1; #1; showl;
    lv = 1'bz; #1; showl;
    #1; $finish;
  end
endmodule
