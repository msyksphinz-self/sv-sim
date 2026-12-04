// monitor_strobe -- $monitor (引数に式を含む) と $strobe (引数に式を含む)、$display との見え方の違い。
// $monitor は呼んだ時刻のスロットの最後に 1 回表示し、以後は引数の値が変わった時刻の最後に表示する
// ($time の変化では表示しない)。$strobe は呼んだ時刻のスロットの最後の値で表示する。
// IEEE 1800-2023: §21.2.2 ($strobe)、§21.2.3 ($monitor)、§4.4.2.9 (Postponed 領域)、§10.4.2。
// 避けるもの (plan §12): 同じ時刻の中ですぐ元に戻る変化 (V-28)、$monitoroff/$monitoron (V-28)、
// $finish と同じ時刻の $monitor/$strobe (V-22)、$strobe と $monitor が同じ時刻に表示すること。
// 監視する式のオペランド (a, b) はそれ自身も引数に入れておき、オペランドが変われば必ず表示される
// ようにする (オペランドの変化で起こすか、引数の値の変化で起こすかの実装差が出ないように)。
// 競合なし: 監視対象を書くのは刺激の 1 プロセスだけ。$strobe は監視対象が変わらない時刻に呼ぶ。
`timescale 1ns/1ns

module top;
  reg  [7:0] a, b;
  reg  [7:0] c;
  reg  [3:0] cnt;
  reg        clk;

  initial clk = 1'b0;
  always #5 clk = ~clk;

  // cnt は NBA で更新する (監視対象ではない。$strobe で見る)
  always @(posedge clk)
    cnt <= cnt + 4'd1;

  initial begin
    a = 8'd1; b = 8'd2; cnt = 4'd0;
    #1;
    $monitor("%0t mon a=%0d b=%0d a+b=%0d a*2=%0d", $time, a, b, a + b, a * 2);
    #10 a = 8'd5;                     // 11: 表示 (a, a+b, a*2 が変わる)
    #10 b = 8'd9;                     // 21: 表示
    #10 begin a = 8'd6; b = 8'd8; end // 31: 2 つ変わっても 1 回だけ表示 (a+b は 14 のまま)
    #10 a = 8'd6;                     // 41: 値が変わらない代入 (表示しない)
    #10 begin a = 8'd7; a = 8'd8; end // 51: 同じ時刻に 2 回変わる。最後の値で 1 回表示
    #2;                               // 53: ここからは $strobe (監視対象は変えない)
    c = 8'd1;
    c <= 8'd2;
    $display("%0t display c=%0d", $time, c);
    $strobe("%0t strobe c=%0d c+1=%0d cnt=%0d", $time, c, c + 8'd1, cnt);
    c = 8'd3;
    #10;                              // 63
    $strobe("%0t strobe c*2=%0d", $time, c * 2);
    c <= 8'd20;
    #7;                               // 70: 立ち下がり。cnt は 65 の立ち上がりで更新済み
    $strobe("%0t strobe cnt=%0d", $time, cnt);
    #5;                               // 75: 立ち上がり。cnt の NBA の後の値を $strobe が見る
    $strobe("%0t strobe at posedge cnt=%0d", $time, cnt);
    #10 a = 8'd100;                   // 85: 監視に戻る
    #10 $finish;                      // 95: 変化なし
  end
endmodule
