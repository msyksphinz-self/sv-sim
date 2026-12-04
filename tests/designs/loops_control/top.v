// loops_control -- ループと分岐: for (増加・減少・入れ子)、while (条件が先に偽なら 0 回)、repeat (式の回数)、
// forever (クロックで回し、$finish で終わる)、if-else-if の連鎖、名前付きブロックの局所変数、%m、
// ループ変数が reg の for (折り返しに注意した書き方)、$clog2 の表。
// IEEE 1800-2023: §12.7.1 (for)、§12.7.2 (repeat)、§12.7.3 (forever)、§12.7.4 (while)、§12.4.1 (if-else-if)、
// §9.3.4 (ブロック名と局所変数)、§20.8.1 ($clog2)。
// disable は M1 で「構文のみ」なので使わない (ループは条件で抜ける)。
// 競合なし: forever のプロセスは立ち上がりで自分の変数だけを書き、表示は立ち下がりの別の時刻。
`timescale 1ns/1ns

module top;
  integer   i, j, n, cnt;
  integer   primes;
  reg [3:0] r4;
  reg       clk;
  reg [7:0] ticks;
  reg       is_p;

  initial clk = 1'b0;
  always #5 clk = ~clk;

  // forever: 立ち上がりごとに ticks を進める
  initial begin
    ticks = 8'd0;
    forever begin
      @(posedge clk);
      ticks <= ticks + 8'd1;
    end
  end

  initial begin
    #1;
    // 入れ子の for: 九九の一部
    for (i = 1; i <= 3; i = i + 1) begin
      $write("row %0d:", i);
      for (j = 1; j <= 5; j = j + 1)
        $write(" %2d", i * j);
      $write("\n");
    end
    // 減少の for
    for (i = 10; i > 0; i = i - 3)
      $write("%0d ", i);
    $display("| down");
    // while で素数を数える
    primes = 0;
    n = 2;
    while (n < 50) begin
      is_p = 1'b1;
      j = 2;
      while (j * j <= n && is_p) begin
        if (n % j == 0) is_p = 1'b0;
        j = j + 1;
      end
      if (is_p) primes = primes + 1;
      n = n + 1;
    end
    $display("primes below 50: %0d", primes);
    // 条件が最初から偽の while は 0 回
    cnt = 0;
    while (cnt > 0) cnt = cnt - 1;
    $display("while(false) cnt=%0d", cnt);
    // repeat の回数は式 (入口で 1 回だけ評価)
    cnt = 0;
    n = 3;
    repeat (n * 2) begin
      cnt = cnt + 1;
      n = 100;              // 回数には影響しない
    end
    $display("repeat(n*2) cnt=%0d", cnt);
    // reg [3:0] のループ変数 (15 で止める)
    cnt = 0;
    for (r4 = 4'd0; r4 < 4'd15; r4 = r4 + 4'd1)
      cnt = cnt + r4;
    $display("sum r4 0..14 = %0d", cnt);
    // if-else-if
    for (i = -2; i <= 2; i = i + 1)
      if (i < -1)       $display("%0d: very negative", i);
      else if (i < 0)   $display("%0d: negative", i);
      else if (i == 0)  $display("%0d: zero", i);
      else              $display("%0d: positive", i);
    // 名前付きブロックと局所変数
    begin : blk
      integer acc;
      acc = 0;
      for (i = 0; i < 5; i = i + 1) acc = acc + i * i;
      $display("%m acc=%0d", acc);
    end
    // $clog2
    for (i = 0; i <= 9; i = i + 1)
      $write("clog2(%0d)=%0d ", i, $clog2(i));
    $display("");
    // forever のプロセスの進み具合
    @(negedge clk);
    repeat (3) @(negedge clk);
    $display("%0t ticks=%0d", $time, ticks);
    $finish;
  end
endmodule
