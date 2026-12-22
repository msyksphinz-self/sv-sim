// m2a_switch_trireg_share -- スイッチでつないだ trireg の電荷の共有。大きい容量が勝ち、負けた小さい電荷は先へ出ない。
// plan §4.9.2、§4.9.7 (B-1f)、V-85、V-129。IEEE 1800-2023 §6.6.4 (推定)、§28.8、§28.14。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg e, on;

  trireg (medium) t1; trireg (small) t2; wire w;
  bufif1 (t1, 1'b1, e); bufif1 (t2, 1'b0, e);
  tranif1 (t1, t2, on); rtran (t2, w);

  // 同じ容量の逆の値
  trireg (medium) u1; trireg (medium) u2;
  bufif1 (u1, 1'b1, e); bufif1 (u2, 1'b0, e);
  tranif1 (u1, u2, on);

  task show;
    begin
      $display("%0t B e=%b on=%b t1=%b t2=%b w=%b u1=%b u2=%b", $time, e, on, t1, t2, w, u1, u2);
      $display("%0t V e=%b on=%b t1=%v t2=%v w=%v u1=%v u2=%v", $time, e, on, t1, t2, w, u1, u2);
    end
  endtask

  initial begin
    e = 1'b1; on = 1'b0; #1; show;
    e = 1'b0; #1; show;
    on = 1'b1; #1; show;
    on = 1'b0; #1; show;
    #1; $finish;
  end
endmodule
