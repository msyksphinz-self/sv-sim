// m2a_switch_tran_collapse -- tran (とオンの tranif1) だけの網の全節点が、同じドライバを全部つないだ 1 本のネットと
// 同じ値になることを、ドライバの値 0/1/x/z の全 64 組で見る (plan-review.md の E-1)。
//   ring: strong・pull・weak のドライバを持つ 3 節点の輪 (前の値が輪を回って残らないこと。全部 z なら z)
//   line: strong・strong・pull のドライバを持つ 3 節点の列 (同じ強さの衝突が全節点に伝わること)
// IEEE 1800-2023 §28.8、§28.12、§28.13。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg da, db, dc, on;
  integer i, diff_b;

  wire ra, rb, rc, rref;
  assign ra = da; assign (pull0, pull1) rb = db; assign (weak0, weak1) rc = dc;
  tran (ra, rb); tran (rb, rc); tran (rc, ra);
  assign rref = da; assign (pull0, pull1) rref = db; assign (weak0, weak1) rref = dc;

  wire la, lb, lc, lref;
  assign la = da; assign lb = db; assign (pull0, pull1) lc = dc;
  tranif1 (la, lb, on); tran (lb, lc);
  assign lref = da; assign lref = db; assign (pull0, pull1) lref = dc;

  function dec(input [1:0] c);
    case (c)
      2'd0: dec = 1'b0;
      2'd1: dec = 1'b1;
      2'd2: dec = 1'bx;
      default: dec = 1'bz;
    endcase
  endfunction

  initial begin
    on = 1'b1; diff_b = 0;
    for (i = 0; i < 64; i = i + 1) begin
      da = dec(i[5:4]); db = dec(i[3:2]); dc = dec(i[1:0]);
      #1;
      $display("%0t B d=%b%b%b ring=%b%b%b ref=%b line=%b%b%b ref=%b", $time, da, db, dc,
               ra, rb, rc, rref, la, lb, lc, lref);
      $display("%0t V d=%b%b%b ring=%v %v %v ref=%v line=%v %v %v ref=%v", $time, da, db, dc,
               ra, rb, rc, rref, la, lb, lc, lref);
      if (ra !== rref || rb !== rref || rc !== rref) diff_b = diff_b + 1;
      if (la !== lref || lb !== lref || lc !== lref) diff_b = diff_b + 1;
    end
    $display("%0t B different=%0d", $time, diff_b);
    #1; $finish;
  end
endmodule
