// m2a_switch_sram -- 6T の SRAM セル 2 個を 1 組のビット線に付ける。インバータは rtranif (supply -> pull) なので、
// strong の書き込みが勝つ。ビット線は wire なので、プリチャージの後は z に戻り、読み出しでセルの値 (pull) が出る。
// plan §4.9、plan-review の E-7。IEEE 1800-2023 §28.8、§28.13、§28.14 (Table 28-8)、§28.6。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg pcb, we, dw, dwb, wl0, wl1;
  supply1 vdd; supply0 gnd;
  wire bl, blb;
  tranif0 (vdd, bl, pcb); tranif0 (vdd, blb, pcb); tranif0 (bl, blb, pcb);  // プリチャージと等化
  bufif1 (bl, dw, we); bufif1 (blb, dwb, we);                               // 書き込み

  wire q0, qb0;
  rtranif0 (vdd, q0, qb0); rtranif1 (gnd, q0, qb0);
  rtranif0 (vdd, qb0, q0); rtranif1 (gnd, qb0, q0);
  tranif1 (bl, q0, wl0); tranif1 (blb, qb0, wl0);
  wire q1, qb1;
  rtranif0 (vdd, q1, qb1); rtranif1 (gnd, q1, qb1);
  rtranif0 (vdd, qb1, q1); rtranif1 (gnd, qb1, q1);
  tranif1 (bl, q1, wl1); tranif1 (blb, qb1, wl1);

  task show;
    begin
      $display("%0t B pcb=%b we=%b wl=%b%b bl=%b blb=%b q0=%b qb0=%b q1=%b qb1=%b", $time, pcb, we, wl0, wl1,
               bl, blb, q0, qb0, q1, qb1);
      $display("%0t V pcb=%b we=%b wl=%b%b bl=%v blb=%v q0=%v qb0=%v q1=%v qb1=%v", $time, pcb, we, wl0, wl1,
               bl, blb, q0, qb0, q1, qb1);
    end
  endtask

  // 時刻の上限 (下の initial が終わらない場合の備え。0 遅延の発振は止められない)
  initial #1000 $finish;

  initial begin
    pcb = 1'b1; we = 1'b0; dw = 1'b0; dwb = 1'b1; wl0 = 1'b0; wl1 = 1'b0; #1; show;  // 電源投入時の x
    // セル 0 に 1
    we = 1'b1; dw = 1'b1; dwb = 1'b0; #1; show;
    wl0 = 1'b1; #1; show;
    wl0 = 1'b0; #1; show;
    // セル 1 に 0
    dw = 1'b0; dwb = 1'b1; #1; show;
    wl1 = 1'b1; #1; show;
    wl1 = 1'b0; #1; show;
    we = 1'b0; #1; show;
    // プリチャージ -> セル 0 の読み出し -> セル 1 の読み出し
    pcb = 1'b0; #1; show;
    pcb = 1'b1; #1; show;
    wl0 = 1'b1; #1; show;
    wl0 = 1'b0; #1; show;
    pcb = 1'b0; #1; show;
    pcb = 1'b1; #1; show;
    wl1 = 1'b1; #1; show;
    wl1 = 1'b0; #1; show;
    // セル 0 に反転の書き込み、読み出し
    we = 1'b1; dw = 1'b0; dwb = 1'b1; #1; show;
    wl0 = 1'b1; #1; show;
    wl0 = 1'b0; #1; show;
    we = 1'b0; #1; show;
    wl0 = 1'b1; #1; show;
    wl0 = 1'b0; #1; show;
    #1; $finish;
  end
endmodule
