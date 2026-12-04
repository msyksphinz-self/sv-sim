// vcs_check_kw.sv -- is a .sv file compiled as SystemVerilog without
// -sverilog?  (M1-T8, V-25, R-33).  M1 plan 3.1 (U-3).
//
//   kw_sv    : vcs -full64 vcs_check_kw.sv -R -l kw_sv.log
//              provisional: compiles as SV because of the .sv extension
//              (item c25c = ok, k25b prints MATCH)
//   kw_sv_ext: vcs -full64 +systemverilogext+.sv vcs_check_kw.sv -R -l kw_sv_ext.log
//              provisional: ok (c25d)
//   kw_sv_sv : vcs -full64 -sverilog vcs_check_kw.sv -R -l kw_sv_sv.log
//              provisional: ok (c25e, reference run)

module vcs_check_kw_sv;
  logic [3:0] l;
  bit [3:0] b;
  int i;
  string s;
  string got;

  initial begin
    $display("VCSCHK-BEGIN file=vcs_check_kw.sv version=1");
    l = 4'ha;
    b = 4'h5;
    i = -3;
    s = "sv";
    got = $sformatf("%h %h %0d %s", l, b, i, s);
    // got contains only printable ASCII here, so %s is enough (R-20 is
    // about leading zero bytes of reg strings).
    if (got == "a 5 -3 sv") begin
      $display("VCSCHK k25b V-25 | got=%s | svsim=a 5 -3 sv | MATCH | len=%0d",
               got, got.len());
      $display("VCSCHK-END total=1 diff=0 noexp=0 raw=0");
    end else begin
      $display("VCSCHK k25b V-25 | got=%s | svsim=a 5 -3 sv | DIFF | len=%0d",
               got, got.len());
      $display("VCSCHK-END total=1 diff=1 noexp=0 raw=0");
    end
    $finish;
  end
endmodule
