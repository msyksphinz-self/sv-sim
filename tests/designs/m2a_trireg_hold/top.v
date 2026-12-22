// m2a_trireg_hold -- trireg の電荷保持 (減衰なし): 駆動されている間はドライバの値、全ドライバが z になると
// 直前の値を保つ。初期値 (一度も駆動されない) は x、x を駆動してから解放すると x を保つ。
// 電荷強度 small/medium/large の 3 種、ベクタの trireg (ビットごとに保持)、bufif1 と assign の 2 つのドライバ、
// trireg を読むゲート (保持の値が伝わる)。値は %b だけで見る (保持の強度の %v は m2a_trireg_strength)。
// M2a 必須項目 (6)。M2-TC46 の 5。
// IEEE 1800-2023: §6.6.4 (trireg)、§28.15.2 (電荷保持の状態)、§28.11 (電荷強度 small/medium/large)。
// 減衰 (trireg の遅延の 3 つ目) は使わない (V-84)。
// 期待値は expected.svsim.txt (Icarus 12 は trireg に未対応)。各行の根拠は docs/milestones/M2/plan.md §4.7 の規則:
//   D = 駆動の解決 d が HiZ を含まない → 値は d、H = d が HiZ → 直前の値を保つ、X = 初期値は x で保持の状態から始まる。
//   tm_n は §3.6 の gate_buf (not)。行の番号は時刻。書いていないネットは前の行と同じ状態 (H なら同じ値)。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg d, en, d2, en2;
  reg [3:0] dv;
  reg [3:0] env;

  trireg         tm;   assign tm = en ? d : 1'bz;
  trireg (small) tsm;  assign tsm = en ? d : 1'bz;
  trireg (large) tlg;  bufif1 (tlg, d, en);
  trireg         tnv;  assign tnv = en2 ? d2 : 1'bz;   // en2 は最初 0: 一度も駆動されない間は x
  trireg [3:0]   tv;
  assign tv[0] = env[0] ? dv[0] : 1'bz;
  assign tv[1] = env[1] ? dv[1] : 1'bz;
  assign tv[2] = env[2] ? dv[2] : 1'bz;
  assign tv[3] = env[3] ? dv[3] : 1'bz;
  // 2 つのドライバ: どちらかが駆動していれば駆動の状態
  trireg t2;
  assign t2 = en ? d : 1'bz;
  bufif1 (t2, d2, en2);
  // 保持の値を読むゲート
  wire tm_n;
  not (tm_n, tm);

  task show;
    $display("%0t d=%b en=%b d2=%b en2=%b dv=%b env=%b | tm=%b tsm=%b tlg=%b tnv=%b tv=%b t2=%b tm_n=%b",
             $time, d, en, d2, en2, dv, env, tm, tsm, tlg, tnv, tv, t2, tm_n);
  endtask

  initial begin
    d = 1'b0; en = 1'b0; d2 = 1'b0; en2 = 1'b0; dv = 4'b0000; env = 4'b0000;
    #1 show;                                // 1: 全部 x (X)、tm_n = x
    d = 1'b1; en = 1'b1;
    #1 show;                                // 2: tm/tsm/tlg/t2 = 1 (D)、tm_n = 0、tnv と tv は x のまま (X)
    en = 1'b0;
    #1 show;                                // 3: 1 を保つ (H)
    d = 1'b0;
    #1 show;                                // 4: d が変わっても 1 (H)
    en = 1'b1;
    #1 show;                                // 5: 0 (D)、tm_n = 1
    en = 1'b0;
    #1 show;                                // 6: 0 (H)
    #5 show;                                // 11: 時間が経っても 0 (H、減衰なし)
    d = 1'bx; en = 1'b1;
    #1 show;                                // 12: x を駆動 (D)、tm_n = x
    en = 1'b0;
    #1 show;                                // 13: x を保つ (H)
    d = 1'b1; en = 1'b1;
    #1 show;                                // 14: 1 (D)、tm_n = 0
    en = 1'b0;
    #1 show;                                // 15: 1 (H)

    // ベクタ: ビットごとに駆動と保持
    dv = 4'b1010; env = 4'b1111;
    #1 show;                                // 16: tv = 1010 (全ビット D)
    env = 4'b0011; dv = 4'b0101;            // 上位 2 ビットは保持 (10)、下位 2 ビットは駆動 (01)
    #1 show;                                // 17: tv = 1001 (H と D はビットごと)
    env = 4'b0000; dv = 4'b1111;            // 全部保持: 1001
    #1 show;                                // 18: tv = 1001 (H)

    // 2 つのドライバ: en=0 でも en2=1 なら駆動の状態
    d = 1'b0; en = 1'b1; d2 = 1'b0; en2 = 1'b1;
    #1 show;                                // 19: t2 = 0 (両方 0、D)、tm/tsm/tlg/tnv = 0 (D)、tm_n = 1
    en = 1'b0; d2 = 1'b1;
    #1 show;                                // 20: t2 = 1 (bufif1 だけ、D)、tnv = 1 (D)、tm/tsm/tlg は 0 (H)
    en2 = 1'b0;
    #1 show;                                // 21: t2 = 1、tnv = 1 (H)
    #1 $finish;
  end
endmodule
