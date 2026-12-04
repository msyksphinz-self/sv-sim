// vcs_check_nots_b.v -- the module WITH `timescale for the V-19 mixed run.
// See vcs_check_nots_a.v.  Pass this file after vcs_check_nots_a.v.
`timescale 1ns/1ps
module vcs_check_nots_sub;
  reg [8*32:1] got_sub;

  // Called hierarchically from vcs_check_nots: $time in this module's unit.
  task vc_sub_sample;
    begin
      $sformat(got_sub, "%0d", $time);
    end
  endtask
endmodule
