// b1_auto_task_concurrent -- B-1 必須設計 (2) (docs/milestones/M1/plan.md §9.2)。
// 同じ automatic タスク (`repeat (n) @(posedge clk)` と代入内遅延を含む) を、
// 3 つのプロセスから同時に呼ぶ。各呼び出しは自分の引数・局所変数を持つ。
// 代入内遅延の右辺は呼び出しごとの automatic 変数から作り、遅延の値も引数から決まる
// (id=0 の呼び出しは実行時に 0 になる遅延 #0 になる、R-14)。
// IEEE 1800-2023: §13.3.1 (static と automatic のタスク)、§12.7.2 (repeat)、
// §9.4.2 (エッジ)、§9.4.5 (代入内のタイミング制御)。
// 期待値 (M1-TC42 の性質): posedge は 5, 15, 25, 35, ...
//   P2: wait_n(1,2) は 5 に表示、res[2] は #8 で 13。
//   P3: wait_n(2,0) は 15 に表示、res[0] は #0 で 15。
//   P1: wait_n(3,1) は 25 に表示、res[1] は #4 で 29。続けて wait_n(1,3) は 35 に表示、#12 で 47。
// 競合なし: 表示する時刻はプロセスごとに全部違う。res の要素はプロセスごとに別。
// 待つのは clk (モジュールの変数) だけで、automatic 変数を @/wait で待たない (N-2)。
`timescale 1ns/1ns

module top;
  reg     clk;
  integer res [0:3];

  initial clk = 1'b0;
  always #5 clk = ~clk;

  task automatic wait_n(input integer n, input integer id);
    integer k;
    begin
      k = n * 10 + id;
      repeat (n) @(posedge clk);
      $display("%0t wait_n id=%0d n=%0d k=%0d", $time, id, n, k);
      res[id] = #(id * 4) k + 1000;
      $display("%0t wait_n id=%0d res=%0d k=%0d", $time, id, res[id], k);
    end
  endtask

  initial begin
    #1;
    wait_n(3, 1);
    wait_n(1, 3);
  end

  initial begin
    #1;
    wait_n(1, 2);
  end

  initial begin
    #1;
    wait_n(2, 0);
  end

  initial begin
    #60;
    $display("%0t final res0=%0d res1=%0d res2=%0d res3=%0d",
             $time, res[0], res[1], res[2], res[3]);
    $finish;
  end
endmodule
