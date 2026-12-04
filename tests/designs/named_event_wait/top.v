// named_event_wait -- 名前付きイベント (`-> ev` と `@(ev)`、`@(e1 or e2)`、タスクの中から起こす、
// 複数の待ち手) と wait 文 (条件がすでに真なら止まらない、式の条件、イベントとの組み合わせ)。
// IEEE 1800-2023: §15.5 (名前付きイベント)、§15.5.1 (起こす)、§9.4.2 (イベント制御)、§9.4.3 (wait)。
// 競合なし: イベントは待ち手が待ち始めた後 (別の時刻) に起こす。待ち手が同じ時刻に起きる場合は、
// 表示を #1, #2 とずらす。wait の条件の変数は、待ち手とは別の時刻に書く。
`timescale 1ns/1ns

module top;
  event      go;
  event      e1, e2;
  event      fin;
  reg        ready;
  reg  [3:0] cnt;
  integer    hits;

  task fire_twice;
    begin
      -> e1;
      #4 -> e2;
    end
  endtask

  // go の待ち手 1 と 2 (同じイベントで起きるので、表示をずらす)
  initial begin
    @(go);
    #1 $display("%0t waiter1 got go", $time);
  end
  initial begin
    @(go);
    #2 $display("%0t waiter2 got go", $time);
  end

  // e1 または e2 を 2 回待つ
  initial begin
    hits = 0;
    repeat (2) begin
      @(e1 or e2);
      hits = hits + 1;
      $display("%0t or-waiter hit %0d", $time, hits);
    end
  end

  // wait: 条件が真になるまで止まる。すでに真なら止まらない
  initial begin
    #1;   // 時刻 0 の ready の初期化と同じ時刻に読まない
    wait (ready);
    $display("%0t wait(ready) passed ready=%b", $time, ready);
    wait (ready);
    $display("%0t wait(ready) again passed immediately", $time);
    wait (cnt == 4'd3);
    $display("%0t wait(cnt==3) passed cnt=%0d", $time, cnt);
    wait (cnt > 4'd5 && ready);
    $display("%0t wait(cnt>5 && ready) passed cnt=%0d", $time, cnt);
    -> fin;
  end

  initial begin
    ready = 1'b0;
    cnt = 4'd0;
    #10 -> go;             // 待ち手 1 は 11、待ち手 2 は 12 に表示
    #10 fire_twice;        // e1 は 20、e2 は 24
    #10 ready = 1'b1;      // 34
    repeat (8) #3 cnt = cnt + 4'd1;   // 37, 40 (cnt=2), 43 (cnt=3), ..., 58 (cnt=8)
  end

  initial begin
    @(fin);
    #1 $display("%0t fin received cnt=%0d", $time, cnt);
    $finish;
  end
endmodule
