// m2a_inertial_delay -- 遅延の慣性 (ネットの遅延は Icarus 12 が未対応なので m2a_net_delay に分けた):
//   (1) 遅延より短いパルスは消え、長いパルスは通る (buf #4 と assign #4。幅 2 と幅 5。幅 = 遅延ちょうどは使わない)
//   (2) 連続代入の 2 段 (assign #2 の先に assign #3: 計 5。m2a_net_delay の nd と同じ時刻になる形)
//   (3) 予約中と同じ値の再評価は予約を動かさない (assign #5 と or #5。V-115)、予約の取り消し
//   (4) ベクタの連続代入の遅延 #(2,3,4) の選び方 (0 を含まない値へは rise、全部 0 へは fall、全部 z へは turnoff。V-99)
// 出力は $monitor (時刻 9 から) で見る。慣性の細部は V-99/V-115 の暫定に依るので、この 1 本にまとめる (test-plan §8.1 の 8)。
// M2a 必須項目 (12)。M2-TC48 の y2・yo・v。
// IEEE 1800-2023: §10.3.3 (連続代入の遅延)、§28.16 (慣性遅延、Table 28-9)。
// 競合なし: 刺激は 1 つの initial、表示は $monitor だけ (時刻ごとに 1 行)。
`timescale 1ns/1ns

module top;
  reg p, q, x1, x2;
  reg [3:0] s;

  wire y2, ya;
  buf #4 g2 (y2, p);
  assign #4 ya = p;

  wire n1, ns;
  assign #2 n1 = q;
  assign #3 ns = n1;

  wire yo, gy;
  assign #5 yo = x1 | x2;
  or #5 go (gy, x1, x2);

  wire [3:0] v;
  assign #(2,3,4) v = s;

  initial begin
    p = 1'b0; q = 1'b0; x1 = 1'b0; x2 = 1'b0; s = 4'b0000;
    #9 $monitor("%0t p=%b q=%b x=%b%b s=%b | y2=%b ya=%b ns=%b yo=%b gy=%b v=%b",
                $time, p, q, x1, x2, s, y2, ya, ns, yo, gy, v);
    // (1) パルス
    #1  p = 1'b1;      // 10
    #2  p = 1'b0;      // 12: 幅 2 < 4 → y2/ya は変わらない
    #8  p = 1'b1;      // 20
    #5  p = 1'b0;      // 25: 幅 5 > 4 → y2/ya は 24 に 1、29 に 0
    // (2) 2 段の連続代入
    #15 q = 1'b1;      // 40: ns は 40 + 2 + 3 = 45 に 1
    #10 q = 1'b0;      // 50: ns は 55 に 0
    // (3) 予約中と同じ値
    #20 x1 = 1'b1;     // 70: yo/gy は 75 に 1 を予約
    #2  x2 = 1'b1;     // 72: 再評価の値 1 は予約中と同じ → 予約を動かさない (77 にしない)
    #8  x1 = 1'b0;     // 80: x1 と x2 を同じ時刻に 0 → 85 に 0 を予約
        x2 = 1'b0;
    #2  x1 = 1'b1;     // 82: 値 1 は今の出力と同じ → 予約を取り消し、予約しない (85 の変化は起きない)
    #8  x1 = 1'b0;     // 90: 95 に 0
    // (4) ベクタの遅延
    #10 s = 4'b0001;   // 100: rise 2 → 102
    #10 s = 4'b0000;   // 110: fall 3 → 113
    #10 s = 4'bzzzz;   // 120: turnoff 4 → 124
    #10 s = 4'b0x01;   // 130: x を含む → rise 2 → 132
    #10 s = 4'b0000;   // 140: fall 3 → 143
    #10 $finish;       // 150
  end
endmodule
