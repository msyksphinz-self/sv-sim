// intra_assign_delay -- 代入内のタイミング制御。
// (1) ブロッキングの `b = #5 a;` (右辺は今評価し、5 後に代入。その間プロセスは止まる)、
// (2) ノンブロッキングの `q <= #d v;` (プロセスは止まらず、代入だけが後で起きる。波形を作る)、
// (3) ブロッキングの代入内イベント制御 `x = @(posedge clk) y;` (右辺は今の値、代入はエッジの後)、
// (4) 遅延付きの代入の遅延と左辺の添字が変数。
// IEEE 1800-2023: §9.4.5 (代入内のタイミング制御)、§10.4.1、§10.4.2。
// 競合なし: 他のプロセスが変える変数 (a, y) は、読む時刻と別の時刻に変える。表示は TB の 1 プロセス。
// ノンブロッキングの代入内イベント制御 (`a <= @(...) b;`) は M1 では `UN` なので使わない (N-11)。
`timescale 1ns/1ns

module top;
  reg        clk;
  reg  [7:0] a, b;
  reg  [7:0] q;
  reg  [7:0] x, y;
  reg  [7:0] arr [0:3];
  integer    i;
  integer    dly;

  initial clk = 1'b0;
  always #10 clk = ~clk;   // 立ち上がりは 10, 30, 50, ...

  // a と y を変える別のプロセス (読む側と時刻をずらす)
  initial begin
    a = 8'h01;
    y = 8'h0a;
    #3  a = 8'h02;
    #20 y = 8'h0b;   // 時刻 23
    #20 y = 8'h0c;   // 時刻 43
  end

  // q の変化を表示 (q は NBA で書かれるので、表示はその時刻の Active ではなく次に回すため #1 後)
  always @(q) #1 $display("%0t q changed to %h", $time - 1, q);

  initial begin
    #1;
    // (1) 時刻 1 の a (01) を読み、時刻 6 に代入。時刻 3 の a の変化は b に効かない
    b = #5 a;
    $display("%0t (1) b=%h a=%h", $time, b, a);

    // (2) NBA の代入内遅延で波形を作る。プロセスは止まらない
    for (i = 0; i < 4; i = i + 1)
      q <= #(i * 2 + 1) (8'h40 + i);
    $display("%0t (2) scheduled, q=%h", $time, q);
    #10;

    // (3) 右辺は時刻 16 の y (0a)、代入は時刻 30 の立ち上がりの後
    x = @(posedge clk) y;
    $display("%0t (3) x=%h y=%h", $time, x, y);
    // 次の立ち上がり (50) まで。y は 43 に 0c になっている
    x = @(posedge clk) y + 8'h01;
    $display("%0t (3) x=%h y=%h", $time, x, y);

    // (4) 遅延と左辺の添字が変数
    for (i = 0; i < 4; i = i + 1) begin
      dly = 3 - i;
      arr[i] = #(dly) i * 16 + dly;
      $display("%0t (4) arr[%0d]=%h", $time, i, arr[i]);
    end
    #5 $finish;
  end
endmodule
