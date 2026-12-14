// b1_recursive_func -- B-1 必須設計 (1) (docs/milestones/M1/plan.md §9.2、M1-TP Q-4)。
// automatic の再帰関数。再帰呼び出しの前に評価した値を足す形 `f = a + f(n-1);` と、
// 呼び出しの後で引数を読む形 `f = f(n-1) + n;`、局所変数を持つ再帰、相互再帰、
// 連続代入の中の automatic 関数。
// IEEE 1800-2023: §13.4.2 (static と automatic の関数)、§13.4.1 (戻り値)、§10.3 (連続代入)。
// 期待値 (規格から、M1-TC42): sum_to(10)=55, sum_to(100)=5050, sum_rev(10)=55, fact(5)=120,
// fib(10)=55, depth_sum(10)=110, is_even(7)=0, is_even(10)=1。
// 競合なし: プロセスは 2 つ (表示用の initial と、k を変える同じ initial)。連続代入の結果は #1 後に読む。
`timescale 1ns/1ns

module top;
  reg  [3:0]  k = 4'd0;  // 初期化子で時刻 0 の競合を避ける (M1-TR DT-1、V-57)
  wire [31:0] wfact;
  integer     i;

  // 再帰呼び出しの前に評価した n を足す形 (Q-4)。
  function automatic integer sum_to(input integer n);
    begin
      if (n <= 0)
        sum_to = 0;
      else
        sum_to = n + sum_to(n - 1);
    end
  endfunction

  // 呼び出しの後で n を読む形。automatic なので n は呼び出しごと。
  function automatic integer sum_rev(input integer n);
    begin
      if (n <= 0)
        sum_rev = 0;
      else
        sum_rev = sum_rev(n - 1) + n;
    end
  endfunction

  function automatic integer fact(input integer n);
    begin
      if (n <= 1)
        fact = 1;
      else
        fact = n * fact(n - 1);
    end
  endfunction

  function automatic integer fib(input integer n);
    begin
      if (n < 2)
        fib = n;
      else
        fib = fib(n - 1) + fib(n - 2);
    end
  endfunction

  // 局所変数 lv は再帰の後でも自分の呼び出しの値のまま (§13.4.2)。
  function automatic integer depth_sum(input integer n);
    integer lv;
    begin
      lv = n * 2;
      if (n == 0)
        depth_sum = 0;
      else
        depth_sum = depth_sum(n - 1) + lv;
    end
  endfunction

  // 相互再帰 (後で宣言した関数を呼ぶ)。
  function automatic is_even(input integer n);
    begin
      if (n == 0)
        is_even = 1'b1;
      else
        is_even = is_odd(n - 1);
    end
  endfunction

  function automatic is_odd(input integer n);
    begin
      if (n == 0)
        is_odd = 1'b0;
      else
        is_odd = is_even(n - 1);
    end
  endfunction

  // 連続代入の中の automatic 関数 (§10.3)。
  assign wfact = fact(k);

  initial begin
    k = 4'd0;
    #1;
    $display("sum_to(10)=%0d sum_to(100)=%0d", sum_to(10), sum_to(100));
    $display("sum_rev(10)=%0d sum_rev(1)=%0d sum_rev(0)=%0d", sum_rev(10), sum_rev(1), sum_rev(0));
    $display("fact(5)=%0d fact(10)=%0d", fact(5), fact(10));
    $display("fib(10)=%0d fib(15)=%0d", fib(10), fib(15));
    $display("depth_sum(10)=%0d", depth_sum(10));
    $display("is_even(7)=%b is_even(10)=%b", is_even(7), is_even(10));
    // 式の中で 2 回呼ぶ (呼び出しどうしが干渉しない)
    $display("sum_to(3)+sum_to(4)*2=%0d", sum_to(3) + sum_to(4) * 2);
    for (i = 1; i <= 6; i = i + 1) begin
      k = i;
      #1 $display("%0t k=%0d wfact=%0d", $time, k, wfact);
    end
    $finish;
  end
endmodule
