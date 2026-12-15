// m2a_inout_concat -- inout ポートに親のネットの連結をつなぐ: .d({a, bb}) (5 ビットの inout。子のビット 4 ↔ a、
// ビット 3:0 ↔ bb) と .d({bb2[1:0], c, bb2[3:2]}) (部分選択と並べ替え)。子のドライバ、親のドライバ、衝突、解放、
// 子の中の pullup (ベクタの 1 ビット) が連結を通って親に届くこと。値は %b だけ。
// M2a 必須項目 (16) の補足。M2-TC36 の 3。
// IEEE 1800-2023: §23.3.3 (ポート接続、inout はネットの左辺値 (連結を含む) を接続する)、§11.4.12 (連結)、§28.10。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module five(inout [4:0] d, input [4:0] v, input oe, output [4:0] seen);
  pullup (d[2]);
  assign d = oe ? v : 5'bz;
  assign seen = d;
endmodule

module top;
  wire       a, c;
  wire [3:0] bb, bb2;
  reg  [4:0] fv, gv;
  reg        foe, goe, ae;
  reg        av;
  wire [4:0] fseen, gseen;

  five f (.d({a, bb}), .v(fv), .oe(foe), .seen(fseen));
  five g (.d({bb2[1:0], c, bb2[3:2]}), .v(gv), .oe(goe), .seen(gseen));
  assign a = ae ? av : 1'bz;

  task show;
    $display("%0t foe=%b fv=%b goe=%b gv=%b ae=%b av=%b | a=%b bb=%b fseen=%b | bb2=%b c=%b gseen=%b",
             $time, foe, fv, goe, gv, ae, av, a, bb, fseen, bb2, c, gseen);
  endtask

  initial begin
    fv = 5'b00000; gv = 5'b00000; foe = 1'b0; goe = 1'b0; ae = 1'b0; av = 1'b0;
    #1 show;                       // a=z bb=z1zz (bb[2] は子の pullup)、bb2=zzzz、c=1 (g のビット 2 は c)
    foe = 1'b1; fv = 5'b1_0110;
    #1 show;                       // a = 1、bb = 0110
    fv = 5'b0_1001;
    #1 show;                       // a = 0、bb = 1001
    ae = 1'b1; av = 1'b1;
    #1 show;                       // a: 子の 0 と親の 1 の衝突で x
    foe = 1'b0;
    #1 show;                       // a = 1 (親だけ)、bb = z1zz
    goe = 1'b1; gv = 5'b10_0_11;
    #1 show;                       // bb2[1:0] = 10、c = 0、bb2[3:2] = 11 → bb2 = 1110
    gv = 5'b01_1_00;
    #1 show;                       // bb2 = 0001、c = 1
    goe = 1'b0;
    #1 show;                       // bb2 = zzzz、c = 1 (pullup)
    #1 $finish;
  end
endmodule
