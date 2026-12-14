// l58lib.v -- -v library file for V-58 (see lib_top.v).  No `timescale
// on purpose.  Do not pass this file to vcs directly.
module l58 (o, m);
  output o;
  output [7:0] m;
  reg o;
  reg [7:0] m;
  initial begin
`ifdef VCSCHK_L58M
    m = `VCSCHK_L58M;
`else
    m = 8'd0;
`endif
    o = 1'b0;
    #1 o = 1'b1;
  end
endmodule
