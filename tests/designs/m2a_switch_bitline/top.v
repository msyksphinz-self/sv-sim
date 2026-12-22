// m2a_switch_bitline -- プリチャージのビット線。trireg の代わりに、pull の強さの保持回路 (not 2 個) を付ける。
// plan §4.9、plan-review の E-9 の形。IEEE 1800-2023 §28.8、§28.13、§28.12。
// 表示: `B` の行は 4 値 (%b)、`V` の行は強度 (%v)。強度の書式や細部だけの違いを 4 値の違いと分けて見るため、行を分ける。
// 競合なし: 1 つの initial が入力を変え、#1 後に表示する。
`timescale 1ns/1ns

module top;
  reg pcb, wl, data;
  supply1 vdd; supply0 gnd;
  wire bl, blb, n;
  tranif0 (vdd, bl, pcb);
  tranif1 (bl, n, wl); tranif1 (n, gnd, data);
  not (blb, bl); not (pull0, pull1) (bl, blb);   // 保持回路

  task show;
    begin
      $display("%0t B pcb=%b wl=%b data=%b bl=%b blb=%b n=%b", $time, pcb, wl, data, bl, blb, n);
      $display("%0t V pcb=%b wl=%b data=%b bl=%v blb=%v n=%v", $time, pcb, wl, data, bl, blb, n);
    end
  endtask

  // 時刻の上限 (下の initial が終わらない場合の備え。0 遅延の発振は止められない)
  initial #1000 $finish;

  initial begin
    pcb = 1'b1; wl = 1'b0; data = 1'b0; #1; show;   // 電源投入時の x
    pcb = 1'b0; #1; show;                           // プリチャージ
    pcb = 1'b1; #1; show;                           // 保持
    wl = 1'b1; #1; show;                            // data = 0: 放電しない
    wl = 1'b0; #1; show;
    data = 1'b1; #1; show;
    wl = 1'b1; #1; show;                            // 放電
    wl = 1'b0; #1; show;                            // 0 を保持
    data = 1'b0; #1; show;
    pcb = 1'b0; #1; show;                           // もう一度プリチャージ
    pcb = 1'b1; #1; show;
    #1; $finish;
  end
endmodule
