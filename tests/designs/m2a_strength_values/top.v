// m2a_strength_values -- 強度の解決の効果を値 (%b) で見る: 強い方が勝つ (supply > strong > pull > weak)、
// 同じ強さの逆の値は x、強度を指定した pullup/pulldown、強度を指定した連続代入・ゲート (オープンコレクタの
// (strong0, highz1) の nand 3 つで作る wired-AND)、3 つ以上の強さの違うドライバ、ベクタのビットごとの解決。
// M2a の補足 (必須項目 (1)・(7) の強度の解決の基礎。%v は使わない)。
// IEEE 1800-2023: §28.11 (強度)、§28.12 (強度の組み合わせ)、§28.10 (pullup/pulldown の強度)、§28.3.2 (ゲートの駆動強度)、
// §10.3.4 (連続代入の駆動強度)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg s, p, w, su;

  // 4 つの強さの異なるドライバ: supply (su)、strong (s)、pull (p)、weak (w)
  wire n4;
  assign (supply0, supply1) n4 = su;
  assign                    n4 = s;
  assign (pull0, pull1)     n4 = p;
  assign (weak0, weak1)     n4 = w;

  // strong・pull・weak の 3 つ (supply なし)
  wire n3;
  assign                n3 = s;
  assign (pull0, pull1) n3 = p;
  assign (weak0, weak1) n3 = w;

  // pull と weak の 2 つ
  wire n2;
  assign (pull0, pull1) n2 = p;
  assign (weak0, weak1) n2 = w;

  // 強度を指定した pullup/pulldown
  wire ps;  pullup (strong1) (ps);  pulldown (ps);             // St1 と Pu0: 1
  wire pw;  pullup (pw);  pulldown (weak0) (pw);                // Pu1 と We0: 1

  // 0 と 1 で強さの違う駆動 (pull0, strong1) / (strong0, weak1)
  wire a1;  assign (pull0, strong1) a1 = s; assign (strong0, weak1) a1 = p;  // s=0,p=1: Pu0 + We1 = 0、s=1,p=0: St1 + St0 = x

  // オープンコレクタの nand 3 つで wired-AND (0 は strong、1 は highz)、pullup で 1
  reg [2:0] ia, ib;
  wire oc;
  nand (strong0, highz1) (oc, ia[0], ib[0]);
  nand (strong0, highz1) (oc, ia[1], ib[1]);
  nand (strong0, highz1) (oc, ia[2], ib[2]);
  pullup (oc);

  // ベクタ: ビットごとに強さの違うドライバ
  reg [3:0] vs, vw;
  wire [3:0] nv;
  assign                nv = vs;
  assign (weak0, weak1) nv = vw;

  task show;
    $display("%0t su=%b s=%b p=%b w=%b | n4=%b n3=%b n2=%b a1=%b", $time, su, s, p, w, n4, n3, n2, a1);
  endtask

  integer i;

  initial begin
    su = 1'bz; s = 1'bz; p = 1'bz; w = 1'bz; ia = 3'b000; ib = 3'b000; vs = 4'bzzzz; vw = 4'bzzzz;
    #1 show;                                      // 全部 z
    w = 1'b1;
    #1 show;                                      // n4/n3/n2 = 1 (weak だけ)
    p = 1'b0;
    #1 show;                                      // 0 (pull が weak に勝つ)、a1: HiZ (s=z) + St0 (p=0) = 0
    s = 1'b1;
    #1 show;                                      // n4/n3 = 1 (strong)、n2 = 0、a1: St1 + St0 = x
    su = 1'b0;
    #1 show;                                      // n4 = 0 (supply)、n3 = 1
    s = 1'b0; su = 1'bz;
    #1 show;                                      // 0
    p = 1'b1; w = 1'b0;
    #1 show;                                      // n4/n3 = 0 (strong)、n2 = 1 (pull)、a1: Pu0 + We1 = 0
    s = 1'b1; p = 1'b0;
    #1 show;                                      // a1: St1 + St0 = x
    p = 1'b1; w = 1'b1;
    #1 show;                                      // 1、a1: St1 + We1 = 1
    s = 1'bz; p = 1'b0; w = 1'bx;
    #1 show;                                      // n4/n3/n2: Pu0 + WeX = 0、a1: 0

    #1 $display("%0t ps=%b pw=%b", $time, ps, pw);

    // wired-AND: どれかの nand の出力が 0 (ia & ib が 1) なら 0
    for (i = 0; i < 4; i = i + 1) begin
      case (i)
        0: begin ia = 3'b000; ib = 3'b111; end
        1: begin ia = 3'b010; ib = 3'b111; end
        2: begin ia = 3'b111; ib = 3'b101; end
        default: begin ia = 3'b0x0; ib = 3'b010; end   // nand の出力 x → StL、StL + Pu1 で x
      endcase
      #1 $display("%0t oc ia=%b ib=%b oc=%b", $time, ia, ib, oc);
    end

    vs = 4'b01zz; vw = 4'b1010;
    #1 $display("%0t vec vs=%b vw=%b nv=%b", $time, vs, vw, nv);     // 0110
    vs = 4'bz1x0; vw = 4'b0101;
    #1 $display("%0t vec vs=%b vw=%b nv=%b", $time, vs, vw, nv);     // 01x0
    #1 $finish;
  end
endmodule
