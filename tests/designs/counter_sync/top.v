// counter_sync -- 設計集の見本 (M1-T9a、docs/milestones/M1/plan.md §9.2)。
// 同期リセットとロード付きの 4 ビットカウンタ。折り返し (f -> 0) を含む。
// IEEE 1800-2023: §9.2.2 (always)、§9.4.2 (エッジ)、§10.4.2 (ノンブロッキング代入)、
// §13.3 (タスク)、§21.2.1 ($display)。
// 競合なし (plan.md §9.2): 刺激と表示は立ち下がり、DUT は立ち上がりで NBA。
`timescale 1ns/1ns

module counter (
  input            clk,
  input            rst,
  input            load,
  input      [3:0] d,
  output reg [3:0] q
);
  always @(posedge clk)
    if (rst)       q <= 4'd0;
    else if (load) q <= d;
    else           q <= q + 4'd1;
endmodule

module top;
  reg        clk;
  reg        rst;
  reg        load;
  reg  [3:0] d;
  wire [3:0] q;
  integer    i;

  counter u_cnt (.clk(clk), .rst(rst), .load(load), .d(d), .q(q));

  initial clk = 1'b0;
  always #5 clk = ~clk;

  task show;
    $display("%0d rst=%b load=%b d=%h q=%h", $time, rst, load, d, q);
  endtask

  initial begin
    rst = 1'b1; load = 1'b0; d = 4'h0;
    // 時刻 0 の clk の x -> 0 を待たないよう、1 ns ずらしてから立ち下がりを待つ
    #1;
    @(negedge clk); show;
    rst = 1'b0;
    for (i = 0; i < 5; i = i + 1) begin
      @(negedge clk); show;
    end
    load = 1'b1; d = 4'hd;
    @(negedge clk); show;
    load = 1'b0;
    repeat (4) begin
      @(negedge clk); show;
    end
    rst = 1'b1;
    @(negedge clk); show;
    $finish;
  end
endmodule
