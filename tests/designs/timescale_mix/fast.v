// timescale_mix の部品: 単位 1ps、精度 1ps。
// #10500 は 10.5 ns。$time は ps 単位の整数。
`timescale 1ps/1ps

module fast_ps;
  initial begin
    #10500;
    $display("fast  %t time=%0d realtime=%f", $realtime, $time, $realtime);
    #(64'd60000);   // 70.5 ns
    $display("fast  %t time=%0d", $time, $time);
  end
endmodule
