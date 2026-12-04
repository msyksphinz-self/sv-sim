// counter_async_updown -- 非同期リセット (負論理)、イネーブル、アップ/ダウン、ロード付きの 8 ビットカウンタ。
// リセットはクロックのエッジと関係ない時刻に入れて、非同期に効くことを見る。VCD を比べる。
// IEEE 1800-2023: §9.4.2 (posedge/negedge と or)、§10.4.2 (ノンブロッキング代入)、
// §12.4 (if-else-if)、§21.7 (VCD)。
// 競合なし: 刺激と表示は立ち下がり (またはエッジと別の時刻)、DUT は立ち上がりと rst_n の立ち下がりで NBA。
// rst_n を変える時刻 (x3 や x7) はクロックのエッジ (x0, x5) と重ならない。
`timescale 1ns/1ns

module updown (
  input            clk,
  input            rst_n,
  input            en,
  input            up,
  input            load,
  input      [7:0] d,
  output reg [7:0] q,
  output           zero
);
  assign zero = (q == 8'd0);

  always @(posedge clk or negedge rst_n)
    if (!rst_n)
      q <= 8'd0;
    else if (load)
      q <= d;
    else if (en) begin
      if (up)
        q <= q + 8'd1;
      else
        q <= q - 8'd1;
    end
endmodule

module top;
  reg        clk;
  reg        rst_n;
  reg        en;
  reg        up;
  reg        load;
  reg  [7:0] d;
  wire [7:0] q;
  wire       zero;
  reg  [3:0] n;

  updown u_cnt (.clk(clk), .rst_n(rst_n), .en(en), .up(up), .load(load), .d(d), .q(q), .zero(zero));

  initial clk = 1'b0;
  always #5 clk = ~clk;

  initial begin
    $dumpfile("dump.vcd");
    $dumpvars(1, top);
  end

  task show;
    $display("%0d rst_n=%b en=%b up=%b load=%b d=%h q=%h zero=%b",
             $time, rst_n, en, up, load, d, q, zero);
  endtask

  initial begin
    rst_n = 1'b1; en = 1'b0; up = 1'b1; load = 1'b0; d = 8'h00;
    #3 rst_n = 1'b0;           // 非同期リセット (時刻 3)
    #1 show;                   // 時刻 4: q はもう 0
    @(negedge clk);            // 時刻 10
    rst_n = 1'b1; en = 1'b1;
    for (n = 0; n < 4; n = n + 1) begin
      @(negedge clk); show;
    end
    up = 1'b0;                 // ダウン: 0 を下回って ff へ
    repeat (6) begin
      @(negedge clk); show;
    end
    load = 1'b1; d = 8'h7e;
    @(negedge clk); show;
    load = 1'b0; up = 1'b1;
    repeat (3) begin
      @(negedge clk); show;
    end
    en = 1'b0;
    repeat (2) begin
      @(negedge clk); show;
    end
    #2 rst_n = 1'b0;           // 立ち下がりの 2 ns 後 (立ち上がりの 3 ns 前) に非同期リセット
    #1 show;
    #4 rst_n = 1'b1;           // 立ち下がりの 7 ns 後 (次の立ち上がりの 2 ns 後) に解除
    en = 1'b1;
    @(negedge clk); show;
    @(negedge clk); show;
    $finish;
  end
endmodule
