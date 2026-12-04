// vcs_check_stop.v -- $stop in batch mode (M1-T8, V-24, R-19).
//
// Must be run on its own (it stops the simulation).  Two ways (README):
//   (1) vcs -full64 vcs_check_stop.v -R -l stop.log < /dev/null ; echo "exit=$?"
//   (2) vcs -full64 -debug_access vcs_check_stop.v -o stop.simv
//       ./stop.simv -ucli -do stop.tcl -l stop_ucli.log ; echo "exit=$?"
// What to report: the last lines of the log (the $stop message, whether
// the VCSRAW t24a after-stop lines appear), the exit code, which way was
// used, and whether the run waited for input.
// Provisional (sv-sim, M1 6.4, U-4): print a "stopped" message and end the
// simulation with exit code 0; the after-stop lines are not printed.
// Clause 20.2.

module vcs_check_stop;
  initial begin
    $display("VCSCHK-BEGIN file=vcs_check_stop.v version=1");
    $display("VCSCHK t24a V-24 | got=(see VCSRAW t24a lines, the stop message and the exit code) | svsim=before-stop / stop message / no after-stop line / exit=0 | RAW");
    $display("VCSCHK-END total=1 diff=0 noexp=0 raw=1");
    $display("VCSRAW t24a before-stop t=%0d", $time);
    #10 $stop;
    $display("VCSRAW t24a after-stop t=%0d", $time);
    #10 $display("VCSRAW t24a after-stop-delay t=%0d", $time);
    $finish;
  end
endmodule
