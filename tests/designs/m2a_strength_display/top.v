// m2a_strength_display -- %v (強度の表示) のうち曖昧でない値と、bufif の制御 x の基本形。スカラだけ。
// 変数 (St0/St1/StX/HiZ)、未駆動の wire (HiZ)、supply (Su)、tri0/tri1 (Pu)、pullup/pulldown、駆動強度の指定
// (weak/pull/supply)、pull と strong の衝突 (strong が勝つ)、同じ強さの逆の値 (PuX/StX)、強さの違う逆の値、
// ゲートの駆動強度、bufif1/notif1 の制御 0/1/x/z、nmos が pull を通す (制御 0/1)。値は %b も並べる。
// 曖昧な強度の組み合わせ (65X など)、tran・ベクタの %v は m2a_strength_ambiguous、trireg の %v は m2a_trireg_strength。
// M2a 必須項目 (7)。M2-TC49 の一部、M2-TC45 の行 5・6。
// IEEE 1800-2023: §21.2.1.5 (強度の書式 %v、Table 21-4〜21-6)、§28.11 (強度)、§28.12 (組み合わせ)、
// §28.6 (bufif/notif、Table 28-5)、§28.10 (pullup/pulldown)、§6.6.5〜§6.6.7。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg r, d, ctl, ga, gb, mc;

  wire    wu;                                          // 未駆動
  supply0 s0;
  supply1 s1;
  tri0    t0;
  tri1    t1;
  wire    pu;   pullup (pu);
  wire    pd;   pulldown (pd);
  wire    we0;  assign (weak0, weak1)     we0 = 1'b0;
  wire    pl1;  assign (pull0, pull1)     pl1 = 1'b1;
  wire    su0;  assign (supply0, supply1) su0 = 1'b0;
  wire    st1;  assign st1 = 1'b1;                     // 既定の strong
  wire    c_ps; pullup (c_ps);   assign c_ps = 1'b0;   // Pu1 + St0 = St0
  wire    c_pp; pullup (c_pp);   pulldown (c_pp);      // Pu1 + Pu0 = PuX
  wire    c_ss; assign c_ss = 1'b0; assign c_ss = 1'b1;           // StX
  wire    c_wp; assign (weak0, weak1) c_wp = 1'b1; pulldown (c_wp); // We1 + Pu0 = Pu0
  wire    c_su; assign (supply0, supply1) c_su = 1'b1; assign c_su = 1'b0; // Su1
  wire    g_and;  and (weak0, pull1) (g_and, ga, gb);  // 1 → Pu1、0 → We0
  wire    g_buf;  buf (pull0, weak1) (g_buf, ga);
  wire    b1;     bufif1 (b1, d, ctl);                 // 制御 1: St<d>、0: HiZ、x: StH / StL
  wire    n1;     notif1 (n1, d, ctl);                 // bufif1 の逆。制御 x/z: data 1 → StL、data 0 → StH (Table 28-5、plan §3.6)
  wire    mos;    nmos (mos, pu, mc);                  // Pu1 を通す (nmos は強度を変えない。§28.13)

  task show;
    $display("%0t d=%b ctl=%b | b1=%b %v n1=%b %v", $time, d, ctl, b1, b1, n1, n1);
  endtask

  initial begin
    r = 1'b1; d = 1'b1; ctl = 1'b1; ga = 1'b1; gb = 1'b1; mc = 1'b1;
    #1 $display("%0t r=%v", $time, r);
    r = 1'b0;
    #1 $display("%0t r=%v", $time, r);
    r = 1'bz;
    #1 $display("%0t r=%v", $time, r);
    r = 1'bx;
    #1 $display("%0t r=%v", $time, r);
    #1 $display("%0t wu=%b %v s0=%b %v s1=%b %v t0=%b %v t1=%b %v", $time, wu, wu, s0, s0, s1, s1, t0, t0, t1, t1);
    #1 $display("%0t pu=%b %v pd=%b %v we0=%b %v pl1=%b %v su0=%b %v st1=%b %v",
                $time, pu, pu, pd, pd, we0, we0, pl1, pl1, su0, su0, st1, st1);
    #1 $display("%0t c_ps=%b %v c_pp=%b %v c_ss=%b %v c_wp=%b %v c_su=%b %v",
                $time, c_ps, c_ps, c_pp, c_pp, c_ss, c_ss, c_wp, c_wp, c_su, c_su);
    #1 $display("%0t ga=%b gb=%b g_and=%b %v g_buf=%b %v", $time, ga, gb, g_and, g_and, g_buf, g_buf);
    gb = 1'b0; ga = 1'b0;
    #1 $display("%0t ga=%b gb=%b g_and=%b %v g_buf=%b %v", $time, ga, gb, g_and, g_and, g_buf, g_buf);
    #1 $display("%0t mc=%b mos=%b %v", $time, mc, mos, mos);
    mc = 1'b0;
    #1 $display("%0t mc=%b mos=%b %v", $time, mc, mos, mos);

    d = 1'b1; ctl = 1'b1;
    #1 show;
    d = 1'b0;
    #1 show;
    ctl = 1'b0;
    #1 show;
    d = 1'b1; ctl = 1'bx;
    #1 show;
    d = 1'b0;
    #1 show;
    ctl = 1'bz;
    #1 show;
    #1 $finish;
  end
endmodule
