// priority_encoder -- casez (? と z を任意の値とみなす) の 8 入力優先エンコーダと、casex (x も任意) の
// デコーダ、関数の中の casez。入力に x/z を入れて、case/casez/casex の照合の違いを見る。
// IEEE 1800-2023: §12.5 (case: === で照合)、§12.5.1 (casez と casex)、§13.4 (関数)。
// 競合なし: 入力は TB の 1 プロセスが変え、1 ns 後に表示する。@* の入力は時刻 0 では変えない。
`timescale 1ns/1ns

module prienc (
  input      [7:0] req,
  output reg [2:0] idx,
  output reg       valid
);
  always @* begin
    valid = 1'b1;
    casez (req)
      8'b1???????: idx = 3'd7;
      8'b01??????: idx = 3'd6;
      8'b001?????: idx = 3'd5;
      8'b0001????: idx = 3'd4;
      8'b00001???: idx = 3'd3;
      8'b000001??: idx = 3'd2;
      8'b0000001?: idx = 3'd1;
      8'b00000001: idx = 3'd0;
      default: begin
        idx   = 3'd0;
        valid = 1'b0;
      end
    endcase
  end
endmodule

module top;
  reg  [7:0] req;
  wire [2:0] idx;
  wire       valid;
  reg  [3:0] sel;
  reg  [3:0] code_x;
  reg  [3:0] code_z;
  reg  [3:0] code_eq;
  integer    i;
  reg  [7:0] pat [0:9];

  prienc u_pe (.req(req), .idx(idx), .valid(valid));

  // 関数の中の casez (下位側の優先)
  function [2:0] low_first(input [3:0] v);
    begin
      casez (v)
        4'b???1: low_first = 3'd0;
        4'b??10: low_first = 3'd1;
        4'b?100: low_first = 3'd2;
        4'b1000: low_first = 3'd3;
        default: low_first = 3'd7;
      endcase
    end
  endfunction

  task classify;
    begin
      // casex: 項目と式の x/z をどちらも任意とみなす
      casex (sel)
        4'b1xxx: code_x = 4'd8;
        4'b01xx: code_x = 4'd4;
        4'b001x: code_x = 4'd2;
        4'b0001: code_x = 4'd1;
        default: code_x = 4'd0;
      endcase
      // casez: z と ? だけを任意とみなす (x は任意ではない)
      casez (sel)
        4'b1???: code_z = 4'd8;
        4'b01??: code_z = 4'd4;
        4'b001?: code_z = 4'd2;
        4'b0001: code_z = 4'd1;
        default: code_z = 4'd0;
      endcase
      // case: x/z も含めて完全一致
      case (sel)
        4'b1x0z: code_eq = 4'd9;
        4'b0000: code_eq = 4'd0;
        4'bxxxx: code_eq = 4'd15;
        default: code_eq = 4'd3;
      endcase
      $display("sel=%b casex=%0d casez=%0d case=%0d low_first=%0d", sel, code_x, code_z, code_eq, low_first(sel));
    end
  endtask

  initial begin
    pat[0] = 8'b0000_0000;
    pat[1] = 8'b0000_0001;
    pat[2] = 8'b0000_0110;
    pat[3] = 8'b0010_1010;
    pat[4] = 8'b1000_0000;
    pat[5] = 8'b0100_0001;
    pat[6] = 8'b0001_x000;   // casez の ? の位置より上に x が無いので 4 に当たる
    pat[7] = 8'b0000_0z10;   // z は casez の式の側でも任意
    pat[8] = 8'b0x00_0000;   // 上位の x: どの項目にも当たらない → default
    pat[9] = 8'b1x1x_zzzz;
    #1;
    for (i = 0; i < 10; i = i + 1) begin
      req = pat[i];
      #1 $display("req=%b idx=%0d valid=%b", req, idx, valid);
    end
    sel = 4'b0000; classify;
    sel = 4'b0101; classify;
    sel = 4'b1x0z; classify;
    sel = 4'b0x10; classify;
    sel = 4'b00z1; classify;
    sel = 4'bxxxx; classify;
    sel = 4'b0z00; classify;
    $finish;
  end
endmodule
