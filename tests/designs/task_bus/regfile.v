// task_bus の DUT: 8 ビット x 4 のレジスタファイル (書き込みは立ち上がり、読み出しは組合せ)。
// IEEE 1800-2023: §7.4 (配列)、§10.3 (連続代入)、§10.4.2 (ノンブロッキング代入)。
`timescale 1ns/1ns

module regfile (
  input        clk,
  input        we,
  input  [1:0] addr,
  input  [7:0] wdata,
  output [7:0] rdata
);
  reg [7:0] r [0:3];

  assign rdata = r[addr];

  always @(posedge clk)
    if (we) r[addr] <= wdata;
endmodule
