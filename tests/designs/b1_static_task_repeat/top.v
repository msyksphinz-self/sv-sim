// b1_static_task_repeat -- B-1 必須設計 (3) (docs/milestones/M1/plan.md §9.2、§5.4)。
// static のタスクを 2 つのプロセスから時刻をずらして呼ぶ。引数は全呼び出しで共有される
// (Verilog の static の意味論) が、repeat の回数は入口で評価した値を呼び出しごとに持ち、
// 代入内遅延で予約した代入は、予約した時点の右辺の値と遅延を呼び出しごとに持つ。
// IEEE 1800-2023: §13.3 (タスク)、§13.3.1 (static のタスクの引数は共有)、
// §12.7.2 (repeat の回数は 1 回だけ評価)、§9.4.5 (代入内のタイミング制御)。
// 期待値 (M1-TC42 の性質):
//   場面 1: A が時刻 0 に st(1,6,1) → 2 に表示し sres = #6 101 (8 に反映)。
//           B が時刻 3 に st(2,2,2) → 7 に表示し sres = #2 202 (9 に反映)。
//           A は 8 に表示 (tag は B が上書きして 2)、B は 9 に表示。
//   場面 2: P が時刻 20 に st(4,1,3) (repeat 4 回 = 28 まで)。Q が時刻 21 に st(1,1,4) → 23 に表示、24 に反映。
//           P は 28 に表示 (n は Q が上書きして 1 だが、回数 4 は変わらない)、29 に反映。
//   場面 3: (M1-TC42 の例) R が時刻 40 に t1(3)、S が時刻 41 に t1(1) → 42 (S)、43 (R)。
// 競合なし: 表示・書き込みの時刻はすべて違う。共有の引数を書くのは呼び出しの入口だけで、
// その時刻に他方は引数を読まない。
`timescale 1ns/1ns

module top;
  integer sres;
  integer seen;

  task st;
    input integer n;
    input integer d;
    input integer tag;
    begin
      repeat (n) #2;
      $display("%0t st tag=%0d n=%0d d=%0d", $time, tag, n, d);
      sres = #(d) tag * 100 + n;
      $display("%0t st tag=%0d sres=%0d", $time, tag, sres);
    end
  endtask

  task t1;
    input integer n;
    begin
      repeat (n) #1;
      seen = seen + 1;
      $display("%0t t1 n=%0d seen=%0d", $time, n, seen);
    end
  endtask

  // 場面 1
  initial begin
    st(1, 6, 1);
  end
  initial begin
    #3 st(2, 2, 2);
  end

  // 場面 2
  initial begin
    #20 st(4, 1, 3);
  end
  initial begin
    #21 st(1, 1, 4);
  end

  // 場面 3
  initial begin
    seen = 0;
    #40 t1(3);
  end
  initial begin
    #41 t1(1);
  end

  initial begin
    #50 $display("%0t final sres=%0d seen=%0d", $time, sres, seen);
    $finish;
  end
endmodule
