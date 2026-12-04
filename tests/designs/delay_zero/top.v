// delay_zero -- `#0` と、実行時に 0 になる遅延 (変数・式・パラメータ・0.5 未満の実数、plan R-14)。
// 0 の遅延はプロセスを Inactive 領域に移すだけで時刻は進まず、同じ時刻の NBA はまだ反映されない。
// IEEE 1800-2023: §9.4.1 (遅延制御、0 の遅延)、§4.4.2.3 (Inactive 領域)、§4.5、§10.4.2、§21.2.2。
// 競合なし: 1 つのプロセスの中で完結する。時刻 0 には何も読まない。
`timescale 1ns/1ns

module top;
  parameter     PZ = 0;
  integer       d;
  integer       k;
  real          rd;
  reg     [7:0] v;
  reg     [7:0] w;

  initial begin
    #1;
    v = 8'h00;
    v <= 8'h01;
    $display("%0t A v=%h", $time, v);
    #0 $display("%0t B (#0) v=%h", $time, v);
    #1 $display("%0t C (#1) v=%h", $time, v);

    // 実行時に 0 になる変数の遅延
    d = 0;
    v <= 8'h02;
    #d $display("%0t D (#d, d=0) v=%h", $time, v);
    #(d * 5) $display("%0t E (#(d*5)) v=%h", $time, v);
    #(d + 1) $display("%0t F (#(d+1)) v=%h", $time, v);

    // パラメータが 0 の遅延
    v <= 8'h03;
    #PZ $display("%0t G (#PZ) v=%h", $time, v);
    #1 $display("%0t H v=%h", $time, v);

    // 0.5 未満の実数の遅延は 0 に丸まる (§9.4.1 の丸め、1ns/1ns)
    rd = 0.25;
    v <= 8'h04;
    #rd $display("%0t I (#rd, rd=0.25) v=%h", $time, v);
    #1 $display("%0t J v=%h", $time, v);

    // 代入内の 0 遅延: 右辺は今の値、代入は Inactive で行う
    w = 8'h10;
    v <= 8'h05;
    w = #d v;
    $display("%0t K w=%h v=%h", $time, w, v);
    #1 $display("%0t L w=%h v=%h", $time, w, v);

    // 0 と 1 を交互にとる遅延のループ
    for (k = 0; k < 6; k = k + 1) begin
      d = k % 2;
      #d $display("%0t M k=%0d d=%0d", $time, k, d);
    end
    $finish;
  end
endmodule
