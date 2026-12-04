// event_expr -- イベント式の一般の形 (plan B-2): `@(a + b)` (式の値の変化)、`@(posedge v[2])`、
// `@(posedge v[i])` (i は待つ間は変えない)、`@(a or b)` と `@(a, b)`、`@(negedge x)`、
// `@(posedge p or negedge q)`、多ビットの式のエッジ (最下位ビット)、x/z を含むエッジ (0→x, x→1, 1→z)。
// IEEE 1800-2023: §9.4.2 (イベント制御と、エッジの表 9-2)、§9.4.2.1 (or と ,)。
// 競合なし: 刺激のプロセスは値を変えるだけで表示しない。待ち手のプロセスは 1 つで、変化ごとに
// 1 回起きて表示し、刺激は次の変化まで 10 ns 空ける (待ち手は先に次の待ちに入っている)。
// 同じ時刻の中ですぐ戻る変化 (グリッチ) は作らない (Q-10、V-42)。`@(posedge v[i])` で i だけを
// 変える形も作らない (V-41)。
`timescale 1ns/1ns

module top;
  reg  [3:0] a, b;
  reg  [7:0] v;
  reg        x, p, q;
  reg  [3:0] m;
  integer    i;

  // 待ち手 (1 プロセス)
  initial begin
    #1;
    @(a + b);       $display("%0t [1] a+b changed: a=%0d b=%0d sum=%0d", $time, a, b, a + b);
    @(a + b);       $display("%0t [2] a+b changed: a=%0d b=%0d sum=%0d", $time, a, b, a + b);
    @(posedge v[2]); $display("%0t [3] posedge v[2]: v=%b", $time, v);
    i = 5;
    @(posedge v[i]); $display("%0t [4] posedge v[i] (i=%0d): v=%b", $time, i, v);
    @(a or b);       $display("%0t [5] a or b: a=%0d b=%0d", $time, a, b);
    @(a, b);         $display("%0t [6] a, b: a=%0d b=%0d", $time, a, b);
    @(negedge x);    $display("%0t [7] negedge x: x=%b", $time, x);
    @(posedge p or negedge q); $display("%0t [8] posedge p or negedge q: p=%b q=%b", $time, p, q);
    @(posedge p or negedge q); $display("%0t [9] posedge p or negedge q: p=%b q=%b", $time, p, q);
    @(posedge m);    $display("%0t [10] posedge m (lsb): m=%b", $time, m);
    @(posedge x);    $display("%0t [11] posedge x (0->x): x=%b", $time, x);
    @(posedge x);    $display("%0t [12] posedge x (x->1): x=%b", $time, x);
    @(negedge x);    $display("%0t [13] negedge x (1->z): x=%b", $time, x);
    #5 $finish;
  end

  // 刺激 (1 プロセス、表示しない)
  initial begin
    a = 4'd1; b = 4'd2; v = 8'h00; x = 1'b1; p = 1'b0; q = 1'b1; m = 4'b0000;
    #10  a = 4'd3;                 // [1] 3+2
    #10  b = 4'd0;                 // [2] 3+0
    #10  v = 8'b0000_0001;         // v[2] は変わらない (起きない)
    #10  v = 8'b0000_0101;         // [3] v[2] 0->1
    #10  v = 8'b0000_0001;         // v[5] は 0 のまま
    #10  v = 8'b0010_0001;         // [4] v[5] 0->1
    #10  b = 4'd7;                 // [5]
    #10  a = 4'd9;                 // [6]
    #10  x = 1'b0;                 // [7] negedge
    #10  q = 1'b0;                 // [8] negedge q
    #10  q = 1'b1;                 // q の posedge (起きない)
    #10  p = 1'b1;                 // [9] posedge p
    #10  m = 4'b0010;              // 最下位ビットは 0 のまま (起きない)
    #10  m = 4'b0011;              // [10] 最下位ビット 0->1
    #10  x = 1'bx;                 // [11] 0->x は posedge
    #10  x = 1'b1;                 // [12] x->1 は posedge
    #10  x = 1'bz;                 // [13] 1->z は negedge
  end
endmodule
