// m2a_tri01 -- tri0/tri1 のネット: 未駆動で 0/1、駆動すればその値、ドライバが z に戻れば 0/1、x の駆動は x。
// ベクタの tri1 の一部のビットだけを駆動、tri0 を入力ポートにつないで子が読む、bufif1 で駆動する tri0/tri1。
// 比較のため未駆動の wire (z)。最後に weak のドライバ (V-83 の候補、下のコメント)。
// M2a 必須項目 (4)。M2-TC46 の 1・3。
// IEEE 1800-2023: §6.6.5 (tri0/tri1、Table 6-5/6-6)、§28.15.1 (tri0/tri1 の強度 pull)、§28.6 (bufif1)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する (時刻 0 には表示しない)。
`timescale 1ns/1ns

module reader(input i, output o);
  assign o = ~i;
endmodule

module top;
  reg d, en;
  reg [1:0] d2;

  tri0 t0u;                        // 未駆動
  tri1 t1u;                        // 未駆動
  wire wu;                         // 未駆動の wire: z
  tri0 t0;  assign t0 = d;
  tri1 t1;  assign t1 = d;
  tri0 t0b; bufif1 (t0b, d, en);
  tri1 t1b; bufif1 (t1b, d, en);
  tri1 [3:0] t1v;  assign t1v[1:0] = d2;   // 上位 2 ビットは未駆動
  tri0 [3:0] t0v;  assign t0v[2:1] = d2;   // ビット 3 と 0 は未駆動
  tri0 tp;  wire tp_n;
  reader u_rd (.i(tp), .o(tp_n));          // 未駆動の tri0 を子の入力に
  wire t1x; tri1 t1y;
  assign t1y = t1x;                        // 未駆動の wire (z) で駆動: tri1 は 1

  // weak のドライバ (V-83 の候補: 暫定は pull が勝つ)
  tri0 t0w; assign (weak0, weak1) t0w = 1'b1;   // 暫定 0
  tri1 t1w; assign (weak0, weak1) t1w = 1'b0;   // 暫定 1
  tri0 t0p; assign (pull0, pull1) t0p = 1'b1;   // pull 同士の逆の値: x
  tri1 t1s; assign t1s = 1'b0;                  // strong が勝つ: 0

  task show;
    $display("%0t d=%b en=%b d2=%b | t0u=%b t1u=%b wu=%b t0=%b t1=%b t0b=%b t1b=%b t1v=%b t0v=%b tp=%b tp_n=%b t1y=%b",
             $time, d, en, d2, t0u, t1u, wu, t0, t1, t0b, t1b, t1v, t0v, tp, tp_n, t1y);
  endtask

  initial begin
    d = 1'bz; en = 1'b0; d2 = 2'bzz;
    #1 show;
    d = 1'b1; en = 1'b1; d2 = 2'b10;
    #1 show;
    d = 1'b0;            d2 = 2'b01;
    #1 show;
    en = 1'b0;           d2 = 2'bz0;
    #1 show;
    d = 1'bx; en = 1'b1; d2 = 2'bx1;
    #1 show;
    d = 1'bz;            d2 = 2'bzz;
    #1 show;
    #1 $display("%0t weak t0w=%b t1w=%b t0p=%b t1s=%b", $time, t0w, t1w, t0p, t1s);
    #1 $finish;
  end
endmodule
