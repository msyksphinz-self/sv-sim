// vcs_check_ce.v -- one-case-per-run items of the VCS check set (M1-T32:
// V-43 and later, M1 plan 12; M2-T20, M2-T20b: V-80 and later, M2 plan 11).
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
// M2-T20 (V-80 and later, M2 plan 11; README 2.4):
//   ce80a, ce80b: V-80 %v of a variable / an expression
//   ce84a, c, d, f, h, j: V-84 trireg   ce85: V-85 charge sharing
//   ce86: V-86 large charge through rtran
//   ce88a1..ce88f2: V-88a..V-88g inout with dissimilar net types
//   ce88w1, ce88w2: V-88 inout with different widths
//   ce89: V-89 pull through a wider input port
//   ce91 (-sverilog): V-91 release of a variable driven by a port
//   ce92: V-92 force of a part-select   ce100: V-100 net delay + assign delay
//   ce107min/typ/max, ce107nmin/ntyp/nmax (+mindelays, ...): V-107
//   ce109: V-109 `unconnected_drive   ce111: V-111 assign to supply0
//   ce112a, ce112b (-sverilog): V-112 uwire   ce116: V-116 $monitor("%v")
//   ce117d: V-117 input port driven in the child
//   ce119a, ce119b (-sverilog), ce119c: V-119 variable on a gate output
//   ce120a, ce120b: V-120 gate terminal wider than 1 bit
//   ce121a..ce121d: V-121 force/release/assign/deassign in a function
// M2-T20b (V-84, V-89, V-90 additions, V-122 and later; README 2.5):
//   ce84k, m, n: V-84 weak x, force to z, decay after charge sharing
//   ce89: also an output port wider than the net   ce90d: V-90 one net twice
//   ce122a, ce122c: V-122 delay / charge strength of the inner declaration
//   ce123a..ce123c: V-123 forms outside the standard
//   ce124a, c, d: V-124 force that reads or names its own target (ce124d
//     may not end by itself: needs a time limit)
//   ce125a, g, j, m, o, p: V-125 force and release in switch networks
//   ce129: V-129   ce130: V-130 conflict of charges
//   (V-126..V-128, V-130, V-131 without trireg: vcs_check_sw.v)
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
  //      resolution is M2; sv-sim gives "X5" since
  //      M2-T14a: some of the upper bits agree).  The value is recorded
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
  //      Provisional: 0x is not a prefix.  x is a hex digit (one unknown
  //      digit), so the value is 32'h0xff (found = 1).
  // ==================================================================
  reg [31:0] ce74_v;
  integer ce74_ok;

  task ce_case;
    begin
      ce74_v = 32'h1234;
      ce74_ok = $value$plusargs("v74=%h", ce74_v);
      $sformat(got, "%0d %h", ce74_ok, ce74_v);
      vc_check("e74a", "V-74", got, "1 00000xff");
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

`ifdef VCSCHK_CE80A
  // ==================================================================
  // V-80 %v with a variable (not a net)  21.2.1.5 / M2 3.7, 7.
  //      Provisional: the value with strong strength; z is HiZ.
  // ==================================================================
  reg ce80_1, ce80_x, ce80_z;

  task ce_case;
    begin
      ce80_1 = 1'b1;
      ce80_x = 1'bx;
      ce80_z = 1'bz;
      $sformat(got, "%v %v %v", ce80_1, ce80_x, ce80_z);
      vc_check("e80a", "V-80", got, "St1 StX HiZ");
    end
  endtask
`endif

`ifdef VCSCHK_CE80B
  // ==================================================================
  // V-80 %v with an expression (& of two pull nets)  21.2.1.5 / M2 3.7,
  //      7.  Provisional: the value with strong strength.
  // ==================================================================
  reg ce80_d;
  wire ce80_a, ce80_b;
  assign (pull0, pull1) ce80_a = ce80_d;
  assign (pull0, pull1) ce80_b = ce80_d;

  task ce_case;
    begin
      ce80_d = 1'b1;
      #1;
      $sformat(got, "%v", ce80_a & ce80_b);
      vc_check("e80b", "V-80", got, "St1");
    end
  endtask
`endif

`ifdef VCSCHK_CE84A
  // ==================================================================
  // V-84 trireg (default size) after its driver (St1) is turned off
  //      6.6.4, 28.15.2 / M2 4.7.  a: value   b: strength
  // ==================================================================
  trireg ce84_t;
  reg ce84_d, ce84_e;
  bufif1 g84 (ce84_t, ce84_d, ce84_e);

  task ce_case;
    begin
      ce84_d = 1'b1;
      ce84_e = 1'b1;
      #1;
      ce84_e = 1'b0;
      #1;
      $sformat(got, "%b", ce84_t);
      vc_check("e84a", "V-84", got, "1");
      $sformat(got, "%v", ce84_t);
      vc_check("e84b", "V-84", got, "Me1");
    end
  endtask
`endif

`ifdef VCSCHK_CE84C
  // ==================================================================
  // V-84 the held strength of trireg (small) and trireg (large)
  //      6.6.4, 28.15.2 / M2 4.7.
  // ==================================================================
  trireg (small) ce84_s;
  trireg (large) ce84_l;
  reg ce84_d, ce84_e;
  bufif1 g84s (ce84_s, ce84_d, ce84_e);
  bufif1 g84l (ce84_l, ce84_d, ce84_e);

  task ce_case;
    begin
      ce84_d = 1'b1;
      ce84_e = 1'b1;
      #1;
      ce84_e = 1'b0;
      #1;
      $sformat(got, "%v %v", ce84_s, ce84_l);
      vc_check("e84c", "V-84", got, "Sm1 La1");
    end
  endtask
`endif

`ifdef VCSCHK_CE84D
  // ==================================================================
  // V-84 charge decay, trireg #(0, 0, 50)  28.16.2 / M2 4.7.
  //      d: time from turning the driver off to the change to x
  //      e: strength after the decay
  // ==================================================================
  trireg #(0, 0, 50) ce84_t;
  reg ce84_d, ce84_e;
  integer ce84_chg, ce84_t0;
  bufif1 g84 (ce84_t, ce84_d, ce84_e);
  always @(ce84_t) ce84_chg = $time;

  task ce_case;
    begin
      ce84_d = 1'b1;
      ce84_e = 1'b1;
      #10;
      ce84_chg = -1;
      ce84_t0 = $time;
      ce84_e = 1'b0;
      #100;
      if (ce84_chg < 0) got = "none";
      else $sformat(got, "%0d", ce84_chg - ce84_t0);
      vc_check("e84d", "V-84", got, "50");
      $sformat(got, "%v", ce84_t);
      vc_check("e84e", "V-84", got, "MeX");
    end
  endtask
`endif

`ifdef VCSCHK_CE84F
  // ==================================================================
  // V-84 trireg that was driven to x when its driver is turned off
  //      (strength)  6.6.4 / M2 4.7.
  // ==================================================================
  trireg ce84_t;
  reg ce84_d, ce84_e;
  bufif1 g84 (ce84_t, ce84_d, ce84_e);

  task ce_case;
    begin
      ce84_d = 1'bx;
      ce84_e = 1'b1;
      #1;
      ce84_e = 1'b0;
      #1;
      $sformat(got, "%v", ce84_t);
      vc_check("e84f", "V-84", got, "MeX");
    end
  endtask
`endif

`ifdef VCSCHK_CE84H
  // ==================================================================
  // V-84 trireg holding 1 (Me1) and then driven by a bufif1 with data 0
  //      and control x  6.6.4, 28.12 / M2 4.7 (m-3).
  //      h: strength while the control is x   ([St0, Me1])
  //      i: strength after the control goes to 0 (the charge became x)
  // ==================================================================
  trireg ce84_t;
  reg ce84_d, ce84_e;
  bufif1 g84 (ce84_t, ce84_d, ce84_e);

  task ce_case;
    begin
      ce84_d = 1'b1;
      ce84_e = 1'b1;
      #1;
      ce84_e = 1'b0;
      #1;
      ce84_d = 1'b0;
      #1;
      ce84_e = 1'bx;
      #1;
      $sformat(got, "%v", ce84_t);
      vc_check("e84h", "V-84", got, "62X");
      ce84_e = 1'b0;
      #1;
      $sformat(got, "%v", ce84_t);
      vc_check("e84i", "V-84", got, "MeX");
    end
  endtask
`endif

`ifdef VCSCHK_CE84J
  // ==================================================================
  // V-84 trireg that was never driven (strength)  6.6.4 / M2 4.7.
  // ==================================================================
  trireg ce84_t;

  task ce_case;
    begin
      $sformat(got, "%v", ce84_t);
      vc_check("e84j", "V-84", got, "MeX");
    end
  endtask
`endif

`ifdef VCSCHK_CE84K
  // ==================================================================
  // V-84 trireg (large) driven to x by an assignment of strength weak
  //      6.6.4 / M2 4.7 (Q9-2).   k: strength
  //      LaX = the charge (stronger than the driver) counts as well;
  //      WeX = only the driver counts.  The value is x either way.
  // ==================================================================
  trireg (large) ce84_t;
  reg ce84_d;
  assign (weak0, weak1) ce84_t = ce84_d;

  task ce_case;
    begin
      ce84_d = 1'bx;
      #1;
      $sformat(got, "%v", ce84_t);
      vc_check("e84k", "V-84", got, "LaX");
    end
  endtask
`endif

`ifdef VCSCHK_CE84M
  // ==================================================================
  // V-84, V-125(d) trireg holding 1 (no driver): force to z, then release
  //      6.6.4, 10.6.2 / M2 4.7, 4.9.6.
  //      m: values before, during and after the force
  //         "1 z x": the 1 is lost      "1 z 1": the 1 comes back
  //         "1 z z": the net stays z    "1 1 1": the force to z only
  //         turns the drivers off
  // ==================================================================
  trireg ce84_t;
  reg ce84_d, ce84_e;
  reg ce84_v0, ce84_v1;
  bufif1 g84 (ce84_t, ce84_d, ce84_e);

  task ce_case;
    begin
      ce84_d = 1'b1;
      ce84_e = 1'b1;
      #1;
      ce84_e = 1'b0;
      #1;
      ce84_v0 = ce84_t;
      force ce84_t = 1'bz;
      #1;
      ce84_v1 = ce84_t;
      release ce84_t;
      #1;
      $sformat(got, "%b %b %b", ce84_v0, ce84_v1, ce84_t);
      vc_check("e84m", "V-84", got, "1 z x");
    end
  endtask
`endif

`ifdef VCSCHK_CE84N
  // ==================================================================
  // V-84 start of the charge decay of a trireg whose charge was changed
  //      by charge sharing  6.6.4, 28.16.2 / M2 4.9.2, 4.9.6.
  //      s = trireg (small) #(0, 0, 50), l = trireg (large) without
  //      decay, joined by a tranif1.
  //      n: s holds 0, its driver goes off at +0; the switch is on from
  //         +20 to +30 and gives s the 1 of l.  Time of the change of s to
  //         x: 50 = counted from the driver off, 70 = from the start of
  //         the sharing, 80 = from its end, none = no decay any more.
  //      o: value of s at +40 (reference: 1 = the sharing worked)
  //      p: s decays to x, then the switch is on for 10 ns and s is 1
  //         again.  Time from switch-on to the next change to x:
  //         none = it does not decay a second time, 50 / 60 = it does,
  //         counted from the start / the end of the sharing.
  //      q: value of s 5 ns after the switch is off again (reference: 1)
  // ==================================================================
  trireg (small) #(0, 0, 50) ce84_s;
  trireg (large) ce84_l;
  reg ce84_ds, ce84_dl, ce84_e, ce84_c;
  reg ce84_v;
  integer ce84_tx, ce84_t0;
  bufif1 g84s (ce84_s, ce84_ds, ce84_e);
  bufif1 g84l (ce84_l, ce84_dl, ce84_e);
  tranif1 g84t (ce84_l, ce84_s, ce84_c);
  always @(ce84_s) if (ce84_s === 1'bx) ce84_tx = $time;

  task ce_case;
    begin
      ce84_c = 1'b0;
      ce84_ds = 1'b0;
      ce84_dl = 1'b1;
      ce84_e = 1'b1;
      #10;
      ce84_tx = -1;
      ce84_t0 = $time;
      ce84_e = 1'b0;                    // +0
      #20;
      ce84_c = 1'b1;                    // +20
      #10;
      ce84_c = 1'b0;                    // +30
      #10;
      ce84_v = ce84_s;                  // +40
      #160;                             // +200
      if (ce84_tx < 0) got = "none";
      else $sformat(got, "%0d", ce84_tx - ce84_t0);
      vc_check("e84n", "V-84", got, "50");
      $sformat(got, "%b", ce84_v);
      vc_check("e84o", "V-84", got, "1");
      ce84_t0 = $time;
      ce84_c = 1'b1;
      #10;
      ce84_c = 1'b0;
      ce84_tx = -1;
      #5;
      ce84_v = ce84_s;
      #200;
      if (ce84_tx < 0) got = "none";
      else $sformat(got, "%0d", ce84_tx - ce84_t0);
      vc_check("e84p", "V-84", got, "none");
      $sformat(got, "%b", ce84_v);
      vc_check("e84q", "V-84", got, "1");
    end
  endtask
`endif

`ifdef VCSCHK_CE85
  // ==================================================================
  // V-85 charge sharing: trireg (large) holding 1 and trireg (small)
  //      holding 0, joined by turning a tranif1 on  6.6.4.1, 28.8 /
  //      M2 4.9.   a: values   b: strengths   (large small)
  // ==================================================================
  trireg (large) ce85_l;
  trireg (small) ce85_s;
  reg ce85_dl, ce85_ds, ce85_e, ce85_c;
  bufif1 g85l (ce85_l, ce85_dl, ce85_e);
  bufif1 g85s (ce85_s, ce85_ds, ce85_e);
  tranif1 g85t (ce85_l, ce85_s, ce85_c);

  task ce_case;
    begin
      ce85_c = 1'b0;
      ce85_dl = 1'b1;
      ce85_ds = 1'b0;
      ce85_e = 1'b1;
      #1;
      ce85_e = 1'b0;
      #1;
      ce85_c = 1'b1;
      #1;
      $sformat(got, "%b %b", ce85_l, ce85_s);
      vc_check("e85a", "V-85", got, "1 1");
      $sformat(got, "%v %v", ce85_l, ce85_s);
      vc_check("e85b", "V-85", got, "La1 La1");
    end
  endtask
`endif

`ifdef VCSCHK_CE86
  // ==================================================================
  // V-86 a large charge through one rtran into a trireg (small) that
  //      holds the same value  28.14 Table 28-8 / M2 3.5, 4.9.
  //      Strength on the small side (large becomes medium).
  // ==================================================================
  trireg (large) ce86_l;
  trireg (small) ce86_s;
  reg ce86_d, ce86_e;
  bufif1 g86l (ce86_l, ce86_d, ce86_e);
  rtran g86t (ce86_l, ce86_s);

  task ce_case;
    begin
      ce86_d = 1'b1;
      ce86_e = 1'b1;
      #1;
      ce86_e = 1'b0;
      #1;
      $sformat(got, "%v", ce86_s);
      vc_check("e86a", "V-86", got, "Me1");
    end
  endtask
`endif

  // ==================================================================
  // V-88 inout ports that join two different net types  23.3.3.7 /
  //      M2 4.5 (D-3).  One compile per pair and direction; each prints
  //      the value in the parent and in the child.
  //      The parent and the child each have a strong bufif1 on the net
  //      (data CE88_PD/CE88_CD, enable CE88_PE/CE88_CE).  V-88d turns
  //      its driver off before the values are read (CE88_HOLD).
  //        run    parent   child    drivers         dominating type
  //        88a1   wire     wand     1 and 0         wand
  //        88a2   wand     wire     1 and 0         wand
  //        88b1   wand     wor      1 and 0         none: parent (wand)
  //        88b2   wor      wand     1 and 0         none: parent (wor)
  //        88c1   tri0     tri1     none            none: parent (tri0)
  //        88c2   tri1     tri0     none            none: parent (tri1)
  //        88d1   trireg   wire     child 1, off    trireg
  //        88d2   wire     trireg   parent 1, off   trireg
  //        88e1   wand     supply0  parent 1        supply0
  //        88e2   supply0  wand     child 1         supply0
  //        88f1   wire     tri0     none            tri0
  //        88f2   tri0     wire     none            tri0
  //      V-88g: 88b1, 88b2, 88c1 and 88c2 have no dominating type, so the
  //      compile log should have a warning (provisional).
  // ==================================================================
`ifdef VCSCHK_CE88A1
`define CE88_OUT wire
`define CE88_IN wand
`define CE88_CLASH
`define CE88_ID "e88a1"
`define CE88_VID "V-88a"
`define CE88_EXP "0 0"
`endif
`ifdef VCSCHK_CE88A2
`define CE88_OUT wand
`define CE88_IN wire
`define CE88_CLASH
`define CE88_ID "e88a2"
`define CE88_VID "V-88a"
`define CE88_EXP "0 0"
`endif
`ifdef VCSCHK_CE88B1
`define CE88_OUT wand
`define CE88_IN wor
`define CE88_CLASH
`define CE88_ID "e88b1"
`define CE88_VID "V-88b"
`define CE88_EXP "0 0"
`endif
`ifdef VCSCHK_CE88B2
`define CE88_OUT wor
`define CE88_IN wand
`define CE88_CLASH
`define CE88_ID "e88b2"
`define CE88_VID "V-88b"
`define CE88_EXP "1 1"
`endif
`ifdef VCSCHK_CE88C1
`define CE88_OUT tri0
`define CE88_IN tri1
`define CE88_ID "e88c1"
`define CE88_VID "V-88c"
`define CE88_EXP "0 0"
`endif
`ifdef VCSCHK_CE88C2
`define CE88_OUT tri1
`define CE88_IN tri0
`define CE88_ID "e88c2"
`define CE88_VID "V-88c"
`define CE88_EXP "1 1"
`endif
`ifdef VCSCHK_CE88D1
`define CE88_OUT trireg
`define CE88_IN wire
`define CE88_CHILD1
`define CE88_HOLD
`define CE88_ID "e88d1"
`define CE88_VID "V-88d"
`define CE88_EXP "1 1"
`endif
`ifdef VCSCHK_CE88D2
`define CE88_OUT wire
`define CE88_IN trireg
`define CE88_PARENT1
`define CE88_HOLD
`define CE88_ID "e88d2"
`define CE88_VID "V-88d"
`define CE88_EXP "1 1"
`endif
`ifdef VCSCHK_CE88E1
`define CE88_OUT wand
`define CE88_IN supply0
`define CE88_PARENT1
`define CE88_ID "e88e1"
`define CE88_VID "V-88e"
`define CE88_EXP "0 0"
`endif
`ifdef VCSCHK_CE88E2
`define CE88_OUT supply0
`define CE88_IN wand
`define CE88_CHILD1
`define CE88_ID "e88e2"
`define CE88_VID "V-88e"
`define CE88_EXP "0 0"
`endif
`ifdef VCSCHK_CE88F1
`define CE88_OUT wire
`define CE88_IN tri0
`define CE88_ID "e88f1"
`define CE88_VID "V-88f"
`define CE88_EXP "0 0"
`endif
`ifdef VCSCHK_CE88F2
`define CE88_OUT tri0
`define CE88_IN wire
`define CE88_ID "e88f2"
`define CE88_VID "V-88f"
`define CE88_EXP "0 0"
`endif

`ifdef CE88_ID
  `CE88_OUT ce88_n;
  reg ce88_pd, ce88_pe, ce88_cd, ce88_ce;
  bufif1 g88 (ce88_n, ce88_pd, ce88_pe);
  vcs_check_ce_m88 u88 (.p(ce88_n), .d(ce88_cd), .e(ce88_ce));

  task ce_case;
    begin
      ce88_pd = 1'b1;
      ce88_pe = 1'b0;
      ce88_cd = 1'b1;
      ce88_ce = 1'b0;
`ifdef CE88_CLASH
      ce88_pe = 1'b1;
      ce88_cd = 1'b0;
      ce88_ce = 1'b1;
`endif
`ifdef CE88_PARENT1
      ce88_pe = 1'b1;
`endif
`ifdef CE88_CHILD1
      ce88_ce = 1'b1;
`endif
      #1;
`ifdef CE88_HOLD
      ce88_pe = 1'b0;
      ce88_ce = 1'b0;
      #1;
`endif
      $sformat(got, "%b %b", ce88_n, u88.p);
      vc_check(`CE88_ID, `CE88_VID, got, `CE88_EXP);
    end
  endtask
`endif

`ifdef VCSCHK_CE88W1
  // ==================================================================
  // V-88 an 8-bit inout port on a 4-bit net; the child drives a5
  //      23.3.3 / M2 4.5.  Prints the parent net and the child port.
  //      Provisional: the low 4 bits are joined, the rest is not.
  // ==================================================================
  wire [3:0] ce88_n;
  reg [7:0] ce88_d;
  vcs_check_ce_m88w1 u88 (.p(ce88_n), .d(ce88_d));

  task ce_case;
    begin
      ce88_d = 8'ha5;
      #1;
      $sformat(got, "%h %h", ce88_n, u88.p);
      vc_check("e88w1", "V-88", got, "5 a5");
    end
  endtask
`endif

`ifdef VCSCHK_CE88W2
  // ==================================================================
  // V-88 a 4-bit inout port on an 8-bit net; the child drives 5
  //      23.3.3 / M2 4.5.  Prints the parent net and the child port.
  //      Provisional: the low 4 bits are joined, the rest is not.
  // ==================================================================
  wire [7:0] ce88_n;
  reg [3:0] ce88_d;
  vcs_check_ce_m88w2 u88 (.p(ce88_n), .d(ce88_d));

  task ce_case;
    begin
      ce88_d = 4'h5;
      #1;
      $sformat(got, "%h %h", ce88_n, u88.p);
      vc_check("e88w2", "V-88", got, "z5 5");
    end
  endtask
`endif

`ifdef VCSCHK_CE89
  // ==================================================================
  // V-89, V-117 ports wider than the net connected to them  23.3.3 /
  //      M2 4.5 (v1.4: such ports are continuous assignments, as in M1,
  //      until the result of this case is known).
  //      input port: 8 bits, on a 4-bit net driven with pull strength
  //      a: strength of bit 0 in the child: St1 = the port is a separate
  //         net driven by a continuous assignment, Pu1 = the port is the
  //         same net (alias) and keeps the strength
  //      b: bits 7:4 in the child: 0000 = extended with 0,
  //         zzzz = not connected
  //      e: the same question as a, by value: in the child, bit 0 goes
  //         through an nmos to a net with a pulldown:
  //         1 = the port is strong, x = the port kept the pull strength
  //      output port: 8 bits, with a pullup on bit 0, on a 4-bit net
  //      c: strength of bit 0 in the parent (St1 / Pu1 as in a)
  //      d: by value, as in e, in the parent
  //      f: bit 1 (no driver in the child) in the parent (reference: z)
  // ==================================================================
  wire [3:0] ce89_n;
  reg [3:0] ce89_d;
  reg ce89_on;
  assign (pull0, pull1) ce89_n = ce89_d;
  vcs_check_ce_m89 u89 (.i(ce89_n), .on(ce89_on));
  wire [3:0] ce89_w;
  wire ce89_y;
  vcs_check_ce_m89o u89o (.o(ce89_w));
  nmos g89 (ce89_y, ce89_w[0], ce89_on);
  pulldown g89p (ce89_y);

  task ce_case;
    begin
      ce89_d = 4'b0001;
      ce89_on = 1'b1;
      #1;
      $sformat(got, "%v", u89.i[0]);
      vc_check("e89a", "V-89", got, "St1");
      $sformat(got, "%b", u89.i[7:4]);
      vc_check("e89b", "V-89", got, "0000");
      $sformat(got, "%v", ce89_w[0]);
      vc_check("e89c", "V-89", got, "St1");
      $sformat(got, "%b", ce89_y);
      vc_check("e89d", "V-89", got, "1");
      $sformat(got, "%b", u89.y);
      vc_check("e89e", "V-89", got, "1");
      $sformat(got, "%b", ce89_w[1]);
      vc_check("e89f", "V-89", got, "z");
    end
  endtask
`endif

`ifdef VCSCHK_CE90D
  // ==================================================================
  // V-90, V-124 force of a concatenation that names one net twice, by two
  //      names: the parent net w and the input port i of the child that w
  //      is connected to (scalar, by name)  10.6.2, 23.3.3 / M2 5.1.
  //      d: force {w, u.i} = 2'b10; prints w and u.i
  //         "0 0": one net, the rightmost bit of the right side wins
  //         "1 1": one net, the leftmost bit wins   "1 0": two nets
  // ==================================================================
  wire ce90_w;
  reg ce90_d;
  assign ce90_w = ce90_d;
  vcs_check_ce_m90 u90 (.i(ce90_w));

  task ce_case;
    begin
      ce90_d = 1'bx;
      #1;
      force {ce90_w, u90.i} = 2'b10;
      #1;
      $sformat(got, "%b %b", ce90_w, u90.i);
      vc_check("e90d", "V-90", got, "0 0");
    end
  endtask
`endif

`ifdef VCSCHK_CE91
  // ==================================================================
  // V-91 a variable driven by an output port: force 0, then release while
  //      the port drives 1  10.6.2, 6.5 / M2 5.1 (m-21).  Run with
  //      -sverilog.  Provisional: back to the driven value.
  // ==================================================================
  reg ce91_v;
  reg ce91_d;
  vcs_check_ce_m91 u91 (.o(ce91_v), .d(ce91_d));

  task ce_case;
    begin
      ce91_d = 1'b1;
      #1;
      force ce91_v = 1'b0;
      #1;
      release ce91_v;
      #1;
      $sformat(got, "%b", ce91_v);
      vc_check("e91c", "V-91", got, "1");
    end
  endtask
`endif

`ifdef VCSCHK_CE92
  // ==================================================================
  // V-92 force of a part-select of a net  10.6.2 / M2 5.1.
  //      a: force w[3:0] = c while w is driven with a5
  //      b: the driver changes to 3a while w[3:0] is forced
  //      c: after release w[3:0]
  // ==================================================================
  wire [7:0] ce92_w;
  reg [7:0] ce92_d;
  assign ce92_w = ce92_d;

  task ce_case;
    begin
      ce92_d = 8'ha5;
      #1;
      force ce92_w[3:0] = 4'hc;
      #1;
      $sformat(got, "%h", ce92_w);
      vc_check("e92a", "V-92", got, "ac");
      ce92_d = 8'h3a;
      #1;
      $sformat(got, "%h", ce92_w);
      vc_check("e92b", "V-92", got, "3c");
      release ce92_w[3:0];
      #1;
      $sformat(got, "%h", ce92_w);
      vc_check("e92c", "V-92", got, "3a");
    end
  endtask
`endif

`ifdef VCSCHK_CE100
  // ==================================================================
  // V-100 a net delay (3) and the delay of its continuous assignment (2)
  //      6.7, 10.3.3 / M2 4.11.  Time from the input change to the change
  //      of the net.  Provisional: the sum.
  // ==================================================================
  wire #3 ce100_w;
  reg ce100_a;
  integer ce100_chg, ce100_t0;
  assign #2 ce100_w = ce100_a;
  always @(ce100_w) ce100_chg = $time;

  task ce_case;
    begin
      ce100_a = 1'b0;
      #20;
      ce100_chg = -1;
      ce100_t0 = $time;
      ce100_a = 1'b1;
      #20;
      if (ce100_chg < 0) got = "none";
      else $sformat(got, "%0d", ce100_chg - ce100_t0);
      vc_check("e100a", "V-100", got, "5");
    end
  endtask
`endif

  // ==================================================================
  // V-107 +mindelays / +typdelays / +maxdelays and (2:4:6)  11.11 /
  //      M2 4.11.  Time from the input change to the output change.
  //      ce107min/typ/max: a gate, and a procedural delay
  //      ce107nmin/ntyp/nmax: a net delay
  // ==================================================================
`ifdef VCSCHK_CE107MIN
`define CE107_GP
`define CE107_ID1 "e107a"
`define CE107_ID2 "e107b"
`define CE107_EXP "2"
`endif
`ifdef VCSCHK_CE107TYP
`define CE107_GP
`define CE107_ID1 "e107c"
`define CE107_ID2 "e107d"
`define CE107_EXP "4"
`endif
`ifdef VCSCHK_CE107MAX
`define CE107_GP
`define CE107_ID1 "e107e"
`define CE107_ID2 "e107f"
`define CE107_EXP "6"
`endif
`ifdef VCSCHK_CE107NMIN
`define CE107_N
`define CE107_ID1 "e107g"
`define CE107_EXP "2"
`endif
`ifdef VCSCHK_CE107NTYP
`define CE107_N
`define CE107_ID1 "e107h"
`define CE107_EXP "4"
`endif
`ifdef VCSCHK_CE107NMAX
`define CE107_N
`define CE107_ID1 "e107i"
`define CE107_EXP "6"
`endif

`ifdef CE107_EXP
  reg ce107_a;
  integer ce107_chg, ce107_t0;
`ifdef CE107_GP
  wire ce107_y;
  buf #(2:4:6) g107 (ce107_y, ce107_a);
`endif
`ifdef CE107_N
  wire #(2:4:6) ce107_y;
  assign ce107_y = ce107_a;
`endif
  always @(ce107_y) ce107_chg = $time;

  task ce_case;
    begin
      ce107_a = 1'b0;
      #20;
      ce107_chg = -1;
      ce107_t0 = $time;
      ce107_a = 1'b1;
      #20;
      if (ce107_chg < 0) got = "none";
      else $sformat(got, "%0d", ce107_chg - ce107_t0);
      vc_check(`CE107_ID1, "V-107", got, `CE107_EXP);
`ifdef CE107_GP
      ce107_t0 = $time;
      #(2:4:6) ce107_chg = $time;
      $sformat(got, "%0d", ce107_chg - ce107_t0);
      vc_check(`CE107_ID2, "V-107", got, `CE107_EXP);
`endif
    end
  endtask
`endif

`ifdef VCSCHK_CE109
  // ==================================================================
  // V-109 `unconnected_drive pull1  22.9 / M2 4.6.  The child module is
  //      defined under the directive; none of its ports is connected.
  //      a: input port, value     b: input port, strength
  //      c: inout port, value     d: output port without a driver, value
  //      e: input port of a module defined outside the directive but
  //         instantiated inside it (recorded only: the plan does not say
  //         which place counts)
  // ==================================================================
  vcs_check_ce_m109 u109 (.i(), .io(), .o());
  vcs_check_ce_m109w u109w ();

  task ce_case;
    begin
      $sformat(got, "%b", u109.i);
      vc_check("e109a", "V-109", got, "1");
      $sformat(got, "%v", u109.i);
      vc_check("e109b", "V-109", got, "Pu1");
      $sformat(got, "%b", u109.io);
      vc_check("e109c", "V-109", got, "z");
      $sformat(got, "%b", u109.o);
      vc_check("e109d", "V-109", got, "z");
      $sformat(got, "%b", u109w.u.i);
      vc_noexp_chk("e109e", "V-109", got);
    end
  endtask
`endif

`ifdef VCSCHK_CE111
  // ==================================================================
  // V-111 a continuous assignment of 1 to a supply0 net  6.6.6, 28.15.3 /
  //      M2 3.3.   a: value   b: strength
  // ==================================================================
  supply0 ce111_n;
  reg ce111_d;
  assign ce111_n = ce111_d;

  task ce_case;
    begin
      ce111_d = 1'b1;
      #1;
      $sformat(got, "%b", ce111_n);
      vc_check("e111a", "V-111", got, "0");
      $sformat(got, "%v", ce111_n);
      vc_check("e111b", "V-111", got, "Su0");
    end
  endtask
`endif

`ifdef VCSCHK_CE112A
  // ==================================================================
  // V-112 a uwire net with one driver (control for ce112b: shows that the
  //      keyword itself is accepted)  6.6.2 / M2 4.8.  With -sverilog.
  // ==================================================================
  uwire ce112_u;
  reg ce112_d;
  assign ce112_u = ce112_d;

  task ce_case;
    begin
      ce112_d = 1'b1;
      #1;
      $sformat(got, "%b", ce112_u);
      vc_check("e112a", "V-112", got, "1");
    end
  endtask
`endif

`ifdef VCSCHK_CE112B
  // ==================================================================
  // V-112 a uwire net with two drivers  6.6.2 / M2 4.8.  With -sverilog.
  //      Provisional: an elaboration error.  (The log shows the stage.)
  // ==================================================================
  uwire ce112_u;
  reg ce112_d;
  assign ce112_u = ce112_d;
  assign ce112_u = ce112_d;

  task ce_case;
    begin
      ce112_d = 1'b1;
      #1;
      $sformat(got, "%b", ce112_u);
      vc_check("e112b", "V-112", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE116
  // ==================================================================
  // V-116 $monitor("%v") when only the strength changes (We1 -> St1)
  //      21.2.3 / M2 4.4, 7 (Q-2).  Provisional: only the first line.
  //      (@(n): vcs_check_net.v, n116a)
  // ==================================================================
  wire ce116_n;
  reg ce116_d, ce116_e;
  assign (weak0, weak1) ce116_n = ce116_d;
  bufif1 g116 (ce116_n, ce116_d, ce116_e);

  task ce_case;
    begin
      ce116_d = 1'b1;
      ce116_e = 1'b0;
      #1;
      $monitor("VCSRAW e116a %v", ce116_n);
      #1;
      ce116_e = 1'b1;
      #1;
      $monitoroff;
      vc_raw_chk("e116a", "V-116", "We1");
    end
  endtask
`endif

`ifdef VCSCHK_CE117D
  // ==================================================================
  // V-117 an input port driven inside the child (port coercion); the port
  //      is connected to a bit-select that has no other driver  23.3.3 /
  //      M2 4.5 (U-5).  Provisional: the parent sees the value.
  // ==================================================================
  wire [3:0] ce117_b;
  reg ce117_d;
  vcs_check_ce_m117 u117 (.i(ce117_b[0]), .d(ce117_d));

  task ce_case;
    begin
      ce117_d = 1'b0;
      #1;
      $sformat(got, "%b", ce117_b[0]);
      vc_check("e117d", "V-117", got, "0");
    end
  endtask
`endif

`ifdef VCSCHK_CE119A
  // ==================================================================
  // V-119 a reg on the output terminal of a gate  28.5 / M2 4.10.
  //      Provisional: error (SM0029).
  // ==================================================================
  reg ce119_y, ce119_d;
  buf g119 (ce119_y, ce119_d);

  task ce_case;
    begin
      ce119_d = 1'b1;
      #1;
      $sformat(got, "%b", ce119_y);
      vc_check("e119a", "V-119", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE119B
  // ==================================================================
  // V-119 a logic variable on the output terminal of a gate  28.5, 6.5 /
  //      M2 4.10.  Run with -sverilog.  Provisional: error (SM0029).
  // ==================================================================
  logic ce119_y;
  reg ce119_d;
  buf g119 (ce119_y, ce119_d);

  task ce_case;
    begin
      ce119_d = 1'b1;
      #1;
      $sformat(got, "%b", ce119_y);
      vc_check("e119b", "V-119", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE119C
  // ==================================================================
  // V-119 a reg on a terminal of tran  28.8 / M2 4.10.
  //      Provisional: error (SM0029).
  // ==================================================================
  reg ce119_y;
  wire ce119_w;
  tran g119 (ce119_y, ce119_w);

  task ce_case;
    begin
      ce119_y = 1'b1;
      #1;
      $sformat(got, "%b", ce119_w);
      vc_check("e119c", "V-119", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE120A
  // ==================================================================
  // V-120 a 2-bit net (2'b10) on the input terminal of a gate  28.3 /
  //      M2 4.10.  Provisional: bit 0 is used, with a warning (SM0127).
  // ==================================================================
  wire [1:0] ce120_a;
  reg [1:0] ce120_d;
  wire ce120_y;
  assign ce120_a = ce120_d;
  buf g120 (ce120_y, ce120_a);

  task ce_case;
    begin
      ce120_d = 2'b10;
      #1;
      $sformat(got, "%b", ce120_y);
      vc_check("e120a", "V-120", got, "0");
    end
  endtask
`endif

`ifdef VCSCHK_CE120B
  // ==================================================================
  // V-120 a 2-bit net on the output terminal of a gate  28.3 / M2 4.10.
  //      Provisional: bit 0 is driven, with a warning (SM0127).
  // ==================================================================
  wire [1:0] ce120_y;
  reg ce120_d;
  buf g120 (ce120_y, ce120_d);

  task ce_case;
    begin
      ce120_d = 1'b1;
      #1;
      $sformat(got, "%b", ce120_y);
      vc_check("e120b", "V-120", got, "z1");
    end
  endtask
`endif

  // ==================================================================
  // V-121 force (a), release (b), assign (c) and deassign (d) inside a
  //      function  13.4.4, 10.6 (1364-2005 10.4.4) / M2 5.1.
  //      Provisional: error (SM0034).
  // ==================================================================
`ifdef VCSCHK_CE121A
`define CE121_ID "e121a"
`define CE121_STMT force ce121_v = 4'h7
`endif
`ifdef VCSCHK_CE121B
`define CE121_ID "e121b"
`define CE121_STMT release ce121_v
`endif
`ifdef VCSCHK_CE121C
`define CE121_ID "e121c"
`define CE121_STMT assign ce121_v = 4'h7
`endif
`ifdef VCSCHK_CE121D
`define CE121_ID "e121d"
`define CE121_STMT deassign ce121_v
`endif

`ifdef CE121_ID
  reg [3:0] ce121_v, ce121_r;

  function [3:0] ce121_f;
    input [3:0] a;
    begin
      `CE121_STMT;
      ce121_f = a;
    end
  endfunction

  task ce_case;
    begin
      ce121_v = 4'h1;
      ce121_r = ce121_f(4'h3);
      #1;
      $sformat(got, "%h %h", ce121_r, ce121_v);
      vc_check(`CE121_ID, "V-121", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE122A
  // ==================================================================
  // V-122 a net delay in the declaration inside the child, on nets of the
  //      same type joined by an inout port  23.3.3.7, 6.7 / M2 4.5.
  //      The parent drives the net.  Prints the time from the change of
  //      the driver to the change of the parent net and of the child net.
  //      a: wire (parent), wire #3 (child):
  //         "3 3" = one net, the inner delay is used
  //         "0 0" = one net, the inner delay is ignored
  //         "0 3" = two nets
  //      b: wire #5 (parent), wire #3 (child):
  //         "5 5" = the outer delay is used   "3 3" = the inner one
  //         "5 8" = two nets                  "8 8" = the sum
  // ==================================================================
  wire ce122_n;
  wire #5 ce122_m;
  reg ce122_d;
  integer ce122_t0, ce122_tn, ce122_tm;
  assign ce122_n = ce122_d;
  assign ce122_m = ce122_d;
  vcs_check_ce_m122 u122n (.p(ce122_n));
  vcs_check_ce_m122 u122m (.p(ce122_m));
  always @(ce122_n) ce122_tn = $time;
  always @(ce122_m) ce122_tm = $time;

  task ce_case;
    begin
      ce122_d = 1'b0;
      #30;
      ce122_t0 = $time;
      ce122_d = 1'b1;
      #30;
      $sformat(got, "%0d %0d", ce122_tn - ce122_t0, u122n.t - ce122_t0);
      vc_check("e122a", "V-122", got, "3 3");
      $sformat(got, "%0d %0d", ce122_tm - ce122_t0, u122m.t - ce122_t0);
      vc_check("e122b", "V-122", got, "5 5");
    end
  endtask
`endif

`ifdef VCSCHK_CE122C
  // ==================================================================
  // V-122 the charge strength in the declaration inside the child, on
  //      trireg nets joined by an inout port  23.3.3.7, 6.6.4 / M2 4.5.
  //      Prints the held strength of the parent net and the child net.
  //      c: trireg (parent), trireg (small) (child):
  //         "Sm1 Sm1" = the inner one is used, "Me1 Me1" = the default
  //         medium of the outer one is used, "Me1 Sm1" = two nets
  //      d: trireg (large) (parent), trireg (small) (child):
  //         "La1 La1" = the outer one is used
  // ==================================================================
  trireg ce122_n;
  trireg (large) ce122_m;
  reg ce122_d, ce122_e;
  bufif1 g122n (ce122_n, ce122_d, ce122_e);
  bufif1 g122m (ce122_m, ce122_d, ce122_e);
  vcs_check_ce_m122 u122n (.p(ce122_n));
  vcs_check_ce_m122 u122m (.p(ce122_m));

  task ce_case;
    begin
      ce122_d = 1'b1;
      ce122_e = 1'b1;
      #1;
      ce122_e = 1'b0;
      #1;
      $sformat(got, "%v %v", ce122_n, u122n.p);
      vc_check("e122c", "V-122", got, "Sm1 Sm1");
      $sformat(got, "%v %v", ce122_m, u122m.p);
      vc_check("e122d", "V-122", got, "La1 La1");
    end
  endtask
`endif

  // ==================================================================
  // V-123 forms outside the standard that Icarus accepts
  //      10.6, 28.10 / M2 11.  Provisional: errors.
  //      a: force of a bit-select of a variable (SM0030)
  //      b: procedural assign to a bit-select of a variable (SM0030)
  //      c: pullup with two terminals (SM0028)
  //      (An instance with "#1" without parentheses: V-72, run ce72.)
  //      If it compiles, got shows what it does: a, b: the variable
  //      (4'b0000 before; bit 1 is set to 1), c: the two nets.
  // ==================================================================
`ifdef VCSCHK_CE123A
  reg [3:0] ce123_r;

  task ce_case;
    begin
      ce123_r = 4'b0000;
      #1;
      force ce123_r[1] = 1'b1;
      #1;
      $sformat(got, "%b", ce123_r);
      vc_check("e123a", "V-123", got, "(compile error)");
    end
  endtask
`endif
`ifdef VCSCHK_CE123B
  reg [3:0] ce123_r;

  task ce_case;
    begin
      ce123_r = 4'b0000;
      #1;
      assign ce123_r[1] = 1'b1;
      #1;
      $sformat(got, "%b", ce123_r);
      vc_check("e123b", "V-123", got, "(compile error)");
    end
  endtask
`endif
`ifdef VCSCHK_CE123C
  wire ce123_a, ce123_b;
  pullup g123 (ce123_a, ce123_b);

  task ce_case;
    begin
      #1;
      $sformat(got, "%b %b", ce123_a, ce123_b);
      vc_check("e123c", "V-123", got, "(compile error)");
    end
  endtask
`endif

`ifdef VCSCHK_CE124A
  // ==================================================================
  // V-124 force {a, b} = {b, c}: the right side reads a net that the same
  //      force drives  10.6.2 / M2 5.1.  a and b are driven to 0; prints
  //      a and b.
  //      a: 1 ns after the force with c = 1
  //         "1 1" = evaluated again until nothing changes
  //         "0 1" = evaluated once (a keeps the old b)
  //      b: 1 ns after c changes to 0
  //         "0 0" = follows c completely   "1 0" = a is one step behind
  //         "1 1" = the force does not follow c at all
  // ==================================================================
  wire ce124_a, ce124_b;
  reg ce124_c, ce124_d;
  assign ce124_a = ce124_d;
  assign ce124_b = ce124_d;

  task ce_case;
    begin
      ce124_d = 1'b0;
      ce124_c = 1'b1;
      #1;
      force {ce124_a, ce124_b} = {ce124_b, ce124_c};
      #1;
      $sformat(got, "%b %b", ce124_a, ce124_b);
      vc_check("e124a", "V-124", got, "1 1");
      ce124_c = 1'b0;
      #1;
      $sformat(got, "%b %b", ce124_a, ce124_b);
      vc_check("e124b", "V-124", got, "0 0");
    end
  endtask
`endif

`ifdef VCSCHK_CE124C
  // ==================================================================
  // V-124 the same net twice on the left side: force {a, a} = 2'b10
  //      10.6.2 / M2 5.1.   c: value of a
  //      0 = the rightmost bit of the right side is used, 1 = the leftmost
  //      bit, x = the two bits conflict
  // ==================================================================
  wire ce124_a;
  reg ce124_d;
  assign ce124_a = ce124_d;

  task ce_case;
    begin
      ce124_d = 1'bz;                   // neither 0 nor 1 without the force
      #1;
      force {ce124_a, ce124_a} = 2'b10;
      #1;
      $sformat(got, "%b", ce124_a);
      vc_check("e124c", "V-124", got, "0");
    end
  endtask
`endif

`ifdef VCSCHK_CE124D
  // ==================================================================
  // V-124 force a = ~a: endless loop, error, or evaluated once?
  //      10.6.2 / M2 5.1.  This run MAY NOT END BY ITSELF: use a time
  //      limit (run_vcs.sh stops it after 60 s, exit=124 or 137).
  //      Raw lines (the VCSCHK line comes first, before the force):
  //        VCSRAW e124d before 0     always
  //        VCSRAW e124d after <a>    only if the simulator goes on
  //      Provisional: only the first line; sv-sim stops with a runtime
  //      error (RT0002).
  // ==================================================================
  reg ce124_a;

  task ce_case;
    begin
      ce124_a = 1'b0;
      #1;
      vc_raw_chk("e124d", "V-124", "before 0");
      $display("VCSRAW e124d before %b", ce124_a);
`ifndef VCSCHK_NOFFLUSH
      $fflush;
`endif
      #1;
      force ce124_a = ~ce124_a;
      #1;
      $display("VCSRAW e124d after %b", ce124_a);
    end
  endtask
`endif

`ifdef VCSCHK_CE125A
  // ==================================================================
  // V-125 (a), (b), (c) force of a net that is joined to other nets by
  //      tran  10.6.2, 28.8 / M2 4.9.6 (test-plan W-26).
  //      a: force n = 1; values of n and of four other nets:
  //           w (tran, no driver), r (rtran, no driver),
  //           d (tran, driven St0), p (tran, pulldown)
  //         expected "1 1 1 x 1".  0/z at w and r = the force does not
  //         pass the switch; 0 at d = only the driver counts;
  //         1 at d = the force itself reaches d
  //      b: the strengths of the same nets
  //      c: St1 (net s) -tran- m -tran- Pu0 (net q), force m = z;
  //         values s m q: "1 z 0" = the force cuts the path,
  //         "1 z 1" or "1 1 1" = the St1 still reaches q
  //      d: St1 (net s) -tran- m -tran- v (no driver), force m = 0;
  //         values s m v (reference: "x 0 0")
  //      e: the same nets in the statement right after "release m;"
  //         "1 1 1" = the network is solved at once
  //      f: the same nets 1 ns later (reference: "1 1 1")
  // ==================================================================
  wire ce125_n1, ce125_n2, ce125_n3, ce125_n4;
  wire ce125_w, ce125_r, ce125_d, ce125_p;
  wire ce125_s, ce125_m, ce125_q;
  wire ce125_s2, ce125_m2, ce125_v;
  reg ce125_0, ce125_1;
  tran g125a (ce125_n1, ce125_w);
  rtran g125b (ce125_n2, ce125_r);
  tran g125c (ce125_n3, ce125_d);
  assign ce125_d = ce125_0;
  tran g125d (ce125_n4, ce125_p);
  pulldown g125e (ce125_p);
  assign ce125_s = ce125_1;
  tran g125f (ce125_s, ce125_m);
  tran g125g (ce125_m, ce125_q);
  assign (pull0, pull1) ce125_q = ce125_0;
  assign ce125_s2 = ce125_1;
  tran g125h (ce125_s2, ce125_m2);
  tran g125i (ce125_m2, ce125_v);

  task ce_case;
    reg [2:0] v0, v1;
    begin
      ce125_0 = 1'b0;
      ce125_1 = 1'b1;
      #1;
      force ce125_n1 = 1'b1;
      force ce125_n2 = 1'b1;
      force ce125_n3 = 1'b1;
      force ce125_n4 = 1'b1;
      #1;
      $sformat(got, "%b %b %b %b %b", ce125_n1, ce125_w, ce125_r, ce125_d,
               ce125_p);
      vc_check("e125a", "V-125", got, "1 1 1 x 1");
      $sformat(got, "%v %v %v %v %v", ce125_n1, ce125_w, ce125_r, ce125_d,
               ce125_p);
      vc_check("e125b", "V-125", got, "St1 St1 Pu1 StX St1");
      force ce125_m = 1'bz;
      #1;
      $sformat(got, "%b %b %b", ce125_s, ce125_m, ce125_q);
      vc_check("e125c", "V-125", got, "1 z 0");
      force ce125_m2 = 1'b0;
      #1;
      v0 = {ce125_s2, ce125_m2, ce125_v};
      release ce125_m2;
      v1 = {ce125_s2, ce125_m2, ce125_v};
      #1;
      $sformat(got, "%b %b %b", v0[2], v0[1], v0[0]);
      vc_check("e125d", "V-125", got, "x 0 0");
      $sformat(got, "%b %b %b", v1[2], v1[1], v1[0]);
      vc_check("e125e", "V-125", got, "1 1 1");
      $sformat(got, "%b %b %b", ce125_s2, ce125_m2, ce125_v);
      vc_check("e125f", "V-125", got, "1 1 1");
    end
  endtask
`endif

`ifdef VCSCHK_CE125G
  // ==================================================================
  // V-125 (e) force of a supply0 net that is joined to a net by tran
  //      6.6.6, 10.6.2, 28.8 / M2 4.9.4, 4.9.6 (test-plan W-42).
  //      g: values of the supply net and of the other net, force to 1
  //         "1 1" = the forced value passes   "1 0" = the other net still
  //         gets the supply value   "0 0" = the force has no effect
  //      h: strengths of the same
  //      i: values after the release (reference: "0 0")
  // ==================================================================
  supply0 ce125_g;
  wire ce125_c;
  tran g125 (ce125_g, ce125_c);

  task ce_case;
    begin
      #1;
      force ce125_g = 1'b1;
      #1;
      $sformat(got, "%b %b", ce125_g, ce125_c);
      vc_check("e125g", "V-125", got, "1 1");
      $sformat(got, "%v %v", ce125_g, ce125_c);
      vc_check("e125h", "V-125", got, "St1 St1");
      release ce125_g;
      #1;
      $sformat(got, "%b %b", ce125_g, ce125_c);
      vc_check("e125i", "V-125", got, "0 0");
    end
  endtask
`endif

`ifdef VCSCHK_CE125J
  // ==================================================================
  // V-125 (d) force and release of a trireg without a driver, no switch
  //      6.6.4, 10.6.2 / M2 4.7, 4.9.6 (test-plan W-30).
  //      j: t holds 0; force t = 1; release.  Values before, during and
  //         after the force: "0 1 1" = the forced value stays as the
  //         charge, "0 1 0" = back to the charge before the force
  //      k: strength after the release
  //      l: u = trireg #(0, 0, 50) holds 0, its driver goes off at +0;
  //         force u = 1 at +20, release at +40.  Time of the change of u
  //         to x: 90 = counted from the release, 50 = from the driver off,
  //         70 = from the force, none = no decay any more
  //      (force to z: run ce84m)
  // ==================================================================
  trireg ce125_t;
  trireg #(0, 0, 50) ce125_u;
  reg ce125_d, ce125_e;
  reg ce125_v0, ce125_v1;
  integer ce125_tx, ce125_t0;
  bufif1 g125t (ce125_t, ce125_d, ce125_e);
  bufif1 g125u (ce125_u, ce125_d, ce125_e);
  always @(ce125_u) if (ce125_u === 1'bx) ce125_tx = $time;

  task ce_case;
    begin
      ce125_d = 1'b0;
      ce125_e = 1'b1;
      #10;
      ce125_tx = -1;
      ce125_t0 = $time;
      ce125_e = 1'b0;                   // +0
      #20;
      ce125_v0 = ce125_t;
      force ce125_t = 1'b1;             // +20
      force ce125_u = 1'b1;
      #20;
      ce125_v1 = ce125_t;
      release ce125_t;                  // +40
      release ce125_u;
      #10;
      $sformat(got, "%b %b %b", ce125_v0, ce125_v1, ce125_t);
      vc_check("e125j", "V-125", got, "0 1 1");
      $sformat(got, "%v", ce125_t);
      vc_check("e125k", "V-125", got, "Me1");
      #150;
      if (ce125_tx < 0) got = "none";
      else $sformat(got, "%0d", ce125_tx - ce125_t0);
      vc_check("e125l", "V-125", got, "90");
    end
  endtask
`endif

`ifdef VCSCHK_CE125M
  // ==================================================================
  // V-125 (d) the same in a switch network: t = trireg (medium) and
  //      u = trireg (small), both holding 0 and joined by tran; force
  //      t = 1; release  6.6.4, 10.6.2, 28.8 / M2 4.9.6 (W-30).
  //      m: values of t and u after the release: "1 1" = the forced value
  //         stays as the charge, "0 0" = back to the charge before it
  //      n: strengths of the same
  // ==================================================================
  trireg (medium) ce125_t;
  trireg (small) ce125_u;
  reg ce125_d, ce125_e;
  bufif1 g125t (ce125_t, ce125_d, ce125_e);
  tran g125 (ce125_t, ce125_u);

  task ce_case;
    begin
      ce125_d = 1'b0;
      ce125_e = 1'b1;
      #1;
      ce125_e = 1'b0;
      #1;
      force ce125_t = 1'b1;
      #1;
      release ce125_t;
      #1;
      $sformat(got, "%b %b", ce125_t, ce125_u);
      vc_check("e125m", "V-125", got, "1 1");
      $sformat(got, "%v %v", ce125_t, ce125_u);
      vc_check("e125n", "V-125", got, "Me1 Me1");
    end
  endtask
`endif

  // ==================================================================
  // V-125 release of a net with a net delay (wire #5)  6.7, 10.6.2 /
  //      M2 4.9.6, 4.11.
  //      ce125o: the net alone (items o, q)
  //      ce125p: the net joined to another net by tran (items p, r)
  //      o, p: the driver is 0 all the time, the net is forced to 1.
  //         Time from the release to the change of the net to 0:
  //         0 = the release does not use the net delay, 5 = it does
  //      q, r: the driver changes from 0 to 1, 2 ns later the net (forced
  //         to x) is released.  Prints the value of the net in the
  //         statement after the release, and the time from the release to
  //         the change of the net to 1:
  //         "0 3" = back to the old value, the delay goes on as if there
  //                 had been no force
  //         "1 0" = back to the value of the driver at once
  //         "x 3" / "x 5" = x until the delay (from the change of the
  //                 driver / from the release) is over
  // ==================================================================
`ifdef VCSCHK_CE125O
`define CE125_ID1 "e125o"
`define CE125_ID2 "e125q"
`define CE125_EXP2 "0 3"
`endif
`ifdef VCSCHK_CE125P
`define CE125_ID1 "e125p"
`define CE125_ID2 "e125r"
`define CE125_EXP2 "1 0"
`endif
`ifdef CE125_ID1
  wire #5 ce125_n;
  reg ce125_d, ce125_v;
  integer ce125_t0, ce125_t1, ce125_tr; // changes to 0, to 1; the release
  assign ce125_n = ce125_d;
`ifdef VCSCHK_CE125P
  wire ce125_c;
  tran g125 (ce125_n, ce125_c);
`endif
  always @(ce125_n) begin
    if (ce125_n === 1'b0) ce125_t0 = $time;
    if (ce125_n === 1'b1) ce125_t1 = $time;
  end

  task ce_case;
    begin
      ce125_d = 1'b0;
      #20;
      force ce125_n = 1'b1;
      #20;
      ce125_t0 = -1;
      ce125_tr = $time;
      release ce125_n;
      #20;
      if (ce125_t0 < 0) got = "none";
      else $sformat(got, "%0d", ce125_t0 - ce125_tr);
      vc_check(`CE125_ID1, "V-125", got, "0");
      force ce125_n = 1'bx;
      #20;
      ce125_d = 1'b1;
      #2;
      ce125_t1 = -1;
      ce125_tr = $time;
      release ce125_n;
      ce125_v = ce125_n;
      #20;
      if (ce125_t1 < 0) $sformat(got, "%b none", ce125_v);
      else $sformat(got, "%b %0d", ce125_v, ce125_t1 - ce125_tr);
      vc_check(`CE125_ID2, "V-125", got, `CE125_EXP2);
    end
  endtask
`endif

`ifdef VCSCHK_CE129
  // ==================================================================
  // V-129 charge sharing with a net behind it: t1 = trireg (medium)
  //      holding 1 -tranif1- t2 = trireg (small) holding 0 -rtran- w
  //      6.6.4.1, 28.8, 28.14 / M2 4.9.2 (W-18).  Order: t1 t2 w.
  //      a, b: values and strengths with the switch on
  //         w = 1: only the winning charge passes t2
  //         w = x: the losing 0 of t2 reaches w as well
  //      c, d: values and strengths after the switch is off again
  //         t2 = 1: t2 keeps the value it got, with its own size
  // ==================================================================
  trireg (medium) ce129_t1;
  trireg (small) ce129_t2;
  wire ce129_w;
  reg ce129_d1, ce129_d2, ce129_e, ce129_c;
  bufif1 g129a (ce129_t1, ce129_d1, ce129_e);
  bufif1 g129b (ce129_t2, ce129_d2, ce129_e);
  tranif1 g129c (ce129_t1, ce129_t2, ce129_c);
  rtran g129d (ce129_t2, ce129_w);

  task ce_case;
    begin
      ce129_c = 1'b0;
      ce129_d1 = 1'b1;
      ce129_d2 = 1'b0;
      ce129_e = 1'b1;
      #1;
      ce129_e = 1'b0;
      #1;
      ce129_c = 1'b1;
      #1;
      $sformat(got, "%b %b %b", ce129_t1, ce129_t2, ce129_w);
      vc_check("e129a", "V-129", got, "1 1 1");
      $sformat(got, "%v %v %v", ce129_t1, ce129_t2, ce129_w);
      vc_check("e129b", "V-129", got, "Me1 Me1 Sm1");
      ce129_c = 1'b0;
      #1;
      $sformat(got, "%b %b %b", ce129_t1, ce129_t2, ce129_w);
      vc_check("e129c", "V-129", got, "1 1 1");
      $sformat(got, "%v %v %v", ce129_t1, ce129_t2, ce129_w);
      vc_check("e129d", "V-129", got, "Me1 Sm1 Sm1");
    end
  endtask
`endif

`ifdef VCSCHK_CE130
  // ==================================================================
  // V-130 a conflict of two charges with a wor behind it: t1 = trireg
  //      holding 1 -tranif1- t2 = trireg holding 0 -tran- w (wor)
  //      6.6.4.1, 28.8, 28.12.4 / M2 4.9.1 (P2), 4.9.2.  Order: t1 t2 w.
  //      i, j: values and strengths with the switch on
  //         w = x: the conflict (x) passes; w = 1: the wor gets 0 and 1
  //      (the conflicts of drivers: run sw, n130a-h)
  // ==================================================================
  trireg (medium) ce130_t1, ce130_t2;
  wor ce130_w;
  reg ce130_d1, ce130_d2, ce130_e, ce130_c;
  bufif1 g130a (ce130_t1, ce130_d1, ce130_e);
  bufif1 g130b (ce130_t2, ce130_d2, ce130_e);
  tranif1 g130c (ce130_t1, ce130_t2, ce130_c);
  tran g130d (ce130_t2, ce130_w);

  task ce_case;
    begin
      ce130_c = 1'b0;
      ce130_d1 = 1'b1;
      ce130_d2 = 1'b0;
      ce130_e = 1'b1;
      #1;
      ce130_e = 1'b0;
      #1;
      ce130_c = 1'b1;
      #1;
      $sformat(got, "%b %b %b", ce130_t1, ce130_t2, ce130_w);
      vc_check("e130i", "V-130", got, "x x x");
      $sformat(got, "%v %v %v", ce130_t1, ce130_t2, ce130_w);
      vc_check("e130j", "V-130", got, "MeX MeX MeX");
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

`ifdef CE88_ID
module vcs_check_ce_m88 (p, d, e);
  inout p;
  input d, e;
  `CE88_IN p;
  bufif1 g (p, d, e);
endmodule
`endif

`ifdef VCSCHK_CE88W1
module vcs_check_ce_m88w1 (p, d);
  inout [7:0] p;
  input [7:0] d;
  assign p = d;
endmodule
`endif

`ifdef VCSCHK_CE88W2
module vcs_check_ce_m88w2 (p, d);
  inout [3:0] p;
  input [3:0] d;
  assign p = d;
endmodule
`endif

`ifdef VCSCHK_CE89
module vcs_check_ce_m89 (i, on);
  input [7:0] i;
  input on;
  wire [7:0] use_i;
  wire y;
  assign use_i = i;
  nmos g (y, i[0], on);
  pulldown p (y);
endmodule

module vcs_check_ce_m89o (o);
  output [7:0] o;
  pullup g (o[0]);
endmodule
`endif

`ifdef VCSCHK_CE90D
module vcs_check_ce_m90 (i);
  input i;
  wire use_i;
  assign use_i = i;
endmodule
`endif

`ifdef VCSCHK_CE91
module vcs_check_ce_m91 (o, d);
  output o;
  input d;
  assign o = d;
endmodule
`endif

`ifdef VCSCHK_CE109
// Defined outside the directive (V-109 e).
module vcs_check_ce_m109n (i);
  input i;
  wire use_i;
  assign use_i = i;
endmodule

`unconnected_drive pull1
module vcs_check_ce_m109 (i, io, o);
  input i;
  inout io;
  output o;
  wire use_i, use_io;
  assign use_i = i;
  assign use_io = io;
endmodule

module vcs_check_ce_m109w;
  vcs_check_ce_m109n u (.i());
endmodule
`nounconnected_drive
`endif

`ifdef VCSCHK_CE117D
module vcs_check_ce_m117 (i, d);
  input i;
  input d;
  assign i = d;
endmodule
`endif

`ifdef VCSCHK_CE122A
module vcs_check_ce_m122 (p);
  inout p;
  wire #3 p;
  integer t;
  always @(p) t = $time;
endmodule
`endif

`ifdef VCSCHK_CE122C
module vcs_check_ce_m122 (p);
  inout p;
  trireg (small) p;
endmodule
`endif
