// func_task_misc -- 関数とタスクのいろいろ: 範囲付き・符号付き・integer・real の戻り値、関数から関数を呼ぶ、
// static の関数の局所変数が呼び出しの間で値を保つ、非 ANSI の宣言 (input を本体で宣言)、
// タスクの output / inout 引数、時間を消費するタスク、タスクからタスクを呼ぶ、配列要素への output。
// IEEE 1800-2023: §13.3 (タスク)、§13.4 (関数)、§13.4.1 (戻り値の型)、§13.5 (引数の向き)、
// §13.4.2 (static の局所変数は保たれる)。
// 避けるもの: output の実引数の添字が、タスクの実行中に変わる形 (V-40)。
// 競合なし: 刺激と表示は TB の 1 プロセス。
`timescale 1ns/1ns

module top;
  reg  [7:0]  a, b;
  reg  [15:0] w;
  integer     n;
  reg  [7:0]  res [0:3];
  reg  [7:0]  x, y;
  real        rr;
  reg         clk;

  initial clk = 1'b0;
  always #5 clk = ~clk;

  // 範囲付きの戻り値と、非 ANSI の宣言
  function [15:0] mul_add;
    input [7:0] p;
    input [7:0] q;
    input [7:0] c;
    begin
      mul_add = p * q + c;
    end
  endfunction

  // 符号付きの戻り値
  function signed [7:0] neg_half(input signed [7:0] v);
    neg_half = -(v >>> 1);
  endfunction

  // integer の戻り値と、関数から関数を呼ぶ
  function integer sum_sq(input integer p, input integer q);
    sum_sq = square(p) + square(q);
  endfunction

  function integer square(input integer v);
    square = v * v;
  endfunction

  // real の戻り値
  function real scale(input real v, input integer k);
    scale = v * k / 4.0;
  endfunction

  // static の関数の局所変数は呼び出しの間で値を保つ
  function [7:0] counter_fn(input [7:0] step);
    reg [7:0] total;
    begin
      if (step == 8'd0) total = 8'd0;
      else              total = total + step;
      counter_fn = total;
    end
  endfunction

  // output と inout の引数
  task minmax(input [7:0] p, input [7:0] q, output [7:0] mn, output [7:0] mx);
    begin
      if (p < q) begin mn = p; mx = q; end
      else       begin mn = q; mx = p; end
    end
  endtask

  task incr_by(inout [7:0] v, input [7:0] d);
    v = v + d;
  endtask

  // 時間を消費するタスクと、タスクからタスクを呼ぶ
  task wait_cycles(input integer c);
    repeat (c) @(negedge clk);
  endtask

  task step_and_show(inout [7:0] v);
    begin
      wait_cycles(2);
      incr_by(v, 8'd5);
      $display("%0t step_and_show v=%0d", $time, v);
    end
  endtask

  initial begin
    #1;
    w = mul_add(8'd20, 8'd30, 8'd7);
    $display("mul_add=%0d", w);
    $display("neg_half(-9)=%0d neg_half(10)=%0d", neg_half(-8'sd9), neg_half(8'sd10));
    $display("sum_sq(3,4)=%0d", sum_sq(3, 4));
    rr = scale(2.5, 3);
    $display("scale=%f", rr);
    // 呼び出しは 1 文に 1 回 (引数の評価順に依存しないように)
    x = counter_fn(0);
    x = counter_fn(3);
    y = counter_fn(4);
    $display("counter_fn: %0d %0d", x, y);
    x = counter_fn(10);
    y = counter_fn(1);
    $display("counter_fn again: %0d %0d", x, y);
    a = 8'd42; b = 8'd17;
    minmax(a, b, x, y);
    $display("minmax(42,17) -> %0d %0d", x, y);
    minmax(b, a, res[0], res[1]);
    $display("minmax to array -> res0=%0d res1=%0d", res[0], res[1]);
    incr_by(a, 8'd8);
    $display("incr_by a=%0d", a);
    res[2] = 8'd250;
    incr_by(res[2], 8'd10);
    $display("incr_by res2=%0d (wraps)", res[2]);
    step_and_show(a);
    step_and_show(a);
    $finish;
  end
endmodule
