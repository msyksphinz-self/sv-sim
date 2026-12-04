// b1_auto_task_fork -- B-1 必須設計 (4) (docs/milestones/M1/plan.md §9.2、M1-R Q-2)。
// automatic タスクの中の fork/join を 2 つのプロセスから呼び、fork の子が親の automatic 変数
// (引数と局所変数) を読み書きする。子どうしの同期は名前付きイベント (モジュールの変数) で行い、
// automatic 変数を @/wait で待たない (N-2)。
// IEEE 1800-2023: §9.3.2 (fork/join、子は親の automatic 変数を参照できる)、§13.3.1、§15.5。
// 期待値 (M1-TC42 の性質):
//   t(10, r1) と t(100, r2) を時刻 0 に同時に呼ぶ → どちらも時刻 2 に戻り、r1=23, r2=203。
//   P1 は時刻 2 に、P2 は #1 後の時刻 3 に表示する。
//   tsync(5, q1) を時刻 10 に、tsync(7, q2) を時刻 20 に呼ぶ (別のプロセス)。
//   子 1 が #1 後に a = base*2 を書いて ev を起こし、子 2 が @(ev) の後に a を読んで b = a + 1。
//   → q1 = 10 + 11 = 21 (時刻 13)、q2 = 14 + 15 = 29 (時刻 23)。
// 競合なし: 表示の時刻はすべて違う。ev を起こすのは子 1 だけで、待つのはその呼び出しの子 2 だけ
// (2 つの tsync は時刻が重ならない)。
`timescale 1ns/1ns

module top;
  integer r1, r2;
  integer q1, q2;
  event   ev;

  task automatic t(input integer base, output integer sum);
    integer a, b;
    begin
      fork
        begin #1 a = base + 1; end
        begin #2 b = base + 2; end
      join
      sum = a + b;
    end
  endtask

  task automatic tsync(input integer base, output integer res);
    integer a, b;
    begin
      a = 0;
      b = 0;
      fork
        begin
          #1 a = base * 2;
          -> ev;
        end
        begin
          @(ev);
          b = a + 1;
          #2 a = a + 0;
        end
      join
      res = a + b;
    end
  endtask

  initial begin
    t(10, r1);
    $display("%0t P1 r1=%0d", $time, r1);
    #8;
    tsync(5, q1);
    $display("%0t P1 q1=%0d", $time, q1);
  end

  initial begin
    t(100, r2);
    #1 $display("%0t P2 r2=%0d", $time, r2);
    #17;
    tsync(7, q2);
    $display("%0t P2 q2=%0d", $time, q2);
  end

  initial begin
    #40 $display("%0t final r1=%0d r2=%0d q1=%0d q2=%0d", $time, r1, r2, q1, q2);
    $finish;
  end
endmodule
