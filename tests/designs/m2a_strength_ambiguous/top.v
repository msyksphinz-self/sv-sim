// m2a_strength_ambiguous -- 強度の細部 (Icarus と VCS で分かれうる点) をこの 1 本にまとめる (test-plan §8.1 の 5)。
// %v と %b を並べて出す:
//   (A) 曖昧な強度の組み合わせ: open-drain の x + pullup (65X、付録 A-2)、bufif1 の制御 x + pullup、
//       付録 A-6 (V-113)、付録 A-7 (V-114)、StL + StH、StL + We1 (V-81)
//   (B) は欠番: trireg の強度は Icarus 12 が未対応なので m2a_trireg_strength に分けた (V-84)
//   (C) tran/rtran の連鎖の強度の減衰 (test-plan §7.2 の W-1、W-2。V-86)、tranif1/rtranif1 の制御 x (W-3、W-7。V-87)
//   (D) MOS の制御 x、rnmos/rpmos/rcmos の減衰
//   (E) ベクタの %v (V-80)。式の引数の %v は、Icarus がコンパイル時に拒む可能性があるので入れない
// M2a 必須項目 (7) の補足 (曖昧な値)、(8)・(9) の強度の細部。M2-TC44 行 5、TC47、TC49。
// IEEE 1800-2023: §21.2.1.5 (%v)、§28.12 (曖昧な強度の組み合わせ)、§28.13 (tran と非抵抗のスイッチの減衰)、
// §28.14 (抵抗のスイッチの減衰、Table 28-8)、§28.8 (tran/tranif)、§28.7 (MOS)。
// 期待値 (sv-sim の暫定) は各行のコメント。%v の書式は test-plan §6.4 (V-80)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg dx, cx, mc, tc;

  // (A) 曖昧な強度の組み合わせ (cx は常に x)
  wire od;  assign (strong0, highz1) od = dx; pullup (od);          // dx=x: StL + Pu1 = 65X (A-2)、%b x
  wire bp0; pullup (bp0); bufif1 (bp0, 1'b0, cx);                   // StL + Pu1 = 65X
  wire bp1; pullup (bp1); bufif1 (bp1, 1'b1, cx);                   // StH + Pu1 = [Pu1, St1] = 561 (Q-8 の順)、%b x
  wire a6;  pullup (a6);  bufif1 (pull0, pull1) (a6, 1'b0, cx);     // PuL + Pu1 = PuX (A-6、V-113)
  wire a7;  pulldown (a7); bufif1 (a7, 1'b0, cx);
            bufif1 (weak0, weak1) (a7, 1'b1, cx);                   // StL + Pu0 + WeH = 650、%b 0 (A-7、V-114)
  wire lh;  bufif1 (lh, 1'b0, cx); bufif1 (lh, 1'b1, cx);           // StL + StH = StX
  wire lw;  bufif1 (lw, 1'b0, cx); assign (weak0, weak1) lw = 1'b1; // StL + We1 = [St0, We1] = 63X (V-81)

  // (C) tran 網 (節点はすべて wire)
  wire w1a, w1b, w1c, w1d, w1e;                                     // W-1
  assign w1a = 1'b1;
  tran (w1a, w1b); rtran (w1b, w1c); rtran (w1c, w1d); rtran (w1d, w1e);   // St1 St1 Pu1 We1 Me1
  supply1 w2a; wire w2b, w2c;                                       // W-2
  tran (w2a, w2b); rtran (w2b, w2c);                                // Su1 St1 Pu1
  wire w3p, w3q;                                                    // W-3
  assign w3p = 1'b1; pulldown (w3q); tranif1 (w3p, w3q, tc);       // tc=0: St1 Pu0 / 1: St1 St1 / x: St1 56X
  supply1 w7a; wire w7b;                                            // W-7
  rtranif1 (w7a, w7b, tc);                                          // tc=x: Su1 PuH、tc=1: Su1 Pu1

  // (D) MOS
  wire mpu;  pullup (mpu);
  wire mo_n; nmos (mo_n, mpu, mc);                                  // mc=1: Pu1、x: PuH、0: HiZ
  wire mo_p; pmos (mo_p, mpu, mc);                                  // mc=0: Pu1、x: PuH、1: HiZ
  wire mst;  assign mst = 1'b1;
  wire mo_rn; rnmos (mo_rn, mst, 1'b1);                             // St1 → Pu1
  wire mo_rp; rpmos (mo_rp, mpu, 1'b0);                             // Pu1 → We1
  wire mo_rc; rcmos (mo_rc, w2a, 1'b1, 1'b1);                       // Su1 → Pu1
  wire mo_c;  cmos (mo_c, w2a, 1'b1, 1'b1);                         // Su1 → St1 (§28.13)

  // (E) ベクタ
  wire [3:0] b4;
  assign b4 = 4'b01zx;                                              // St0 St1 HiZ StX (MSB から空白区切り)

  initial begin
    dx = 1'bx; cx = 1'bx; mc = 1'b1; tc = 1'b0;
    #1 $display("%0t A od=%b %v bp0=%b %v bp1=%b %v", $time, od, od, bp0, bp0, bp1, bp1);
    #1 $display("%0t A a6=%b %v a7=%b %v lh=%b %v lw=%b %v", $time, a6, a6, a7, a7, lh, lh, lw, lw);
    dx = 1'b0;
    #1 $display("%0t A od=%b %v", $time, od, od);                    // St0
    dx = 1'bz;
    #1 $display("%0t A od=%b %v", $time, od, od);                    // Pu1

    #1 $display("%0t C W1 %v %v %v %v %v", $time, w1a, w1b, w1c, w1d, w1e);
    #1 $display("%0t C W2 %v %v %v", $time, w2a, w2b, w2c);
    #1 $display("%0t C W3 tc=%b %v %v W7 %v %v", $time, tc, w3p, w3q, w7a, w7b);
    tc = 1'b1;
    #1 $display("%0t C W3 tc=%b %v %v W7 %v %v", $time, tc, w3p, w3q, w7a, w7b);
    tc = 1'bx;
    #1 $display("%0t C W3 tc=%b %v %v W7 %v %v w3q=%b w7b=%b", $time, tc, w3p, w3q, w7a, w7b, w3q, w7b);

    #1 $display("%0t D mc=%b mo_n=%v mo_p=%v rn=%v rp=%v rc=%v c=%v", $time, mc, mo_n, mo_p, mo_rn, mo_rp, mo_rc, mo_c);
    mc = 1'bx;
    #1 $display("%0t D mc=%b mo_n=%b %v mo_p=%b %v", $time, mc, mo_n, mo_n, mo_p, mo_p);
    mc = 1'b0;
    #1 $display("%0t D mc=%b mo_n=%v mo_p=%v", $time, mc, mo_n, mo_p);

    #1 $display("%0t E b4=%b %v", $time, b4, b4);
    #1 $finish;
  end
endmodule
