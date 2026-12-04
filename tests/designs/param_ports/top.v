// param_ports -- パラメータの上書き (位置指定 #(..)、名前指定 #(.N(..))、既定値のまま)、本体で宣言した
// parameter の上書き、パラメータから作る localparam と $clog2、位置指定と名前指定のポート接続、
// 未接続のポート、ポート幅の不一致 (広いものを狭い入力に、狭いものを広い入力に、狭い出力へ)。
// IEEE 1800-2023: §23.2.2 (ポート宣言)、§23.3.2 (位置・名前の接続)、§23.3.3 (ポート接続の規則、
// 幅の違いは代入と同じく切り詰め・0 拡張)、§23.10.2 (#(...) によるパラメータの上書き)、
// §6.20.2 (parameter)、§6.20.4 (localparam)、§20.8.1 ($clog2)。
// 避けるもの (plan §12): 符号付きのポートの幅の不一致 (V-30)。defparam は M1 で「構文のみ」なので使わない。
// 競合なし: 各インスタンスの表示は ID パラメータで時刻をずらす。入力は TB の 1 プロセスが変え、#1 後に読む。
`timescale 1ns/1ns

// ANSI ヘッダのパラメータ
module scaler #(
  parameter W     = 4,
  parameter [7:0] K = 8'd3,
  parameter ID    = 0
) (
  input  [W-1:0]   a,
  output [W+7:0]   y,
  output [W-1:0]   a_echo
);
  localparam LOGW = $clog2(W);
  localparam YW   = W + 8;
  assign y      = a * K;
  assign a_echo = a;
  initial #(100 + ID) $display("%m: W=%0d K=%0d LOGW=%0d YW=%0d", W, K, LOGW, YW);
endmodule

// 本体で宣言した parameter (非 ANSI のポート)
module packer (lo, hi, out);
  parameter LW = 2;
  parameter HW = 3;
  parameter ID = 10;
  localparam OW = LW + HW;
  input  [LW-1:0] lo;
  input  [HW-1:0] hi;
  output [OW-1:0] out;
  assign out = {hi, lo};
  initial #(100 + ID) $display("%m: LW=%0d HW=%0d OW=%0d", LW, HW, OW);
endmodule

module top;
  reg  [3:0]  a4;
  reg  [15:0] a16;
  wire [11:0] y_def;
  wire [15:0] y_pos;
  wire [3:0]  y_narrow;     // 出力 [W+7:0] = [15:0] より狭い (上位を切り詰め)
  wire [3:0]  e_def;
  wire [7:0]  e_pos;
  wire [4:0]  p_def;
  wire [9:0]  p_named;
  wire [7:0]  p_wide;       // 出力より広い (上位は 0 拡張)

  // 既定値のまま、名前指定の接続
  scaler u_def (.a(a4), .y(y_def), .a_echo(e_def));
  // 位置指定のパラメータの上書きと位置指定の接続。入力に広い a16 を渡す (下位 8 ビットだけ)
  scaler #(8, 8'd5, 1) u_pos (a16, y_pos, e_pos);
  // 名前指定の上書き。出力を狭い線につなぎ、a_echo は未接続
  scaler #(.W(8), .ID(2)) u_narrow (.a(a4), .y(y_narrow), .a_echo());

  packer                          u_pk_def (.lo(2'b10), .hi(3'b101), .out(p_def));
  packer #(.LW(4), .HW(6), .ID(3)) u_pk_named (.hi(6'h2a), .lo(a4), .out(p_named));
  packer #(1, 2, 4)               u_pk_wide (a4, a4, p_wide);

  initial begin
    #1;
    a4 = 4'd9; a16 = 16'h1234;
    #1 $display("y_def=%h e_def=%h y_pos=%h e_pos=%h y_narrow=%h", y_def, e_def, y_pos, e_pos, y_narrow);
    $display("p_def=%b p_named=%b p_wide=%b", p_def, p_named, p_wide);
    a4 = 4'hf; a16 = 16'hffff;
    #1 $display("y_def=%h e_def=%h y_pos=%h e_pos=%h y_narrow=%h", y_def, e_def, y_pos, e_pos, y_narrow);
    $display("p_def=%b p_named=%b p_wide=%b", p_def, p_named, p_wide);
    #200 $finish;
  end
endmodule
