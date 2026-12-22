// m2a_force_release -- force/release: ネット (連続代入で駆動)、変数、階層名 (子の中のネットと変数)、
// 右辺が変数の force (右辺の変化に追従)、x/z の force、force 中のドライバの変化、force 中の手続きの代入と NBA (効かない)、
// 2 つのインスタンスの同じ名前を別々に force、ゲートの出力のネットの force。force/release の後は #1 待ってから表示する。
// M2a 必須項目 (13)。M2-TC32、TC35 の 2。
// IEEE 1800-2023: §10.6.2 (force/release: ネットの release はドライバの値に戻る、変数の release は値を保つ)。
// 競合なし: 1 つの initial が操作し、#1 後に表示する。子の always は表示しない。
`timescale 1ns/1ns

module child(input i, output o, output reg r);
  wire n;
  assign n = i;
  assign o = n;
  always @(i) r = i;
endmodule

module top;
  reg a, b, c;
  reg [3:0] r4, s4;
  wire w;
  wire [3:0] w4;
  wire ga;
  wire o1, o2, r1, r2;

  assign w  = a;
  assign w4 = s4;
  and (ga, a, c);
  child u1 (.i(a), .o(o1), .r(r1));
  child u2 (.i(c), .o(o2), .r(r2));

  initial begin
    a = 1'b0; b = 1'b0; c = 1'b1; r4 = 4'h5; s4 = 4'h0;
    // 子の r は時刻 0 の @(i) を拾うかどうかが実行順に依るので、i を変えるまで表示しない
    #1 $display("%0t init w=%b w4=%h r4=%h ga=%b o1=%b o2=%b", $time, w, w4, r4, ga, o1, o2);

    // ネット: force の間はドライバが変わっても force の値、release でドライバの値に戻る
    force w = 1'b1;
    #1 $display("%0t A w=%b", $time, w);                 // 1
    a = 1'b1;
    #1 a = 1'b0;
    #1 $display("%0t B w=%b", $time, w);                 // 1
    release w;
    #1 $display("%0t C w=%b", $time, w);                 // 0 (a = 0)

    // 変数: force の間は手続きの代入・NBA が効かない、release は値を保つ
    force r4 = 4'h3;
    #1 r4 = 4'h7;
       r4 <= 4'h8;
    #1 $display("%0t D r4=%h", $time, r4);               // 3
    release r4;
    #1 $display("%0t E r4=%h", $time, r4);               // 3 (値を保つ)
    r4 = 4'h9;
    #1 $display("%0t F r4=%h", $time, r4);               // 9

    // ベクタのネット全体の force
    force w4 = 4'b1010;
    s4 = 4'b0110;
    #1 $display("%0t G w4=%b", $time, w4);               // 1010
    release w4;
    #1 $display("%0t H w4=%b", $time, w4);               // 0110

    // 右辺が変数: 右辺の変化に追従する
    force w = b;
    #1 $display("%0t I w=%b", $time, w);                 // 0
    b = 1'b1;
    #1 $display("%0t J w=%b", $time, w);                 // 1
    b = 1'b0;
    #1 $display("%0t K w=%b", $time, w);                 // 0
    force w = ~b;                                        // 2 回目の force は前の force を置き換える
    #1 b = 1'b1;
    #1 $display("%0t L w=%b", $time, w);                 // 0 (~b。右辺への追従は plan §5.1。Icarus 12 は式の右辺を 1 回しか評価せず 1)
    release w;
    #1 $display("%0t M w=%b", $time, w);                 // 0 (a = 0)

    // x と z の force
    force w = 1'bx;
    #1 $display("%0t N w=%b", $time, w);                 // x
    force w = 1'bz;
    #1 $display("%0t O w=%b", $time, w);                 // z
    release w;
    #1 $display("%0t P w=%b", $time, w);                 // 0

    // 階層名: 子の中のネット (u1.n) と変数 (u1.r)。2 つのインスタンスは別
    force u1.n = 1'b1;
    #1 $display("%0t Q o1=%b u1.n=%b o2=%b u2.n=%b", $time, o1, u1.n, o2, u2.n);   // 1 1 1 1
    force top.u2.n = 1'b0;
    #1 $display("%0t R o1=%b o2=%b", $time, o1, o2);     // 1 0
    release u1.n;
    #1 $display("%0t S o1=%b o2=%b", $time, o1, o2);     // 0 0 (u1 は a = 0 に戻る、u2 は force のまま)
    release top.u2.n;
    #1 $display("%0t T o1=%b o2=%b", $time, o1, o2);     // 0 1 (c = 1)
    force u1.r = 1'b1;
    a = 1'b1;
    #1 a = 1'b0;                                         // 子の always が r に書いても force の値
    #1 $display("%0t U r1=%b", $time, r1);               // 1
    release u1.r;
    #1 $display("%0t V r1=%b", $time, r1);               // 1 (値を保つ)
    a = 1'b1;
    #1 a = 1'b0;
    #1 $display("%0t W r1=%b", $time, r1);               // 0 (子の always が書く)

    // ゲートの出力のネット
    a = 1'b1;
    force ga = 1'b0;
    #1 $display("%0t X ga=%b", $time, ga);               // 0
    release ga;
    #1 $display("%0t Y ga=%b", $time, ga);               // 1 (a & c)
    #1 $finish;
  end
endmodule
