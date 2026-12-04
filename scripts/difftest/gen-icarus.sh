#!/bin/sh
# gen-icarus.sh -- run the design set (tests/designs) with Icarus Verilog and
# produce the expected outputs (M1-T9a, docs/milestones/M1/plan.md §9.1, §9.4).
#
# Usage (from anywhere; the script moves to the repository root):
#   scripts/difftest/gen-icarus.sh [--mode golden|designs] [--filter S] [--out DIR]
#
#   --mode golden   (default; CI job icarus-golden)
#       Overwrite the committed expected.icarus.txt / expected.vcd.icarus with
#       the new output.  Check the result with `git diff --exit-code tests/designs`.
#       Designs without expected.icarus.txt are "uncreated": only the artifacts
#       are produced and they never fail the run (first-time mode, plan §13.3).
#       Exit code 1 when a design that has committed expected output fails to
#       load, compile or run.
#   --mode designs  (CI job icarus-designs)
#       Never write into tests/designs; produce the artifacts only; exit 0.
#   --filter S      Comma/space separated substrings of design names (empty = all).
#   --out DIR       Artifact directory (default target/difftest/icarus).
#
# Environment: IVERILOG, VVP (commands; default iverilog, vvp).
# The work is done by the svsim-difftest binary (crates/svsim-difftest).
# Icarus is not installed in the development environment (U-2); this runs in CI.

set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"
exec cargo run --quiet --locked -p svsim-difftest -- gen-icarus "$@"
