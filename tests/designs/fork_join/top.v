// fork_join -- fork/join (join は全部の子の終わりを待つ)、入れ子の fork、名前付きの fork と名前付き
// ブロックの局所変数、ループの中の fork、static タスクの中の fork、子どうしの名前付きイベントでの同期。
// IEEE 1800-2023: §9.3.2 (並列ブロック)、§9.3.4 (ブロック名)、§9.3.5 (文の開始時刻)、§15.5。
// 競合なし: 子が表示する時刻は全部違う。同じ変数を書く子は時刻が違う。
`timescale 1ns/1ns

module top;
  reg  [7:0] r;
  integer    total;
  integer    k;
  event      handoff;

  task par_add;
    input integer x;
    input integer y;
    output integer s;
    integer t1, t2;
    begin
      fork
        #2 t1 = x * 2;
        #3 t2 = y * 3;
      join
      s = t1 + t2;
    end
  endtask

  initial begin
    #1;
    $display("%0t start", $time);
    fork
      #5  $display("%0t child A", $time);
      #2  $display("%0t child B", $time);
      begin
        #3 $display("%0t child C1", $time);
        #4 $display("%0t child C2", $time);
      end
    join
    $display("%0t after join 1 (expect 8)", $time);

    // 入れ子の fork と名前付きの fork の局所変数
    fork : outer
      integer loc;
      begin
        loc = 10;
        fork
          #1 loc = loc + 1;
          #2 loc = loc * 2;
        join
        $display("%0t nested loc=%0d (%m)", $time, loc);
      end
      #4 $display("%0t outer sibling", $time);
    join
    $display("%0t after join 2", $time);

    // 子どうしを名前付きイベントで同期する
    r = 8'h00;
    fork
      begin
        #2 r = 8'h5a;
        -> handoff;
      end
      begin
        @(handoff);
        #1 $display("%0t got handoff r=%h", $time, r);
      end
    join

    // ループの中の fork (毎回 join まで待つ)
    total = 0;
    for (k = 1; k <= 3; k = k + 1)
      fork
        #(k) total = total + k;
        #(k + 1) total = total + 100;
      join
    $display("%0t loop total=%0d", $time, total);

    // static タスクの中の fork
    par_add(4, 5, total);
    $display("%0t par_add=%0d", $time, total);

    // 0 個の遅延の子 (#0 でない、すぐ終わる子) と遅い子
    fork
      r = 8'h11;
      #3 r = r + 8'h01;
    join
    $display("%0t r=%h", $time, r);
    $finish;
  end
endmodule
