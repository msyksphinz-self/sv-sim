// blocking_nba_swap -- ブロッキング代入とノンブロッキング代入の使い分け。
// (1) 立ち上がりで a <= b; b <= a; の入れ替え、(2) ブロッキングの連鎖 (同じエッジで値が伝わる) と
// ノンブロッキングの連鎖 (1 段ずつ遅れる)、(3) 同じプロセスの中で同じ変数に複数回 NBA (最後が勝つ、§4.6)、
// (4) ブロッキングと NBA を混ぜた場合の $display と $strobe の見え方。
// IEEE 1800-2023: §10.4.1 (ブロッキング)、§10.4.2 (ノンブロッキング)、§4.6 (同じプロセスの NBA の順序)、
// §21.2.2 ($strobe)。
// 競合なし: 各変数を書くプロセスは 1 つ。ブロッキングの連鎖は 1 つの always の中で完結させる。
// 表示は立ち下がり ($strobe は TB の 1 プロセスからだけ呼ぶ)。
`timescale 1ns/1ns

module top;
  reg       clk;
  reg [7:0] a, b;
  reg [7:0] bx1, bx2, bx3;   // ブロッキングの連鎖
  reg [7:0] nx1, nx2, nx3;   // ノンブロッキングの連鎖
  reg [7:0] din;
  reg [7:0] multi;
  reg [7:0] m;

  initial clk = 1'b0;
  always #5 clk = ~clk;

  always @(posedge clk) begin
    a <= b;
    b <= a;
  end

  always @(posedge clk) begin
    bx1 = din;
    bx2 = bx1;
    bx3 = bx2;
  end

  always @(posedge clk) begin
    nx1 <= din;
    nx2 <= nx1;
    nx3 <= nx2;
  end

  // 同じプロセスの中の複数の NBA: 予約した順に反映され、最後のものが残る
  always @(posedge clk) begin
    multi <= 8'h11;
    multi <= din;
    if (din[0])
      multi <= 8'hff;
  end

  initial begin
    #1;
    @(negedge clk);
    a = 8'h0a; b = 8'h0b; din = 8'h01;
    repeat (5) begin
      @(negedge clk);
      $display("%0d a=%h b=%h blk=%h,%h,%h nba=%h,%h,%h multi=%h",
               $time, a, b, bx1, bx2, bx3, nx1, nx2, nx3, multi);
      din = din + 8'h01;
    end
    // ブロッキングと NBA を同じプロセスで混ぜる
    m = 8'h01;
    m <= 8'h02;
    $display("%0d after blocking+nba: display m=%h", $time, m);
    $strobe("%0d strobe m=%h", $time, m);
    m = 8'h03;
    #0 $display("%0d after #0: m=%h", $time, m);
    #1 $display("%0d after #1: m=%h", $time, m);
    $finish;
  end
endmodule
