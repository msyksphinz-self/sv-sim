// task_bus -- 設計集の見本 (M1-T9a、docs/milestones/M1/plan.md §9.2)。
// タスクでバスを駆動するテストベンチ、名前付きイベント、plusargs、複数ファイル (meta.toml の files)。
// IEEE 1800-2023: §13.3 (タスク、input/output 引数)、§15.5 (名前付きイベント)、
// §21.6 ($test$plusargs / $value$plusargs)、§12.7.1 (for)、§21.2.1 ($display)。
// 競合なし (plan.md §9.2): バスは立ち下がりで駆動し、DUT は立ち上がりで書く。
// 名前付きイベント done は、待つ側が時刻 0 から待っており、起こすのはずっと後。
`timescale 1ns/1ns

module top;
  reg        clk;
  reg        we;
  reg  [1:0] addr;
  reg  [7:0] wdata;
  wire [7:0] rdata;
  reg  [7:0] base;
  reg        verbose;
  reg  [7:0] got;
  integer    k;
  integer    errors;
  event      done;

  regfile u_rf (.clk(clk), .we(we), .addr(addr), .wdata(wdata), .rdata(rdata));

  initial clk = 1'b0;
  always #5 clk = ~clk;

  task bus_write;
    input [1:0] a;
    input [7:0] dat;
    begin
      @(negedge clk);
      we = 1'b1; addr = a; wdata = dat;
      @(negedge clk);
      we = 1'b0;
      if (verbose)
        $display("%0d write [%0d] <= %h", $time, a, dat);
    end
  endtask

  task bus_read;
    input  [1:0] a;
    output [7:0] dat;
    begin
      @(negedge clk);
      we = 1'b0; addr = a;
      #1 dat = rdata;
    end
  endtask

  initial begin
    we = 1'b0; addr = 2'd0; wdata = 8'h00; errors = 0;
    verbose = $test$plusargs("verbose");
    if (!$value$plusargs("base=%h", base))
      base = 8'h10;
    $display("base=%h verbose=%b", base, verbose);
    #1;
    for (k = 0; k < 4; k = k + 1)
      bus_write(k[1:0], base + k * 3);
    for (k = 3; k >= 0; k = k - 1) begin
      bus_read(k[1:0], got);
      $display("%0d read  [%0d] -> %h", $time, k, got);
      if (got !== base + k * 3)
        errors = errors + 1;
    end
    -> done;
  end

  initial begin
    @(done);
    $display("%0d done errors=%0d", $time, errors);
    $finish;
  end
endmodule
