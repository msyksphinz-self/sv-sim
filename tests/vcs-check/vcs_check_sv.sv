// vcs_check_sv.sv -- VCS behaviour check set, SystemVerilog part (M1-T8).
//
// Run from tests/vcs-check (see README.md; run_vcs.sh does everything):
//   vcs -full64 -sverilog vcs_check_sv.sv -R -l sv.log
//
// Items that need SV (int, bit, logic, string, ==?).  sv-sim runs this file
// from M3.  Clause numbers are IEEE 1800-2023 from memory (not verified);
// "M0 3.5(c)" = docs/milestones/M0/plan.md, "A-n" = M0 test-plan appendix A.
//
// Line format (M1 plan 11.1), same as vcs_check_v.v:
//   VCSCHK <id> <V-ID> | got=<value> | svsim=<provisional> | MATCH|DIFF | len=<n>
// got is formatted with $sformatf into a string and printed one byte at a
// time with %c (R-20); non-printable bytes, '<' and '|' print as <hh>.

module vcs_check_sv;
  // ------------------------------------------------------------------
  // Helpers
  // ------------------------------------------------------------------
  int vc_total, vc_diff, vc_noexp, vc_raw;

  function automatic void vc_puts(string s);
    bit [7:0] b;
    for (int k = 0; k < s.len(); k++) begin
      b = s[k];
      if (b < 8'h20 || b > 8'h7e || b == 8'h3c || b == 8'h7c)
        $write("<%h>", b);
      else
        $write("%c", b);
    end
  endfunction

  function automatic void vc_check(string id, string vid, string g, string e);
    vc_total = vc_total + 1;
    $write("VCSCHK ");
    vc_puts(id);
    $write(" ");
    vc_puts(vid);
    $write(" | got=");
    vc_puts(g);
    $write(" | svsim=");
    vc_puts(e);
    if (g == e)
      $write(" | MATCH");
    else begin
      $write(" | DIFF");
      vc_diff = vc_diff + 1;
    end
    $display(" | len=%0d", g.len());
  endfunction

  // ==================================================================
  // V-1 (A-1, logic version)  11.4.2 / M0 3.5(c)
  // ==================================================================
  task automatic s01a();
    logic signed [7:0] a, b;
    a = 8'sh80;
    b = -8'sd1;
    vc_check("s01a", "V-1", $sformatf("%h %h", a / b, a % b), "80 00");
  endtask

  task automatic s01b();                // int: -2^31 / -1
    int i, m1;
    i = 32'sh8000_0000;
    m1 = -1;
    vc_check("s01b", "V-1", $sformatf("%0d %0d", i / m1, i % m1),
             "-2147483648 0");
  endtask

  // ==================================================================
  // V-2 (A-2) 2-state division/modulus by zero, 0 ** -1
  //     11.4.2, 11.4.7 / M0 3.5(c)
  // ==================================================================
  task automatic s02a();
    int a, z;
    a = 5;
    z = 0;
    vc_check("s02a", "V-2", $sformatf("%0d %0d", a / z, a % z), "0 0");
  endtask

  task automatic s02b();                // 4-state literals, stored in bit
    bit signed [7:0] p;
    p = 8'sd0 ** -8'sd1;
    vc_check("s02b", "V-2", $sformatf("%0d", p), "0");
  endtask

  task automatic s02c();                // 2-state operands
    int zi, m1;
    zi = 0;
    m1 = -1;
    vc_check("s02c", "V-2", $sformatf("%0d", zi ** m1), "0");
  endtask

  // ==================================================================
  // V-3 (A-3, logic version)  11.4.10 / M0 3.5(d)
  // ==================================================================
  task automatic s03a();
    logic signed [3:0] s;
    s = 4'bz000;
    vc_check("s03a", "V-3", $sformatf("%b %b", s >>> 1, s >>> 8), "zz00 zzzz");
  endtask

  // ==================================================================
  // V-4 (A-4, int part) NaN/Inf to int, int'() cast, $rtoi
  //     6.12.1, 6.24.1, 20.5 / M0 3.5(i)
  // ==================================================================
  task automatic s04a();
    real rz, rn, ri;
    int i;
    rz = 0.0;
    rn = rz / rz;
    ri = 1.0 / rz;
    i = rn;
    vc_check("s04a", "V-4", $sformatf("%0d %0d %0d", i, int'(ri), $rtoi(-ri)),
             "0 0 0");
  endtask

  // ==================================================================
  // V-5 (A-5) integral with X/Z or zero bytes to string  6.16, 6.24.1
  //     / M0 3.5(h).  Provisional: X/Z bits are 0, zero bytes dropped.
  // ==================================================================
  task automatic s05a();
    string s;
    s = string'(16'h41xx);
    vc_check("s05a", "V-5", $sformatf("%0d [%s]", s.len(), s), "1 [A]");
  endtask

  task automatic s05b();
    string s;
    s = string'(24'h41_00_42);
    vc_check("s05b", "V-5", $sformatf("%0d [%s]", s.len(), s), "2 [AB]");
  endtask

  // ==================================================================
  // V-6 (A-6) atoi family  6.16.9 / M0 3.5(h).  Provisional: sign, space,
  //     0x prefix are not accepted (scan stops), leading '_' is skipped,
  //     more than 32 bits is truncated.
  // ==================================================================
  task automatic s06a();
    string sm, ss, sx, su, sp, sa, sb, s_;
    sm = "-12";
    ss = " 12";
    sx = "0xff";
    su = "_12";
    sp = "+12";
    sa = "12ab";
    sb = "4294967297";
    s_ = "_";
    vc_check("s06a", "V-6",
             $sformatf("%0d %0d %0d %0d %0d %0d %0d %0d", sm.atoi(), ss.atoi(),
                       sx.atohex(), su.atoi(), sp.atoi(), sa.atoi(), sb.atoi(),
                       s_.atoi()),
             "0 0 0 12 0 12 1 0");
  endtask

  task automatic s06b();
    string sh;
    sh = "1ffffffff";
    vc_check("s06b", "V-6", $sformatf("%h", sh.atohex()), "ffffffff");
  endtask

  // ==================================================================
  // V-9 (A-9) 2-state data with 4-state self-determined operands
  //     11.6, 6.11.2 / M0 3.5.1.  Provisional: evaluated as 4-state
  //     (x shown); assignment to bit gives 0; a select with an X index of
  //     a 2-state vector gives 0.
  // ==================================================================
  task automatic s09a();
    bit [7:0] b;
    logic [2:0] s;
    b = 8'ha5;
    s = 'x;
    vc_check("s09a", "V-9", $sformatf("%b %b %b", b << s, b ** s, b[s]),
             "xxxxxxxx xxxxxxxx 0");
  endtask

  task automatic s09b();
    bit [7:0] b, r;
    logic [2:0] s;
    b = 8'ha5;
    s = 'x;
    r = b << s;
    vc_check("s09b", "V-9", $sformatf("%b", r), "00000000");
  endtask

  task automatic s09c();
    bit [7:0] b;
    logic [2:0] s;
    b = 8'ha5;
    s = 'x;
    vc_check("s09c", "V-9", $sformatf("%b %b", b >>> s, b[s +: 2]),
             "xxxxxxxx 00");
  endtask

  task automatic s09d();
    bit [7:0] b1, b2, r;
    logic c;
    b1 = 8'hf0;
    b2 = 8'hff;
    c = 1'bx;
    r = c ? b1 : b2;
    vc_check("s09d", "V-9", $sformatf("%b %b", c ? b1 : b2, r),
             "1111xxxx 11110000");
  endtask

  // ==================================================================
  // V-16 (A-16) wildcard equality ==?  11.4.6 / M0 3.5(b)
  // ==================================================================
  task automatic s16a();
    vc_check("s16a", "V-16",
             $sformatf("%b %b %b", 4'b1x10 ==? 4'b1x1z, 4'b1x10 ==? 4'b1010,
                       4'b1x1z ==? 4'b1010),
             "1 x x");
  endtask

  // ==================================================================
  // V-46 (M1-T32) write-back order of a function output argument and
  //      the return value that name the same variable: x = f(x, x)
  //      13.4 / M1 5.4.  Provisional: the output arguments are written
  //      first (in the order of the formals), then the return value, so
  //      the return value stays (5 + 10 = 15).
  // ==================================================================
  function automatic int s46_f(input int i, output int o);
    o = i + 1;
    return i + 10;
  endfunction

  task automatic s46a();
    int x;
    x = 5;
    x = s46_f(x, x);
    vc_check("s46a", "V-46", $sformatf("%0d", x), "15");
  endtask

  initial begin
    vc_total = 0;
    vc_diff = 0;
    vc_noexp = 0;
    vc_raw = 0;
    $display("VCSCHK-BEGIN file=vcs_check_sv.sv version=1");
    s01a(); s01b();
    s02a(); s02b(); s02c();
    s03a();
    s04a();
    s05a(); s05b();
    s06a(); s06b();
    s09a(); s09b(); s09c(); s09d();
    s16a();
    s46a();
    $display("VCSCHK-END total=%0d diff=%0d noexp=%0d raw=%0d",
             vc_total, vc_diff, vc_noexp, vc_raw);
    $finish;
  end
endmodule
