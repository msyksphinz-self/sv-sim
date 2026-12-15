// m2a_gates_all -- 全 n 入力ゲート (and/nand/or/nor/xor/xnor) の 2 入力の全 16 通りと 3 入力の全 64 通り
// ({0,1,x,z}。z の入力は x とみなす)、4 入力、buf/not の複数出力 (入力 0/1/x/z)、入力が式・ビット選択のゲート、
// 出力がベクタのネットのビット選択のゲート、名前つき/名前なしのインスタンス。遅延なし。
// M2a 必須項目 (10)。
// IEEE 1800-2023: §28.4 (and/nand/or/nor/xor/xnor、Table 28-3)、§28.5 (buf/not、Table 28-4)、
// §28.3 (ゲートの宣言、端子の並び)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg a, b, c, d;
  reg [3:0] v;

  // 2 入力
  wire y_and2, y_nand2, y_or2, y_nor2, y_xor2, y_xnor2;
  and  g_and2  (y_and2,  a, b);
  nand g_nand2 (y_nand2, a, b);
  or   g_or2   (y_or2,   a, b);
  nor  g_nor2  (y_nor2,  a, b);
  xor  g_xor2  (y_xor2,  a, b);
  xnor g_xnor2 (y_xnor2, a, b);

  // 3 入力 (名前なし)
  wire y_and3, y_nand3, y_or3, y_nor3, y_xor3, y_xnor3;
  and  (y_and3,  a, b, c);
  nand (y_nand3, a, b, c);
  or   (y_or3,   a, b, c);
  nor  (y_nor3,  a, b, c);
  xor  (y_xor3,  a, b, c);
  xnor (y_xnor3, a, b, c);

  // 4 入力、1 つの宣言に 2 つのインスタンス
  wire y_and4, y_xor4, y_or4a, y_or4b;
  and g_and4 (y_and4, a, b, c, d);
  xor g_xor4 (y_xor4, a, b, c, d);
  or  g_or4a (y_or4a, a, b, c, d), g_or4b (y_or4b, v[0], v[1], v[2], v[3]);

  // buf/not の複数出力
  wire b_o1, b_o2, b_o3, n_o1, n_o2;
  buf g_buf (b_o1, b_o2, b_o3, a);
  not g_not (n_o1, n_o2, a);

  // 入力が式・ビット選択、出力がベクタのネットのビット選択
  wire [3:0] yv;
  and  (yv[0], v[0], v[1]);
  or   (yv[1], v[2], a & b);
  xor  (yv[2], v[3], ^v[2:0]);
  not  (yv[3], v == 4'b1111);

  function v4(input [1:0] k);
    case (k)
      2'd0: v4 = 1'b0;
      2'd1: v4 = 1'b1;
      2'd2: v4 = 1'bx;
      default: v4 = 1'bz;
    endcase
  endfunction

  integer i;

  initial begin
    a = 1'b0; b = 1'b0; c = 1'b0; d = 1'b0; v = 4'b0000;

    // 2 入力の全 16 通り
    for (i = 0; i < 16; i = i + 1) begin
      a = v4(i / 4); b = v4(i % 4);
      #1 $display("%0t 2in a=%b b=%b and=%b nand=%b or=%b nor=%b xor=%b xnor=%b",
                  $time, a, b, y_and2, y_nand2, y_or2, y_nor2, y_xor2, y_xnor2);
    end

    // 3 入力の全 64 通り
    for (i = 0; i < 64; i = i + 1) begin
      a = v4(i / 16); b = v4((i / 4) % 4); c = v4(i % 4);
      #1 $display("%0t 3in abc=%b%b%b and=%b nand=%b or=%b nor=%b xor=%b xnor=%b",
                  $time, a, b, c, y_and3, y_nand3, y_or3, y_nor3, y_xor3, y_xnor3);
    end

    // 4 入力 (一部)
    a = 1'b1; b = 1'b1; c = 1'b1; d = 1'b1;
    #1 $display("%0t 4in abcd=%b%b%b%b and=%b xor=%b or=%b", $time, a, b, c, d, y_and4, y_xor4, y_or4a);
    d = 1'b0;
    #1 $display("%0t 4in abcd=%b%b%b%b and=%b xor=%b or=%b", $time, a, b, c, d, y_and4, y_xor4, y_or4a);
    a = 1'b0; b = 1'b0; c = 1'b0; d = 1'bz;
    #1 $display("%0t 4in abcd=%b%b%b%b and=%b xor=%b or=%b", $time, a, b, c, d, y_and4, y_xor4, y_or4a);
    d = 1'b0;
    #1 $display("%0t 4in abcd=%b%b%b%b and=%b xor=%b or=%b", $time, a, b, c, d, y_and4, y_xor4, y_or4a);

    // buf/not の複数出力
    for (i = 0; i < 4; i = i + 1) begin
      a = v4(i);
      #1 $display("%0t buf a=%b buf=%b%b%b not=%b%b", $time, a, b_o1, b_o2, b_o3, n_o1, n_o2);
    end

    // 式・ビット選択の入力
    a = 1'b1; b = 1'b1;
    v = 4'b0000;
    #1 $display("%0t vec v=%b yv=%b or4b=%b", $time, v, yv, y_or4b);
    v = 4'b0011;
    #1 $display("%0t vec v=%b yv=%b or4b=%b", $time, v, yv, y_or4b);
    v = 4'b1111;
    #1 $display("%0t vec v=%b yv=%b or4b=%b", $time, v, yv, y_or4b);
    b = 1'b0; v = 4'b1x00;
    #1 $display("%0t vec v=%b yv=%b or4b=%b", $time, v, yv, y_or4b);
    v = 4'bz000;
    #1 $display("%0t vec v=%b yv=%b or4b=%b", $time, v, yv, y_or4b);
    #1 $finish;
  end
endmodule
