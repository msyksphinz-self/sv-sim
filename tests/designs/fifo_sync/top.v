// fifo_sync -- 設計集の見本 (M1-T9a、docs/milestones/M1/plan.md §9.2)。
// メモリ配列を使う深さ 4 の同期 FIFO (full/empty)。VCD を比べる設計の見本 (meta.toml の vcd)。
// IEEE 1800-2023: §7.4 (配列)、§10.3 (連続代入)、§10.4.2 (ノンブロッキング代入)、
// §23.2.2.4 (パラメータ付きポート)、§21.7 (VCD: $dumpfile/$dumpvars)。
// 競合なし (plan.md §9.2): 刺激と表示は立ち下がり、DUT は立ち上がりで NBA。
// VCD は最上位のスコープだけ ($dumpvars(1, top))。メモリ配列は VCD に含めない
// (Icarus は配列を既定で出さないため)。
`timescale 1ns/1ns

module fifo #(
  parameter W          = 8,
  parameter DEPTH_LOG2 = 2
) (
  input            clk,
  input            rst,
  input            wr,
  input            rd,
  input  [W-1:0]   din,
  output [W-1:0]   dout,
  output           full,
  output           empty
);
  localparam DEPTH = 1 << DEPTH_LOG2;

  reg [W-1:0]        mem [0:DEPTH-1];
  reg [DEPTH_LOG2:0] wp;
  reg [DEPTH_LOG2:0] rp;

  assign empty = (wp == rp);
  assign full  = (wp[DEPTH_LOG2] != rp[DEPTH_LOG2]) &&
                 (wp[DEPTH_LOG2-1:0] == rp[DEPTH_LOG2-1:0]);
  assign dout  = mem[rp[DEPTH_LOG2-1:0]];

  always @(posedge clk)
    if (rst) begin
      wp <= 0;
      rp <= 0;
    end else begin
      if (wr && !full) begin
        mem[wp[DEPTH_LOG2-1:0]] <= din;
        wp <= wp + 1'b1;
      end
      if (rd && !empty)
        rp <= rp + 1'b1;
    end
endmodule

module top;
  reg        clk;
  reg        rst;
  reg        wr;
  reg        rd;
  reg  [7:0] din;
  wire [7:0] dout;
  wire       full;
  wire       empty;

  fifo #(.W(8), .DEPTH_LOG2(2)) u_fifo (
    .clk(clk), .rst(rst), .wr(wr), .rd(rd), .din(din),
    .dout(dout), .full(full), .empty(empty)
  );

  initial clk = 1'b0;
  always #5 clk = ~clk;

  initial begin
    $dumpfile("dump.vcd");
    $dumpvars(1, top);
  end

  task show;
    $display("%0d wr=%b rd=%b din=%h dout=%h full=%b empty=%b",
             $time, wr, rd, din, dout, full, empty);
  endtask

  initial begin
    rst = 1'b1; wr = 1'b0; rd = 1'b0; din = 8'h00;
    #1;
    @(negedge clk); show;
    rst = 1'b0;
    // 5 回書く (4 回目で full、5 回目は捨てられる)
    wr = 1'b1;
    repeat (5) begin
      din = din + 8'h11;
      @(negedge clk); show;
    end
    wr = 1'b0;
    // 5 回読む (4 回目で empty、5 回目は何もしない)
    rd = 1'b1;
    repeat (5) begin
      @(negedge clk); show;
    end
    // 読み書きを同時に
    wr = 1'b1; din = 8'ha5;
    @(negedge clk); show;
    din = 8'h5a;
    @(negedge clk); show;
    wr = 1'b0; rd = 1'b0;
    @(negedge clk); show;
    $finish;
  end
endmodule
