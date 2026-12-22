// vcs_check_sw.v -- switch networks without trireg and without force
// (M2-T20b: V-87 (added), V-126, V-127, V-128, V-130..V-132; M2 plan 4.9, 11).
//
// Run from tests/vcs-check (run_vcs.sh does everything; README 2.5):
//   vcs -full64 vcs_check_sw.v -R -l sw.log
// One compile for all items: only tran/rtran/tranif0/tranif1, pmos/nmos,
// supply0, supply1, wire, wand and wor, which every tool should accept.  Networks
// with trireg, force or net delays are separate runs of vcs_check_ce.v.
//
// Every question has two items: the values (%b) first, then the strengths
// (%v).  Judge the rule by the VALUE item; the strength item may differ
// only because the tool prints %v in another format (V-80).
// svsim= is the sv-sim provisional result and must equal provisional.txt.
// Rule under test (M2 plan 4.9.1): a value that loses at a net does not
// pass through that net; two values that tie both pass.
// Clause numbers are IEEE 1800-2023 from memory (not verified).
// Only Verilog-2005 constructs, no SV keyword as an identifier.
// "A -tran- B" is a tran between the nets A and B; St1, Pu0, ... is the
// strength and value of the net's own driver.
//
// Time slots: 10: static items (V-126, V-130)   100: V-87   200: V-127
//   300: V-128   400: V-131   500: V-132

`timescale 1ns/1ps

module vcs_check_sw;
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

  // Constant 0/1 used as assignment inputs (variables, so that nothing is a
  // literal connection).  Set at time 0.
  reg r0, r1;

  // ==================================================================
  // V-87 St0 -tran- Pu1 -tranif1(ctl)- Pu0  28.8, 28.13 / M2 4.9.1
  //      (M2 test-plan W-23).  Nets: a = St0, b = Pu1, c = Pu0.
  //      In b the Pu1 loses to the St0, so c is 0 whether the switch is on
  //      or off, and c should be 0 for an unknown control as well.
  //      e: value of c, control x   (0 = the losing Pu1 does not reach c;
  //                                  x = the Pu1 passes through b, or the
  //                                  tool just gives up for a control x)
  //      f: value of c, control z
  //      g: values of c, control 0 and control 1 (reference: 0 0)
  //      h: strengths of a, b and c, control x
  // ==================================================================
  wire n87_a, n87_b, n87_c;
  reg n87_ctl;
  assign n87_a = r0;
  pullup g87b (n87_b);
  pulldown g87c (n87_c);
  tran g87ab (n87_a, n87_b);
  tranif1 g87bc (n87_b, n87_c, n87_ctl);

  task n87;                             // slot 100
    reg v0, v1, vx, vz;
    reg [8*VC_W:1] s;
    begin
      n87_ctl = 1'b0;
      #1;
      v0 = n87_c;
      n87_ctl = 1'b1;
      #1;
      v1 = n87_c;
      n87_ctl = 1'bx;
      #1;
      vx = n87_c;
      $sformat(s, "%v %v %v", n87_a, n87_b, n87_c);
      n87_ctl = 1'bz;
      #1;
      vz = n87_c;
      $sformat(got, "%b", vx);
      vc_check("n87e", "V-87", got, "0");
      $sformat(got, "%b", vz);
      vc_check("n87f", "V-87", got, "0");
      $sformat(got, "%b %b", v0, v1);
      vc_check("n87g", "V-87", got, "0 0");
      vc_check("n87h", "V-87", s, "St0 St0 650");
    end
  endtask

  // ==================================================================
  // V-126 does a value pass through a supply net?  28.8, 28.13 /
  //      M2 4.9.1 (W-13, W-14, W-15).  Order: left, middle, right net.
  //      a, b: St1 -tran- supply0 -tran- (no driver)
  //      c, d: supply1 -tran- supply0 -tran- (no driver)
  //      e, f: St1 -rtran- supply0 -rtran- (no driver)
  //      The right net is the point: 0 = only the supply0 reaches it,
  //      x = the 1 of the left net passes through the supply0 net.
  // ==================================================================
  wire n126_a, n126_c, n126_d, n126_e, n126_g;
  supply0 n126_s1, n126_s2, n126_s3;
  supply1 n126_p;
  assign n126_a = r1;
  tran g126a (n126_a, n126_s1);
  tran g126b (n126_s1, n126_c);
  tran g126c (n126_p, n126_s2);
  tran g126d (n126_s2, n126_d);
  assign n126_e = r1;
  rtran g126e (n126_e, n126_s3);
  rtran g126f (n126_s3, n126_g);

  task n126;
    begin
      $sformat(got, "%b %b %b", n126_a, n126_s1, n126_c);
      vc_check("n126a", "V-126", got, "x 0 0");
      $sformat(got, "%v %v %v", n126_a, n126_s1, n126_c);
      vc_check("n126b", "V-126", got, "StX Su0 St0");
      $sformat(got, "%b %b %b", n126_p, n126_s2, n126_d);
      vc_check("n126c", "V-126", got, "1 0 0");
      $sformat(got, "%v %v %v", n126_p, n126_s2, n126_d);
      vc_check("n126d", "V-126", got, "Su1 Su0 St0");
      $sformat(got, "%b %b %b", n126_e, n126_s3, n126_g);
      vc_check("n126e", "V-126", got, "1 0 0");
      $sformat(got, "%v %v %v", n126_e, n126_s3, n126_g);
      vc_check("n126f", "V-126", got, "St1 Su0 Pu0");
    end
  endtask

  // ==================================================================
  // V-127 two CMOS inverters (tranif0 to supply1, tranif1 to supply0)
  //      that share the supply nets  28.8 / M2 4.9.1, 4.9.4 (W-16).
  //      Prints o1 o2 for the inputs i1 i2.
  //      a: inputs 0 1 (reference)   b: inputs x 1   c: inputs x 0
  //      (the point is o2: the x of the first inverter must not come
  //       through the shared supplies)
  //      d, e: strengths of b and c
  // ==================================================================
  supply1 n127_vdd;
  supply0 n127_gnd;
  reg n127_i1, n127_i2;
  wire n127_o1, n127_o2;
  tranif0 g127p1 (n127_vdd, n127_o1, n127_i1);
  tranif1 g127n1 (n127_gnd, n127_o1, n127_i1);
  tranif0 g127p2 (n127_vdd, n127_o2, n127_i2);
  tranif1 g127n2 (n127_gnd, n127_o2, n127_i2);

  task n127;                            // slot 200
    reg [8*VC_W:1] s1, s2;
    begin
      n127_i1 = 1'b0;
      n127_i2 = 1'b1;
      #1;
      $sformat(got, "%b %b", n127_o1, n127_o2);
      vc_check("n127a", "V-127", got, "1 0");
      n127_i1 = 1'bx;
      #1;
      $sformat(got, "%b %b", n127_o1, n127_o2);
      vc_check("n127b", "V-127", got, "x 0");
      $sformat(s1, "%v %v", n127_o1, n127_o2);
      n127_i2 = 1'b0;
      #1;
      $sformat(got, "%b %b", n127_o1, n127_o2);
      vc_check("n127c", "V-127", got, "x 1");
      $sformat(s2, "%v %v", n127_o1, n127_o2);
      vc_check("n127d", "V-127", s1, "StX St0");
      vc_check("n127e", "V-127", s2, "StX St1");
    end
  endtask

  // ==================================================================
  // V-128 a chain of three of these inverters on the same supplies, the
  //      input goes x -> 0 -> 1  28.8 / M2 4.9.1 (W-17).
  //      Prints the outputs of stage 1, 2, 3.
  //      a: input x (never assigned since time 0)   b: input 0
  //      c: input 1   (b = "x x x": the x of time 0 never goes away)
  // ==================================================================
  supply1 n128_vdd;
  supply0 n128_gnd;
  reg n128_i;                           // x until slot 300
  wire n128_1, n128_2, n128_3;
  tranif0 g128p1 (n128_vdd, n128_1, n128_i);
  tranif1 g128n1 (n128_gnd, n128_1, n128_i);
  tranif0 g128p2 (n128_vdd, n128_2, n128_1);
  tranif1 g128n2 (n128_gnd, n128_2, n128_1);
  tranif0 g128p3 (n128_vdd, n128_3, n128_2);
  tranif1 g128n3 (n128_gnd, n128_3, n128_2);

  task n128;                            // slot 300
    begin
      $sformat(got, "%b %b %b", n128_1, n128_2, n128_3);
      vc_check("n128a", "V-128", got, "x x x");
      n128_i = 1'b0;
      #5;
      $sformat(got, "%b %b %b", n128_1, n128_2, n128_3);
      vc_check("n128b", "V-128", got, "1 0 1");
      n128_i = 1'b1;
      #5;
      $sformat(got, "%b %b %b", n128_1, n128_2, n128_3);
      vc_check("n128c", "V-128", got, "0 1 0");
    end
  endtask

  // ==================================================================
  // V-130 wand and wor nets between switches  28.8, 28.12.4 / M2 4.9.1
  //      (P2) (W-20, W-22).  Order: a, m, b, c.
  //      a, b: a = St1 -tran- m (wand) -tran- b = St0, and m -tran- c
  //      c, d: the same with m a wor
  //      e, f: the same with m a wire and c a wand (St0 and St1 meet in m
  //            through switches)
  //      g, h: one wire with both drivers St0 and St1 -tran- a wand
  //            (order: wire, wand)
  //      e and g ask the same question ("what does a wand get from a
  //      conflict?") for a conflict of switches and of drivers.
  // ==================================================================
  wire n130_a1, n130_b1, n130_c1;
  wand n130_m1;
  assign n130_a1 = r1;
  assign n130_b1 = r0;
  tran g130a (n130_a1, n130_m1);
  tran g130b (n130_m1, n130_b1);
  tran g130c (n130_m1, n130_c1);
  wire n130_a2, n130_b2, n130_c2;
  wor n130_m2;
  assign n130_a2 = r1;
  assign n130_b2 = r0;
  tran g130d (n130_a2, n130_m2);
  tran g130e (n130_m2, n130_b2);
  tran g130f (n130_m2, n130_c2);
  wire n130_a3, n130_b3, n130_m3;
  wand n130_c3;
  assign n130_a3 = r1;
  assign n130_b3 = r0;
  tran g130g (n130_a3, n130_m3);
  tran g130h (n130_m3, n130_b3);
  tran g130i (n130_m3, n130_c3);
  wire n130_a4;
  wand n130_c4;
  assign n130_a4 = r1;
  assign n130_a4 = r0;
  tran g130j (n130_a4, n130_c4);

  task n130;
    begin
      $sformat(got, "%b %b %b %b", n130_a1, n130_m1, n130_b1, n130_c1);
      vc_check("n130a", "V-130", got, "x 0 0 0");
      $sformat(got, "%v %v %v %v", n130_a1, n130_m1, n130_b1, n130_c1);
      vc_check("n130b", "V-130", got, "StX St0 St0 St0");
      $sformat(got, "%b %b %b %b", n130_a2, n130_m2, n130_b2, n130_c2);
      vc_check("n130c", "V-130", got, "1 1 x 1");
      $sformat(got, "%v %v %v %v", n130_a2, n130_m2, n130_b2, n130_c2);
      vc_check("n130d", "V-130", got, "St1 St1 StX St1");
      $sformat(got, "%b %b %b %b", n130_a3, n130_m3, n130_b3, n130_c3);
      vc_check("n130e", "V-130", got, "x x x 0");
      $sformat(got, "%v %v %v %v", n130_a3, n130_m3, n130_b3, n130_c3);
      vc_check("n130f", "V-130", got, "StX StX StX St0");
      $sformat(got, "%b %b", n130_a4, n130_c4);
      vc_check("n130g", "V-130", got, "x x");
      $sformat(got, "%v %v", n130_a4, n130_c4);
      vc_check("n130h", "V-130", got, "StX StX");
    end
  endtask

  // ==================================================================
  // V-131 a multiplexer: tranif1 and tranif0 with the same control s join
  //      two nets that are both 1 to one output  28.8 / M2 4.9.1 (W-24).
  //      a: value of the output, s = 0 and s = 1 (reference: 1 1)
  //      b: value, s = x   (x = each switch is unknown on its own;
  //                         1 = the tool sees that one of them is on)
  //      c: strength, s = x
  // ==================================================================
  wire n131_a, n131_b, n131_y;
  reg n131_s;
  assign n131_a = r1;
  assign n131_b = r1;
  tranif1 g131a (n131_a, n131_y, n131_s);
  tranif0 g131b (n131_b, n131_y, n131_s);

  task n131;                            // slot 400
    reg v0, v1;
    begin
      n131_s = 1'b0;
      #1;
      v0 = n131_y;
      n131_s = 1'b1;
      #1;
      v1 = n131_y;
      $sformat(got, "%b %b", v0, v1);
      vc_check("n131a", "V-131", got, "1 1");
      n131_s = 1'bx;
      #1;
      $sformat(got, "%b", n131_y);
      vc_check("n131b", "V-131", got, "x");
      $sformat(got, "%v", n131_y);
      vc_check("n131c", "V-131", got, "StH");
    end
  endtask

  // ==================================================================
  // V-132 the chains of V-128 with the power written as ordinary nets
  //      (wire vdd = 1'b1; wire gnd = 1'b0;), so the power has the same
  //      strength (St) as the signals  28.8 / M2 4.9.1.
  //      Input x -> 0 -> 1 -> 0.  Every item prints four groups, one per
  //      input value, in this order; a group is stage 1, 2, (3).
  //      Every chain has its own vdd and gnd.
  //      sv-sim: while the output of stage 1 is x, both switches of stage
  //      2 may be on, so vdd and gnd may meet with equal strength and are x
  //      themselves; stage 1 then passes on this x: the x keeps itself.
  //      a: one inverter with tranif0/tranif1 (reference: x 1 0 1)
  //      b: two stages with tranif0/tranif1
  //         xx xx xx xx = the x of time 0 stays;  xx 10 01 10 = inverts
  //      c: three stages with tranif0/tranif1
  //         xxx xxx xxx xxx = stays;  xxx 101 010 101 = inverts
  //      d: vdd and gnd of the chain of c (groups: vdd gnd)
  //         xx xx xx xx = the power nets are x;  xx 10 10 10 = recover
  //      e: two stages with pmos/nmos (one direction; reference)
  //      f: three stages with pmos/nmos (one direction; reference)
  //      g: the chain of b, but its input is 0 since time 0, never x
  //         (one group)   xx = the x of the nets at time 0 is enough
  // ==================================================================
  reg n132_i;                           // x until slot 500
  wire n132_va = 1'b1;
  wire n132_ga = 1'b0;
  wire n132_a1;
  tranif0 g132a1 (n132_a1, n132_va, n132_i);
  tranif1 g132a2 (n132_a1, n132_ga, n132_i);
  wire n132_vb = 1'b1;
  wire n132_gb = 1'b0;
  wire n132_b1, n132_b2;
  tranif0 g132b1 (n132_b1, n132_vb, n132_i);
  tranif1 g132b2 (n132_b1, n132_gb, n132_i);
  tranif0 g132b3 (n132_b2, n132_vb, n132_b1);
  tranif1 g132b4 (n132_b2, n132_gb, n132_b1);
  wire n132_vc = 1'b1;
  wire n132_gc = 1'b0;
  wire n132_c1, n132_c2, n132_c3;
  tranif0 g132c1 (n132_c1, n132_vc, n132_i);
  tranif1 g132c2 (n132_c1, n132_gc, n132_i);
  tranif0 g132c3 (n132_c2, n132_vc, n132_c1);
  tranif1 g132c4 (n132_c2, n132_gc, n132_c1);
  tranif0 g132c5 (n132_c3, n132_vc, n132_c2);
  tranif1 g132c6 (n132_c3, n132_gc, n132_c2);
  wire n132_ve = 1'b1;
  wire n132_ge = 1'b0;
  wire n132_e1, n132_e2;
  pmos g132e1 (n132_e1, n132_ve, n132_i);
  nmos g132e2 (n132_e1, n132_ge, n132_i);
  pmos g132e3 (n132_e2, n132_ve, n132_e1);
  nmos g132e4 (n132_e2, n132_ge, n132_e1);
  wire n132_vf = 1'b1;
  wire n132_gf = 1'b0;
  wire n132_f1, n132_f2, n132_f3;
  pmos g132f1 (n132_f1, n132_vf, n132_i);
  nmos g132f2 (n132_f1, n132_gf, n132_i);
  pmos g132f3 (n132_f2, n132_vf, n132_f1);
  nmos g132f4 (n132_f2, n132_gf, n132_f1);
  pmos g132f5 (n132_f3, n132_vf, n132_f2);
  nmos g132f6 (n132_f3, n132_gf, n132_f2);
  reg n132_z = 1'b0;
  wire n132_vg = 1'b1;
  wire n132_gg = 1'b0;
  wire n132_g1, n132_g2;
  tranif0 g132g1 (n132_g1, n132_vg, n132_z);
  tranif1 g132g2 (n132_g1, n132_gg, n132_z);
  tranif0 g132g3 (n132_g2, n132_vg, n132_g1);
  tranif1 g132g4 (n132_g2, n132_gg, n132_g1);

  task n132;                            // slot 500
    integer k;
    reg [3:0] a;
    reg [7:0] b, d, e;
    reg [11:0] c, f;
    begin
      for (k = 0; k < 4; k = k + 1) begin
        case (k)
          0: ;                          // still x
          2: n132_i = 1'b1;
          default: n132_i = 1'b0;
        endcase
        #5;
        a = {a[2:0], n132_a1};
        b = {b[5:0], n132_b1, n132_b2};
        c = {c[8:0], n132_c1, n132_c2, n132_c3};
        d = {d[5:0], n132_vc, n132_gc};
        e = {e[5:0], n132_e1, n132_e2};
        f = {f[8:0], n132_f1, n132_f2, n132_f3};
      end
      $sformat(got, "%b %b %b %b", a[3], a[2], a[1], a[0]);
      vc_check("n132a", "V-132", got, "x 1 0 1");
      $sformat(got, "%b %b %b %b", b[7:6], b[5:4], b[3:2], b[1:0]);
      vc_check("n132b", "V-132", got, "xx xx xx xx");
      $sformat(got, "%b %b %b %b", c[11:9], c[8:6], c[5:3], c[2:0]);
      vc_check("n132c", "V-132", got, "xxx xxx xxx xxx");
      $sformat(got, "%b %b %b %b", d[7:6], d[5:4], d[3:2], d[1:0]);
      vc_check("n132d", "V-132", got, "xx xx xx xx");
      $sformat(got, "%b %b %b %b", e[7:6], e[5:4], e[3:2], e[1:0]);
      vc_check("n132e", "V-132", got, "xx 10 01 10");
      $sformat(got, "%b %b %b %b", f[11:9], f[8:6], f[5:3], f[2:0]);
      vc_check("n132f", "V-132", got, "xxx 101 010 101");
      $sformat(got, "%b%b", n132_g1, n132_g2);
      vc_check("n132g", "V-132", got, "xx");
    end
  endtask

  // ==================================================================
  // Main sequence
  // ==================================================================
  initial begin
    r0 = 1'b0;
    r1 = 1'b1;
    vc_begin("vcs_check_sw.v");
    vc_goto(10);
    n126; n130;
    vc_goto(100); n87;
    vc_goto(200); n127;
    vc_goto(300); n128;
    vc_goto(400); n131;
    vc_goto(500); n132;
    vc_end;
    $finish;
  end
endmodule
