// vcs_check_kw37.v -- keyword table of macro body tokens (M1-T8, V-37).
// Clauses 22.14 (`begin_keywords), 22.5.1 (`define, ``); M1 plan 3.1 (Q-1).
//
// Each case is a separate compile because the "wrong" interpretation is a
// syntax error.  Always with -sverilog (README / run_vcs.sh):
//   vcs -full64 -sverilog +define+VCSCHK_K37_1 vcs_check_kw37.v -R -l kw37_1.log
//   vcs -full64 -sverilog +define+VCSCHK_K37_2 vcs_check_kw37.v -R -l kw37_2.log
//   vcs -full64 -sverilog +define+VCSCHK_K37_3 vcs_check_kw37.v -R -l kw37_3.log
// Provisional (sv-sim): macro body tokens keep the keyword table of the
// DEFINITION; only a spelling made by `` uses the table at the USE site.
//   case 1 (c37a): `logic` defined under 1364-2005, used under 1800-2005
//                  -> identifier -> compiles, prints k37a
//   case 2 (c37b): `logic` defined under 1800-2005, used under 1364-2005
//                  -> keyword (data type) -> compiles, prints k37b
//   case 3 (c37c): `log``ic` defined under 1364-2005, used under 1800-2005
//                  -> keyword at the use site -> compile error
// If VCS re-keywords at the use site, cases 1 and 2 fail to compile.

`begin_keywords "1364-2005"
`define K37_DECL1 reg [3:0] logic;
`define K37_CAT3 reg [3:0] log``ic;
`end_keywords

`begin_keywords "1800-2005"
`define K37_DECL2 logic [3:0] k37v;
`end_keywords

`ifdef VCSCHK_K37_1
`begin_keywords "1800-2005"
module vcs_check_kw37;
  `K37_DECL1
  initial begin
    $display("VCSCHK-BEGIN file=vcs_check_kw37.v version=1");
    $display("VCSCHK k37a V-37 | got=compiled | svsim=compiled | MATCH | len=8");
    $display("VCSCHK-END total=1 diff=0 noexp=0 raw=0");
    $finish;
  end
endmodule
`end_keywords
`endif

`ifdef VCSCHK_K37_2
`begin_keywords "1364-2005"
module vcs_check_kw37;
  `K37_DECL2
  initial begin
    k37v = 4'h5;
    $display("VCSCHK-BEGIN file=vcs_check_kw37.v version=1");
    $display("VCSCHK k37b V-37 | got=compiled k37v=%0d | svsim=compiled k37v=5 | %s | len=16",
             k37v, (k37v == 4'h5) ? "MATCH" : " DIFF");
    $display("VCSCHK-END total=1 diff=%0d noexp=0 raw=0", (k37v == 4'h5) ? 0 : 1);
    $finish;
  end
endmodule
`end_keywords
`endif

`ifdef VCSCHK_K37_3
`begin_keywords "1800-2005"
module vcs_check_kw37;
  `K37_CAT3
  initial begin
    $display("VCSCHK-BEGIN file=vcs_check_kw37.v version=1");
    $display("VCSCHK k37c V-37 | got=compiled | svsim=(compile error) | DIFF | len=8");
    $display("VCSCHK-END total=1 diff=1 noexp=0 raw=0");
    $finish;
  end
endmodule
`end_keywords
`endif
