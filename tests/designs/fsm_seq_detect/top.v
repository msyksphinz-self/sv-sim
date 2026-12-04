// fsm_seq_detect -- 系列 1011 を (重なりを許して) 検出する Moore 型 FSM と、同じ系列を検出する
// Mealy 型 FSM。状態は localparam、次状態は @* の組合せ回路 (case)、状態レジスタは同期リセット。
// VCD を比べる。
// IEEE 1800-2023: §6.20.4 (localparam)、§12.5 (case)、§9.4.2.2 (@*)、§10.4.2、§21.7 (VCD)。
// 競合なし: 刺激と表示は立ち下がり、DUT は立ち上がりで NBA。@* の入力は時刻 0 では変えない
// (最初の刺激は時刻 10)。
`timescale 1ns/1ns

module det_moore (
  input      clk,
  input      rst,
  input      din,
  output     hit
);
  localparam [2:0] S0 = 3'd0, S1 = 3'd1, S10 = 3'd2, S101 = 3'd3, S1011 = 3'd4;
  reg [2:0] st, nx;

  assign hit = (st == S1011);

  always @* begin
    nx = st;
    case (st)
      S0:     nx = din ? S1    : S0;
      S1:     nx = din ? S1    : S10;
      S10:    nx = din ? S101  : S0;
      S101:   nx = din ? S1011 : S10;
      S1011:  nx = din ? S1    : S10;
      default: nx = S0;
    endcase
  end

  always @(posedge clk)
    if (rst) st <= S0;
    else     st <= nx;
endmodule

module det_mealy (
  input      clk,
  input      rst,
  input      din,
  output reg hit
);
  localparam [1:0] A = 2'd0, B = 2'd1, C = 2'd2, D = 2'd3;
  reg [1:0] st, nx;

  always @* begin
    hit = 1'b0;
    case (st)
      A: nx = din ? B : A;
      B: nx = din ? B : C;
      C: nx = din ? D : A;
      D: begin
           nx  = din ? B : C;
           hit = din;
         end
    endcase
  end

  always @(posedge clk)
    if (rst) st <= A;
    else     st <= nx;
endmodule

module top;
  reg         clk;
  reg         rst;
  reg         din;
  wire        hit_moore;
  wire        hit_mealy;
  reg  [23:0] stream;
  reg  [4:0]  k;
  reg  [7:0]  count;

  det_moore u_moore (.clk(clk), .rst(rst), .din(din), .hit(hit_moore));
  det_mealy u_mealy (.clk(clk), .rst(rst), .din(din), .hit(hit_mealy));

  initial clk = 1'b0;
  always #5 clk = ~clk;

  initial begin
    $dumpfile("dump.vcd");
    $dumpvars(1, top);
  end

  initial begin
    stream = 24'b1011_0110_1101_1000_1011_1011;
    count = 8'd0;
    #1;
    @(negedge clk);
    rst = 1'b1; din = 1'b0;
    @(negedge clk);
    rst = 1'b0;
    for (k = 0; k < 24; k = k + 1) begin
      din = stream[23 - k];
      #1 if (hit_mealy) count = count + 8'd1;
      @(negedge clk);
      $display("%0d din=%b moore=%b mealy_now=%b count=%0d", $time, din, hit_moore, hit_mealy, count);
    end
    $finish;
  end
endmodule
