// vcs_check_warn.v -- compile-time warnings (M1-T8): V-18, V-11, V-10.
//
// What matters here is the COMPILE log, not (only) the run output.
// Report which of the tagged lines below get a warning (file:line).
//   vcs -full64 +lint=all vcs_check_warn.v -R -l warn.log
//   vcs -full64 +lint=all +define+VCSCHK_W10 vcs_check_warn.v -R -l warn_w10.log
// Tags (also in provisional.txt, kind WARN/COMPILE):
//   W18-A  4'o17          dropped bits all 0   -> provisional: no warning
//   W18-B  8'h0ff         dropped bits all 0   -> provisional: no warning
//   W18-C  4'hff          dropped bits not 0   -> provisional: truncation warning
//   W11-A  'h1_0000_0000  unsized, > 32 bits   -> provisional: warning (widened)
//   W11-B  4294967296     unsized, > 32 bits   -> provisional: warning (widened)
//   W10-A  $clog2(8'bx) in a constant expression (only with +define+VCSCHK_W10)
//                                              -> provisional: a diagnostic
// Clauses: 5.7.1 (literal size), 20.8.1 ($clog2); M0 3.5(g), 3.5(e); A-18.

module vcs_check_warn;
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

  reg [3:0] w18_a;
  reg [7:0] w18_b;
  reg [3:0] w18_c;
  reg [63:0] w11_a, w11_b;
`ifdef VCSCHK_W10
  localparam W10_P = $clog2(8'bx);     // W10-A
`endif

  initial begin
    vc_begin("vcs_check_warn.v");
    w18_a = 4'o17;                      // W18-A
    w18_b = 8'h0ff;                     // W18-B
    w18_c = 4'hff;                      // W18-C
    w11_a = 'h1_0000_0000;              // W11-A
    w11_b = 4294967296;                 // W11-B
    $sformat(got, "%h %h %h", w18_a, w18_b, w18_c);
    vc_check("w18v", "V-18", got, "f ff f");
    $sformat(got, "%h %h", w11_a, w11_b);
    vc_check("w11v", "V-11", got, "0000000100000000 0000000100000000");
`ifdef VCSCHK_W10
    $sformat(got, "%0d", W10_P);
    vc_noexp_chk("w10v", "V-10", got);
`endif
    vc_end;
    $finish;
  end
endmodule
