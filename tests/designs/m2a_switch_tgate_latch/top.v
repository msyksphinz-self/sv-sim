// m2a_switch_tgate_latch -- 伝送ゲートのラッチ 2 種。plan-review の E-6。IEEE 1800-2023 §28.8、§28.13、§28.5。
//   (A) 帰還も伝送ゲートで開閉する。en と enb (not の出力) が同時に変わらなくても、途中は「両方オン」にしかならないので、
//       s が浮いて x に固着することは無い (en の立ち下がり: 入力と帰還は同じ値。立ち上がり: 一時的な x の後に入力の値)
//   (B) 弱い (pull) 帰還を常につなぎ、入力の strong が勝つ
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg d, en;
  wire enb, dn;
  not (enb, en);
  assign dn = d;

  // (A)
  wire s, qb, fb;
  tranif1 (dn, s, en);  tranif0 (dn, s, enb);
  not (qb, s); not (fb, qb);
  tranif1 (fb, s, enb); tranif0 (fb, s, en);

  // (B)
  wire s2, q2b;
  tranif1 (dn, s2, en);
  not (q2b, s2); not (pull0, pull1) (s2, q2b);

  task show;
    begin
      $display("%0t B d=%b en=%b s=%b qb=%b s2=%b q2b=%b", $time, d, en, s, qb, s2, q2b);
      $display("%0t V d=%b en=%b s=%v qb=%v s2=%v q2b=%v", $time, d, en, s, qb, s2, q2b);
    end
  endtask

  // 時刻の上限 (下の initial が終わらない場合の備え。0 遅延の発振は止められない)
  initial #1000 $finish;

  initial begin
    d = 1'b1; en = 1'b1; #1; show;
    en = 1'b0; #1; show;
    d = 1'b0; #1; show;
    en = 1'b1; #1; show;
    d = 1'b1; #1; show;
    d = 1'b0; #1; show;
    en = 1'b0; #1; show;
    d = 1'b1; #1; show;
    en = 1'bx; #1; show;
    en = 1'b1; #1; show;
    en = 1'b0; #1; show;
    #1; $finish;
  end
endmodule
