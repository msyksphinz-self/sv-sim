// m2a_i2c_open_drain -- I2C 風の open-drain バス。SDA に (strong0, highz1) の連続代入が 4 つ
// (マスタ 3 つ + スレーブ 1 つ)、SCL に 1 つ、両方に pullup。START/STOP の検出、アドレスの一致と ACK、
// 不一致の NACK、2 つのマスタのアービトレーション (どれかが 0 なら 0)、3 つ目のドライバの衝突と解放。
// VCD を比べる (値は 0/1 だけ。曖昧な強度の値は出さない)。
// M2a 必須項目 (1)。M2-TC44 の形の拡張。
// IEEE 1800-2023: §28.11 (強度)、§28.12 (強度の組み合わせ: St0 + Pu1 = St0、HiZ + Pu1 = Pu1)、
// §28.10 (pullup)、§10.3.4 (連続代入の駆動強度)、§6.6.1 (wire の多重ドライバ)、§23.3.3 (inout ポート)。
// 競合なし: 周期 10 の SCL。マスタは SCL が低い T+2 に SDA を変え、T+5 に SCL を上げ、T+7 に標本をとって
// 表示し、T+10 に SCL を下げる。スレーブは SCL の立ち上がりで標本をとり (SDA は T+2 から安定)、
// SCL の立ち下がりで ACK を出す/外す (表示は T+7 だけ)。表示は top の 1 つの initial からだけ。
`timescale 1ns/1ns

module i2c_slave #(parameter [6:0] ADDR = 7'h2A) (inout scl, inout sda);
  reg       sda_o;     // 1 = 解放 (open drain)
  reg       active;    // START から STOP まで
  reg       first;     // 次の 1 バイトがアドレス
  reg       selected;  // アドレスが一致した
  reg [3:0] bitcnt;
  reg [7:0] shreg;
  reg [7:0] last_byte;
  reg [3:0] nbytes;

  assign (strong0, highz1) sda = sda_o;

  initial begin
    sda_o = 1'b1; active = 1'b0; first = 1'b0; selected = 1'b0;
    bitcnt = 4'd0; shreg = 8'h00; last_byte = 8'h00; nbytes = 4'd0;
  end

  // START: SCL が高い間に SDA が下がる
  always @(negedge sda)
    if (scl === 1'b1) begin
      active = 1'b1; first = 1'b1; selected = 1'b0; bitcnt = 4'd0;
    end

  // STOP: SCL が高い間に SDA が上がる
  always @(posedge sda)
    if (scl === 1'b1)
      active = 1'b0;

  always @(posedge scl)
    if (active) begin
      if (bitcnt < 4'd8) begin
        shreg  = {shreg[6:0], sda};
        bitcnt = bitcnt + 4'd1;
      end else begin
        // 9 番目のクロック (ACK のビット)
        bitcnt = 4'd0;
        if (first) begin
          selected = (shreg[7:1] == ADDR);
          first    = 1'b0;
        end else if (selected) begin
          last_byte = shreg;
          nbytes    = nbytes + 4'd1;
        end
      end
    end

  always @(negedge scl)
    if (active && bitcnt == 4'd8 && (first ? (shreg[7:1] == ADDR) : selected))
      sda_o = 1'b0;   // ACK
    else
      sda_o = 1'b1;
endmodule

module top;
  wire scl, sda;
  reg  m0_scl;                 // マスタ 0 だけが SCL を駆動する
  reg  m0_sda, m1_sda, m2_sda; // 1 = 解放
  reg  lost0, lost1;
  reg  rb;
  integer nbit;

  assign (strong0, highz1) scl = m0_scl;
  assign (strong0, highz1) sda = m0_sda;
  assign (strong0, highz1) sda = m1_sda;
  assign (strong0, highz1) sda = m2_sda;
  pullup (scl);
  pullup (sda);

  i2c_slave #(7'h2A) u_slave (.scl(scl), .sda(sda));

  initial begin
    $dumpfile("dump.vcd");
    $dumpvars(1, top);
  end

  // 1 ビット: SCL が低い時刻 T に呼ぶ。T+10 (SCL が低い) に戻る。
  // arb = 1 のとき、1 を送って 0 を読んだマスタはアービトレーションに負ける (以後は解放)。
  task clk_bit(input b0, input b1, input arb, output bus_bit);
    begin
      #2 m0_sda = lost0 ? 1'b1 : b0;
         m1_sda = lost1 ? 1'b1 : b1;
      #3 m0_scl = 1'b1;
      #2 bus_bit = sda;
         $display("%0t bit%0d scl=%b sda=%b m0=%b m1=%b", $time, nbit, scl, sda, m0_sda, m1_sda);
         if (arb && !lost0 && b0 && sda === 1'b0) lost0 = 1'b1;
         if (arb && !lost1 && b1 && sda === 1'b0) lost1 = 1'b1;
         nbit = nbit + 1;
      #3 m0_scl = 1'b0;
    end
  endtask

  // START: SCL と SDA が高い状態から。SCL が低い状態で戻る。
  task start_cond(input use0, input use1);
    begin
      lost0 = !use0; lost1 = !use1;
      #2 if (use0) m0_sda = 1'b0;
         if (use1) m1_sda = 1'b0;
      #1 $display("%0t START scl=%b sda=%b active=%b", $time, scl, sda, u_slave.active);
      #2 m0_scl = 1'b0;
      nbit = 0;
    end
  endtask

  // STOP: SCL が低い状態から。勝ったマスタ 0 だけが SDA を下げてから解放する。
  task stop_cond;
    begin
      #2 m0_sda = 1'b0; m1_sda = 1'b1;
      #3 m0_scl = 1'b1;
      #2 m0_sda = 1'b1;
      #1 $display("%0t STOP scl=%b sda=%b active=%b", $time, scl, sda, u_slave.active);
      #2;
    end
  endtask

  task send_byte(input [7:0] d0, input [7:0] d1);
    integer i;
    begin
      for (i = 7; i >= 0; i = i - 1)
        clk_bit(d0[i], d1[i], 1'b1, rb);
      clk_bit(1'b1, 1'b1, 1'b0, rb);   // マスタは解放し、スレーブの ACK を読む
      $display("%0t byte m0=%h m1=%h ack=%b lost0=%b lost1=%b", $time, d0, d1, ~rb, lost0, lost1);
    end
  endtask

  initial begin
    m0_scl = 1'b1; m0_sda = 1'b1; m1_sda = 1'b1; m2_sda = 1'b1;
    lost0 = 1'b0; lost1 = 1'b0; rb = 1'b1; nbit = 0;
    #1 $display("%0t idle scl=%b sda=%b", $time, scl, sda);
    #9;

    // (A) マスタ 0 だけ: アドレス 0x2A 書き込み (0x54) + データ 0xA5、両方 ACK
    start_cond(1'b1, 1'b0);
    send_byte(8'h54, 8'hFF);
    send_byte(8'hA5, 8'hFF);
    stop_cond;
    $display("%0t A: selected=%b last_byte=%h nbytes=%0d", $time, u_slave.selected, u_slave.last_byte, u_slave.nbytes);
    #10;

    // (B) 2 つのマスタが同時に START。マスタ 0 は 0x2A (0101010_0)、マスタ 1 は 0x2C (0101100_0)。
    //     MSB から 5 番目のビット (bit4) でマスタ 1 が 1、マスタ 0 が 0 を送り、マスタ 1 が負ける。
    start_cond(1'b1, 1'b1);
    send_byte(8'h54, 8'h58);
    send_byte(8'h3C, 8'hFF);
    stop_cond;
    $display("%0t B: selected=%b last_byte=%h nbytes=%0d", $time, u_slave.selected, u_slave.last_byte, u_slave.nbytes);
    #10;

    // (C) アドレス不一致 (0x11): NACK (SDA は pullup で 1)
    start_cond(1'b1, 1'b0);
    send_byte(8'h22, 8'hFF);
    stop_cond;
    $display("%0t C: selected=%b last_byte=%h nbytes=%0d", $time, u_slave.selected, u_slave.last_byte, u_slave.nbytes);
    #10;

    // (D) 3 つ目のドライバの衝突と解放 (SCL は高いまま。SDA の変化は START/STOP に見えるので
    //     スレーブの active も表示する)
    m2_sda = 1'b0;
    #1 $display("%0t D: m2 low  sda=%b active=%b", $time, sda, u_slave.active);
    m0_sda = 1'b0;
    #1 $display("%0t D: m0+m2 low sda=%b", $time, sda);
    m2_sda = 1'b1;
    #1 $display("%0t D: m0 low  sda=%b", $time, sda);
    m0_sda = 1'b1;
    #1 $display("%0t D: released sda=%b active=%b", $time, sda, u_slave.active);
    #5 $finish;
  end
endmodule
