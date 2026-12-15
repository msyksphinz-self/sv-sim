// m2a_mos_switches -- MOS スイッチ: nmos/pmos/cmos/rnmos/rpmos/rcmos の制御 0/1 とデータ 0/1/x/z、
// pull で駆動したネットをデータ入力にして、入力の強度だけの変化 (Pu1 → St1、4 値は 1 のまま) で出力の値が変わる形
// (R-2、M2-TC24)、supply を電源にした CMOS のインバータと NAND。値は %b で見る。
// M2a 必須項目 (9)。M2-TC24、TC47 の MOS。
// IEEE 1800-2023: §28.7 (nmos/pmos、Table 28-6)、§28.9 (cmos)、§28.13 (MOS は supply を strong に下げる)、
// §28.14 (rnmos/rpmos/rcmos の減衰、Table 28-8)、§28.12 (組み合わせ)、§6.6.7 (supply)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。@ による強度の変化の検出 (V-116) は使わない。
`timescale 1ns/1ns

module top;
  reg d, nc, pc, en, a, b;
  supply1 vdd;
  supply0 gnd;

  // (1) 基本の真理値 (データは strong)
  wire o_n, o_p, o_c, o_rn, o_rp, o_rc;
  nmos  (o_n,  d, nc);
  pmos  (o_p,  d, pc);
  cmos  (o_c,  d, nc, pc);
  rnmos (o_rn, d, nc);
  rpmos (o_rp, d, pc);
  rcmos (o_rc, d, nc, pc);

  // (2) pull で駆動したデータ入力。en=0: pn = Pu1、en=1: pn = St1 (4 値はどちらも 1)
  wire pn;
  pullup (pn);
  bufif1 (pn, 1'b1, en);
  wire o2;  rnmos (o2, pn, 1'b1); assign (weak0, weak1) o2 = 1'b0;  // en=0: We1 + We0 = x、en=1: Pu1 + We0 = 1
  wire o3;  nmos  (o3, pn, 1'b1); pulldown (o3);                    // en=0: Pu1 + Pu0 = x、en=1: St1 + Pu0 = 1
  wire o4;  rpmos (o4, pn, 1'b0); pulldown (o4);                    // en=0: We1 + Pu0 = 0、en=1: Pu1 + Pu0 = x
  wire o5;  cmos  (o5, pn, 1'b1, 1'b0); assign (weak0, weak1) o5 = 1'b0;  // Pu1/St1 + We0 = 1

  // (3) CMOS のインバータと NAND (supply の電源)
  wire inv;
  pmos (inv, vdd, a);
  nmos (inv, gnd, a);
  wire nand_o, mid;
  pmos (nand_o, vdd, a);
  pmos (nand_o, vdd, b);
  nmos (nand_o, mid, a);
  nmos (mid, gnd, b);

  task show1;
    $display("%0t d=%b nc=%b pc=%b | nmos=%b pmos=%b cmos=%b rnmos=%b rpmos=%b rcmos=%b",
             $time, d, nc, pc, o_n, o_p, o_c, o_rn, o_rp, o_rc);
  endtask

  integer i;

  initial begin
    d = 1'b0; nc = 1'b0; pc = 1'b1; en = 1'b0; a = 1'b0; b = 1'b0;
    // (1) d = 0/1/x/z と (nc, pc) = (0,1) (1,1) (0,0) (1,0)
    for (i = 0; i < 16; i = i + 1) begin
      case (i / 4)
        0: d = 1'b0;
        1: d = 1'b1;
        2: d = 1'bx;
        default: d = 1'bz;
      endcase
      case (i % 4)
        0: begin nc = 1'b0; pc = 1'b1; end
        1: begin nc = 1'b1; pc = 1'b1; end
        2: begin nc = 1'b0; pc = 1'b0; end
        default: begin nc = 1'b1; pc = 1'b0; end
      endcase
      #1 show1;
    end

    // (2) 強度だけの変化
    #1 $display("%0t en=%b pn=%b o2=%b o3=%b o4=%b o5=%b", $time, en, pn, o2, o3, o4, o5);
    en = 1'b1;
    #1 $display("%0t en=%b pn=%b o2=%b o3=%b o4=%b o5=%b", $time, en, pn, o2, o3, o4, o5);
    en = 1'b0;
    #1 $display("%0t en=%b pn=%b o2=%b o3=%b o4=%b o5=%b", $time, en, pn, o2, o3, o4, o5);

    // (3) インバータと NAND
    for (i = 0; i < 4; i = i + 1) begin
      a = i[1]; b = i[0];
      #1 $display("%0t a=%b b=%b inv=%b nand=%b mid=%b", $time, a, b, inv, nand_o, mid);
    end
    a = 1'bx; b = 1'b1;
    #1 $display("%0t a=%b b=%b inv=%b nand=%b", $time, a, b, inv, nand_o);
    #1 $finish;
  end
endmodule
