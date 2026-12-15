// m2a_bufif_notif -- 3 状態のゲート bufif0/bufif1/notif0/notif1 の真理値表 (データ・制御とも {0,1,x,z} の全 16 通り。
// 制御が無効なら z、x/z なら L/H/x (%b では x)、データの z は x とみなす)、2 つの bufif の同じ線への駆動
// (逆の値の衝突は x、同じ値はその値)、駆動強度を指定した bufif と strong の bufif (strong が勝つ)、
// bufif0 と bufif1 の対で作る 2:1 のマルチプレクサ。値は %b だけ。
// M2a の補足 (必須項目 (2)・(7) の bufif の基礎)。
// IEEE 1800-2023: §28.6 (bufif0/bufif1/notif0/notif1、Table 28-5)、§28.12 (組み合わせ)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg d, c;
  wire yb1, yb0, yn1, yn0;
  bufif1 (yb1, d, c);
  bufif0 (yb0, d, c);
  notif1 (yn1, d, c);
  notif0 (yn0, d, c);

  // 2 つの bufif1 で同じ線を駆動
  reg da, ea, db, eb;
  wire two;
  bufif1 (two, da, ea);
  bufif1 (two, db, eb);

  // 駆動強度の違う bufif1 (weak と strong): strong が勝つ
  wire ws;
  bufif1 (weak0, weak1) (ws, da, ea);
  bufif1                (ws, db, eb);

  // 2:1 マルチプレクサ (sel=0 で m0、sel=1 で m1)
  reg m0, m1, sel;
  wire mux;
  bufif0 (mux, m0, sel);
  bufif1 (mux, m1, sel);

  function v4(input [1:0] k);
    case (k)
      2'd0: v4 = 1'b0;
      2'd1: v4 = 1'b1;
      2'd2: v4 = 1'bx;
      default: v4 = 1'bz;
    endcase
  endfunction

  integer i;

  initial begin
    d = 1'b0; c = 1'b0; da = 1'b0; ea = 1'b0; db = 1'b0; eb = 1'b0; m0 = 1'b0; m1 = 1'b1; sel = 1'b0;
    for (i = 0; i < 16; i = i + 1) begin
      d = v4(i / 4); c = v4(i % 4);
      #1 $display("%0t d=%b c=%b bufif1=%b bufif0=%b notif1=%b notif0=%b", $time, d, c, yb1, yb0, yn1, yn0);
    end

    // (da, ea, db, eb)
    da = 1'b0; ea = 1'b1; db = 1'b1; eb = 1'b0;
    #1 $display("%0t two: a=%b/%b b=%b/%b two=%b ws=%b", $time, da, ea, db, eb, two, ws);   // 0、0 (weak 0 だけ)
    eb = 1'b1;
    #1 $display("%0t two: a=%b/%b b=%b/%b two=%b ws=%b", $time, da, ea, db, eb, two, ws);   // x、1 (strong が勝つ)
    db = 1'b0;
    #1 $display("%0t two: a=%b/%b b=%b/%b two=%b ws=%b", $time, da, ea, db, eb, two, ws);   // 0、0
    da = 1'b1; ea = 1'b0;
    #1 $display("%0t two: a=%b/%b b=%b/%b two=%b ws=%b", $time, da, ea, db, eb, two, ws);   // 0、0
    eb = 1'b0;
    #1 $display("%0t two: a=%b/%b b=%b/%b two=%b ws=%b", $time, da, ea, db, eb, two, ws);   // z、z

    #1 $display("%0t mux sel=%b m0=%b m1=%b mux=%b", $time, sel, m0, m1, mux);   // 0
    sel = 1'b1;
    #1 $display("%0t mux sel=%b m0=%b m1=%b mux=%b", $time, sel, m0, m1, mux);   // 1
    m0 = 1'b1;
    sel = 1'bx;
    #1 $display("%0t mux sel=%b m0=%b m1=%b mux=%b", $time, sel, m0, m1, mux);   // H + H = H: %b では x
    #1 $finish;
  end
endmodule
