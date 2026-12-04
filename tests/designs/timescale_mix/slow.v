// timescale_mix の部品: 単位 10ns、精度 1ns。
// #2 は 20ns、#1.3 は 13ns。$time は 10ns 単位で丸めた値、$realtime は 10ns 単位の実数。
`timescale 10ns/1ns

module slow_10ns;
  initial begin
    #2;        // 20 ns
    $display("slow  %t time=%0d realtime=%f", $realtime, $time, $realtime);
    #1.3;      // 33 ns: $time は 3.3 → 3
    $display("slow  %t time=%0d realtime=%f", $realtime, $time, $realtime);
    #1.24;     // 12.4 ns は精度 1ns に丸めて 12 ns → 45 ns: $time は 4.5 を避けるためここでは表示しない
    #0.2;      // 47 ns: $time は 4.7 → 5
    $display("slow  %t time=%0d realtime=%f", $realtime, $time, $realtime);
  end
endmodule
