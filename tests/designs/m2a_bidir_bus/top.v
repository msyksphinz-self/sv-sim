// m2a_bidir_bus -- 双方向のデータバス。CPU のモデル (top) が bufif1 8 個でバスに書き、メモリ (mem_core) が
// `assign data = oe ? q : 8'bz;` で読み出しを返す。メモリは inout ポートを 2 段の階層 (top → mem_wrap → mem_core)
// で通し、中間の階層 (mem_wrap) もバスを読み戻す。ステータスレジスタ (top の assign) とのバスの衝突 (x) と解消。
// VCD を比べる (top の階層だけ)。
// M2a 必須項目 (2)。M2-TC45 の形の拡張。
// IEEE 1800-2023: §23.3.3 (ポート接続、inout)、§28.6 (bufif1、Table 28-5)、§6.6.1 (wire の多重ドライバ、Table 6-2)、
// §10.3 (連続代入)。
// 競合なし: クロックは 5, 15, 25, ... で立ち上がる。CPU は立ち下がり (10, 20, ...) の 1 後に入力を変え、
// 立ち下がりの 4 後 (クロックが低い間) に表示する。メモリの書き込みは立ち上がりの NBA。
`timescale 1ns/1ns

module mem_core(input clk, input cs, input we, input [1:0] addr, inout [7:0] data);
  reg [7:0] mem [0:3];
  assign data = (cs && !we) ? mem[addr] : 8'bz;
  always @(posedge clk)
    if (cs && we)
      mem[addr] <= data;
  initial begin
    mem[0] = 8'h00; mem[1] = 8'h11; mem[2] = 8'h22; mem[3] = 8'h33;
  end
endmodule

module mem_wrap(input clk, input cs, input we, input [1:0] addr, inout [7:0] data, output [7:0] seen);
  assign seen = data;   // 中間の階層での読み戻し
  mem_core u_core (.clk(clk), .cs(cs), .we(we), .addr(addr), .data(data));
endmodule

module top;
  reg        clk;
  reg        cs, we, cpu_oe, st_oe;
  reg  [1:0] addr;
  reg  [7:0] wdata, status;
  wire [7:0] bus;
  wire [7:0] seen;
  reg  [7:0] rd;

  // CPU の書き込みドライバ: bufif1 (ゲートの配列は M2b なので 1 個ずつ)
  bufif1 b0 (bus[0], wdata[0], cpu_oe);
  bufif1 b1 (bus[1], wdata[1], cpu_oe);
  bufif1 b2 (bus[2], wdata[2], cpu_oe);
  bufif1 b3 (bus[3], wdata[3], cpu_oe);
  bufif1 b4 (bus[4], wdata[4], cpu_oe);
  bufif1 b5 (bus[5], wdata[5], cpu_oe);
  bufif1 b6 (bus[6], wdata[6], cpu_oe);
  bufif1 b7 (bus[7], wdata[7], cpu_oe);

  // ステータスレジスタ: 条件演算子と 'bz
  assign bus = st_oe ? status : 8'bz;

  mem_wrap u_mem (.clk(clk), .cs(cs), .we(we), .addr(addr), .data(bus), .seen(seen));

  initial begin
    $dumpfile("dump.vcd");
    $dumpvars(1, top);
  end

  initial clk = 1'b0;
  always #5 clk = ~clk;

  task show(input [8*6-1:0] tag);
    $display("%0t %0s cs=%b we=%b oe=%b st=%b addr=%0d bus=%b seen=%b", $time, tag, cs, we, cpu_oe, st_oe, addr, bus, seen);
  endtask

  // 書き込み: 立ち下がりの 1 後に駆動し、次の立ち上がりで書き込まれる
  task write(input [1:0] a, input [7:0] d);
    begin
      @(negedge clk);
      // cs を最後に上げ、最初に下げる (同じ時刻の途中の値でメモリが駆動しないように)
      #1 addr = a; wdata = d; we = 1'b1; cs = 1'b1; cpu_oe = 1'b1;
      #3 show("write");
      @(negedge clk);
      #1 cpu_oe = 1'b0; cs = 1'b0; we = 1'b0;
    end
  endtask

  // 読み出し: メモリがバスを駆動し、CPU は読み戻す
  task read(input [1:0] a);
    begin
      @(negedge clk);
      #1 cpu_oe = 1'b0; addr = a; we = 1'b0; cs = 1'b1;
      #3 rd = bus;
         show("read");
      @(negedge clk);
      #1 cs = 1'b0;
    end
  endtask

  initial begin
    cs = 1'b0; we = 1'b0; cpu_oe = 1'b0; st_oe = 1'b0;
    addr = 2'd0; wdata = 8'h00; status = 8'hC3; rd = 8'h00;
    #2 show("idle");                    // 誰も駆動しない: z
    read(2'd1);
    $display("%0t rd=%h", $time, rd);   // 11
    write(2'd1, 8'hA5);
    write(2'd2, 8'h5A);
    read(2'd1);
    $display("%0t rd=%h", $time, rd);   // a5
    read(2'd2);
    $display("%0t rd=%h", $time, rd);   // 5a
    read(2'd3);
    $display("%0t rd=%h", $time, rd);   // 33

    // ステータスレジスタだけ
    @(negedge clk);
    #1 st_oe = 1'b1;
    #3 show("status");                  // 11000011
    // 衝突: メモリの読み出し (addr 1 = a5) とステータス (c3) → 異なるビットは x
    #1 addr = 2'd1; we = 1'b0; cs = 1'b1;
    #1 show("fight");                   // 1xx00xx1
    // CPU も同じ値 (c3) で駆動すると、c3 と a5 の衝突のまま
    #1 cpu_oe = 1'b1; wdata = 8'hC3;
    #1 show("fight3");
    // メモリを外すと c3 だけ (2 つのドライバが同じ値)
    #1 cs = 1'b0;
    #1 show("agree");                   // 11000011
    #1 st_oe = 1'b0; cpu_oe = 1'b0;
    #1 show("release");                 // z
    // CPU だけが駆動し、wdata の下位 4 ビットが z (bufif1 の data の z は x とみなす。Table 28-5)
    #1 cpu_oe = 1'b1; wdata = 8'h9z;
    #1 show("dataz");                   // bufif1 の data z は x として扱う: 1001xxxx
    #1 cpu_oe = 1'b0;
    #12 $finish;   // clk の変わり目 (5 の倍数の時刻) と重ねない (同じ時刻だと VCD に最後の変化が出るかが競合になる)
  end
endmodule
