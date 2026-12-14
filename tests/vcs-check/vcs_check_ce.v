// vcs_check_ce.v -- one-case-per-run items of the VCS check set (M1-T32:
// V-43 and later; M1 plan 12).
//
// Each case is a separate compile, chosen with +define+VCSCHK_CE<case>,
// because the point of most cases is whether the construct compiles at
// all (a compile error would hide every other case).  Exactly one
// VCSCHK_CE<case> must be defined per run.  Run from tests/vcs-check;
// run_vcs.sh does all runs (README 2.3):
//   vcs -full64 +define+VCSCHK_CE45 vcs_check_ce.v -R -l ce45.log
//   vcs -full64 -sverilog +define+VCSCHK_CE43 vcs_check_ce.v -R -l ce43_sv.log
//   vcs -full64 +define+VCSCHK_CE74 vcs_check_ce.v -R +v74=0xff -l ce74.log
// Cases (run name: V-ID, what):
//   ce43, ce43_sv: V-43 SV_COV_* values (without / with -sverilog)
//   ce43r (-sverilog): V-43 `undef/`define of SV_COV_OK
//   ce45: V-45 {2{3{a}}}          ce47a, ce47b: V-47 use before declaration
//   ce48: V-48 empty item ";"     ce50: V-50 "// comment \" in a macro
//   ce51: V-51 binary ~& ~|       ce52: V-52 #4'd5 ;
//   ce53a, ce53b: V-53 format errors   ce54: V-54 {1, a}
//   ce55: V-55 port width + partial assignment   ce60: V-60 port ranges
//   ce61: V-61 ~ |a   ce62: V-62 "\q"   ce64: V-64 generate begin
//   ce65a, ce65b (-sverilog): V-65 <= and -> in a function
//   ce66: V-66 `timescale inside a module   ce67 (-sverilog): V-67 wire real
//   ce68: V-68 $itor(real)   ce69: V-69 port not in the port list
//   ce70a, ce70b, ce70c: V-70 Annex E / Verilog-XL directives
//   ce71: V-71 implicit net in a port expression   ce72: V-72 inst #3
//   ce73: V-73 argument named like a parameter   ce74: V-74 +v74=0xff
//   ce77a..ce77d: V-77 1800-only syntax in .v   ce78: V-78 `pragma protect
// Cases whose provisional result is a compile error print
// "svsim=(compile error)" and DIFF when they do compile (like k37c).
// Clause numbers are IEEE 1800-2023 from memory (not verified).
// Only Verilog-2005 constructs outside the case under test.

`timescale 1ns/1ps

`ifdef VCSCHK_CE43R
`undef SV_COV_OK
`define SV_COV_OK 9
`endif

`ifdef VCSCHK_CE70A
`delay_mode_zero
`default_decay_time 5
`default_trireg_strength 30
`delay_mode_distributed
`endif

`ifdef VCSCHK_CE70B
`suppress_faults
`enable_portfaults
`disable_portfaults
`nosuppress_faults
`endif

`ifdef VCSCHK_CE78
`pragma protect encoding=(enctype="raw")
`pragma protect author="vcs_check"
`endif

module vcs_check_ce;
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

  // The single case of this run defines the task ce_case (see the list
  // at the top of the file); the main sequence calls it at 10 ns, after
  // ports and continuous assignments have settled.

`ifdef VCSCHK_CE43
  // ==================================================================
  // V-43 values of the predefined macros SV_COV_* (20.14) / M1-T3,
  //      M1-T3b.  -99 = the macro is not defined.  Run without and with
  //      -sverilog (ce43, ce43_sv).  Provisional: defined in both modes
  //      with the values of the 20.14 list (from memory).
  // ==================================================================
  integer ce43_v0, ce43_v1, ce43_v2, ce43_v3, ce43_v4, ce43_v5, ce43_v6,
          ce43_v7, ce43_v8, ce43_v9, ce43_v10, ce43_v11, ce43_v12,
          ce43_v13, ce43_v14;

  task ce_case;
    begin
      ce43_v0 = -99; ce43_v1 = -99; ce43_v2 = -99; ce43_v3 = -99;
      ce43_v4 = -99; ce43_v5 = -99; ce43_v6 = -99; ce43_v7 = -99;
      ce43_v8 = -99; ce43_v9 = -99; ce43_v10 = -99; ce43_v11 = -99;
      ce43_v12 = -99; ce43_v13 = -99; ce43_v14 = -99;
`ifdef SV_COV_START
      ce43_v0 = `SV_COV_START;
`endif
`ifdef SV_COV_STOP
      ce43_v1 = `SV_COV_STOP;
`endif
`ifdef SV_COV_RESET
      ce43_v2 = `SV_COV_RESET;
`endif
`ifdef SV_COV_CHECK
      ce43_v3 = `SV_COV_CHECK;
`endif
`ifdef SV_COV_MODULE
      ce43_v4 = `SV_COV_MODULE;
`endif
`ifdef SV_COV_HIER
      ce43_v5 = `SV_COV_HIER;
`endif
`ifdef SV_COV_ASSERTION
      ce43_v6 = `SV_COV_ASSERTION;
`endif
`ifdef SV_COV_FSM_STATE
      ce43_v7 = `SV_COV_FSM_STATE;
`endif
`ifdef SV_COV_STATEMENT
      ce43_v8 = `SV_COV_STATEMENT;
`endif
`ifdef SV_COV_TOGGLE
      ce43_v9 = `SV_COV_TOGGLE;
`endif
`ifdef SV_COV_OVERFLOW
      ce43_v10 = `SV_COV_OVERFLOW;
`endif
`ifdef SV_COV_ERROR
      ce43_v11 = `SV_COV_ERROR;
`endif
`ifdef SV_COV_NOCOV
      ce43_v12 = `SV_COV_NOCOV;
`endif
`ifdef SV_COV_OK
      ce43_v13 = `SV_COV_OK;
`endif
`ifdef SV_COV_PARTIAL
      ce43_v14 = `SV_COV_PARTIAL;
`endif
      $sformat(got, "%0d %0d %0d %0d %0d %0d %0d %0d %0d %0d %0d %0d %0d %0d %0d",
               ce43_v0, ce43_v1, ce43_v2, ce43_v3, ce43_v4, ce43_v5,
               ce43_v6, ce43_v7, ce43_v8, ce43_v9, ce43_v10, ce43_v11,
               ce43_v12, ce43_v13, ce43_v14);
      vc_check("e43a", "V-43", got, "0 1 2 3 10 11 20 21 22 23 -2 -1 0 1 2");
    end
  endtask
`endif

`ifdef VCSCHK_CE43R
  // ==================================================================
  // V-43 a predefined SV_COV_* macro can be undefined and redefined like
  //      any other macro (22.5.2) / M1-T3b.  Run with -sverilog (ce43r).
  //      The `undef/`define are at the top of the file.
  // ==================================================================
  task ce_case;
    begin
      $sformat(got, "%0d", `SV_COV_OK);
      vc_check("e43b", "V-43", got, "9");
    end
  endtask
`endif

`ifdef VCSCHK_CE45
  // ==================================================================
  // V-45 nested replication without the inner braces: {2{3{a}}}
  //      11.4.12.1 / M1-T5.  The grammar needs {2{{3{a}}}}.
  //      Provisional: syntax error.
  // ==================================================================
  reg ce45_r;

  task ce_case;
    begin
      ce45_r = 1'b1;
      $sformat(got, "%b", {2{3{ce45_r}}});
      vc_check("e45a", "V-45", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE47A
  // ==================================================================
  // V-47 a task body uses a module variable declared later in the
  //      module  23.9, 6.? / M1 R-5, M1-T10.  Provisional: error (used
  //      before its declaration, SM0002).
  // ==================================================================
  task ce47_t;
    begin
      ce47_x = 4'd1;
    end
  endtask

  reg [3:0] ce47_x;

  task ce_case;
    begin
      ce47_t;
      $sformat(got, "x=%0d", ce47_x);
      vc_check("e47a", "V-47", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE47B
  // ==================================================================
  // V-47 a name used before the continuous assignment that implicitly
  //      declares it as a net  6.10 / M1 R-5.  Provisional: error
  //      (used before its implicit declaration, SM0002).
  // ==================================================================
  wire ce47_y;
  assign ce47_y = ce47_w;
  assign ce47_w = 1'b0;

  task ce_case;
    begin
      $sformat(got, "y=%b", ce47_y);
      vc_check("e47b", "V-47", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE48
  // ==================================================================
  // V-48 empty items ";" in a module of a .v file (no -sverilog)
  //      1364-2005 A.1.4 has none; 1800 allows them / M1-T6d.
  //      Provisional: accepted with a warning (SY0007).
  // ==================================================================
  ;
  reg ce48_r;
  ;

  task ce_case;
    begin
      ce48_r = 1'b1;
      got = "compiled";
      vc_check("e48a", "V-48", got, "compiled");
    end
  endtask
`endif

`ifdef VCSCHK_CE50
  // ==================================================================
  // V-50 a one-line comment that ends with a backslash in a macro body
  //      22.5.1 / ivtest br_gh435.  The `define sits in the middle of
  //      an assignment, so every reading compiles:
  //        the macro ends at the comment  -> r = 10 + 2, M = 1  ("12 1")
  //        the comment continues the macro -> r = 10, M = 1 + 2 ("10 3")
  //        the comment swallows the next line -> r = 10, M = 1 ("10 1")
  //      Provisional: the macro ends at the comment ("12 1").
  // ==================================================================
  reg [7:0] ce50_r;

  task ce_case;
    begin
      ce50_r = 8'd10
`define CE50_M 8'd1 // comment \
        + 8'd2
        ;
      $sformat(got, "%0d %0d", ce50_r, `CE50_M);
      vc_check("e50a", "V-50", got, "12 1");
    end
  endtask
`endif

`ifdef VCSCHK_CE51
  // ==================================================================
  // V-51 binary ~& and ~| (a ~& b)  11.4.8 (binary operators are & | ^
  //      ^~ ~^ only) / M1 (Icarus accepts).  Provisional: syntax error.
  // ==================================================================
  reg [3:0] ce51_a, ce51_b;

  task ce_case;
    begin
      ce51_a = 4'b1100;
      ce51_b = 4'b1010;
      $sformat(got, "%b %b", ce51_a ~& ce51_b, ce51_a ~| ce51_b);
      vc_check("e51a", "V-51", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE52
  // ==================================================================
  // V-52 a delay with a sized literal and no parentheses (#4'd5 ;)
  //      9.4.1 (delay_value is an unsigned number, real, identifier or
  //      time literal) / M1.  Provisional: syntax error (SY0001).
  // ==================================================================
  integer ce52_t0;

  task ce_case;
    begin
      ce52_t0 = $time;
      #4'd5 ;
      $sformat(got, "d=%0d", $time - ce52_t0);
      vc_check("e52a", "V-52", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE53A
  // ==================================================================
  // V-53 a format with a missing argument  21.2.1 / M1 (diagnostic
  //      defaults).  Provisional: a compile-time warning (SM0113); the
  //      missing value prints as nothing.
  // ==================================================================
  reg [7:0] ce53_a;

  task ce_case;
    begin
      ce53_a = 8'd7;
      vc_raw_chk("e53a", "V-53", "[  7 ]");
      $display("VCSRAW e53a [%d %d]", ce53_a);
    end
  endtask
`endif

`ifdef VCSCHK_CE53B
  // ==================================================================
  // V-53 an unknown conversion (%q)  21.2.1 / M1.  Provisional: a
  //      compile-time warning (SM0113); %q prints as is and the argument
  //      is printed after the text with the default format.
  // ==================================================================
  reg [7:0] ce53_a;

  task ce_case;
    begin
      ce53_a = 8'd7;
      vc_raw_chk("e53b", "V-53", "[%q]  7");
      $display("VCSRAW e53b [%q]", ce53_a);
    end
  endtask
`endif

`ifdef VCSCHK_CE54
  // ==================================================================
  // V-54 an unsized constant in a concatenation ({1, a})  11.4.12 /
  //      M1.  Provisional: error (SM0117).
  // ==================================================================
  reg [3:0] ce54_a;

  task ce_case;
    begin
      ce54_a = 4'h5;
      $sformat(got, "%h", {1, ce54_a});
      vc_check("e54a", "V-54", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE55
  // ==================================================================
  // V-55 a 4-bit output port on an 8-bit net, plus an assignment to the
  //      upper half of the net in the parent  23.3.3 / M1-T12.
  //      sv-sim treats the port as a continuous assignment to the whole
  //      net, so the upper half has two drivers: an error in M1 (UN0302,
  //      resolution is M2; it would give "x5").  The value is recorded
  //      only (NOEXP).
  // ==================================================================
  wire [7:0] ce55_b;
  vcs_check_ce_c55 u55 (.y(ce55_b));
  assign ce55_b[7:4] = 4'ha;

  task ce_case;
    begin
      $sformat(got, "%h", ce55_b);
      vc_noexp_chk("e55a", "V-55", got);
    end
  endtask
`endif

`ifdef VCSCHK_CE60
  // ==================================================================
  // V-60 non-ANSI port (module) and task argument with a range on only
  //      one of the two declarations (input n; wire [7:0] n;)
  //      23.2.2.1, 13.3 / M1-T27.  Provisional: accepted, the range of
  //      the declaration that has one is used ("a5 5a").
  // ==================================================================
  wire [7:0] ce60_o;
  reg [7:0] ce60_tv;
  vcs_check_ce_c60 u60 (8'ha5, ce60_o);

  task ce60_t;
    input a;
    reg [7:0] a;
    begin
      ce60_tv = a;
    end
  endtask

  task ce_case;
    begin
      ce60_t(8'h5a);
      $sformat(got, "%h %h", ce60_o, ce60_tv);
      vc_check("e60a", "V-60", got, "a5 5a");
    end
  endtask
`endif

`ifdef VCSCHK_CE61
  // ==================================================================
  // V-61 a unary operator followed by a unary reduction without
  //      parentheses (~ |a, ~ &a, ~ ^a)  11.4.9, A.8.3 (the operand of a
  //      unary operator is a primary) / ivtest pr2794144.
  //      Provisional: accepted as ~(|a) etc.
  // ==================================================================
  reg [1:0] ce61_in;
  reg ce61_r1, ce61_r2, ce61_r3;

  task ce_case;
    begin
      ce61_in = 2'b01;
      ce61_r1 = ~ |ce61_in;
      ce61_r2 = ~ &ce61_in;
      ce61_r3 = ~ ^ce61_in;
      $sformat(got, "%b%b%b", ce61_r1, ce61_r2, ce61_r3);
      vc_check("e61a", "V-61", got, "010");
    end
  endtask
`endif

`ifdef VCSCHK_CE62
  // ==================================================================
  // V-62 an undefined escape in a string literal ("\q")  5.9.1 /
  //      M1-T14a.  Provisional: the backslash is dropped ("aqb").
  // ==================================================================
  task ce_case;
    begin
      $sformat(got, "a\qb");
      vc_check("e62a", "V-62", got, "aqb");
    end
  endtask
`endif

`ifdef VCSCHK_CE64
  // ==================================================================
  // V-64 a bare begin-end (no label) directly in a generate region
  //      27.? / 1364-2001 compatibility.  Provisional: accepted (the
  //      parser does; sv-sim elaborates generate from M2).
  // ==================================================================
  reg [3:0] ce64_r;
  generate
    begin
      initial ce64_r = 4'h6;
    end
  endgenerate

  task ce_case;
    begin
      $sformat(got, "%h", ce64_r);
      vc_check("e64a", "V-64", got, "6");
    end
  endtask
`endif

`ifdef VCSCHK_CE65A
  // ==================================================================
  // V-65 a nonblocking assignment in a function (1364-2005 10.4.4
  //      forbids it; 1800 to be checked).  Run with -sverilog (ce65a).
  //      Provisional (M1): not supported (UN0217, M3) = compile error.
  // ==================================================================
  reg [3:0] ce65_q, ce65_y;

  function [3:0] ce65_f;
    input [3:0] a;
    begin
      ce65_q <= a;
      ce65_f = a;
    end
  endfunction

  task ce_case;
    begin
      ce65_q = 4'h0;
      ce65_y = ce65_f(4'h3);
      #1;
      $sformat(got, "%h %h", ce65_y, ce65_q);
      vc_check("e65a", "V-65", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE65B
  // ==================================================================
  // V-65 an event trigger (->) in a function.  Run with -sverilog
  //      (ce65b).  Provisional (M1): not supported (UN0217, M3).
  // ==================================================================
  reg [3:0] ce65_q, ce65_y;
  event ce65_e;
  always @(ce65_e) ce65_q = 4'h1;

  function [3:0] ce65_f;
    input [3:0] a;
    begin
      -> ce65_e;
      ce65_f = a;
    end
  endfunction

  task ce_case;
    begin
      ce65_q = 4'h0;
      ce65_y = ce65_f(4'h3);
      #1;
      $sformat(got, "%h %h", ce65_y, ce65_q);
      vc_check("e65b", "V-65", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE66
  // ==================================================================
  // V-66 `timescale inside a module (between module and endmodule)
  //      22.7 / ivtest no_timescale_in_module.  The modules are at the
  //      end of the file: vcs_check_ce_m66 has `timescale 1us/1ns after
  //      its header, vcs_check_ce_m66b follows it without a directive.
  //      Each raises its output after #1; the times are seen here in ns.
  //      Provisional: accepted; the directive applies from the next
  //      module (m66: 1 ns, m66b: 1 us -> "1.000 1000.000").
  // ==================================================================
  wire ce66_o1, ce66_o2;
  real ce66_t1, ce66_t2;
  vcs_check_ce_m66 u66a (ce66_o1);
  vcs_check_ce_m66b u66b (ce66_o2);
  always @(posedge ce66_o1) ce66_t1 = $realtime;
  always @(posedge ce66_o2) ce66_t2 = $realtime;

  task ce_case;
    begin
      #2000;
      $sformat(got, "%0.3f %0.3f", ce66_t1, ce66_t2);
      vc_check("e66a", "V-66", got, "1.000 1000.000");
    end
  endtask
`endif

`ifdef VCSCHK_CE67
  // ==================================================================
  // V-67 a net of type real (wire real)  6.7.1 / ivtest br_gh156.
  //      Run with -sverilog (ce67).  Provisional: error (SM0023).
  // ==================================================================
  wire real ce67_tau = 2.0 * 3.14;

  task ce_case;
    begin
      $sformat(got, "%0.2f", ce67_tau);
      vc_check("e67a", "V-67", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE68
  // ==================================================================
  // V-68 $itor with a real argument  20.5 / ivtest itor_rtoi.
  //      Provisional: error (SM0101, $itor needs an integer).
  // ==================================================================
  real ce68_r;

  task ce_case;
    begin
      ce68_r = $itor(10.5);
      $sformat(got, "%g", ce68_r);
      vc_check("e68a", "V-68", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE69
  // ==================================================================
  // V-69 a port declaration (output reg a;) in a module without a port
  //      list  23.2.2 / ivtest module_output_port_var2.
  //      Provisional: error (SM0010, not in the port list).
  // ==================================================================
  vcs_check_ce_m69 u69 ();

  task ce_case;
    begin
      $sformat(got, "%b", u69.a);
      vc_check("e69a", "V-69", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE70A
  // ==================================================================
  // V-70 the Annex E directives (`delay_mode_zero, `default_decay_time,
  //      `default_trireg_strength, `delay_mode_distributed) at the top
  //      of the file  Annex E / ivtest pr1467825.
  //      Provisional: accepted and ignored.
  // ==================================================================
  task ce_case;
    begin
      got = "compiled";
      vc_check("e70a", "V-70", got, "compiled");
    end
  endtask
`endif

`ifdef VCSCHK_CE70B
  // ==================================================================
  // V-70 Verilog-XL directives (`suppress_faults, `enable_portfaults,
  //      `disable_portfaults, `nosuppress_faults; not in IEEE 1364/1800)
  //      / ivtest pr1467825.  Provisional: error (undefined macro,
  //      PP0001).
  // ==================================================================
  task ce_case;
    begin
      got = "compiled";
      vc_check("e70b", "V-70", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE70C
  // ==================================================================
  // V-70 Verilog-XL `protect / `endprotect around a declaration /
  //      ivtest pr478.  Provisional: error (undefined macro, PP0001).
  // ==================================================================
`protect
  reg ce70_r;
`endprotect

  task ce_case;
    begin
      ce70_r = 1'b1;
      got = "compiled";
      vc_check("e70c", "V-70", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE71
  // ==================================================================
  // V-71 an undeclared name inside an expression of a port connection
  //      (.r(!r))  6.10 (implicit nets come from a port connection that
  //      is the name alone) / ivtest pr1705027.
  //      Provisional: error (SM0001, not declared).
  // ==================================================================
  vcs_check_ce_m71 u71 (.r(!ce71_r));

  task ce_case;
    begin
      got = "compiled";
      vc_check("e71a", "V-71", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE72
  // ==================================================================
  // V-72 a module instance with #value (no parentheses) as a parameter
  //      override  23.3.2 (#value is a delay of gates/UDPs) / ivtest
  //      z1, z2.  Provisional: error (SM0011).
  // ==================================================================
  wire [7:0] ce72_o;
  vcs_check_ce_m72 #3 u72 (ce72_o);

  task ce_case;
    begin
      $sformat(got, "%0d", ce72_o);
      vc_check("e72a", "V-72", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE73
  // ==================================================================
  // V-73 a function argument with the same name as the module parameter
  //      used in the range of the function and of the argument itself
  //      (input [w-1:0] w)  23.9 / ivtest br961, M1-T30 (M-b).
  //      Provisional: the ranges use the parameter (declared earlier);
  //      the body uses the argument ("21").
  // ==================================================================
  localparam ce73_w = 8;

  function [ce73_w-1:0] ce73_copy;
    input [ce73_w-1:0] ce73_w;
    begin
      ce73_copy = ce73_w;
    end
  endfunction

  task ce_case;
    begin
      $sformat(got, "%0d", ce73_copy(21));
      vc_check("e73a", "V-73", got, "21");
    end
  endtask
`endif

`ifdef VCSCHK_CE74
  // ==================================================================
  // V-74 $value$plusargs with %h and a 0x prefix (+v74=0xff)  21.6 /
  //      M1 (plusargs.rs).  The plusarg is given at run time (README).
  //      Provisional: 0x is not accepted; the conversion stops at x and
  //      gives 0 (found = 1).
  // ==================================================================
  reg [31:0] ce74_v;
  integer ce74_ok;

  task ce_case;
    begin
      ce74_v = 32'h1234;
      ce74_ok = $value$plusargs("v74=%h", ce74_v);
      $sformat(got, "%0d %h", ce74_ok, ce74_v);
      vc_check("e74a", "V-74", got, "1 00000000");
    end
  endtask
`endif

`ifdef VCSCHK_CE77A
  // ==================================================================
  // V-77 SV-only syntax in a .v file without -sverilog: an ANSI task
  //      argument without a direction  13.3 (1800: input) / 1364-2005
  //      10.2.1 (direction required) / ivtest br1027a.
  //      Provisional: accepted (sv-sim reads .v with the 1800 grammar).
  // ==================================================================
  reg [3:0] ce77_r;

  task ce77_t(reg [3:0] a);
    ce77_r = a;
  endtask

  task ce_case;
    begin
      ce77_t(4'h7);
      $sformat(got, "%h", ce77_r);
      vc_check("e77a", "V-77", got, "7");
    end
  endtask
`endif

`ifdef VCSCHK_CE77B
  // ==================================================================
  // V-77 a variable (reg) on an output port  23.3.3.2 (1800) /
  //      1364-2005 12.3.9.2 (nets only) / ivtest br_gh956a.
  //      Provisional: accepted.
  // ==================================================================
  reg [3:0] ce77_r;
  vcs_check_ce_m77b u77 (ce77_r);

  task ce_case;
    begin
      $sformat(got, "%h", ce77_r);
      vc_check("e77b", "V-77", got, "9");
    end
  endtask
`endif

`ifdef VCSCHK_CE77C
  // ==================================================================
  // V-77 a parameter port list without the keyword parameter (#(P = 3))
  //      A.1.3 (1800) / 1364-2005 A.1.3 / ivtest parameter_omit1.
  //      Provisional: accepted.
  // ==================================================================
  wire [3:0] ce77_w;
  vcs_check_ce_m77c u77 (ce77_w);

  task ce_case;
    begin
      $sformat(got, "%h", ce77_w);
      vc_check("e77c", "V-77", got, "3");
    end
  endtask
`endif

`ifdef VCSCHK_CE77D
  // ==================================================================
  // V-77 a default value of an ANSI input port (input [3:0] i = 4'h4)
  //      23.2.2.4 (1800-2009 and later) / ivtest
  //      module_input_port_list_def.  Provisional: accepted.
  // ==================================================================
  wire [3:0] ce77_w;
  vcs_check_ce_m77d u77 (.o(ce77_w));

  task ce_case;
    begin
      $sformat(got, "%h", ce77_w);
      vc_check("e77d", "V-77", got, "4");
    end
  endtask
`endif

`ifdef VCSCHK_CE78
  // ==================================================================
  // V-78 `pragma protect lines outside an encrypted envelope (the
  //      directives are at the top of the file)  22.11, 34 / M1-T3,
  //      M1-T3b.  Provisional: a warning (PP0029) and ignored.
  // ==================================================================
  task ce_case;
    begin
      got = "compiled";
      vc_check("e78a", "V-78", got, "compiled");
    end
  endtask
`endif

  initial begin
    vc_begin("vcs_check_ce.v");
    #10;
    ce_case;
    vc_end;
    $finish;
  end
endmodule

// ----------------------------------------------------------------------
// Modules used by some cases.
// ----------------------------------------------------------------------
`ifdef VCSCHK_CE55
module vcs_check_ce_c55 (y);
  output [3:0] y;
  assign y = 4'h5;
endmodule
`endif

`ifdef VCSCHK_CE60
module vcs_check_ce_c60 (n, o);
  input n;
  wire [7:0] n;
  output [7:0] o;
  assign o = n;
endmodule
`endif

`ifdef VCSCHK_CE66
module vcs_check_ce_m66 (o);
  output o;
  reg o;
`timescale 1us/1ns
  initial begin
    o = 1'b0;
    #1 o = 1'b1;
  end
endmodule

module vcs_check_ce_m66b (o);
  output o;
  reg o;
  initial begin
    o = 1'b0;
    #1 o = 1'b1;
  end
endmodule
`timescale 1ns/1ps
`endif

`ifdef VCSCHK_CE69
module vcs_check_ce_m69;
  output reg a;
  initial a = 1'b1;
endmodule
`endif

`ifdef VCSCHK_CE71
module vcs_check_ce_m71 (r);
  input r;
endmodule
`endif

`ifdef VCSCHK_CE72
module vcs_check_ce_m72 (o);
  parameter P = 1;
  output [7:0] o;
  assign o = P;
endmodule
`endif

`ifdef VCSCHK_CE77B
module vcs_check_ce_m77b (output [3:0] o);
  assign o = 4'h9;
endmodule
`endif

`ifdef VCSCHK_CE77C
module vcs_check_ce_m77c #(P = 3) (output [3:0] o);
  assign o = P;
endmodule
`endif

`ifdef VCSCHK_CE77D
module vcs_check_ce_m77d (input [3:0] i = 4'h4, output [3:0] o);
  assign o = i;
endmodule
`endif
