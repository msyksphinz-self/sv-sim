// readmem_rom -- $readmemh / $readmemb で初期化したメモリ (同期読み出しの ROM)。データファイルを同梱する:
// rom.hex (注釈、`_`、`@アドレス`、x の数字を含む 16 語)、part.hex (開始・終了アドレスの引数で 4..7 に読む)、
// pat.bin (4 ビット x 8 語の 2 進)。ファイルは配列の範囲をちょうど埋める (V-35 の境界を避ける)。
// IEEE 1800-2023: §21.4 ($readmemh/$readmemb)、§7.4 (配列)、§10.4.2。
// 競合なし: $readmem は時刻 0、読み出しは時刻 10 以降。アドレスは立ち下がりで変え、DUT は立ち上がりで NBA。
`timescale 1ns/1ns

module rom16x8 (
  input            clk,
  input      [3:0] addr,
  output reg [7:0] data
);
  reg [7:0] mem [0:15];
  initial $readmemh("rom.hex", mem);
  always @(posedge clk)
    data <= mem[addr];
endmodule

module top;
  reg        clk;
  reg  [3:0] addr;
  wire [7:0] data;
  reg  [7:0] rom2 [0:15];
  reg  [3:0] pat  [0:7];
  reg  [7:0] sum;
  integer    i;

  rom16x8 u_rom (.clk(clk), .addr(addr), .data(data));

  initial clk = 1'b0;
  always #5 clk = ~clk;

  initial begin
    $readmemh("part.hex", rom2, 4, 7);
    $readmemb("pat.bin", pat);
    #1;
    for (i = 0; i < 16; i = i + 1) begin
      @(negedge clk);
      addr = i;
      @(negedge clk);
      $display("%0d addr=%h data=%h", $time, addr, data);
    end
    for (i = 3; i < 9; i = i + 1)
      $display("rom2[%0d]=%h", i, rom2[i]);
    sum = 8'd0;
    for (i = 0; i < 8; i = i + 1) begin
      $display("pat[%0d]=%b", i, pat[i]);
      sum = sum + pat[i];
    end
    $display("sum=%0d direct=%h", sum, u_rom.mem[9]);
    $finish;
  end
endmodule
