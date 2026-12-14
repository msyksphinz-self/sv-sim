// vcs_check_vcd.v -- $var lines of a VCD file (M1-T32: V-49, V-76).
//
// Run from tests/vcs-check (run_vcs.sh gives the file name with a plusarg
// so that the VCD is written to the output directory; README 2.3):
//   vcs -full64 vcs_check_vcd.v -R +vcdfile=<out>/vcd.vcd -l vcd.log
//   vcs -full64 -sverilog +define+VCSCHK_VCD_SV vcs_check_vcd.v -R +vcdfile=<out>/vcd_sv.vcd -l vcd_sv.log
// Without +vcdfile= the file is vcs_check_vcd.vcd in the current directory.
// The result is the header of the VCD file ($scope/$var/$upscope up to
// $enddefinitions), not a VCSCHK value: run_vcs.sh copies the header into
// summary.txt, and the sv-sim test compares it with provisional.txt
// (kind VCD: one "scope <type> <name>" / "var <type> <size> <name>
// [<range>]" / "upscope" entry per header statement; the identifier code
// is dropped).
//   V-49 (21.7.2.?, M1-T24): which declarations show a range on $var.
//        Provisional: the range is shown only when the width is > 1 or
//        the left bound is not 0 (reg [0:0] -> none, reg [1:1] -> [1:1]);
//        integer [31:0], time [63:0], real none.  Parameters are not
//        dumped.
//   V-76 (M1-T17): variables of an unnamed block (SV only, run vcd_sv).
//        Provisional: dumped in the nearest named scope (here u).
// Clause numbers are IEEE 1800-2023 from memory (not verified).

`timescale 1ns/1ps

module vcs_check_vcd;
  reg [8*200:1] vcd_file;

  vcs_check_vcd_d u ();

  initial begin
    $display("VCSCHK-BEGIN file=vcs_check_vcd.v version=1");
    if (!$value$plusargs("vcdfile=%s", vcd_file))
      vcd_file = "vcs_check_vcd.vcd";
    $dumpfile(vcd_file);
    $dumpvars(0, u);
`ifdef VCSCHK_VCD_SV
    $display("VCSCHK d76a V-76 | got=(see the VCD header) | svsim=(see provisional.txt) | RAW");
`else
    $display("VCSCHK d49a V-49 | got=(see the VCD header) | svsim=(see provisional.txt) | RAW");
`endif
    #5;
    $display("VCSCHK-END total=1 diff=0 noexp=0 raw=1");
    $finish;
  end
endmodule

module vcs_check_vcd_d;
  parameter P = 5;
  reg z0;
  reg [0:0] z1;
  reg [1:1] s1;
  reg [7:0] v8;
  reg [0:3] r4;
  integer i;
  time tm;
  real rl;
  wire [3:0] w4;

  assign w4 = v8[3:0];

  initial begin
    z0 = 1'b0;
    z1 = 1'b1;
    s1 = 1'b0;
    v8 = 8'h12;
    r4 = 4'h3;
    i = 7;
    tm = 9;
    rl = 1.5;
    begin : nb
      reg q;
      q = 1'b1;
    end
`ifdef VCSCHK_VCD_SV
    begin
      reg uq;
      uq = 1'b1;
    end
`endif
  end
endmodule
