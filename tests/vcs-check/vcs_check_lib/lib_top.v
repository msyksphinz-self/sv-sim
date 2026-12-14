// lib_top.v -- library search with -v / -y (M1-T32: V-58, V-59).
//
// Run from tests/vcs-check (README 2.3; run_vcs.sh does all three):
//   lib58:  vcs -full64 +define+VCSCHK_L58 -v vcs_check_lib/l58lib.v vcs_check_lib/lib_top.v -R
//   lib59a: vcs -full64 -v vcs_check_lib/l59v.v -y vcs_check_lib/l59y +libext+.v vcs_check_lib/lib_top.v -R
//   lib59b: vcs -full64 -y vcs_check_lib/l59y +libext+.v -v vcs_check_lib/l59v.v vcs_check_lib/lib_top.v -R
//
// V-58 (M1-T18, plan 7.1): does a -v library file see the macros and the
//      `timescale of the input files read before it?  l58lib.v has no
//      `timescale and uses `VCSCHK_L58M (defined below) when defined.
//      Provisional: no (library files are read with a fresh
//      preprocessor): the macro is undefined, and the module gets the
//      default 1s/1s (warning EL0011), so its #1 is 1e9 ns.
// V-59 (M1-T18): module l59 exists both in the -v file (l59v.v, says
//      "v") and in the -y directory (l59y/l59.v, says "y").  Which one is
//      used, and does the order of -v and -y on the command line matter?
//      Provisional: -v first, regardless of the order ("v" in both runs).
// Clause numbers are IEEE 1800-2023 from memory (not verified).

`timescale 1ns/1ps
`define VCSCHK_L58M 7

module vcs_check_lib;
  // ------------------------------------------------------------------
  // Common helpers (identical copy in every Verilog file of the set).
  // Line format (M1 plan 11.1):
  //   VCSCHK <id> <V-ID> | got=<value> | svsim=<provisional> | MATCH|DIFF | len=<n>
  //   VCSCHK <id> <V-ID> | got=<value> | svsim=? | NOEXP | len=<n>
  //   VCSCHK <id> <V-ID> | got=(see VCSRAW <id> lines) | svsim=<expected lines> | RAW
  // got/svsim are printed by vc_puts (R-20): leading zero bytes are skipped
  // and the rest is printed one byte at a time with %c, so the output does
  // not depend on how %s treats leading zero bytes (V-34).  Bytes that are
  // not printable ASCII, '<' and '|' are printed as <hh>; bytes with X/Z
  // bits are printed as <xx>.  len=<n> is the byte count after skipping
  // the leading zero bytes.  MATCH/DIFF compares the two registers (===).
  // ------------------------------------------------------------------
  localparam VC_W = 256;                 // max bytes of got/svsim
  integer vc_total, vc_diff, vc_noexp, vc_raw;
  reg [8*VC_W:1] got;

  task vc_puts;
    input [8*VC_W:1] s;
    integer k;
    reg started;
    reg [7:0] b;
    begin
      started = 1'b0;
      for (k = VC_W; k >= 1; k = k - 1) begin
        b = s[8*k -: 8];
        if (started || b !== 8'h00) begin
          started = 1'b1;
          if (^b === 1'bx)
            $write("<xx>");
          else if (b < 8'h20 || b > 8'h7e || b == 8'h3c || b == 8'h7c)
            $write("<%h>", b);
          else
            $write("%c", b);
        end
      end
    end
  endtask

  function integer vc_len;
    input [8*VC_W:1] s;
    integer k;
    begin
      vc_len = 0;
      for (k = VC_W; k >= 1; k = k - 1)
        if (vc_len != 0 || s[8*k -: 8] !== 8'h00)
          vc_len = vc_len + 1;
    end
  endfunction

  task vc_head;
    input [8*16:1] id;
    input [8*8:1] vid;
    begin
      $write("VCSCHK ");
      vc_puts(id);
      $write(" ");
      vc_puts(vid);
      $write(" | got=");
    end
  endtask

  // Self-checking item: got (actual) against e (sv-sim provisional).
  task vc_check;
    input [8*16:1] id;
    input [8*8:1] vid;
    input [8*VC_W:1] g;
    input [8*VC_W:1] e;
    begin
      vc_total = vc_total + 1;
      vc_head(id, vid);
      vc_puts(g);
      $write(" | svsim=");
      vc_puts(e);
      if (g === e)
        $write(" | MATCH");
      else begin
        $write(" | DIFF");
        vc_diff = vc_diff + 1;
      end
      $display(" | len=%0d", vc_len(g));
    end
  endtask

  // Item without a provisional value: only records got.
  task vc_noexp_chk;
    input [8*16:1] id;
    input [8*8:1] vid;
    input [8*VC_W:1] g;
    begin
      vc_total = vc_total + 1;
      vc_noexp = vc_noexp + 1;
      vc_head(id, vid);
      vc_puts(g);
      $display(" | svsim=? | NOEXP | len=%0d", vc_len(g));
    end
  endtask

  // Item whose result is the raw output (VCSRAW lines, $stop, ...).
  task vc_raw_chk;
    input [8*16:1] id;
    input [8*8:1] vid;
    input [8*VC_W:1] e;
    begin
      vc_total = vc_total + 1;
      vc_raw = vc_raw + 1;
      vc_head(id, vid);
      $write("(see VCSRAW ");
      vc_puts(id);
      $write(" lines) | svsim=");
      vc_puts(e);
      $display(" | RAW");
    end
  endtask

  task vc_begin;
    input [8*40:1] fname;
    begin
      vc_total = 0;
      vc_diff = 0;
      vc_noexp = 0;
      vc_raw = 0;
      $write("VCSCHK-BEGIN file=");
      vc_puts(fname);
      $display(" version=1");
    end
  endtask

  task vc_end;
    begin
      $display("VCSCHK-END total=%0d diff=%0d noexp=%0d raw=%0d",
               vc_total, vc_diff, vc_noexp, vc_raw);
    end
  endtask
  // ------------------------------------------------------------------

`ifdef VCSCHK_L58
  wire l58_o;
  wire [7:0] l58_m;
  real l58_t;
  l58 u58 (l58_o, l58_m);
  always @(posedge l58_o) l58_t = $realtime;

  initial begin
    vc_begin("lib_top.v");
    #2000000000;
    if (l58_m == 8'd0)
      got = "undef";
    else
      $sformat(got, "%0d", l58_m);
    vc_check("l58a", "V-58", got, "undef");
    $sformat(got, "%0.3f", l58_t);
    vc_check("l58b", "V-58", got, "1000000000.000");
    vc_end;
    $finish;
  end
`else
  wire [7:0] l59_w;
  l59 u59 (l59_w);

  initial begin
    vc_begin("lib_top.v");
    #1;
    got = l59_w;
`ifdef VCSCHK_L59B
    vc_check("l59b", "V-59", got, "v");
`else
    vc_check("l59a", "V-59", got, "v");
`endif
    vc_end;
    $finish;
  end
`endif
endmodule
