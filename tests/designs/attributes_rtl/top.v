// attributes_rtl -- 属性 `(* ... *)` の付いた RTL (属性は読んで無視する、plan R-6)。
// 属性を付ける位置 (Annex A): モジュール宣言の前、ポート宣言の前、変数・ネット宣言の前、
// always/initial/assign の前、インスタンスの前、文 (case と if) の前。値付きの属性 (`keep = 1`) と
// 複数の属性 (`full_case, parallel_case`) を含む。動作は属性の無い場合と同じ。
// IEEE 1800-2023: §5.12 (属性)、Annex A (属性を書ける位置)、§12.5 (case)。
// 競合なし: 刺激と表示は立ち下がり、DUT は立ち上がりで NBA。
`timescale 1ns/1ns

(* top_hint = "dec", keep_hierarchy *)
module dec2to4 (
  (* clock *) input clk,
  input      [1:0] a,
  input            en,
  output reg [3:0] y
);
  (* keep = 1 *) reg [3:0] nxt;

  (* comb *)
  always @* begin
    (* full_case, parallel_case *)
    case (a)
      2'd0: nxt = 4'b0001;
      2'd1: nxt = 4'b0010;
      2'd2: nxt = 4'b0100;
      2'd3: nxt = 4'b1000;
      default: nxt = 4'b0000;
    endcase
  end

  (* seq *)
  always @(posedge clk)
    (* hint = "enable" *)
    if (en) y <= nxt;
    else    y <= 4'b0000;
endmodule

module top;
  reg        clk;
  reg  [1:0] a;
  reg        en;
  wire [3:0] y;
  (* mark_debug = "true" *) wire [3:0] y_inv;
  integer    i;

  (* inst_attr *) dec2to4 u_dec (.clk(clk), .a(a), .en(en), .y(y));

  // Attribute on a continuous assign ((* cont *) assign ...) is legal (§5.12, A.1.4) but
  // Icarus 12 rejects it, so it is left out here; the sv-sim parser tests cover it.
  assign y_inv = ~y;

  initial clk = 1'b0;
  always #5 clk = ~clk;

  (* tb *)
  initial begin
    #1;
    en = 1'b0; a = 2'd0;
    @(negedge clk);
    en = 1'b1;
    for (i = 0; i < 4; i = i + 1) begin
      a = i;
      @(negedge clk);
      $display("%0t a=%0d en=%b y=%b y_inv=%b", $time, a, en, y, y_inv);
    end
    en = 1'b0;
    @(negedge clk);
    $display("%0t a=%0d en=%b y=%b y_inv=%b", $time, a, en, y, y_inv);
    $finish;
  end
endmodule
