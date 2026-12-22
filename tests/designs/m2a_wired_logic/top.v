// m2a_wired_logic -- 配線論理のネット wand/wor/triand/trior と wire/tri を、同じ 2 つのドライバ (a, b) で駆動し、
// (a, b) を {0,1,x,z} x {0,1,x,z} の全 16 通りにする。3 つのドライバのベクタの wand/wor、ゲートの出力で駆動する wor。
// 最後に強度の違うドライバ (weak と strong) の wand/wor (V-82 の候補、下のコメント)。
// M2a 必須項目 (3)。M2-TC46 の 1・2。
// IEEE 1800-2023: §6.6.1 (wire/tri、Table 6-2)、§6.6.3 (wand/triand、Table 6-3; wor/trior、Table 6-4)、
// §28.12.4 (配線論理の強度)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg a, b;
  wand   wa;  assign wa = a;  assign wa = b;
  wor    wo;  assign wo = a;  assign wo = b;
  triand ta;  assign ta = a;  assign ta = b;
  trior  to;  assign to = a;  assign to = b;
  wire   ww;  assign ww = a;  assign ww = b;
  tri    tt;  assign tt = a;  assign tt = b;

  // 3 つのドライバのベクタ
  reg  [3:0] va, vb;
  wand [3:0] wav;  assign wav = 4'b1100; assign wav = va; assign wav = vb;
  wor  [3:0] wov;  assign wov = 4'b0011; assign wov = va; assign wov = vb;

  // ゲートの出力 2 つで駆動する wor と wand
  reg  g0, g1, g2;
  wor  gwo;
  wand gwa;
  and (gwo, g0, g1);
  and (gwo, g1, g2);
  or  (gwa, g0, g1);
  or  (gwa, g1, g2);

  // 強度の違うドライバ (§28.12.4。V-82 の候補: 暫定は強い方が勝つ)
  wand ws_a;  assign (weak0, weak1) ws_a = 1'b0;  assign ws_a = 1'b1;   // 暫定 1 (plan §3.2。Icarus 12 は 0)
  wor  ws_o;  assign (weak0, weak1) ws_o = 1'b1;  assign ws_o = 1'b0;   // 暫定 0 (plan §3.2。Icarus 12 は 1)
  wand ws_b;  assign (pull0, pull1) ws_b = 1'b1;  assign ws_b = 1'b0;   // strong の 0 が勝つ: 0
  wor  ws_c;  assign (pull0, pull1) ws_c = 1'b0;  assign ws_c = 1'b1;   // strong の 1 が勝つ: 1

  function v4(input [1:0] k);
    case (k)
      2'd0: v4 = 1'b0;
      2'd1: v4 = 1'b1;
      2'd2: v4 = 1'bx;
      default: v4 = 1'bz;
    endcase
  endfunction

  integer i, j;

  initial begin
    va = 4'b0000; vb = 4'b0000; g0 = 1'b0; g1 = 1'b0; g2 = 1'b0;
    for (i = 0; i < 4; i = i + 1)
      for (j = 0; j < 4; j = j + 1) begin
        a = v4(i); b = v4(j);
        #1 $display("%0t a=%b b=%b wand=%b wor=%b triand=%b trior=%b wire=%b tri=%b",
                    $time, a, b, wa, wo, ta, to, ww, tt);
      end

    va = 4'b1010; vb = 4'b1111;
    #1 $display("%0t va=%b vb=%b wand=%b wor=%b", $time, va, vb, wav, wov);
    va = 4'b1x0z; vb = 4'bzz11;
    #1 $display("%0t va=%b vb=%b wand=%b wor=%b", $time, va, vb, wav, wov);
    va = 4'bzzzz; vb = 4'bzzzz;
    #1 $display("%0t va=%b vb=%b wand=%b wor=%b", $time, va, vb, wav, wov);
    va = 4'bxxxx; vb = 4'b0101;
    #1 $display("%0t va=%b vb=%b wand=%b wor=%b", $time, va, vb, wav, wov);

    g0 = 1'b1; g1 = 1'b1; g2 = 1'b0;
    #1 $display("%0t g=%b%b%b gwo=%b gwa=%b", $time, g0, g1, g2, gwo, gwa);
    g0 = 1'b0; g1 = 1'b1; g2 = 1'b1;
    #1 $display("%0t g=%b%b%b gwo=%b gwa=%b", $time, g0, g1, g2, gwo, gwa);
    g0 = 1'b0; g1 = 1'b0; g2 = 1'b0;
    #1 $display("%0t g=%b%b%b gwo=%b gwa=%b", $time, g0, g1, g2, gwo, gwa);
    g0 = 1'b1; g1 = 1'bx; g2 = 1'b0;
    #1 $display("%0t g=%b%b%b gwo=%b gwa=%b", $time, g0, g1, g2, gwo, gwa);

    #1 $display("%0t strength ws_a=%b ws_o=%b ws_b=%b ws_c=%b", $time, ws_a, ws_o, ws_b, ws_c);
    #1 $finish;
  end
endmodule
