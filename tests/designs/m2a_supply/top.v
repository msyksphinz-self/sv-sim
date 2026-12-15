// m2a_supply -- supply0/supply1 のネット: ゲートや式の入力、子の入力ポート、bufif1 のデータ、
// supply の強さの連続代入 (supply0, supply1) と strong の衝突 (supply が勝つ)、pull と supply。
// 最後に supply のネット自体への連続代入 (V-111 の候補、下のコメント)。
// M2a 必須項目 (5)。M2-TC46 の 4。
// IEEE 1800-2023: §6.6.7 (supply0/supply1)、§28.11 (強度 supply)、§28.12 (強い方が勝つ)、§10.3.4 (駆動強度)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module inv(input i, output o);
  assign o = ~i;
endmodule

module top;
  supply0 gnd;
  supply1 vdd;
  supply0 [3:0] gnd4;
  supply1 [3:0] vdd4;
  reg a, en, s;

  wire n_and, n_or, n_inv, n_buf, n_expr;
  wire [3:0] n_vec;
  and    (n_and, vdd, a);         // vdd は 1
  or     (n_or,  gnd, a);         // gnd は 0
  inv    u_inv (.i(vdd), .o(n_inv));
  bufif1 (n_buf, vdd, en);        // データが supply のネット
  assign n_expr = vdd ^ gnd ^ a;
  assign n_vec = vdd4 ^ {gnd4[3:1], a};

  // supply の強さの連続代入と strong のドライバ: supply が勝つ
  wire c1; assign (supply0, supply1) c1 = s; assign c1 = ~s;
  // pull と supply
  wire c2; pullup (c2); assign (supply0, supply1) c2 = 1'b0;   // 0
  // supply のネットどうしをつなぐ
  wire c3; assign c3 = vdd; assign c3 = gnd;                   // strong 1 と strong 0: x

  // supply のネットへの連続代入 (§6.6.7。V-111 の候補: 暫定は supply の値のまま)
  supply0 s0x; assign s0x = 1'b1;   // 暫定 0
  supply1 s1x; assign s1x = 1'b0;   // 暫定 1

  task show;
    $display("%0t a=%b en=%b s=%b | gnd=%b vdd=%b gnd4=%b vdd4=%b and=%b or=%b inv=%b buf=%b expr=%b vec=%b c1=%b c2=%b c3=%b",
             $time, a, en, s, gnd, vdd, gnd4, vdd4, n_and, n_or, n_inv, n_buf, n_expr, n_vec, c1, c2, c3);
  endtask

  initial begin
    a = 1'b0; en = 1'b0; s = 1'b0;
    #1 show;
    a = 1'b1; en = 1'b1; s = 1'b1;
    #1 show;
    a = 1'bx; en = 1'b0;
    #1 show;
    s = 1'bx;
    #1 show;
    #1 $display("%0t assigned supply s0x=%b s1x=%b", $time, s0x, s1x);
    #1 $finish;
  end
endmodule
