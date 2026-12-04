// timescale_mix -- モジュールごとに違う `timescale の組み合わせ (1ns/1ps、10ns/1ns、1ps/1ps) と、
// %t (全体の精度と $timeformat)、$time / $stime / $realtime がモジュールの単位で返ること、
// 実数の遅延の精度への丸め。ファイルは meta.toml の files の順に渡す (どのファイルも先頭に `timescale)。
// IEEE 1800-2023: §22.7 (`timescale)、§3.14 (時間の単位と精度)、§20.3 ($time/$stime/$realtime)、
// §20.4.2 ($timeformat)、§21.2.1 (%t)、§9.4.1 (遅延の丸め)。
// 避けるもの: 0.5 ちょうどの丸め (V-31, V-32)、$timeformat なしの %t (V-20)、$printtimescale。
// 競合なし: 表示する時刻はモジュールごとに全部違う。$timeformat は時刻 0 に 1 回だけ呼び、
// 他のモジュールの表示はそれより後。
`timescale 1ns/1ps

module top;
  integer n;

  slow_10ns u_slow ();
  fast_ps   u_fast ();

  initial begin
    $timeformat(-9, 3, " ns", 14);
    #1.234;   // 1234 ps
    $display("top   %t time=%0d realtime=%f stime=%0d", $realtime, $time, $realtime, $stime);
    #3.5;     // 4734 ps
    $display("top   %t time=%0d realtime=%f", $realtime, $time, $realtime);
    #0.0004;  // 精度 1ps より細かいので 0 に丸まる
    $display("top   %t (after #0.0004)", $realtime);
    #95.266;  // 100000 ps = 100 ns
    $display("top   %t time=%0d", $time, $time);
    for (n = 0; n < 3; n = n + 1) begin
      #(n * 0.25 + 0.001);
      $display("top   %t n=%0d", $realtime, n);
    end
    #200;
    $finish;
  end
endmodule
