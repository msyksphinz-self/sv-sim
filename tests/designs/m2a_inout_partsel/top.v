// m2a_inout_partsel -- inout ポートに親のネットの部分選択・ビット選択をつなぐ (静的な別名):
//   u0: .sda(bus[0])  子の中に pullup と (strong0, highz1) のドライバ、親にも (strong0, highz1) のドライバ。
//       子の pullup の強度がビット選択の接続を通って親に届き、どちらかが 0 なら 0、両方解放なら 1 (Pu1)。
//   u1: .sda(bus[1])  親にドライバなし。子の pullup で 1、子が下げると 0。
//   m2: .p(bus[2])    2 段 (top → mid → od_dev)。中間は単純な名前の接続。
//   q:  .io(bus[7:4]) 部分選択。子の assign ? : 'bz と、親の同じ部分への assign の衝突。
// bus[3] は誰も駆動しない (z)。読み戻しは親 (bus)、子の出力ポート (seen)、階層名 (u0.sda) の 3 通り。
// inout なので U-5 (入力・出力ポートの部分選択の接続) に依らない (test-plan §8.2 の (16))。
// M2a 必須項目 (16)。M2-TC36 の 2・8 (連結 (3) は m2a_inout_concat)。
// IEEE 1800-2023: §23.3.3 (ポート接続、inout はネットの左辺値を接続する)、§28.10 (pullup)、§28.12 (組み合わせ)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module od_dev(inout sda, input pull_low, output seen);
  pullup (sda);
  assign (strong0, highz1) sda = ~pull_low;
  assign seen = sda;
endmodule

module mid(inout p, input low, output seen);
  od_dev u (.sda(p), .pull_low(low), .seen(seen));
endmodule

module quad(inout [3:0] io, input [3:0] drv, input oe, output [3:0] seen);
  assign io = oe ? drv : 4'bz;
  assign seen = io;
endmodule

module top;
  wire [7:0] bus;
  reg  d0, l0, l1, l2;
  reg  [3:0] qdrv, pdrv;
  reg  qoe, poe;
  wire s0, s1, s2;
  wire [3:0] qseen;

  assign (strong0, highz1) bus[0] = d0;
  od_dev u0 (.sda(bus[0]), .pull_low(l0), .seen(s0));
  od_dev u1 (.sda(bus[1]), .pull_low(l1), .seen(s1));
  mid    m2 (.p(bus[2]), .low(l2), .seen(s2));
  quad   q  (.io(bus[7:4]), .drv(qdrv), .oe(qoe), .seen(qseen));
  assign bus[7:4] = poe ? pdrv : 4'bz;

  task show;
    $display("%0t d0=%b l=%b%b%b qoe=%b poe=%b | bus=%b s0=%b s1=%b s2=%b u0.sda=%b m2.u.sda=%b qseen=%b",
             $time, d0, l0, l1, l2, qoe, poe, bus, s0, s1, s2, u0.sda, m2.u.sda, qseen);
  endtask

  initial begin
    d0 = 1'b1; l0 = 1'b0; l1 = 1'b0; l2 = 1'b0;
    qdrv = 4'h0; pdrv = 4'h0; qoe = 1'b0; poe = 1'b0;
    #1 show;                                   // bus = zzzz_z111 (ビット 2:0 は pullup)
    d0 = 1'b0;
    #1 show;                                   // 親が bus[0] を下げる: 子の seen も 0
    d0 = 1'b1; l0 = 1'b1;
    #1 show;                                   // 子が下げる: 親の bus[0] も 0
    d0 = 1'b0;
    #1 show;                                   // 両方: 0
    d0 = 1'b1; l0 = 1'b0; l1 = 1'b1; l2 = 1'b1;
    #1 show;                                   // bus[2:0] = 001 (ビット 2・1 は子が下げる)
    l1 = 1'b0; l2 = 1'b0;
    qoe = 1'b1; qdrv = 4'hA;
    #1 show;                                   // bus[7:4] = 1010 (子)
    qoe = 1'b0; poe = 1'b1; pdrv = 4'h5;
    #1 show;                                   // bus[7:4] = 0101 (親)、子の qseen も 0101
    qoe = 1'b1; qdrv = 4'h6;
    #1 show;                                   // 0110 と 0101 の衝突: 01xx
    qoe = 1'b0; poe = 1'b0;
    #1 show;                                   // zzzz

    #1 $finish;
  end
endmodule
