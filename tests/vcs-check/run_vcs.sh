#!/bin/sh
# run_vcs.sh -- run the whole VCS check set and collect the logs (M1-T8).
#
# Usage:  sh run_vcs.sh [output-directory]        (default: vcs_logs)
# Environment (all optional):
#   VCS               VCS command                          (default: vcs)
#   VCS_OPTS          options added to every vcs command    (default: -full64)
#   VCS_UCLI_OPTS     compile options for the UCLI $stop run (default: -debug_access)
#   VCSCHK_TIMEOUT    seconds per command when "timeout" exists (default: 600)
#   VCSCHK_NO_MDIR    set to 1 to drop -Mdir=... (per-run csrc directory)
# Output: <output-directory>/<run>.log (VCS -l log), <run>.out (stdout and
# stderr), <run>.exit (exit code), <run>.cmd (the command), and summary.txt
# (what to send back; see README.md).  Each compile writes its simv and
# csrc into <output-directory>, not into this directory.
# The script never reads standard input for the simulations (< /dev/null),
# so a $stop that waits for input ends instead of hanging.

HERE=$(cd "$(dirname "$0")" && pwd) || exit 1
cd "$HERE" || exit 1

VCS=${VCS:-vcs}
VCS_OPTS=${VCS_OPTS:--full64}
VCS_UCLI_OPTS=${VCS_UCLI_OPTS:--debug_access}
TO=${VCSCHK_TIMEOUT:-600}
OUTARG=${1:-vcs_logs}

mkdir -p "$OUTARG" || exit 1
OUT=$(cd "$OUTARG" && pwd) || exit 1

if command -v timeout >/dev/null 2>&1; then
  TMO="timeout $TO"
else
  TMO=""
fi

# V-39: absolute path used by vcs_check_filelist/list_env*.f
VCSCHK_F39ENV="$HERE/vcs_check_filelist/env"
export VCSCHK_F39ENV

# run <name> <vcs arguments...>
#   Compile with VCS (and run, when the arguments contain -R).
run() {
  name=$1
  shift
  if [ "${VCSCHK_NO_MDIR:-0}" = 1 ]; then
    mdir=""
  else
    mdir="-Mdir=$OUT/$name.csrc"
  fi
  echo "[run_vcs] $name"
  echo "$VCS $VCS_OPTS $* -o $OUT/$name.simv $mdir -l $OUT/$name.log" > "$OUT/$name.cmd"
  # shellcheck disable=SC2086
  $TMO $VCS $VCS_OPTS "$@" -o "$OUT/$name.simv" $mdir -l "$OUT/$name.log" \
    > "$OUT/$name.out" 2>&1 < /dev/null
  echo $? > "$OUT/$name.exit"
}

# runsim <name> <simv> <simv arguments...>
#   Run an already compiled simv.
runsim() {
  name=$1
  simv=$2
  shift 2
  echo "[run_vcs] $name"
  echo "$simv $* -l $OUT/$name.log" > "$OUT/$name.cmd"
  # shellcheck disable=SC2086
  $TMO "$simv" "$@" -l "$OUT/$name.log" > "$OUT/$name.out" 2>&1 < /dev/null
  echo $? > "$OUT/$name.exit"
}

# ---- main sets ----
run v          vcs_check_v.v -R
run v_sv       -sverilog vcs_check_v.v -R
run sv         -sverilog vcs_check_sv.sv -R

# ---- compile-time warnings (V-18, V-11, V-10) ----
run warn       +lint=all vcs_check_warn.v -R
run warn_w10   +lint=all +define+VCSCHK_W10 vcs_check_warn.v -R

# ---- $stop (V-24, R-19) ----
run stop_null  vcs_check_stop.v -R
runsim stop_simv "$OUT/stop_null.simv"
# shellcheck disable=SC2086
run stop_dbg   $VCS_UCLI_OPTS vcs_check_stop.v
runsim stop_ucli "$OUT/stop_dbg.simv" -ucli -do "$HERE/stop.tcl"

# ---- `timescale missing / mixed (V-19) ----
run nots_alone vcs_check_nots_a.v -R
run nots_mix   +define+VCSCHK_NOTS_SUB vcs_check_nots_a.v vcs_check_nots_b.v -R

# ---- keywords (V-25, R-33) ----
run kw_v       vcs_check_kw.v -R
run kw_v_sv    -sverilog vcs_check_kw.v -R
run kw_sv      vcs_check_kw.sv -R
run kw_sv_ext  +systemverilogext+.sv vcs_check_kw.sv -R
run kw_sv_sv   -sverilog vcs_check_kw.sv -R

# ---- keyword table of macro bodies (V-37) ----
run kw37_1     -sverilog +define+VCSCHK_K37_1 vcs_check_kw37.v -R
run kw37_2     -sverilog +define+VCSCHK_K37_2 vcs_check_kw37.v -R
run kw37_3     -sverilog +define+VCSCHK_K37_3 vcs_check_kw37.v -R

# ---- `include search order (V-36) ----
run inc        +incdir+vcs_check_inc/inc vcs_check_inc/sub/top_inc.v -R

# ---- filelists (V-39) ----
run fl_f       +define+F39_MODE_F -f vcs_check_filelist/list.f -R
run fl_F       +define+F39_MODE_BIGF -F vcs_check_filelist/list.f -R
run fl_hash    +define+F39_MODE_HASH -f vcs_check_filelist/list_hash.f -R
run fl_env1    +define+F39_MODE_ENV1 -f vcs_check_filelist/list_env1.f -R
run fl_env2    +define+F39_MODE_ENV2 -f vcs_check_filelist/list_env2.f -R

# ---- summary ----
RUNS="v v_sv sv warn warn_w10 stop_null stop_simv stop_dbg stop_ucli
nots_alone nots_mix kw_v kw_v_sv kw_sv kw_sv_ext kw_sv_sv kw37_1 kw37_2 kw37_3
inc fl_f fl_F fl_hash fl_env1 fl_env2"

{
  echo "VCSCHK-SUMMARY version=1"
  echo "## vcs -ID (version lines only)"
  $VCS -ID 2>&1 | grep -i 'version' | head -n 5
  echo "## VCS_OPTS=$VCS_OPTS VCS_UCLI_OPTS=$VCS_UCLI_OPTS"
  for name in $RUNS; do
    echo
    echo "################ $name exit=$(cat "$OUT/$name.exit" 2>/dev/null)"
    echo "# cmd: $(cat "$OUT/$name.cmd" 2>/dev/null)"
    # The -l log normally has both compile and run output; fall back to the
    # captured stdout when it has no VCSCHK line.
    src="$OUT/$name.log"
    if [ ! -s "$src" ] || ! grep -q '^VCSCHK' "$src"; then
      if grep -q '^VCSCHK' "$OUT/$name.out" 2>/dev/null; then
        src="$OUT/$name.out"
      fi
    fi
    echo "# lines from: $(basename "$src")"
    grep -E '^(VCSCHK|VCSRAW)' "$src" 2>/dev/null
    dsrc="$OUT/$name.log"
    [ -s "$dsrc" ] || dsrc="$OUT/$name.out"
    echo "# diagnostics from $(basename "$dsrc") (Error/Warning/Lint, 4 lines of context):"
    grep -E -A4 '(Error|Warning|Lint)-\[' "$dsrc" 2>/dev/null | head -n 150
    case $name in
      stop_*|nots_*|kw*|fl_*|inc)
        echo "# last 15 lines of $(basename "$src"):"
        tail -n 15 "$src" 2>/dev/null
        ;;
    esac
  done
} 2>&1 | sed -e "s#$OUT#<OUT>#g" -e "s#$HERE#<DIR>#g" \
             -e "s#${HOME:-/nonexistent-home-dir}#<HOME>#g" > "$OUT/summary.txt"
# Paths are shortened to <OUT>, <DIR> (this directory) and <HOME>.  Check
# summary.txt before sending it (README: nothing from your work environment).

echo "[run_vcs] done. Send back: $OUT/summary.txt (see README.md)"
