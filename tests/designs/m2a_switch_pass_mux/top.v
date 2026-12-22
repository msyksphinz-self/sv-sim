// m2a_switch_pass_mux -- パスゲートのマルチプレクサ。(A) 相補の伝送ゲートの 2:1 (選択 x を含む)、(B) tranif1 の木の 4:1。
// plan §4.9.1、V-87、V-131。IEEE 1800-2023 §28.8、§28.13。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg a, b, s;
  wire sb, na, nb, o;
  not (sb, s);
  assign na = a; assign nb = b;
  tranif1 (na, o, sb); tranif0 (na, o, s);    // s = 0 で a
  tranif1 (nb, o, s);  tranif0 (nb, o, sb);   // s = 1 で b

  // (B) i0..i3、s0 が下位
  reg i0, i1, i2, i3, s0, s1;
  wire n0, n1, n2, n3, s0b, s1b, m0, m1, y;
  not (s0b, s0); not (s1b, s1);
  assign n0 = i0; assign n1 = i1; assign n2 = i2; assign n3 = i3;
  tranif1 (n0, m0, s0b); tranif1 (n1, m0, s0);
  tranif1 (n2, m1, s0b); tranif1 (n3, m1, s0);
  tranif1 (m0, y, s1b);  tranif1 (m1, y, s1);

  task showa;
    begin
      $display("%0t BA a=%b b=%b s=%b na=%b nb=%b o=%b", $time, a, b, s, na, nb, o);
      $display("%0t VA a=%b b=%b s=%b na=%v nb=%v o=%v", $time, a, b, s, na, nb, o);
    end
  endtask

  task showb;
    begin
      $display("%0t BB i=%b%b%b%b s1=%b s0=%b m0=%b m1=%b y=%b", $time, i0, i1, i2, i3, s1, s0, m0, m1, y);
      $display("%0t VB i=%b%b%b%b s1=%b s0=%b m0=%v m1=%v y=%v", $time, i0, i1, i2, i3, s1, s0, m0, m1, y);
    end
  endtask

  // 時刻の上限 (下の initial が終わらない場合の備え。0 遅延の発振は止められない)
  initial #1000 $finish;

  initial begin
    i0 = 1'b0; i1 = 1'b1; i2 = 1'b1; i3 = 1'b0; s0 = 1'b0; s1 = 1'b0;
    a = 1'b0; b = 1'b1; s = 1'b0; #1; showa; showb;
    s = 1'b1; #1; showa;
    a = 1'b1; b = 1'b0; #1; showa;
    s = 1'b0; #1; showa;
    s = 1'bx; #1; showa;
    b = 1'b1; #1; showa;
    a = 1'b0; b = 1'b0; #1; showa;
    s = 1'b1; #1; showa;
    s0 = 1'b1; #1; showb;
    s1 = 1'b1; #1; showb;
    s0 = 1'b0; #1; showb;
    i2 = 1'b0; #1; showb;
    i2 = 1'bz; #1; showb;
    #1; $finish;
  end
endmodule
