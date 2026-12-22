// m2a_net_delay -- ネットの遅延 (m2a_inertial_delay から分けた。Icarus 12 はネットの遅延に未対応):
//   np: wire #4 に遅延なしの連続代入。短いパルス (幅 2) は消え、長いパルス (幅 5) は通る
//   nw: wire #4 の 0 → 1 と 1 → 0
//   nd: wire #3 に assign #2。遅延は足し合わさって 5 (V-100)
// Icarus で動く同じ動作の形 (assign #4、assign #2 と assign #3 の 2 段) は m2a_inertial_delay の ya・ns。
// 出力は $monitor (時刻 9 から) で見る。
// M2a 必須項目 (12)。M2-TC48 の nd。
// IEEE 1800-2023: §6.7.1 (ネットの遅延)、§10.3.3 (連続代入の遅延)、§28.16 (慣性遅延、Table 28-9)。
// 期待値は expected.svsim.txt。根拠 (docs/milestones/M2/plan.md の節番号) は刺激の行のコメント。
//   P = §4.11 の「ネットの遅延」(単位の解決の結果をネットの遅延で予約してからメンバに書く)、
//   I = §4.11 の慣性遅延の 2 (新しい値で予約を取り消し、今の出力と違えば予約し直す)、
//   M = §21.2.3 ($monitor は引数が変わった時刻の終わりに 1 行。刺激の変化も 1 行になる)。
// 競合なし: 刺激は 1 つの initial、表示は $monitor だけ (時刻ごとに 1 行)。
`timescale 1ns/1ns

module top;
  reg p, q;

  wire #4 np; assign np = p;
  wire #4 nw; assign nw = q;
  wire #3 nd; assign #2 nd = q;

  initial begin
    p = 1'b0; q = 1'b0;
    #9 $monitor("%0t p=%b q=%b | np=%b nw=%b nd=%b", $time, p, q, np, nw, nd);
                       //  9: 全部 0 に落ち着いている (np/nw は 4、nd は 2 + 3 = 5 に 0。P)
    #1  p = 1'b1;      // 10: np は 14 に 1 を予約 (P)
    #2  p = 1'b0;      // 12: 予約を取り消す。0 は今の出力と同じなので予約しない (I)。14 の行は出ない
    #8  p = 1'b1;      // 20: np は 24 に 1 (P)
    #5  p = 1'b0;      // 25: np は 29 に 0 (P)
    #15 q = 1'b1;      // 40: nw は 44 に 1 (P)、nd は 40 + 2 + 3 = 45 に 1 (P、V-100)
    #10 q = 1'b0;      // 50: nw は 54 に 0 (P)、nd は 55 に 0 (P、V-100)
    #10 $finish;       // 60
  end
endmodule
