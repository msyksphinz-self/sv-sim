#!/bin/sh
# icarus-vcs-check.sh -- compile (and run) the VCS check set (tests/vcs-check)
# with Icarus Verilog and collect the VCSCHK lines (M1-T9a; plan §9.4, §11;
# TC36-9, TC37).  Used by the CI job icarus-vcs-check.
#
# Usage:  scripts/difftest/icarus-vcs-check.sh [output-directory]
#         (default: target/difftest/vcs-check, relative to the repository root)
# Environment: IVERILOG, VVP (commands; default iverilog, vvp),
#              VCSCHK_TIMEOUT (seconds per command; default 120).
#
# The runs mirror tests/vcs-check/run_vcs.sh (same run names where possible).
# Icarus has no "-sverilog" switch and does not choose the language by file
# extension, so "without -sverilog" is mapped to -g2005 and "with -sverilog"
# to -g2012.  Runs that are expected to fail to compile (kw_v_sv, kw37_*,
# fl_hash, ...) are part of what is checked, so the script never stops on an
# error and always exits 0.  DIFF lines are recorded, not judged (TC37).
#
# Output: <out>/<run>.cmd (commands), <run>.compile.log / .compile.exit
# (iverilog), <run>.out / .exit (vvp), and summary.txt.

set -u

ROOT=$(cd "$(dirname "$0")/../.." && pwd) || exit 1
OUTARG=${1:-$ROOT/target/difftest/vcs-check}
mkdir -p "$OUTARG" || exit 1
OUT=$(cd "$OUTARG" && pwd) || exit 1
HERE="$ROOT/tests/vcs-check"
# V-35, V-36 and V-39 depend on the current directory (README §1).
cd "$HERE" || exit 1

IVERILOG=${IVERILOG:-iverilog}
VVP=${VVP:-vvp}
TO=${VCSCHK_TIMEOUT:-120}
if command -v timeout >/dev/null 2>&1; then
  TMO="timeout $TO"
else
  TMO=""
fi

# V-39: absolute path used by vcs_check_filelist/list_env*.f
VCSCHK_F39ENV="$HERE/vcs_check_filelist/env"
export VCSCHK_F39ENV

RUNS=""

# compile <name> <iverilog arguments...>
compile() {
  name=$1
  shift
  RUNS="$RUNS $name"
  echo "[icarus-vcs-check] compile $name"
  echo "$IVERILOG $* -o $OUT/$name.vvp" > "$OUT/$name.cmd"
  # shellcheck disable=SC2086
  $TMO "$IVERILOG" "$@" -o "$OUT/$name.vvp" > "$OUT/$name.compile.log" 2>&1 < /dev/null
  echo $? > "$OUT/$name.compile.exit"
}

# simulate <name> <compiled-name> <vvp options...>
#   Run <compiled-name>.vvp when it compiled.  Standard input is /dev/null,
#   so a $stop prompt (without -n) reads EOF instead of waiting.
simulate() {
  name=$1
  comp=$2
  shift 2
  case " $RUNS " in *" $name "*) ;; *) RUNS="$RUNS $name" ;; esac
  if [ "$(cat "$OUT/$comp.compile.exit")" != 0 ]; then
    echo "not run: $comp did not compile" > "$OUT/$name.out"
    echo "-" > "$OUT/$name.exit"
    return
  fi
  echo "[icarus-vcs-check] run $name"
  echo "$VVP $* $OUT/$comp.vvp" >> "$OUT/$name.cmd"
  # shellcheck disable=SC2086
  $TMO "$VVP" "$@" "$OUT/$comp.vvp" > "$OUT/$name.out" 2>&1 < /dev/null
  echo $? > "$OUT/$name.exit"
}

# both <name> <iverilog arguments...>: compile, then run with vvp -n
both() {
  n=$1
  shift
  compile "$n" "$@"
  simulate "$n" "$n" -n
}

# ---- main sets ----
both v          -g2005 vcs_check_v.v
both v_sv       -g2012 vcs_check_v.v
both sv         -g2012 vcs_check_sv.sv

# ---- compile-time warnings (V-18, V-11, V-10) ----
both warn       -g2005 -Wall vcs_check_warn.v
both warn_w10   -g2005 -Wall -DVCSCHK_W10 vcs_check_warn.v

# ---- $stop (V-24): -n makes $stop act like $finish; without -n the
#      interactive prompt reads EOF from /dev/null ----
compile stop    -g2005 vcs_check_stop.v
simulate stop_n    stop -n
simulate stop_null stop

# ---- `timescale missing / mixed (V-19) ----
both nots_alone -g2005 vcs_check_nots_a.v
both nots_mix   -g2005 -DVCSCHK_NOTS_SUB vcs_check_nots_a.v vcs_check_nots_b.v

# ---- keywords (V-25, R-33) ----
both kw_v       -g2005 vcs_check_kw.v
both kw_v_sv    -g2012 vcs_check_kw.v
both kw_sv      -g2005 vcs_check_kw.sv
both kw_sv_sv   -g2012 vcs_check_kw.sv

# ---- keyword table of macro bodies (V-37) ----
both kw37_1     -g2012 -DVCSCHK_K37_1 vcs_check_kw37.v
both kw37_2     -g2012 -DVCSCHK_K37_2 vcs_check_kw37.v
both kw37_3     -g2012 -DVCSCHK_K37_3 vcs_check_kw37.v

# ---- `include search order (V-36); Icarus searches the includer's
#      directory only with -grelative-include ----
both inc        -g2005 -I vcs_check_inc/inc vcs_check_inc/sub/top_inc.v
both inc_rel    -g2005 -grelative-include -I vcs_check_inc/inc vcs_check_inc/sub/top_inc.v

# ---- filelists (V-39): -c (= -f) paths relative to the current directory,
#      -F relative to the command file ----
both fl_f       -g2005 -DF39_MODE_F -c vcs_check_filelist/list.f
both fl_F       -g2005 -DF39_MODE_BIGF -F vcs_check_filelist/list.f
both fl_hash    -g2005 -DF39_MODE_HASH -c vcs_check_filelist/list_hash.f
both fl_env1    -g2005 -DF39_MODE_ENV1 -c vcs_check_filelist/list_env1.f
both fl_env2    -g2005 -DF39_MODE_ENV2 -c vcs_check_filelist/list_env2.f

# ---- summary ----
{
  echo "VCSCHK-SUMMARY version=1 tool=icarus"
  echo "## $("$IVERILOG" -V 2>&1 | head -n 1)"
  echo "## run  compile-exit  run-exit  VCSCHK-END"
  for name in $RUNS; do
    ce=$(cat "$OUT/$name.compile.exit" 2>/dev/null || echo "(shared)")
    re=$(cat "$OUT/$name.exit" 2>/dev/null || echo "-")
    end=$(grep '^VCSCHK-END' "$OUT/$name.out" 2>/dev/null | head -n 1)
    echo "## $name  compile=$ce  run=$re  ${end:-(no VCSCHK-END)}"
  done
  for name in $RUNS; do
    echo
    echo "################ $name"
    cat "$OUT/$name.cmd" 2>/dev/null | sed 's/^/# cmd: /'
    if [ -f "$OUT/$name.compile.log" ]; then
      echo "# compile exit=$(cat "$OUT/$name.compile.exit") (iverilog messages, first 60 lines):"
      head -n 60 "$OUT/$name.compile.log"
    fi
    echo "# run exit=$(cat "$OUT/$name.exit" 2>/dev/null)"
    grep -E '^(VCSCHK|VCSRAW)' "$OUT/$name.out" 2>/dev/null
    echo "# other output lines (first 30):"
    grep -v -E '^(VCSCHK|VCSRAW)' "$OUT/$name.out" 2>/dev/null | head -n 30
  done
} > "$OUT/summary.txt" 2>&1

# Paths are shortened like run_vcs.sh does.
sed -e "s#$OUT#<OUT>#g" -e "s#$HERE#<DIR>#g" "$OUT/summary.txt" > "$OUT/summary.tmp" &&
  mv "$OUT/summary.tmp" "$OUT/summary.txt"

# Compact table for the job log.
grep '^## ' "$OUT/summary.txt"
echo "[icarus-vcs-check] done: $OUT/summary.txt"
exit 0
