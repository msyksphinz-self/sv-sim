// m2a_gate_delays -- ゲートの遅延: 1 つ (#d)、2 つ (rise, fall)、3 つ (rise, fall, turnoff)、min:typ:max (typ を使う)、
// 複数出力の buf の遅延。0/1/x/z への遷移ごとの遅延の選び方 (Table 28-9: 0 へは fall、1 へは rise、z へは turnoff
// (無ければ rise と fall の小さい方)、x へは最小)。入力は遅延より十分長い間隔 (10) で変える (慣性は m2a_inertial_delay)。
// 出力は $monitor (時刻 9 から) と VCD で見る。bufif の制御は 0/1 だけ (L/H への遷移は使わない、V-101)。
// M2a 必須項目 (11)。M2-TC48 の g1・g3。
// IEEE 1800-2023: §28.16 (ゲートとネットの遅延、Table 28-9)、§28.16.1 (min:typ:max)、§28.3.4 (ゲートの遅延の指定)。
// 競合なし: 刺激は 1 つの initial、表示は $monitor だけ (時刻ごとに 1 行)。同じ時刻に変わる出力は 1 行にまとまる。
`timescale 1ns/1ns

module top;
  reg a, b, c, d, en;
  wire y1, y2, y3, y4, y5, y6a, y6b, y7, y8;

  and    #(2,3)             g1 (y1, a, b);
  nand   #4                 g2 (y2, a, b);
  bufif1 #(1,2,3)           g3 (y3, d, en);
  notif0 #(4,5,6)           g4 (y4, d, en);
  or     #(1:2:3, 4:5:6)    g5 (y5, a, c);     // typ: rise 2、fall 5
  buf    #(3,1)             g6 (y6a, y6b, c);
  bufif0 #(2,4)             g7 (y7, d, en);    // turnoff なし: z へは min(2, 4) = 2
  xor    #(1,2)             g8 (y8, a, c);

  initial begin
    $dumpfile("dump.vcd");
    $dumpvars(1, top);
  end

  initial begin
    a = 1'b0; b = 1'b0; c = 1'b0; d = 1'b1; en = 1'b0;
    #9 $monitor("%0t a=%b b=%b c=%b d=%b en=%b | y1=%b y2=%b y3=%b y4=%b y5=%b y6=%b%b y7=%b y8=%b",
                $time, a, b, c, d, en, y1, y2, y3, y4, y5, y6a, y6b, y7, y8);
    #1  a = 1'b1;     // 10: y1 は 0 のまま、y2 は 1 のまま、y5 → 1 (rise 2)、y8 → 1 (rise 1)
    #10 b = 1'b1;     // 20: y1 → 1 (rise 2)、y2 → 0 (4)
    #10 b = 1'b0;     // 30: y1 → 0 (fall 3)、y2 → 1 (4)
    #10 b = 1'bx;     // 40: y1 → x (min 2)、y2 → x (4)
    #10 b = 1'b0;     // 50: y1 → 0 (fall 3)、y2 → 1 (4)
    #10 en = 1'b1;    // 60: y3 z → 1 (rise 1)、y4 0 → z (turnoff 6)、y7 1 → z (min 2)
    #10 d = 1'b0;     // 70: y3 → 0 (fall 2)
    #10 d = 1'bx;     // 80: y3 → x (min 1)
    #10 en = 1'b0;    // 90: y3 → z (turnoff 3)、y4 → x (min 4)、y7 → x (min 2)
    #10 c = 1'b1;     // 100: y5 1 のまま、y6 → 1 (rise 3)、y8 → 0 (fall 2)
    #10 c = 1'bx;     // 110: y6 → x (min 1)、y8 → x (min 1)
    #10 c = 1'b0;     // 120: y6 → 0 (fall 1)、y8 → 1 (rise 1)
    #10 a = 1'b0;     // 130: y5 → 0 (fall 5)、y8 → 0 (fall 2)
    #10 $finish;      // 140
  end
endmodule
