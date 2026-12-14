// vcs_check_v.v -- VCS behaviour check set, Verilog-2005 part (M1-T8).
//
// Run from tests/vcs-check (see README.md; run_vcs.sh does everything):
//   vcs -full64 vcs_check_v.v -R -l v.log              (Verilog mode)
//   vcs -full64 -sverilog vcs_check_v.v -R -l v_sv.log (same file, SV mode)
//
// Every item prints one "VCSCHK" line (format: see the helper block).
// svsim= is the sv-sim provisional result and must equal provisional.txt.
// Clause numbers are IEEE 1800-2023 and are from memory (not verified
// against the text); "M0 3.5(c)" etc. refer to docs/milestones/M0/plan.md,
// "M1 6.4" etc. to docs/milestones/M1/plan.md, "A-n" to the M0 test-plan
// appendix A.
//
// Timed items run in separate 100 ns slots (M1 plan 11.1):
//   0: untimed items   100: V-27b, V-12a   200: V-12b   300: V-20
//   400: V-28   500: V-31   600: V-32   700: V-38b   800: V-40   900: V-41
//   1000: V-30, V-33   1100: V-42, V-56, V-57   1200: V-20 (v20d)
//   1300: V-22 (ends with $finish)
// The file uses only Verilog-2005 constructs and no SV keyword as an
// identifier, so it must compile both with and without -sverilog.
// The file reads vcs_check_data/*.hex (V-35): run it from tests/vcs-check.

`timescale 1ns/100ps

module vcs_check_v;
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

  // Move to absolute time t (ns).  Uses $realtime so that fractional times
  // left by V-31/V-32 are absorbed.
  task vc_goto;
    input integer t;
    begin
      if ($realtime < t)
        #(t - $realtime);
    end
  endtask

  // ==================================================================
  // V-1  signed division of the minimum value by -1, and modulus
  //      11.4.2 / M0 3.5(c) / A-1 (rewritten with reg signed)
  // ==================================================================
  reg signed [7:0] v01_a, v01_b;
  integer v01_im;

  task v01a;
    begin
      v01_a = 8'sh80;
      v01_b = -8'sd1;
      $sformat(got, "%h %h", v01_a / v01_b, v01_a % v01_b);
      vc_check("v01a", "V-1", got, "80 00");
    end
  endtask

  task v01b;                            // 32-bit integer: -2^31 / -1
    begin
      v01_im = -2147483647 - 1;
      $sformat(got, "%0d %0d", v01_im / -1, v01_im % -1);
      vc_check("v01b", "V-1", got, "-2147483648 0");
    end
  endtask

  task v01c;                            // constant expression form
    begin
      $sformat(got, "%h %h", 8'sh80 / -8'sd1, 8'sh80 % -8'sd1);
      vc_check("v01c", "V-1", got, "80 00");
    end
  endtask

  // ==================================================================
  // V-3  >>> with a Z sign bit, shift amount >= width
  //      11.4.10 / M0 3.5(d) / A-3
  // ==================================================================
  reg signed [3:0] v03_s;

  task v03a;
    begin
      v03_s = 4'bz000;
      $sformat(got, "%b %b", v03_s >>> 1, v03_s >>> 8);
      vc_check("v03a", "V-3", got, "zz00 zzzz");
    end
  endtask

  // ==================================================================
  // V-4  NaN / +-Inf to integer, $rtoi   (A-4, $rtoi part)
  //      6.12.1, 20.5 / M0 3.5(i)
  // ==================================================================
  real v04_rz, v04_rn, v04_ri;
  integer v04_i;

  task v04a;
    begin
      v04_rz = 0.0;
      v04_rn = v04_rz / v04_rz;         // NaN (computed at run time)
      v04_ri = 1.0 / v04_rz;            // +Inf
      v04_i = v04_rn;
      $sformat(got, "%0d %0d %0d", v04_i, $rtoi(v04_ri), $rtoi(-v04_ri));
      vc_check("v04a", "V-4", got, "0 0 0");
    end
  endtask

  // ==================================================================
  // V-7  field widths of %d/%h (21.2.1.3, 21.2.1.4) / M0 3.9 rules 3-5 / A-7
  // ==================================================================
  reg [7:0] v07_v;
  reg signed [7:0] v07_n;
  integer v07_one;
  reg [8*6:1] v07_fmt;                  // "[%-5d]": exactly 6 chars, no zero bytes

  task v07a;                            // A-7 as written
    begin
      v07_v = 8'd42;
      v07_n = -8'sd5;
      $sformat(got, "[%d][%5d][%05d][%5h][%0h][%d][%5h][%05d][%1h]",
               v07_v, v07_v, v07_n, v07_v, 12'bxxxx_0000_0001,
               8'bx, 8'bx, 8'bx, 8'h0a);
      vc_check("v07a", "V-7", got,
               "[ 42][   42][-0005][0002a][x01][  x][000xx][0000x][a]");
    end
  endtask

  task v07b;                            // automatic width: signed, X, Z, 32-bit
    begin
      v07_n = -8'sd5;
      v07_one = 1;
      $sformat(got, "[%d][%d][%d][%d]", v07_n, 8'b0000_x001, 8'bz, v07_one);
      vc_check("v07b", "V-7", got, "[  -5][  X][  z][          1]");
    end
  endtask

  task v07c;                            // %-5d (left justify): format in a reg
    begin
      v07_fmt = "[%-5d]";
      v07_v = 8'd42;
      $sformat(got, v07_fmt, v07_v);
      vc_noexp_chk("v07c", "V-7", got);
    end
  endtask

  // ==================================================================
  // V-8  ?: with an X condition and Z operands  11.4.11 / M0 3.5(f) / A-8
  // ==================================================================
  reg v08_c;

  task v08a;
    begin
      v08_c = 1'bx;
      $sformat(got, "%b %b %b %b", v08_c ? 1'bz : 1'bz,
               v08_c ? 4'b1x0z : 4'b1x0z, v08_c ? 1'bz : 1'b1,
               v08_c ? 1'b0 : 1'b0);
      vc_check("v08a", "V-8", got, "x 1x0x x 0");
    end
  endtask

  // ==================================================================
  // V-10 $clog2(0), $clog2 of X at run time  20.8.1 / M0 3.5(e) / A-10
  //      (the constant-expression X case is in vcs_check_warn.v, W10)
  // ==================================================================
  localparam V10_P = $clog2(0);
  reg [7:0] v10_xs, v10_zero, v10_one, v10_five;

  task v10a;
    begin
      v10_xs = 8'bx;
      v10_zero = 8'd0;
      v10_one = 8'd1;
      v10_five = 8'd5;
      $sformat(got, "%0d %0d %0d %0d %0d", V10_P, $clog2(v10_xs),
               $clog2(v10_zero), $clog2(v10_five), $clog2(v10_one));
      vc_check("v10a", "V-10", got, "0 x 0 3 0");
    end
  endtask

  // ==================================================================
  // V-11 unsized literals wider than 32 bits, 'hx in a 64-bit context
  //      5.7.1 / M0 3.5(g) / A-11.  $bits is SV, so the self-determined
  //      width is seen through the automatic width of %h (9 digits = 33
  //      or 34 bits, 8 digits = truncated to 32 bits).
  // ==================================================================
  reg [63:0] v11_r64;

  task v11a;
    begin
      $sformat(got, "%h %h", 'h1_0000_0000, 4294967296);
      vc_check("v11a", "V-11", got, "100000000 100000000");
    end
  endtask

  task v11b;
    begin
      v11_r64 = 'h1_0000_0000;
      $sformat(got, "%h", v11_r64);
      vc_check("v11b", "V-11", got, "0000000100000000");
    end
  endtask

  task v11c;
    begin
      v11_r64 = 'hx;
      $sformat(got, "%h %h", v11_r64, 64'hx | 'hx);
      vc_check("v11c", "V-11", got, "xxxxxxxxxxxxxxxx xxxxxxxxxxxxxxxx");
    end
  endtask

  // ==================================================================
  // V-12 edges among 0/1/x/z, multi-bit edge expression (LSB only)
  //      9.4.2 / M0 3.5(k) / A-12.  Bit k of the mask = the edge fired at
  //      step k.  Steps: 1 x->z  2 z->1  3 1->z  4 z->x  5 x->0  6 0->x
  //      7 x->1  8 1->0  9 0->z  10 z->0  11 0->1  12 1->x
  //      posedge expected at 2,6,7,9,11; negedge at 3,5,8,10,12.
  // ==================================================================
  reg v12_s;
  reg [12:0] v12_pmask, v12_nmask;
  integer v12_step;
  always @(posedge v12_s) v12_pmask = v12_pmask | (13'd1 << v12_step);
  always @(negedge v12_s) v12_nmask = v12_nmask | (13'd1 << v12_step);

  task v12a;                            // slot 100
    begin
      v12_pmask = 13'd0;
      v12_nmask = 13'd0;
      v12_step = 1;  v12_s = 1'bz;  #1;
      v12_step = 2;  v12_s = 1'b1;  #1;
      v12_step = 3;  v12_s = 1'bz;  #1;
      v12_step = 4;  v12_s = 1'bx;  #1;
      v12_step = 5;  v12_s = 1'b0;  #1;
      v12_step = 6;  v12_s = 1'bx;  #1;
      v12_step = 7;  v12_s = 1'b1;  #1;
      v12_step = 8;  v12_s = 1'b0;  #1;
      v12_step = 9;  v12_s = 1'bz;  #1;
      v12_step = 10; v12_s = 1'b0;  #1;
      v12_step = 11; v12_s = 1'b1;  #1;
      v12_step = 12; v12_s = 1'bx;  #1;
      $sformat(got, "pos=%b neg=%b", v12_pmask, v12_nmask);
      vc_check("v12a", "V-12", got, "pos=0101011000100 neg=1010100101000");
    end
  endtask

  // 2-bit expression: steps 0 xx->00, 1 00->10, 2 10->11, 3 11->01, 4 01->00
  reg [1:0] v12_v2;
  reg [4:0] v12_pm2, v12_nm2;
  integer v12_step2;
  always @(posedge v12_v2) v12_pm2 = v12_pm2 | (5'd1 << v12_step2);
  always @(negedge v12_v2) v12_nm2 = v12_nm2 | (5'd1 << v12_step2);

  task v12b;                            // slot 200
    begin
      v12_pm2 = 5'd0;
      v12_nm2 = 5'd0;
      v12_step2 = 0; v12_v2 = 2'b00; #1;
      v12_step2 = 1; v12_v2 = 2'b10; #1;
      v12_step2 = 2; v12_v2 = 2'b11; #1;
      v12_step2 = 3; v12_v2 = 2'b01; #1;
      v12_step2 = 4; v12_v2 = 2'b00; #1;
      $sformat(got, "pos=%b neg=%b", v12_pm2, v12_nm2);
      vc_check("v12b", "V-12", got, "pos=00100 neg=10001");
    end
  endtask

  // ==================================================================
  // V-13 %h/%o digits mixing X and Z, partial top digit
  //      21.2.1.4 / M0 3.9 rule 1 / A-13
  // ==================================================================
  task v13a;
    begin
      $sformat(got, "%h %o %h %o %h", 4'bxz01, 3'bxz1, 8'bzzzz_01z0,
               4'bz000, 5'bx0000);
      vc_check("v13a", "V-13", got, "X X zZ z0 x0");
    end
  endtask

  // ==================================================================
  // V-14 integer with X/Z to real  6.12.2 / M0 3.5(i) / A-14
  // ==================================================================
  real v14_r1, v14_r2;

  task v14a;
    begin
      v14_r1 = 8'b1x01;
      v14_r2 = 4'bz011;
      $sformat(got, "%f %f", v14_r1, v14_r2);
      vc_check("v14a", "V-14", got, "9.000000 3.000000");
    end
  endtask

  // ==================================================================
  // V-15 == / != with a known mismatch plus X  11.4.5 / M0 3.5(b) / A-15
  // ==================================================================
  task v15a;
    begin
      $sformat(got, "%b %b %b %b", 4'b1x00 == 4'b0x00, 4'b1x00 == 4'b1000,
               4'b1x00 != 4'b0x00, 4'b1x00 != 4'b1000);
      vc_check("v15a", "V-15", got, "0 x 1 x");
    end
  endtask

  // ==================================================================
  // V-17 casez / casex matching  12.5.1 / M0 3.5(b) / A-17
  //      H = item 4'b1101 hit, M = default (miss)
  // ==================================================================
  reg [7:0] v17_a, v17_b, v17_c;

  task v17a;
    begin
      casez (4'b1x01)
        4'b1101: v17_a = "H";
        default: v17_a = "M";
      endcase
      casex (4'b1x01)
        4'b1101: v17_b = "H";
        default: v17_b = "M";
      endcase
      casez (4'b1z01)
        4'b1101: v17_c = "H";
        default: v17_c = "M";
      endcase
      $sformat(got, "casez=%c casex=%c casez2=%c", v17_a, v17_b, v17_c);
      vc_check("v17a", "V-17", got, "casez=M casex=H casez2=H");
    end
  endtask

  // ==================================================================
  // V-20 %t without $timeformat  20.4.2, 21.2.1 / M1 6.4
  //      Global precision is 1ps (module vcs_check_v_fine below), this
  //      module is 1ns/100ps.  Provisional: unit = global precision (ps),
  //      0 fraction digits, minimum width 20; %0t = no padding.
  // ==================================================================
  task v20a;                            // slot 300
    begin
      $sformat(got, "[%t][%0t]", $time, $time);
      vc_check("v20a", "V-20", got, "[              300000][300000]");
      #1;
      vc_check("v20b", "V-20", u_fine.got20, "[              300000]");
    end
  endtask
  // v20c (%t of $realtime at 600.6 ns) is inside v32a.

  vcs_check_v_fine u_fine();

  // ==================================================================
  // V-21 $random sequences  20.15.1, Annex N / M1 6.4
  //      No provisional numbers yet (NOEXP): sv-sim fills them in once its
  //      Annex N implementation exists.  v21e checks determinism only.
  // ==================================================================
  integer v21_seed;

  task v21_five;
    integer r1, r2, r3, r4, r5;
    begin
      r1 = $random(v21_seed);
      r2 = $random(v21_seed);
      r3 = $random(v21_seed);
      r4 = $random(v21_seed);
      r5 = $random(v21_seed);
      $sformat(got, "%0d %0d %0d %0d %0d seed=%0d", r1, r2, r3, r4, r5,
               v21_seed);
    end
  endtask

  task v21a;
    begin
      v21_seed = 0;
      v21_five;
      vc_noexp_chk("v21a", "V-21", got);
    end
  endtask

  task v21b;
    begin
      v21_seed = 1;
      v21_five;
      vc_noexp_chk("v21b", "V-21", got);
    end
  endtask

  task v21c;
    begin
      v21_seed = -1;
      v21_five;
      vc_noexp_chk("v21c", "V-21", got);
    end
  endtask

  task v21d;                            // must be the first $random without seed
    integer r1, r2, r3, r4, r5;
    begin
      r1 = $random;
      r2 = $random;
      r3 = $random;
      r4 = $random;
      r5 = $random;
      $sformat(got, "%0d %0d %0d %0d %0d", r1, r2, r3, r4, r5);
      vc_noexp_chk("v21d", "V-21", got);
    end
  endtask

  task v21e;
    reg [8*VC_W:1] first;
    begin
      v21_seed = 1;
      v21_five;
      first = got;
      v21_seed = 1;
      v21_five;
      if (got === first)
        got = "same";
      else
        got = "differ";
      vc_check("v21e", "V-21", got, "same");
    end
  endtask

  // ==================================================================
  // V-22 $strobe/$monitor pending in the slot where $finish is called
  //      20.2, 21.2.2, 21.2.3 / M1 6.2.  Provisional: neither prints.
  //      The VCSCHK-END line is printed before, so this is the last item.
  // ==================================================================
  reg [3:0] v22_m;

  task v22a;                            // slot 1100
    begin
      vc_raw_chk("v22a", "V-22",
                 "(no VCSRAW v22a line; simulation ends at $finish)");
      vc_end;
      v22_m = 4'd0;
      $monitor("VCSRAW v22a monitor t=%0d m=%0d", $time, v22_m);
      $monitoron;
      $strobe("VCSRAW v22a strobe t=%0d", $time);
      $finish;
    end
  endtask

  // ==================================================================
  // V-23 arguments without a format (automatic width)  21.2.1 / M1 6.4,
  //      M0 3.9 rule 3.  $swrite* is used instead of $display* so that
  //      the text can be compared (same formatting rules, 21.3.3).
  // ==================================================================
  reg [7:0] v23_a;
  reg [15:0] v23_b;
  reg signed [7:0] v23_n;

  task v23a;
    begin
      v23_a = 8'd5;
      v23_b = 16'd300;
      $swrite(got, "[", v23_a, "][", v23_b, "]");
      vc_check("v23a", "V-23", got, "[  5][  300]");
    end
  endtask

  task v23b;
    begin
      $swrite(got, "[", 5, "]");
      vc_check("v23b", "V-23", got, "[          5]");
    end
  endtask

  task v23c;
    begin
      $swrite(got, "[", 'bx, "]");
      vc_check("v23c", "V-23", got, "[         x]");
    end
  endtask

  task v23d;
    begin
      v23_a = 8'd5;
      $swriteh(got, "[", v23_a, "][", 5, "]");
      vc_check("v23d", "V-23", got, "[05][00000005]");
    end
  endtask

  task v23e;
    begin
      $swriteb(got, "[", 4'b10xz, "]");
      vc_check("v23e", "V-23", got, "[10xz]");
    end
  endtask

  task v23f;
    begin
      v23_n = -8'sd5;
      $swrite(got, "[", v23_n, "]");
      vc_check("v23f", "V-23", got, "[  -5]");
    end
  endtask

  // ==================================================================
  // V-26 real formatting (%f %e %g, width/precision, no format, %d)
  //      21.2.1 / M1 6.4.  Provisional: same as C printf; no format = %g;
  //      %d of a real = rounded to an integer.  Risky formats are passed
  //      through a reg so that the compiler cannot reject them.
  // ==================================================================
  real v26_z, v26_r1, v26_r2, v26_r3, v26_r4, v26_r5, v26_p, v26_m;
  reg [8*9:1] v26_fmt_lj;               // "[%-10.3f]"
  reg [8*7:1] v26_fmt_d0;               // "%0d %0d"
  reg [8*4:1] v26_fmt_d;                // "[%d]"

  task v26_init;
    begin
      v26_z = 0.0;
      v26_r1 = 1.0e20;
      v26_r2 = 0.1;
      v26_r3 = -v26_z;                  // -0.0
      v26_r4 = 1.0 / 3.0;
      v26_r5 = 1.0e-7;
      v26_p = 2.5;
      v26_m = -2.5;
    end
  endtask

  task v26a;
    begin
      v26_init;
      $sformat(got, "%f %f %f %f %f", v26_r1, v26_r2, v26_r3, v26_r4, v26_r5);
      vc_check("v26a", "V-26", got,
               "100000000000000000000.000000 0.100000 -0.000000 0.333333 0.000000");
    end
  endtask

  task v26b;
    begin
      v26_init;
      $sformat(got, "%e %e %e %e %e", v26_r1, v26_r2, v26_r3, v26_r4, v26_r5);
      vc_check("v26b", "V-26", got,
               "1.000000e+20 1.000000e-01 -0.000000e+00 3.333333e-01 1.000000e-07");
    end
  endtask

  task v26c;
    begin
      v26_init;
      $sformat(got, "%g %g %g %g %g", v26_r1, v26_r2, v26_r3, v26_r4, v26_r5);
      vc_check("v26c", "V-26", got, "1e+20 0.1 -0 0.333333 1e-07");
    end
  endtask

  task v26d;
    begin
      v26_init;
      $sformat(got, "[%10.3f]", v26_r4);
      vc_check("v26d", "V-26", got, "[     0.333]");
    end
  endtask

  task v26e;
    begin
      v26_init;
      v26_fmt_lj = "[%-10.3f]";
      $sformat(got, v26_fmt_lj, v26_r4);
      vc_check("v26e", "V-26", got, "[0.333     ]");
    end
  endtask

  task v26f;
    begin
      v26_init;
      $swrite(got, "[", v26_r2, "][", v26_r1, "][", v26_r4, "]");
      vc_check("v26f", "V-26", got, "[0.1][1e+20][0.333333]");
    end
  endtask

  task v26g;
    begin
      v26_init;
      v26_fmt_d0 = "%0d %0d";
      $sformat(got, v26_fmt_d0, v26_p, v26_m);
      vc_check("v26g", "V-26", got, "3 -3");
    end
  endtask

  task v26h;                            // %d (automatic width) of a real
    begin
      v26_init;
      v26_fmt_d = "[%d]";
      $sformat(got, v26_fmt_d, v26_p);
      vc_noexp_chk("v26h", "V-26", got);
    end
  endtask

  // ==================================================================
  // V-27 variable declaration initializers vs. initial; does an
  //      initializer trigger @(v)?  6.8 / M1 5.5 (R-26)
  //      Provisional: initializers run before every process and do not
  //      create a value-change event.
  // ==================================================================
  reg v27_a = 1'b1;
  reg v27_b = 1'b1;
  reg v27_seen_a;
  reg v27_fired;
  always @(v27_b) v27_fired = 1'b1;

  task v27a;                            // v27_seen_a is sampled first thing at time 0
    begin
      $sformat(got, "a=%b", v27_seen_a);
      vc_check("v27a", "V-27", got, "a=1");
    end
  endtask

  task v27b;                            // slot 100
    begin
      $sformat(got, "fired=%b", v27_fired);
      vc_check("v27b", "V-27", got, "fired=x");
    end
  endtask

  // ==================================================================
  // V-28 $monitor: several changes in one slot, $monitoroff/$monitoron,
  //      second $monitor call  21.2.3 / M1 6.4.  RAW: compare the VCSRAW
  //      v28a lines with svsim=.  Provisional: one line per slot, printed
  //      when a value differs from the last printed one ($time excluded),
  //      $monitoron prints at once even without a change (21.2.3), a new
  //      $monitor replaces the old one and prints in its own slot.
  // ==================================================================
  integer v28_m, v28_n;

  task v28a;                            // slot 400
    begin
      v28_m = 0;
      v28_n = 0;
      $monitor("VCSRAW v28a mon1 t=%0d m=%0d", $time, v28_m);
      #1;                               // 401
      v28_m = 1;
      v28_m = 2;
      #0 v28_m = 3;
      #1;                               // 402
      $monitoroff;
      v28_m = 4;
      #1;                               // 403
      $monitoron;
      #1;                               // 404
      $monitoroff;
      #1;                               // 405
      $monitoron;
      #1;                               // 406
      $monitor("VCSRAW v28a mon2 t=%0d n=%0d", $time, v28_n);
      #1;                               // 407
      v28_m = 5;
      v28_n = 1;
      #1;                               // 408
      v28_m = 6;
      #1;                               // 409
      $monitoroff;
      vc_raw_chk("v28a", "V-28",
                 "mon1 t=400 m=0 / mon1 t=401 m=3 / mon1 t=403 m=4 / mon1 t=405 m=4 / mon2 t=406 n=0 / mon2 t=407 n=1");
    end
  endtask

  // ==================================================================
  // V-29 case: width/sign extension of expression and items, X in items
  //      12.5 / M1 4.4.  a: all signed -> sign extension -> hit (H)
  //      b: mixed sign -> unsigned, zero extension -> 2nd item (B)
  //      c: X in item, compared with === (B)   d: X in expression (B)
  // ==================================================================
  reg signed [3:0] v29_cs;
  reg [7:0] v29_ra, v29_rb, v29_rc, v29_rd;

  task v29a;
    begin
      v29_cs = 4'b1111;
      case (v29_cs)
        8'sb1111_1111: v29_ra = "H";
        default:       v29_ra = "M";
      endcase
      case (v29_cs)
        8'b1111_1111: v29_rb = "A";
        8'b0000_1111: v29_rb = "B";
        default:      v29_rb = "D";
      endcase
      case (2'b1x)
        2'b10:   v29_rc = "A";
        2'b1x:   v29_rc = "B";
        default: v29_rc = "D";
      endcase
      case (4'bxx00)
        4'b0000: v29_rd = "A";
        4'bxx00: v29_rd = "B";
        default: v29_rd = "D";
      endcase
      $sformat(got, "a=%c b=%c c=%c d=%c", v29_ra, v29_rb, v29_rc, v29_rd);
      vc_check("v29a", "V-29", got, "a=H b=B c=B d=B");
    end
  endtask

  // ==================================================================
  // V-30 port width mismatch and signed ports  23.3.3 / M1 5.6
  //      u30a: 8-bit reg -> 4-bit input (truncate), 4-bit output -> 8-bit
  //            wire (zero extend), unsigned 2-bit -> signed 4-bit input
  //      u30b: unsigned 2-bit -> 4-bit input, 4-bit output -> 2-bit wire,
  //            signed 2-bit -> signed input (sign extend), signed 4-bit
  //            output -> unsigned 8-bit wire (sign extend)
  // ==================================================================
  reg [7:0] r30_a8;
  reg [1:0] r30_u2, r30_x2;
  reg signed [1:0] r30_s2;
  wire [7:0] w30_o8;
  wire signed [7:0] w30_s8;
  wire [1:0] w30_o2;
  wire [7:0] w30_u8;
  vcs_check_v_p30 u30a (.i4(r30_a8), .is4(r30_u2), .o4(w30_o8), .os4(w30_s8));
  vcs_check_v_p30 u30b (.i4(r30_x2), .is4(r30_s2), .o4(w30_o2), .os4(w30_u8));

  task v30a;                            // slot 1000
    begin
      r30_a8 = 8'ha5;
      r30_u2 = 2'b11;
      r30_x2 = 2'b10;
      r30_s2 = 2'b11;
      #1;
      $sformat(got, "%h %h %b %h", w30_o8, w30_s8, w30_o2, w30_u8);
      vc_check("v30a", "V-30", got, "05 03 10 ff");
    end
  endtask

  // ==================================================================
  // V-31 delay rounding (1ns/100ps), X/Z delay, negative delay
  //      9.4.1, 22.7 / M1 6.1.  Provisional: round half away from zero
  //      to the precision, X/Z delay = 0, negative delay = interpreted as
  //      unsigned (so it does not fire before $finish).
  // ==================================================================
  reg [7:0] v31_xd, v31_zd;
  integer v31_negd;
  reg v31_neg_fired;
  event v31_ev;
  always @(v31_ev) begin
    #(v31_negd) v31_neg_fired = 1'b1;
  end

  task v31a;                            // slot 500
    real t0, d1, d2, d3, d4, d5;
    begin
      t0 = $realtime; #1.55; d1 = $realtime - t0;
      t0 = $realtime; #1.25; d2 = $realtime - t0;
      t0 = $realtime; #1.04; d3 = $realtime - t0;
      $sformat(got, "%f %f %f", d1, d2, d3);
      vc_check("v31a", "V-31", got, "1.600000 1.300000 1.000000");
      v31_xd = 8'bx;
      v31_zd = 8'bz;
      t0 = $realtime; #(v31_xd); d4 = $realtime - t0;
      t0 = $realtime; #(v31_zd); d5 = $realtime - t0;
      $sformat(got, "%f %f", d4, d5);
      vc_check("v31b", "V-31", got, "0.000000 0.000000");
      v31_negd = -1;
      -> v31_ev;
      #50;
      if (v31_neg_fired === 1'b1)
        got = "fired";
      else
        got = "none";
      vc_check("v31c", "V-31", got, "none");
    end
  endtask

  // ==================================================================
  // V-32 $time rounding and $realtime (1ns/100ps)  20.3.1 / M1 6.4
  //      Provisional: $time rounds half away from zero.
  //      Also V-20 (v20c): %t of $realtime at 600.6 ns.
  // ==================================================================
  time v32_t1, v32_t2, v32_t3;
  real v32_rt;

  task v32a;                            // slot 600
    begin
      #0.4; v32_t1 = $time;             // 600.4
      #0.1; v32_t2 = $time;             // 600.5
      #0.1; v32_t3 = $time;             // 600.6
      v32_rt = $realtime;
      $sformat(got, "[%t]", $realtime);
      vc_check("v20c", "V-20", got, "[              600600]");
      #0.4;                             // back to 601.0
      $sformat(got, "%0d %0d %0d %f", v32_t1, v32_t2, v32_t3, v32_rt);
      vc_check("v32a", "V-32", got, "600 601 601 600.600000");
    end
  endtask

  // ==================================================================
  // V-33 %m in a named block, task, block in a task, function
  //      21.2.1.6 / M1 6.4.  Provisional: instance path joined with '.'.
  // ==================================================================
  vcs_check_v_m33 u33 ();

  task v33a;                            // slot 1000 (u33 filled at time 0)
    begin
      vc_check("v33a", "V-33", u33.m_mod, "vcs_check_v.u33");
      vc_check("v33b", "V-33", u33.m_blk, "vcs_check_v.u33.blk");
      vc_check("v33c", "V-33", u33.m_task, "vcs_check_v.u33.t33");
      vc_check("v33d", "V-33", u33.m_tblk, "vcs_check_v.u33.t33.tb");
      vc_check("v33e", "V-33", u33.m_func, "vcs_check_v.u33.f33");
    end
  endtask
  // v33f (%m directly in the unnamed initial of this module) is in the
  // main initial block.

  // ==================================================================
  // V-34 %s: leading zero bytes, bytes with X/Z, %c of a multi-bit value
  //      21.2.1.7 / M1 6.4.  Provisional: a leading zero byte prints as a
  //      space; X/Z bits are taken as 0.
  // ==================================================================
  reg [8*4:1] v34_s4;
  reg [8*3:1] v34_s3;

  task v34a;
    begin
      v34_s4 = "ab";
      $sformat(got, "[%s]", v34_s4);
      vc_check("v34a", "V-34", got, "[  ab]");
    end
  endtask

  task v34b;
    begin
      v34_s3 = {8'bx, "AB"};
      $sformat(got, "[%s]", v34_s3);
      vc_check("v34b", "V-34", got, "[ AB]");
    end
  endtask

  task v34c;
    begin
      v34_s3 = {8'bz, "AB"};
      $sformat(got, "[%s]", v34_s3);
      vc_check("v34c", "V-34", got, "[ AB]");
    end
  endtask

  task v34d;                            // X byte in the middle
    begin
      v34_s3 = {"A", 8'bx, "B"};
      $sformat(got, "[%s]", v34_s3);
      vc_noexp_chk("v34d", "V-34", got);
    end
  endtask

  task v34e;                            // byte with one X bit (0100_001x)
    begin
      v34_s3 = {"A", 8'b0100_001x, "B"};
      $sformat(got, "[%s]", v34_s3);
      vc_noexp_chk("v34e", "V-34", got);
    end
  endtask

  task v34f;                            // %c of a 16-bit value
    begin
      $sformat(got, "[%c]", 16'h4142);
      vc_noexp_chk("v34f", "V-34", got);
    end
  endtask

  // ==================================================================
  // V-35 $readmemh corner cases  21.4 / M1 6.4.  Memory [0:7] is filled
  //      with ee before each load.  Provisional: missing words are left
  //      as they are (warning); an out-of-range address is warned and the
  //      word ignored, reading continues; x/z digits are kept; start >
  //      finish loads with decreasing addresses.
  // ==================================================================
  reg [7:0] v35_m [0:7];

  task v35_clear;
    integer k;
    begin
      for (k = 0; k < 8; k = k + 1)
        v35_m[k] = 8'hee;
    end
  endtask

  task v35_fmt;
    begin
      $sformat(got, "%h %h %h %h %h %h %h %h", v35_m[0], v35_m[1], v35_m[2],
               v35_m[3], v35_m[4], v35_m[5], v35_m[6], v35_m[7]);
    end
  endtask

  task v35a;                            // 3 words for 8 locations
    begin
      v35_clear;
      $readmemh("vcs_check_data/v35_short.hex", v35_m);
      v35_fmt;
      vc_check("v35a", "V-35", got, "11 22 33 ee ee ee ee ee");
    end
  endtask

  task v35b;                            // @6 then 4 words (2 out of range)
    begin
      v35_clear;
      $readmemh("vcs_check_data/v35_oor1.hex", v35_m);
      v35_fmt;
      vc_check("v35b", "V-35", got, "ee ee ee ee ee ee 61 62");
    end
  endtask

  task v35c;                            // @10 (out of range) aa, then @1 01
    begin
      v35_clear;
      $readmemh("vcs_check_data/v35_oor2.hex", v35_m);
      v35_fmt;
      vc_check("v35c", "V-35", got, "ee 01 ee ee ee ee ee ee");
    end
  endtask

  task v35d;                            // x/z digits
    begin
      v35_clear;
      $readmemh("vcs_check_data/v35_xz.hex", v35_m);
      v35_fmt;
      vc_check("v35d", "V-35", got, "1x z2 xx zz ee ee ee ee");
    end
  endtask

  task v35e;                            // start 5 > finish 2
    begin
      v35_clear;
      $readmemh("vcs_check_data/v35_desc.hex", v35_m, 5, 2);
      v35_fmt;
      vc_check("v35e", "V-35", got, "ee ee a2 a3 a4 a5 ee ee");
    end
  endtask

  // ==================================================================
  // V-38 min:typ:max default selection  11.11 / M1 3.5, 4.3
  //      Provisional: typ.
  // ==================================================================
  reg [3:0] v38_r;

  task v38a;
    begin
      v38_r = (4'd1:4'd2:4'd3);
      $sformat(got, "%0d", v38_r);
      vc_check("v38a", "V-38", got, "2");
    end
  endtask

  task v38b;                            // slot 700
    real t0, d;
    begin
      t0 = $realtime;
      #(1:2:3);
      d = $realtime - t0;
      $sformat(got, "%f", d);
      vc_check("v38b", "V-38", got, "2.000000");
    end
  endtask

  // ==================================================================
  // V-40 task output argument with a dynamic index, index changes while
  //      the task waits  13.3 / M1 5.2 (N-16).  Provisional: the index
  //      is evaluated at the call (writes v40_mem[1]).
  // ==================================================================
  reg [7:0] v40_mem [0:3];
  integer v40_i;
  event v40_ev;
  always @(v40_ev) begin
    #2 v40_i = 2;
  end

  task v40_t;
    output [7:0] o;
    begin
      #5 o = 8'h77;
    end
  endtask

  task v40a;                            // slot 800
    begin
      v40_mem[0] = 8'h00;
      v40_mem[1] = 8'h00;
      v40_mem[2] = 8'h00;
      v40_mem[3] = 8'h00;
      v40_i = 1;
      -> v40_ev;
      v40_t(v40_mem[v40_i]);
      $sformat(got, "%h %h %h %h i=%0d", v40_mem[0], v40_mem[1], v40_mem[2],
               v40_mem[3], v40_i);
      vc_check("v40a", "V-40", got, "00 77 00 00 i=2");
    end
  endtask

  // ==================================================================
  // V-41 @(posedge a[i]) when only i changes and the selected bit goes
  //      0 -> 1  9.4.2 / M1 5.2 (N-17).  Provisional: the edge fires.
  // ==================================================================
  reg [3:0] v41_a;
  integer v41_i;
  integer v41_t;
  always @(posedge v41_a[v41_i]) v41_t = $time;

  task v41a;                            // slot 900
    begin
      v41_a = 4'b0010;
      v41_i = 0;                        // a[i]: x -> 0
      #1;
      v41_i = 1;                        // a[i]: 0 -> 1 (a unchanged)
      #1;
      if (v41_t === 32'bx)
        got = "none";
      else
        $sformat(got, "fired t=%0d", v41_t);
      vc_check("v41a", "V-41", got, "fired t=901");
    end
  endtask

  // ==================================================================
  // ---- M1-T32 additions (V-42 and later; M1 plan 12) ----
  // ==================================================================

  // ==================================================================
  // V-11 (M1-T25) width of unsized signed literals wider than 32 bits,
  //      seen through sign extension into 40 bits  5.7.1
  //      Provisional: 'sh/'so/'sb take exactly the bits of the value
  //      (here 33, MSB set -> negative); a decimal number (or 'sd) wider
  //      than 32 bits gets one more bit for the sign (2^32 -> 34 bits,
  //      positive); 2^31..2^32-1 stays a negative 32-bit number.
  // ==================================================================
  reg [39:0] v11_d1, v11_d2, v11_d3, v11_d4, v11_d5;

  task v11d;
    begin
      v11_d1 = 'sh1_0000_0000;
      v11_d2 = 4294967296;
      v11_d3 = 'sd4294967296;
      v11_d4 = 3000000000;
      v11_d5 = 'sh8000_0000;
      $sformat(got, "%h %h %h %h %h", v11_d1, v11_d2, v11_d3, v11_d4, v11_d5);
      vc_check("v11d", "V-11", got,
               "ff00000000 0100000000 0100000000 ffb2d05e00 ff80000000");
    end
  endtask

  // ==================================================================
  // V-20 (M1, %t rounding) %t rounds half away from zero, for integer
  //      and real arguments  21.2.1.3, 20.4.2.  Units 10 ns, 0 digits:
  //      25 ns -> 2.5 -> 3, 15 ns -> 2, 2.5 ns -> 0, -25.0 ns -> -3.
  //      $timeformat changes %t for the rest of the run, so this item
  //      runs after every other %t item (slot 1200).
  // ==================================================================
  task v20d;                            // slot 1200
    begin
      $timeformat(-8, 0, "", 0);
      $sformat(got, "[%t][%t][%t][%t]", 25, 15, 2.5, -25.0);
      vc_check("v20d", "V-20", got, "[3][2][0][-3]");
    end
  endtask

  // ==================================================================
  // V-42 @(expression) whose value changes and returns within one time
  //      step (a + b: 1 -> 0 -> 1)  9.4.2 / M1-TP Q-10.
  //      Provisional (known difference, fixed in M3): the event control
  //      does not fire ("none").
  // ==================================================================
  reg v42_a, v42_b, v42_arm, v42_hit;
  always @(v42_a + v42_b)
    if (v42_arm === 1'b1)
      v42_hit = 1'b1;

  task v42a;                            // slot 1100
    begin
      v42_arm = 1'b0;
      v42_hit = 1'b0;
      v42_a = 1'b1;
      v42_b = 1'b0;
      #1;
      v42_arm = 1'b1;
      v42_a = 1'b0;                     // a + b: 1 -> 0
      v42_b = 1'b1;                     // a + b: 0 -> 1 (same time step)
      #1;
      v42_arm = 1'b0;
      if (v42_hit === 1'b1)
        got = "fired";
      else
        got = "none";
      vc_check("v42a", "V-42", got, "none");
    end
  endtask

  // ==================================================================
  // V-44 associativity of ** and unary minus against **  11.3.2
  //      (Table 11-2) / M1-T5.  Provisional: ** is left associative
  //      (2**3**2 = (2**3)**2 = 64) and a unary operator binds tighter
  //      (-2**2 = (-2)**2 = 4).
  // ==================================================================
  integer v44_a, v44_b;

  task v44a;
    begin
      v44_a = 2 ** 3 ** 2;
      v44_b = -2 ** 2;
      $sformat(got, "%0d %0d", v44_a, v44_b);
      vc_check("v44a", "V-44", got, "64 4");
    end
  endtask

  // ==================================================================
  // V-46 write-back order of output arguments that name the same
  //      variable: t(x, x)  13.3 / M1 5.4.  Provisional: written in the
  //      order of the formal arguments, so the last one stays (2).
  //      (x = f(x) with a function output argument is SV: s46a.)
  // ==================================================================
  reg [7:0] v46_x;

  task v46_t;
    output [7:0] o1;
    output [7:0] o2;
    begin
      o1 = 8'd1;
      o2 = 8'd2;
    end
  endtask

  task v46a;
    begin
      v46_x = 8'd0;
      v46_t(v46_x, v46_x);
      $sformat(got, "%0d", v46_x);
      vc_check("v46a", "V-46", got, "2");
    end
  endtask

  // ==================================================================
  // V-56 width of a parameter override expression  6.20.2, 10.8 /
  //      M1-T12.  #(.P(8'hFF + 8'h01)): P has a range [8:0], so the
  //      expression is evaluated as an assignment to 9 bits (256); Q has
  //      no type, so the expression is self-determined (8 bits, 0).
  // ==================================================================
  wire [15:0] v56_p, v56_q;
  vcs_check_v_p56 #(.P(8'hFF + 8'h01), .Q(8'hFF + 8'h01)) u56 (v56_p, v56_q);

  task v56a;                            // slot 1100 (ports settled)
    begin
      $sformat(got, "%0d %0d", v56_p, v56_q);
      vc_check("v56a", "V-56", got, "256 0");
    end
  endtask

  // ==================================================================
  // V-57 is a continuous assignment evaluated at time 0, and before or
  //      after an initial block that sets its operand?  10.3, 4.? /
  //      M1-T14c (b1_recursive_func).  The function records every
  //      argument it is called with (4 bits each, oldest first).
  //      This is a race at time 0 by design.  Provisional = sv-sim with
  //      the default order (fifo): the assignment runs first with X,
  //      then again with 3 ("000000x3").
  // ==================================================================
  reg [31:0] v57_log = 32'h0;
  reg [3:0] v57_k;

  function [3:0] v57_f;
    input [3:0] a;
    begin
      v57_log = {v57_log[27:0], a};
      v57_f = a;
    end
  endfunction

  wire [3:0] v57_y = v57_f(v57_k);
  initial v57_k = 4'd3;

  task v57a;                            // slot 1100
    begin
      $sformat(got, "%h", v57_log);
      vc_check("v57a", "V-57", got, "000000x3");
    end
  endtask

  // ==================================================================
  // V-63 an empty argument prints one space  21.2.1.1 / M1-T14a
  // ==================================================================
  task v63a;
    begin
      $swrite(got, "a", , "b");
      vc_check("v63a", "V-63", got, "a b");
    end
  endtask

  // ==================================================================
  // V-75 the name printed by $printtimescale (with a module instance
  //      argument and without one)  20.4.1 / M1-T24.  Raw output: the
  //      VCSRAW prefix is written first with $write, so the message of
  //      $printtimescale ends the line.  Provisional: the hierarchical
  //      name of the instance; without an argument, the same name as %m
  //      (the scope of the call, here the task v75a) with the time unit
  //      of its module.
  // ==================================================================
  task v75a;
    begin
      vc_raw_chk("v75a", "V-75",
                 "Time scale of (vcs_check_v.u_fine) is 1ns / 1ps / Time scale of (vcs_check_v.v75a) is 1ns / 100ps");
      $write("VCSRAW v75a ");
      $printtimescale(u_fine);
      $write("VCSRAW v75a ");
      $printtimescale;
    end
  endtask

  // ==================================================================
  // Main sequence
  // ==================================================================
  initial begin
    v27_seen_a = v27_a;                 // V-27: must stay the first statement
    vc_begin("vcs_check_v.v");
    // ---- time 0 ----
    v21d;                               // first unseeded $random call
    v27a;
    v01a; v01b; v01c;
    v03a;
    v04a;
    v07a; v07b; v07c;
    v08a;
    v10a;
    v11a; v11b; v11c;
    v13a;
    v14a;
    v15a;
    v17a;
    v21a; v21b; v21c; v21e;
    v23a; v23b; v23c; v23d; v23e; v23f;
    v26a; v26b; v26c; v26d; v26e; v26f; v26g; v26h;
    v29a;
    $sformat(got, "%m");                // V-33: unnamed initial of the top
    vc_check("v33f", "V-33", got, "vcs_check_v");
    v34a; v34b; v34c; v34d; v34e; v34f;
    v35a; v35b; v35c; v35d; v35e;
    v38a;
    v11d;                               // M1-T32 additions (time 0)
    v44a;
    v46a;
    v63a;
    v75a;
    // ---- timed items ----
    vc_goto(100);  v27b; v12a;
    vc_goto(200);  v12b;
    vc_goto(300);  v20a;
    vc_goto(400);  v28a;
    vc_goto(500);  v31a;
    vc_goto(600);  v32a;
    vc_goto(700);  v38b;
    vc_goto(800);  v40a;
    vc_goto(900);  v41a;
    vc_goto(1000); v30a; v33a;
    vc_goto(1100); v42a; v56a; v57a;
    vc_goto(1200); v20d;                // changes $timeformat: after all %t items
    vc_goto(1300); v22a;                // prints VCSCHK-END, then $finish
  end
endmodule

// ----------------------------------------------------------------------
// V-30 port module
// ----------------------------------------------------------------------
module vcs_check_v_p30 (i4, is4, o4, os4);
  input [3:0] i4;
  input signed [3:0] is4;
  output [3:0] o4;
  output signed [3:0] os4;
  assign o4 = i4;
  assign os4 = is4;
endmodule

// ----------------------------------------------------------------------
// V-33 %m scopes (instance u33)
// ----------------------------------------------------------------------
module vcs_check_v_m33;
  reg [8*64:1] m_mod, m_blk, m_task, m_tblk, m_func;

  task t33;
    begin
      $sformat(m_task, "%m");
      begin : tb
        $sformat(m_tblk, "%m");
      end
    end
  endtask

  function [8*64:1] f33;
    input dummy;
    reg [8*64:1] tmp;
    begin
      $sformat(tmp, "%m");
      f33 = tmp;
    end
  endfunction

  initial begin
    $sformat(m_mod, "%m");
    begin : blk
      $sformat(m_blk, "%m");
    end
    t33;
    m_func = f33(1'b0);
  end
endmodule

// ----------------------------------------------------------------------
// V-20: a module with a finer precision, so that the global precision of
// the design is 1ps while vcs_check_v itself is 1ns/100ps.
// ----------------------------------------------------------------------
`timescale 1ns/1ps
module vcs_check_v_fine;
  reg [8*64:1] got20;
  initial begin
    #300;
    $sformat(got20, "[%t]", $time);
  end
endmodule

// ----------------------------------------------------------------------
// V-56 parameter override (instance u56): P has a range, Q has no type.
// ----------------------------------------------------------------------
`timescale 1ns/100ps
module vcs_check_v_p56 (po, qo);
  parameter [8:0] P = 0;
  parameter Q = 0;
  output [15:0] po, qo;
  assign po = P;
  assign qo = Q;
endmodule
