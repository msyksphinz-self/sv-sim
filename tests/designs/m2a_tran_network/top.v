// m2a_tran_network -- 双方向スイッチの網: tran/rtran の連鎖、tranif0/tranif1/rtranif0/rtranif1 の制御 0/1、
// 駆動する側が入れ替わる双方向の伝搬、パストランジスタの 2:1 マルチプレクサ。
// 強度の減衰は値 (%b) で見える形にする: rtran を通った strong は pull になり、反対側の pull と同じ強さで衝突して x、
// tran なら strong のまま勝つ (test-plan §7.2 の W-4、W-5、W-12)。制御 x/z は使わない (m2a_strength_ambiguous)。
// M2a 必須項目 (8)。M2-TC47。
// IEEE 1800-2023: §28.8 (tran/tranif/rtran/rtranif)、§28.13 (tran は supply を strong に下げる以外は強度を変えない)、
// §28.14 (抵抗のスイッチの減衰、Table 28-8: strong → pull、pull → weak)、§28.12 (組み合わせ)、§28.10 (pullup/pulldown)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg sa;
  reg dl, dr, ctl;
  reg dx, dy, ex, ey;
  reg m0, m1, sel;

  // (1) W-1 の形の連鎖: a -tran- b -rtran- c -rtran- d -rtran- e。値は全節点に伝わる
  wire ca, cb, cc, cd, ce;
  assign ca = sa;
  tran (ca, cb); rtran (cb, cc); rtran (cc, cd); rtran (cd, ce);

  // (2) 減衰が値に出る形
  wire r1a, r1b;  assign r1a = 1'b1; rtran (r1a, r1b); pulldown (r1b);  // St1 → Pu1 と Pu0: x
  wire t1a, t1b;  assign t1a = 1'b1; tran  (t1a, t1b); pulldown (t1b);  // St1 と Pu0: 1
  wire r2a, r2b;  pullup (r2a); rtran (r2a, r2b); assign (weak0, weak1) r2b = 1'b0;  // Pu1 → We1 と We0: x
  wire t2a, t2b;  pullup (t2a); tran  (t2a, t2b); assign (weak0, weak1) t2b = 1'b0;  // Pu1 と We0: 1
  wire w4a, w4b, w4c;                                                   // W-4: St0 -tran- b -tran- St1: 全部 x
  assign w4a = 1'b0; assign w4c = 1'b1; tran (w4a, w4b); tran (w4b, w4c);
  wire w5a, w5b, w5c;                                                   // W-5: a=0 b=1 c=1
  assign w5a = 1'b0; assign w5c = 1'b1; rtran (w5a, w5b); tran (w5b, w5c);
  wire w12a, w12b;                                                      // W-12: a=0 b=x
  assign w12a = 1'b0; pullup (w12b); rtran (w12a, w12b);

  // (3) 制御つきのスイッチ: 左は strong、右は weak で駆動する。オンなら strong の値が両側に、オフなら各自の値
  wire f1l, f1r; assign f1l = dl; assign (weak0, weak1) f1r = dr; tranif1  (f1l, f1r, ctl);
  wire f0l, f0r; assign f0l = dl; assign (weak0, weak1) f0r = dr; tranif0  (f0l, f0r, ctl);
  wire g1l, g1r; assign g1l = dl; assign (weak0, weak1) g1r = dr; rtranif1 (g1l, g1r, ctl);   // St → Pu で We に勝つ
  wire g0l, g0r; assign g0l = dl; pulldown (g0r);                 rtranif0 (g0l, g0r, ctl);   // St1 → Pu1 と Pu0: x

  // (4) 駆動する側が入れ替わる双方向の伝搬
  wire bx, by;
  bufif1 (bx, dx, ex);
  bufif1 (by, dy, ey);
  tran (bx, by);

  // (5) パストランジスタの 2:1 マルチプレクサ (sel=0 で m0、sel=1 で m1)
  wire mi0, mi1, mo;
  assign mi0 = m0; assign mi1 = m1;
  tranif0 (mi0, mo, sel);
  tranif1 (mi1, mo, sel);

  initial begin
    sa = 1'b1; dl = 1'b1; dr = 1'b0; ctl = 1'b0;
    dx = 1'b0; dy = 1'b0; ex = 1'b0; ey = 1'b0; m0 = 1'b0; m1 = 1'b1; sel = 1'b0;

    #1 $display("%0t (1) sa=%b chain=%b%b%b%b%b", $time, sa, ca, cb, cc, cd, ce);
    sa = 1'b0;
    #1 $display("%0t (1) sa=%b chain=%b%b%b%b%b", $time, sa, ca, cb, cc, cd, ce);
    sa = 1'bz;
    #1 $display("%0t (1) sa=%b chain=%b%b%b%b%b", $time, sa, ca, cb, cc, cd, ce);
    sa = 1'bx;
    #1 $display("%0t (1) sa=%b chain=%b%b%b%b%b", $time, sa, ca, cb, cc, cd, ce);

    #1 $display("%0t (2) rtran:%b%b tran:%b%b rtran_pull:%b%b tran_pull:%b%b", $time, r1a, r1b, t1a, t1b, r2a, r2b, t2a, t2b);
    #1 $display("%0t (2) W4=%b%b%b W5=%b%b%b W12=%b%b", $time, w4a, w4b, w4c, w5a, w5b, w5c, w12a, w12b);

    #1 $display("%0t (3) ctl=%b dl=%b dr=%b tranif1=%b%b tranif0=%b%b rtranif1=%b%b rtranif0=%b%b",
                $time, ctl, dl, dr, f1l, f1r, f0l, f0r, g1l, g1r, g0l, g0r);
    ctl = 1'b1;
    #1 $display("%0t (3) ctl=%b dl=%b dr=%b tranif1=%b%b tranif0=%b%b rtranif1=%b%b rtranif0=%b%b",
                $time, ctl, dl, dr, f1l, f1r, f0l, f0r, g1l, g1r, g0l, g0r);
    dl = 1'b0; dr = 1'b1;
    #1 $display("%0t (3) ctl=%b dl=%b dr=%b tranif1=%b%b tranif0=%b%b rtranif1=%b%b rtranif0=%b%b",
                $time, ctl, dl, dr, f1l, f1r, f0l, f0r, g1l, g1r, g0l, g0r);
    ctl = 1'b0;
    #1 $display("%0t (3) ctl=%b dl=%b dr=%b tranif1=%b%b tranif0=%b%b rtranif1=%b%b rtranif0=%b%b",
                $time, ctl, dl, dr, f1l, f1r, f0l, f0r, g1l, g1r, g0l, g0r);
    dl = 1'bz;
    #1 $display("%0t (3) ctl=%b dl=%b dr=%b tranif1=%b%b tranif0=%b%b rtranif1=%b%b rtranif0=%b%b",
                $time, ctl, dl, dr, f1l, f1r, f0l, f0r, g1l, g1r, g0l, g0r);

    #1 $display("%0t (4) ex=%b ey=%b bx=%b by=%b", $time, ex, ey, bx, by);
    dx = 1'b1; ex = 1'b1;
    #1 $display("%0t (4) ex=%b ey=%b bx=%b by=%b", $time, ex, ey, bx, by);
    ex = 1'b0; dy = 1'b0; ey = 1'b1;
    #1 $display("%0t (4) ex=%b ey=%b bx=%b by=%b", $time, ex, ey, bx, by);
    ex = 1'b1;
    #1 $display("%0t (4) ex=%b ey=%b bx=%b by=%b", $time, ex, ey, bx, by);
    dx = 1'b0;
    #1 $display("%0t (4) ex=%b ey=%b bx=%b by=%b", $time, ex, ey, bx, by);

    #1 $display("%0t (5) sel=%b m0=%b m1=%b mo=%b", $time, sel, m0, m1, mo);
    sel = 1'b1;
    #1 $display("%0t (5) sel=%b m0=%b m1=%b mo=%b", $time, sel, m0, m1, mo);
    m1 = 1'b0;
    #1 $display("%0t (5) sel=%b m0=%b m1=%b mo=%b", $time, sel, m0, m1, mo);
    sel = 1'b0; m0 = 1'b1;
    #1 $display("%0t (5) sel=%b m0=%b m1=%b mo=%b", $time, sel, m0, m1, mo);
    #1 $finish;
  end
endmodule
