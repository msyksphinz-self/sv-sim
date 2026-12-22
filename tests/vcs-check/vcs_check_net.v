// vcs_check_net.v -- net items of the VCS check set (M2-T20: the M2a items
// of V-79..V-118 that every tool should be able to compile; M2 plan 11).
//
// Run from tests/vcs-check (run_vcs.sh does everything; README 2.4):
//   vcs -full64 vcs_check_net.v -R -l net.log
//   vcs -full64 -sverilog vcs_check_net.v -R -l net_sv.log
// Items that may stop the compile (trireg, net delays, dissimilar net
// types, uwire, ...) are separate runs of vcs_check_ce.v.
//
// svsim= is the sv-sim provisional result and must equal provisional.txt.
// Strength items ask one question each; unless the item says otherwise the
// result is the %v text, whose last character is the value.  The strength
// ranges ([St0, Pu1] etc.) are those of the M2 plan 3.1-3.2:
//   StL = [St0, HiZ]: bufif1 with data 0 and control x
//   StH = [HiZ, St1]: bufif1 with data 1 and control x
// Clause numbers are IEEE 1800-2023 from memory (not verified).
// Only Verilog-2005 constructs, no SV keyword as an identifier.
//
// Time slots: 10: static items   100: V-90, V-91, V-93   200: V-99
//   400: V-101   500: V-115   600: V-116

`timescale 1ns/1ps

module vcs_check_net;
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

  // Wait until the absolute time t.
  task vc_goto;
    input integer t;
    begin
      if ($realtime < t)
        #(t - $realtime);
    end
  endtask

  // Constant 0/1/x/z values used as gate and assignment inputs (variables,
  // so that nothing is a literal connection).  Set at time 0.
  reg r0, r1, rx, rz;

  // ==================================================================
  // V-79 an ambiguous strength L or H read as a value  28.11 / M2 3.1.
  //      a: %b of an L net and of an H net
  //      b: is the value in an expression x (===)?
  //      c: strength after a continuous assignment copies the L/H value
  // ==================================================================
  wire n79_l, n79_h;
  wire [1:0] n79_c;
  bufif1 g79l (n79_l, r0, rx);
  bufif1 g79h (n79_h, r1, rx);
  assign n79_c = {n79_l, n79_h};

  task n79;
    begin
      $sformat(got, "%b %b", n79_l, n79_h);
      vc_check("n79a", "V-79", got, "x x");
      $sformat(got, "%b %b", n79_l === 1'bx, n79_h === 1'bx);
      vc_check("n79b", "V-79", got, "1 1");
      $sformat(got, "%v", n79_c);
      vc_check("n79c", "V-79", got, "StX StX");
    end
  endtask

  // ==================================================================
  // V-80 format of %v  21.2.1.5 / M2 3.7.
  //      a: unambiguous strengths      b: x with one strength on both sides
  //      c: a net without a driver     d: L and H
  //      e: ambiguous, value x, different ends ([St0, Pu1])
  //      f: ambiguous, value 0 ([St0, Pu0])
  //      g: ambiguous, value 1 ([We1, St1]; the order of the two digits)
  //      h: a vector (order and separator)     i: a part-select
  //      j: the same with $display instead of $sformat (raw lines)
  // ==================================================================
  wire n80_su, n80_st, n80_pu, n80_we, n80_px, n80_z, n80_ph;
  wire n80_e, n80_f, n80_g;
  wire [3:0] n80_v;
  assign (supply0, supply1) n80_su = r1;
  assign n80_st = r0;
  assign (pull0, pull1) n80_pu = r1;
  assign (weak0, weak1) n80_we = r0;
  assign (pull0, pull1) n80_px = rx;
  bufif1 (pull0, pull1) g80ph (n80_ph, r1, rx);
  bufif1 g80e (n80_e, r0, rx);
  assign (pull0, pull1) n80_e = r1;
  bufif1 g80f (n80_f, r0, rx);
  assign (pull0, pull1) n80_f = r0;
  bufif1 g80g (n80_g, r1, rx);
  assign (weak0, weak1) n80_g = r1;
  assign n80_v = {r1, r0, rx, rz};

  task n80;
    begin
      $sformat(got, "%v %v %v %v", n80_su, n80_st, n80_pu, n80_we);
      vc_check("n80a", "V-80", got, "Su1 St0 Pu1 We0");
      $sformat(got, "%v", n80_px);
      vc_check("n80b", "V-80", got, "PuX");
      $sformat(got, "%v", n80_z);
      vc_check("n80c", "V-80", got, "HiZ");
      $sformat(got, "%v %v %v", n79_l, n79_h, n80_ph);
      vc_check("n80d", "V-80", got, "StL StH PuH");
      $sformat(got, "%v", n80_e);
      vc_check("n80e", "V-80", got, "65X");
      $sformat(got, "%v", n80_f);
      vc_check("n80f", "V-80", got, "650");
      $sformat(got, "%v", n80_g);
      vc_check("n80g", "V-80", got, "361");
      $sformat(got, "%v", n80_v);
      vc_check("n80h", "V-80", got, "St1 St0 StX HiZ");
      $sformat(got, "%v", n80_v[3:2]);
      vc_check("n80i", "V-80", got, "St1 St0");
      $display("VCSRAW n80j %v %v", n80_pu, n80_e);
      $display("VCSRAW n80j %v", n80_v);
      vc_raw_chk("n80j", "V-80", "Pu1 65X / St1 St0 StX HiZ");
    end
  endtask

  // ==================================================================
  // V-81 combining ambiguous strengths  28.12.2, 28.12.3 / M2 3.2.
  //      a: StL + StH          b: StL + StH + pullup
  //      c: PuL + WeH          d: StL + We1
  //      e: StH + We0          f: StX + Pu1
  //      g: StL + Su1
  // ==================================================================
  wire n81_a, n81_b, n81_c, n81_d, n81_e, n81_f, n81_g;
  bufif1 g81a0 (n81_a, r0, rx);
  bufif1 g81a1 (n81_a, r1, rx);
  bufif1 g81b0 (n81_b, r0, rx);
  bufif1 g81b1 (n81_b, r1, rx);
  pullup g81b2 (n81_b);
  bufif1 (pull0, pull1) g81c0 (n81_c, r0, rx);
  bufif1 (weak0, weak1) g81c1 (n81_c, r1, rx);
  bufif1 g81d0 (n81_d, r0, rx);
  assign (weak0, weak1) n81_d = r1;
  bufif1 g81e0 (n81_e, r1, rx);
  assign (weak0, weak1) n81_e = r0;
  assign n81_f = rx;
  assign (pull0, pull1) n81_f = r1;
  bufif1 g81g0 (n81_g, r0, rx);
  assign (supply0, supply1) n81_g = r1;

  task n81;
    begin
      $sformat(got, "%v", n81_a);
      vc_check("n81a", "V-81", got, "StX");
      $sformat(got, "%v", n81_b);
      vc_check("n81b", "V-81", got, "StX");
      $sformat(got, "%v", n81_c);
      vc_check("n81c", "V-81", got, "53X");
      $sformat(got, "%v", n81_d);
      vc_check("n81d", "V-81", got, "63X");
      $sformat(got, "%v", n81_e);
      vc_check("n81e", "V-81", got, "36X");
      $sformat(got, "%v", n81_f);
      vc_check("n81f", "V-81", got, "StX");
      $sformat(got, "%v", n81_g);
      vc_check("n81g", "V-81", got, "Su1");
    end
  endtask

  // ==================================================================
  // V-82 wired logic with drivers of different strength, and of the same
  //      strength with opposite values  28.12.4 / M2 3.2.
  //      a: wand We0 + St1   b: wor St0 + We1   (the stronger one wins)
  //      c: wand Pu0 + Pu1   d: wor Pu0 + Pu1   (AND / OR)
  // ==================================================================
  wand n82_a, n82_c;
  wor n82_b, n82_d;
  assign (weak0, weak1) n82_a = r0;
  assign n82_a = r1;
  assign n82_b = r0;
  assign (weak0, weak1) n82_b = r1;
  assign (pull0, pull1) n82_c = r0;
  assign (pull0, pull1) n82_c = r1;
  assign (pull0, pull1) n82_d = r0;
  assign (pull0, pull1) n82_d = r1;

  task n82;
    begin
      $sformat(got, "%v", n82_a);
      vc_check("n82a", "V-82", got, "St1");
      $sformat(got, "%v", n82_b);
      vc_check("n82b", "V-82", got, "St0");
      $sformat(got, "%v", n82_c);
      vc_check("n82c", "V-82", got, "Pu0");
      $sformat(got, "%v", n82_d);
      vc_check("n82d", "V-82", got, "Pu1");
    end
  endtask

  // ==================================================================
  // V-83 tri0/tri1 with a weak driver of the opposite value  28.15.1 /
  //      M2 3.3.  a: tri0 + We1   b: tri1 + We0   (the pull wins)
  // ==================================================================
  tri0 n83_a;
  tri1 n83_b;
  assign (weak0, weak1) n83_a = r1;
  assign (weak0, weak1) n83_b = r0;

  task n83;
    begin
      $sformat(got, "%v", n83_a);
      vc_check("n83a", "V-83", got, "Pu0");
      $sformat(got, "%v", n83_b);
      vc_check("n83b", "V-83", got, "Pu1");
    end
  endtask

  // ==================================================================
  // V-86 strength reduction through switches  28.13, 28.14 Table 28-8 /
  //      M2 3.5.  (large through rtran: run ce86.)
  //      a: supply through one rtran
  //      b: strong through 1, 2, 3, 4 and 5 rtran in a row
  //      c: supply through one tran (not resistive)
  //      d: St0 through one rtran against a pullup (equal strengths)
  // ==================================================================
  wire n86_s, n86_s1, n86_t;
  wire n86_0, n86_1, n86_2, n86_3, n86_4, n86_5;
  wire n86_a, n86_b;
  assign (supply0, supply1) n86_s = r1;
  rtran g86s (n86_s, n86_s1);
  tran g86t (n86_s, n86_t);
  assign n86_0 = r1;
  rtran g86_1 (n86_0, n86_1);
  rtran g86_2 (n86_1, n86_2);
  rtran g86_3 (n86_2, n86_3);
  rtran g86_4 (n86_3, n86_4);
  rtran g86_5 (n86_4, n86_5);
  assign n86_a = r0;
  rtran g86d (n86_a, n86_b);
  pullup g86p (n86_b);

  task n86;
    begin
      $sformat(got, "%v", n86_s1);
      vc_check("n86a", "V-86", got, "Pu1");
      $sformat(got, "%v %v %v %v %v", n86_1, n86_2, n86_3, n86_4, n86_5);
      vc_check("n86b", "V-86", got, "Pu1 We1 Me1 Sm1 Sm1");
      $sformat(got, "%v", n86_t);
      vc_check("n86c", "V-86", got, "St1");
      $sformat(got, "%v", n86_b);
      vc_check("n86d", "V-86", got, "PuX");
    end
  endtask

  // ==================================================================
  // V-87 tranif1 with an unknown control: St1 on one side, a pulldown on
  //      the other  28.8 / M2 4.9.
  //      a: the pulldown side, control x    b: the St1 side, control x
  //      c: the pulldown side, control z
  //      d: rtranif1, control x, Su1 on one side, nothing on the other
  // ==================================================================
  wire n87_a, n87_b, n87_c, n87_d, n87_e, n87_f;
  assign n87_a = r1;
  pulldown g87b (n87_b);
  tranif1 g87ab (n87_a, n87_b, rx);
  assign n87_c = r1;
  pulldown g87d (n87_d);
  tranif1 g87cd (n87_c, n87_d, rz);
  assign (supply0, supply1) n87_e = r1;
  rtranif1 g87ef (n87_e, n87_f, rx);

  task n87;
    begin
      $sformat(got, "%v", n87_b);
      vc_check("n87a", "V-87", got, "56X");
      $sformat(got, "%v", n87_a);
      vc_check("n87b", "V-87", got, "St1");
      $sformat(got, "%v", n87_d);
      vc_check("n87c", "V-87", got, "56X");
      $sformat(got, "%v", n87_f);
      vc_check("n87d", "V-87", got, "PuH");
    end
  endtask

  // ==================================================================
  // V-110 bus conflicts  28.12 / M2 3.2.
  //      a, b: two enabled bufif1 with opposite data (value, strength)
  //      c, d: the same with a pullup (value, strength)
  //      e: one enabled bufif1 with data 0 and a pullup
  // ==================================================================
  wire n110_a, n110_c, n110_e;
  bufif1 g110a0 (n110_a, r0, r1);
  bufif1 g110a1 (n110_a, r1, r1);
  bufif1 g110c0 (n110_c, r0, r1);
  bufif1 g110c1 (n110_c, r1, r1);
  pullup g110c2 (n110_c);
  bufif1 g110e0 (n110_e, r0, r1);
  pullup g110e1 (n110_e);

  task n110;
    begin
      $sformat(got, "%b", n110_a);
      vc_check("n110a", "V-110", got, "x");
      $sformat(got, "%v", n110_a);
      vc_check("n110b", "V-110", got, "StX");
      $sformat(got, "%b", n110_c);
      vc_check("n110c", "V-110", got, "x");
      $sformat(got, "%v", n110_c);
      vc_check("n110d", "V-110", got, "StX");
      $sformat(got, "%v", n110_e);
      vc_check("n110e", "V-110", got, "St0");
    end
  endtask

  // ==================================================================
  // V-113 PuL + Pu1 (D4-a, M2 3.2 appendix A-6): bufif1 (pull0, pull1)
  //      with data 0 and control x, and a pullup.
  //      a: value   b: strength
  //      Set definition: [Pu0, Pu1] = PuX.  The other reading of
  //      28.12.3 gives Pu1.
  // ==================================================================
  wire n113_n;
  bufif1 (pull0, pull1) g113a (n113_n, r0, rx);
  pullup g113b (n113_n);

  task n113;
    begin
      $sformat(got, "%b", n113_n);
      vc_check("n113a", "V-113", got, "x");
      $sformat(got, "%v", n113_n);
      vc_check("n113b", "V-113", got, "PuX");
    end
  endtask

  // ==================================================================
  // V-114 StL + Pu0 + WeH (D4-b, M2 3.2 appendix A-7).
  //      a: value   b: strength
  //      c: strength with the drivers written in the reverse order (the
  //         literal reading of 28.12.3 depends on the order)
  //      Set definition: [St0, Pu0] = 650, value 0.  The literal reading
  //      gives [St0, We1], value x.
  // ==================================================================
  wire n114_n, n114_r;
  bufif1 g114a (n114_n, r0, rx);
  pulldown g114b (n114_n);
  bufif1 (weak0, weak1) g114c (n114_n, r1, rx);
  bufif1 (weak0, weak1) g114d (n114_r, r1, rx);
  pulldown g114e (n114_r);
  bufif1 g114f (n114_r, r0, rx);

  task n114;
    begin
      $sformat(got, "%b", n114_n);
      vc_check("n114a", "V-114", got, "0");
      $sformat(got, "%v", n114_n);
      vc_check("n114b", "V-114", got, "650");
      $sformat(got, "%v", n114_r);
      vc_check("n114c", "V-114", got, "650");
    end
  endtask

  // ==================================================================
  // V-117 ports connected to a bit-select  23.3.3 / M2 4.5 (U-5: the port
  //      is an alias of the bit and keeps the strength).
  //      a: Pu1 seen by the child through an input port
  //      b: the child's pullup seen by the parent through an output port
  //      c: the child's pullup against St0 in the parent (value)
  //      (driving an input port inside the child: run ce117d)
  // ==================================================================
  wire [3:0] n117_b;
  assign (pull0, pull1) n117_b[0] = r1;
  assign n117_b[2] = r0;
  vcs_check_net_p117 u117a (.i(n117_b[0]), .o(n117_b[1]));
  vcs_check_net_p117 u117b (.i(n117_b[0]), .o(n117_b[2]));

  task n117;
    begin
      $sformat(got, "%v", u117a.i);
      vc_check("n117a", "V-117", got, "Pu1");
      $sformat(got, "%v", n117_b[1]);
      vc_check("n117b", "V-117", got, "Pu1");
      $sformat(got, "%b", n117_b[2]);
      vc_check("n117c", "V-117", got, "0");
    end
  endtask

  // ==================================================================
  // V-118 @(posedge n) at time 0 on a tri1 net (a) and on a net with a
  //      pullup (b)  9.4.2 / M2 4.12.  "none" = no event was seen.
  // ==================================================================
  tri1 n118_t;
  wire n118_p;
  pullup g118 (n118_p);
  reg n118_st, n118_sp;                 // stay x unless the event occurs
  always @(posedge n118_t) n118_st = 1'b1;
  always @(posedge n118_p) n118_sp = 1'b1;

  task n118;
    begin
      if (n118_st === 1'b1) got = "event"; else got = "none";
      vc_check("n118a", "V-118", got, "none");
      if (n118_sp === 1'b1) got = "event"; else got = "none";
      vc_check("n118b", "V-118", got, "none");
    end
  endtask

  // ==================================================================
  // V-102 a gate whose input never changes  28.4, 28.5 / M2 4.4.
  //      a: not (y, 1'b0) read at time 0 after #0   b: the same at 10 ns
  // ==================================================================
  wire n102_y;
  reg n102_v;
  not g102 (n102_y, 1'b0);
  initial begin
    #0;
    n102_v = n102_y;
  end

  task n102;
    begin
      $sformat(got, "%b", n102_v);
      vc_check("n102a", "V-102", got, "1");
      $sformat(got, "%b", n102_y);
      vc_check("n102b", "V-102", got, "1");
    end
  endtask

  // ==================================================================
  // V-90 force on the name of a port inside the child, seen from the
  //      parent (scalar net connected by name, driven to 1 in the parent)
  //      10.6.2, 23.3.3 / M2 5.1.
  //      a: input port   b: inout port   c: the input port after release
  // ==================================================================
  wire n90_i, n90_io;
  assign n90_i = r1;
  assign n90_io = r1;
  vcs_check_net_p90 u90 (.i(n90_i), .io(n90_io));

  task n90;
    begin
      force u90.i = 1'b0;
      #1;
      $sformat(got, "%b", n90_i);
      vc_check("n90a", "V-90", got, "0");
      force u90.io = 1'b0;
      #1;
      $sformat(got, "%b", n90_io);
      vc_check("n90b", "V-90", got, "0");
      release u90.i;
      release u90.io;
      #1;
      $sformat(got, "%b", n90_i);
      vc_check("n90c", "V-90", got, "1");
    end
  endtask

  // ==================================================================
  // V-91 a variable after release  10.6.2 / M2 5.1.
  //      a: no assign active: keeps the forced value
  //      b: a procedural assign is active: back to its value
  //      (a variable driven by an output port: run ce91)
  // ==================================================================
  reg [3:0] n91_a, n91_b, n91_s;

  task n91;
    begin
      n91_a = 4'h3;
      force n91_a = 4'h5;
      #1;
      release n91_a;
      #1;
      $sformat(got, "%h", n91_a);
      vc_check("n91a", "V-91", got, "5");
      n91_s = 4'h2;
      assign n91_b = n91_s;
      #1;
      force n91_b = 4'hf;
      #1;
      release n91_b;
      #1;
      $sformat(got, "%h", n91_b);
      vc_check("n91b", "V-91", got, "2");
      deassign n91_b;
    end
  endtask

  // ==================================================================
  // V-93 force with a variable on the right side  10.6.2 / M2 5.1.
  //      a, b: a forced variable / net follows a later change of it
  //      c, d: a forced variable / net read by the next statement
  // ==================================================================
  reg [3:0] n93_r, n93_s, n93_v1, n93_v2;
  wire [3:0] n93_w;
  assign n93_w = 4'h0;

  task n93;
    begin
      n93_r = 4'h0;
      n93_s = 4'h6;
      #1;
      force n93_r = n93_s;
      n93_v1 = n93_r;
      force n93_w = n93_s;
      n93_v2 = n93_w;
      #1;
      n93_s = 4'h9;
      #1;
      $sformat(got, "%h", n93_r);
      vc_check("n93a", "V-93", got, "9");
      $sformat(got, "%h", n93_w);
      vc_check("n93b", "V-93", got, "9");
      $sformat(got, "%h", n93_v1);
      vc_check("n93c", "V-93", got, "6");
      $sformat(got, "%h", n93_v2);
      vc_check("n93d", "V-93", got, "6");
      release n93_r;
      release n93_w;
    end
  endtask

  // ==================================================================
  // V-99 delays of continuous assignments  10.3.3 / M2 4.11.
  //      a: a 2 ns pulse through a 5 ns delay: number of output changes
  //      b..g: which delay of #(rise 4, fall 5, turnoff 3) a 4-bit
  //         assignment uses (time of the last output change):
  //         b 0001->0000   c 0000->0001   d 0001->zzzz   e 0000->0x00
  //         f xxxx->0000   g 0001->0010
  //         (e: 4 = rise, 3 = the minimum; g: 5 = bit by bit)
  //      h: assign #0 read after one #0 of the writer: 1 = behaves like
  //         no delay, 0 = the update is still waiting
  // ==================================================================
  reg n99_a, n99_za, n99_zv;
  wire n99_y, n99_z;
  reg [3:0] n99_va;
  wire [3:0] n99_vy;
  integer n99_n, n99_t, n99_t0;
  assign #5 n99_y = n99_a;
  assign #(4, 5, 3) n99_vy = n99_va;
  assign #0 n99_z = n99_za;
  always @(n99_y) n99_n = n99_n + 1;
  always @(n99_vy) n99_t = $time;

  // Settle at "from", then change to "to" and put the delay in got.
  task n99_step;
    input [3:0] from;
    input [3:0] to;
    begin
      n99_va = from;
      #10;
      n99_t = -1;
      n99_t0 = $time;
      n99_va = to;
      #10;
      if (n99_t < 0) got = "none";
      else $sformat(got, "%0d", n99_t - n99_t0);
    end
  endtask

  task n99;                             // slot 200
    begin
      n99_a = 1'b0;
      #10;
      n99_n = 0;
      n99_a = 1'b1;
      #2;
      n99_a = 1'b0;
      #10;
      $sformat(got, "%0d", n99_n);
      vc_check("n99a", "V-99", got, "0");
      n99_step(4'b0001, 4'b0000);
      vc_check("n99b", "V-99", got, "5");
      n99_step(4'b0000, 4'b0001);
      vc_check("n99c", "V-99", got, "4");
      n99_step(4'b0001, 4'bzzzz);
      vc_check("n99d", "V-99", got, "3");
      n99_step(4'b0000, 4'b0x00);
      vc_check("n99e", "V-99", got, "4");
      n99_step(4'bxxxx, 4'b0000);
      vc_check("n99f", "V-99", got, "5");
      n99_step(4'b0001, 4'b0010);
      vc_check("n99g", "V-99", got, "4");
      n99_za = 1'b0;
      #5;
      n99_za = 1'b1;
      #0;
      n99_zv = n99_z;
      $sformat(got, "%b", n99_zv);
      vc_check("n99h", "V-99", got, "1");
    end
  endtask

  // ==================================================================
  // V-101 gates: delay of a change to x, and z on an input  28.16 Table
  //      28-9, 28.4 / M2 3.6, 4.11.
  //      a: and #(rise 5, fall 4), 0 -> x: 4 = the minimum, 5 = rise
  //      b: bufif1 #(rise 4, fall 5, turnoff 3), 1 -> x: 3 = the minimum
  //      c: buf and and with a z input (value)
  // ==================================================================
  reg n101_a, n101_d;
  wire n101_y, n101_b, n101_c1, n101_c2;
  integer n101_ta, n101_tb, n101_t0;
  and #(5, 4) g101a (n101_y, n101_a, r1);
  bufif1 #(4, 5, 3) g101b (n101_b, n101_d, r1);
  buf g101c (n101_c1, rz);
  and g101d (n101_c2, rz, r1);
  always @(n101_y) n101_ta = $time;
  always @(n101_b) n101_tb = $time;

  task n101;                            // slot 400
    begin
      n101_a = 1'b0;
      n101_d = 1'b1;
      #20;
      n101_ta = -1;
      n101_tb = -1;
      n101_t0 = $time;
      n101_a = 1'bx;
      n101_d = 1'bx;
      #20;
      if (n101_ta < 0) got = "none";
      else $sformat(got, "%0d", n101_ta - n101_t0);
      vc_check("n101a", "V-101", got, "4");
      if (n101_tb < 0) got = "none";
      else $sformat(got, "%0d", n101_tb - n101_t0);
      vc_check("n101b", "V-101", got, "3");
      $sformat(got, "%b %b", n101_c1, n101_c2);
      vc_check("n101c", "V-101", got, "x x");
    end
  endtask

  // ==================================================================
  // V-115 re-evaluation that gives the value already scheduled  10.3.3,
  //      28.16 / M2 4.11.  a = 1 at +0, b = 1 at +2; the delay is 5.
  //      Time of the output change: 5 = the event stays, 7 = it moves.
  //      a: assign #5 y = a | b     b: or #5 (y, a, b)
  // ==================================================================
  reg n115_a, n115_b;
  wire n115_y, n115_g;
  integer n115_ty, n115_tg, n115_t0;
  assign #5 n115_y = n115_a | n115_b;
  or #5 g115 (n115_g, n115_a, n115_b);
  always @(n115_y) n115_ty = $time;
  always @(n115_g) n115_tg = $time;

  task n115;                            // slot 500
    begin
      n115_a = 1'b0;
      n115_b = 1'b0;
      #20;
      n115_ty = -1;
      n115_tg = -1;
      n115_t0 = $time;
      n115_a = 1'b1;
      #2;
      n115_b = 1'b1;
      #20;
      if (n115_ty < 0) got = "none";
      else $sformat(got, "%0d", n115_ty - n115_t0);
      vc_check("n115a", "V-115", got, "5");
      if (n115_tg < 0) got = "none";
      else $sformat(got, "%0d", n115_tg - n115_t0);
      vc_check("n115b", "V-115", got, "5");
    end
  endtask

  // ==================================================================
  // V-116 a change of the strength only (We1 -> St1 -> We1)  9.4.2 /
  //      M2 4.4 (Q-2).  ($monitor: run ce116)
  //      a: number of @(n) events   b: %v after the change to St1
  // ==================================================================
  reg n116_en;
  wire n116_n;
  integer n116_c;
  assign (weak0, weak1) n116_n = r1;
  bufif1 g116 (n116_n, r1, n116_en);
  always @(n116_n) n116_c = n116_c + 1;

  task n116;                            // slot 600
    reg [8*VC_W:1] s;
    begin
      n116_en = 1'b0;
      #1;
      n116_c = 0;
      n116_en = 1'b1;
      #1;
      $sformat(s, "%v", n116_n);
      n116_en = 1'b0;
      #1;
      $sformat(got, "%0d", n116_c);
      vc_check("n116a", "V-116", got, "0");
      vc_check("n116b", "V-116", s, "St1");
    end
  endtask

  // ==================================================================
  // Main sequence
  // ==================================================================
  initial begin
    r0 = 1'b0;
    r1 = 1'b1;
    rx = 1'bx;
    rz = 1'bz;
    vc_begin("vcs_check_net.v");
    vc_goto(10);
    n79; n80; n81; n82; n83; n86; n87;
    n102;
    n110; n113; n114; n117; n118;
    vc_goto(100); n90; n91; n93;
    vc_goto(200); n99;
    vc_goto(400); n101;
    vc_goto(500); n115;
    vc_goto(600); n116;
    vc_end;
    $finish;
  end
endmodule

// ----------------------------------------------------------------------
// V-90 child module (instance u90)
// ----------------------------------------------------------------------
module vcs_check_net_p90 (i, io);
  input i;
  inout io;
  wire use_i, use_io;
  assign use_i = i;
  assign use_io = io;
endmodule

// ----------------------------------------------------------------------
// V-117 child module (instances u117a, u117b)
// ----------------------------------------------------------------------
module vcs_check_net_p117 (i, o);
  input i;
  output o;
  wire use_i;
  assign use_i = i;
  pullup g (o);
endmodule
