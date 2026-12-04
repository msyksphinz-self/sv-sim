// alu_case -- case で演算を選ぶ 8 ビット ALU (組合せ回路、@*) と、そのフラグ (キャリー、ゼロ、
// 負、オーバーフロー)。符号付きの比較と算術右シフトを含む。
// IEEE 1800-2023: §12.5 (case と default)、§9.4.2.2 (@*)、§11.4 (演算子)、§11.7 ($signed)、
// §11.4.12 (連結を左辺に使う)。
// 競合なし: 入力は TB の 1 プロセスが変え、1 ns 後に表示する。@* の入力は時刻 0 では変えない。
`timescale 1ns/1ns

module alu (
  input      [3:0] op,
  input      [7:0] a,
  input      [7:0] b,
  output reg [7:0] y,
  output reg       c,
  output           z,
  output           n,
  output reg       v
);
  localparam ADD = 4'h0, SUB = 4'h1, AND_ = 4'h2, OR_ = 4'h3, XOR_ = 4'h4, NOR_ = 4'h5,
             SHL = 4'h6, SHR = 4'h7, SRA = 4'h8, SLT = 4'h9, SLTU = 4'ha, MUL = 4'hb,
             ROL = 4'hc, PASSB = 4'hd;

  assign z = (y == 8'h00);
  assign n = y[7];

  always @* begin
    c = 1'b0;
    v = 1'b0;
    case (op)
      ADD: begin
        {c, y} = a + b;
        v = (a[7] == b[7]) && (y[7] != a[7]);
      end
      SUB: begin
        {c, y} = {1'b0, a} - {1'b0, b};
        v = (a[7] != b[7]) && (y[7] != a[7]);
      end
      AND_:  y = a & b;
      OR_:   y = a | b;
      XOR_:  y = a ^ b;
      NOR_:  y = ~(a | b);
      SHL:   {c, y} = {a, 1'b0} << b[2:0];
      SHR:   y = a >> b[2:0];
      SRA:   y = $signed(a) >>> b[2:0];
      SLT:   y = ($signed(a) < $signed(b)) ? 8'd1 : 8'd0;
      SLTU:  y = (a < b) ? 8'd1 : 8'd0;
      MUL:   y = a * b;
      ROL:   y = (a << b[2:0]) | (a >> (4'd8 - b[2:0]));
      PASSB: y = b;
      default: y = 8'hxx;
    endcase
  end
endmodule

module top;
  reg  [3:0] op;
  reg  [7:0] a, b;
  wire [7:0] y;
  wire       c, z, n, v;
  integer    i, j;
  reg  [7:0] av [0:3];
  reg  [7:0] bv [0:3];

  alu u_alu (.op(op), .a(a), .b(b), .y(y), .c(c), .z(z), .n(n), .v(v));

  initial begin
    av[0] = 8'h00; bv[0] = 8'h00;
    av[1] = 8'h7f; bv[1] = 8'h01;
    av[2] = 8'h80; bv[2] = 8'hff;
    av[3] = 8'h5a; bv[3] = 8'h03;
    #1;
    for (i = 0; i < 16; i = i + 1)
      for (j = 0; j < 4; j = j + 1) begin
        op = i; a = av[j]; b = bv[j];
        #1 $display("op=%h a=%h b=%h y=%h c=%b z=%b n=%b v=%b", op, a, b, y, c, z, n, v);
      end
    $finish;
  end
endmodule
