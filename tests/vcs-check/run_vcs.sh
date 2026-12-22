#!/bin/sh
# run_vcs.sh -- run the whole VCS check set and collect the logs (M1-T8,
# M1-T32, M2-T20, M2-T20b).
#
# Usage:  sh run_vcs.sh [output-directory]        (default: vcs_logs)
#         VCSCHK_ONLY=first sh run_vcs.sh first_logs   (the priority set)
# Environment (all optional):
#   VCS               VCS command                          (default: vcs)
#   VCS_OPTS          options added to every vcs command    (default: -full64)
#   VCS_UCLI_OPTS     compile options for the UCLI $stop run (default: -debug_access)
#   VCSCHK_TIMEOUT    seconds per command when "timeout" exists (default: 600)
#   VCSCHK_ONLY       run only a part: "first" (the priority set, see below)
#                     or a list of run names ("net ce89")   (default: all)
#   VCSCHK_NO_MDIR    set to 1 to drop -Mdir=... (per-run csrc directory)
# Output: <output-directory>/<run>.log (VCS -l log), <run>.out (stdout and
# stderr), <run>.exit (exit code), <run>.cmd (the command), vcd.vcd and
# vcd_sv.vcd (V-49/V-76), and summary.txt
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

# The priority set (README, top): the answers sv-sim M2 waits for.  These
# runs also come first in a full run.
FIRST="net sw ce85 ce86 ce129 ce55 ce89 ce125a ce124a"
ONLY=${VCSCHK_ONLY:-}
[ "$ONLY" = first ] && ONLY=$FIRST

# selected <name>: is this run wanted?  DONE keeps the order of the runs.
DONE=""
selected() {
  case " $DONE " in *" $1 "*) return 1 ;; esac
  if [ -n "$ONLY" ]; then
    case " $ONLY " in *" $1 "*) ;; *) return 1 ;; esac
  fi
  DONE="$DONE $1"
}

# V-39: absolute path used by vcs_check_filelist/list_env*.f
VCSCHK_F39ENV="$HERE/vcs_check_filelist/env"
export VCSCHK_F39ENV

# run <name> <vcs arguments...>
#   Compile with VCS (and run, when the arguments contain -R).
run() {
  name=$1
  shift
  selected "$name" || return 0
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
  selected "$name" || return 0
  echo "[run_vcs] $name"
  echo "$simv $* -l $OUT/$name.log" > "$OUT/$name.cmd"
  # shellcheck disable=SC2086
  $TMO "$simv" "$@" -l "$OUT/$name.log" > "$OUT/$name.out" 2>&1 < /dev/null
  echo $? > "$OUT/$name.exit"
}

# ce <run name> <case define suffix> [extra vcs arguments...]
#   One case of vcs_check_ce.v per compile (V-43 and later).
ce() {
  cname=$1
  cdef=$2
  shift 2
  run "$cname" "$@" +define+VCSCHK_CE"$cdef" vcs_check_ce.v -R
}

# ---- the priority set, first (keep in step with FIRST above) ----
run net        vcs_check_net.v -R
run sw         vcs_check_sw.v -R
ce ce85      85
ce ce86      86
ce ce129     129
ce ce55      55
ce ce89      89
ce ce125a    125A
ce ce124a    124A

# ---- main sets ----
run v          vcs_check_v.v -R
run v_sv       -sverilog vcs_check_v.v -R
run sv         -sverilog vcs_check_sv.sv -R

# ---- nets and strengths (V-79 and later, M2-T20; net, sw: above) ----
run net_sv     -sverilog vcs_check_net.v -R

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

# ---- one case per compile (V-43 and later, M1-T32; vcs_check_ce.v) ----
ce ce43    43
ce ce43_sv 43  -sverilog
ce ce43r   43R -sverilog
ce ce45    45
ce ce47a   47A
ce ce47b   47B
ce ce48    48
ce ce50    50
ce ce51    51
ce ce52    52
ce ce53a   53A
ce ce53b   53B
ce ce54    54
ce ce60    60
ce ce61    61
ce ce62    62
ce ce64    64
ce ce65a   65A -sverilog
ce ce65b   65B -sverilog
ce ce66    66
ce ce67    67  -sverilog
ce ce68    68
ce ce69    69
ce ce70a   70A
ce ce70b   70B
ce ce70c   70C
ce ce71    71
ce ce72    72
ce ce73    73
ce ce77a   77A
ce ce77b   77B
ce ce77c   77C
ce ce77d   77D
ce ce78    78
# M2-T20 (V-80 and later, M2 plan 11)
ce ce80a     80A
ce ce80b     80B
ce ce84a     84A
ce ce84c     84C
ce ce84d     84D
ce ce84f     84F
ce ce84h     84H
ce ce84j     84J
ce ce88a1    88A1
ce ce88a2    88A2
ce ce88b1    88B1
ce ce88b2    88B2
ce ce88c1    88C1
ce ce88c2    88C2
ce ce88d1    88D1
ce ce88d2    88D2
ce ce88e1    88E1
ce ce88e2    88E2
ce ce88f1    88F1
ce ce88f2    88F2
ce ce88w1    88W1
ce ce88w2    88W2
ce ce91      91      -sverilog
ce ce92      92
ce ce100     100
ce ce107min  107MIN  +mindelays
ce ce107typ  107TYP  +typdelays
ce ce107max  107MAX  +maxdelays
ce ce107nmin 107NMIN +mindelays
ce ce107ntyp 107NTYP +typdelays
ce ce107nmax 107NMAX +maxdelays
ce ce109     109
ce ce111     111
ce ce112a    112A    -sverilog
ce ce112b    112B    -sverilog
ce ce116     116
ce ce117d    117D
ce ce119a    119A
ce ce119b    119B    -sverilog
ce ce119c    119C
ce ce120a    120A
ce ce120b    120B
ce ce121a    121A
ce ce121b    121B
ce ce121c    121C
ce ce121d    121D
# M2-T20b (V-84, V-90 additions, V-122 and later; README 2.5)
ce ce84k     84K
ce ce84m     84M
ce ce84n     84N
ce ce90d     90D
ce ce122a    122A
ce ce122c    122C
ce ce123a    123A
ce ce123b    123B
ce ce123c    123C
ce ce124c    124C
ce ce125g    125G
ce ce125j    125J
ce ce125m    125M
ce ce125o    125O
ce ce125p    125P
ce ce130     130
# V-74: the plusarg goes to simv (after -R)
run ce74       +define+VCSCHK_CE74 vcs_check_ce.v -R +v74=0xff

# ---- VCD $var lines (V-49, V-76); the VCD goes to the output directory ----
run vcd        vcs_check_vcd.v -R +vcdfile="$OUT/vcd.vcd"
run vcd_sv     -sverilog +define+VCSCHK_VCD_SV vcs_check_vcd.v -R +vcdfile="$OUT/vcd_sv.vcd"

# ---- -v / -y library search (V-58, V-59) ----
run lib58      +define+VCSCHK_L58 -v vcs_check_lib/l58lib.v vcs_check_lib/lib_top.v -R
run lib59a     -v vcs_check_lib/l59v.v -y vcs_check_lib/l59y +libext+.v vcs_check_lib/lib_top.v -R
run lib59b     +define+VCSCHK_L59B -y vcs_check_lib/l59y +libext+.v -v vcs_check_lib/l59v.v vcs_check_lib/lib_top.v -R

# ---- V-124 force a = ~a: may loop forever, so it is the last run, with a
#      limit of 60 s of its own, and it is skipped without "timeout" ----
run ce124d_c   +define+VCSCHK_CE124D vcs_check_ce.v
if timeout -k 1 5 true >/dev/null 2>&1; then
  TMO="timeout -k 10 60"
  runsim ce124d "$OUT/ce124d_c.simv"
elif [ -n "$TMO" ]; then
  TMO="timeout 60"
  runsim ce124d "$OUT/ce124d_c.simv"
elif selected ce124d; then
  echo "[run_vcs] ce124d skipped (no timeout command)"
  echo "skipped: no timeout command" > "$OUT/ce124d.cmd"
  : > "$OUT/ce124d.log"
  : > "$OUT/ce124d.out"
  echo "skipped" > "$OUT/ce124d.exit"
fi

for name in $ONLY; do
  case " $DONE " in *" $name "*) ;; *) echo "[run_vcs] unknown run name in VCSCHK_ONLY: $name" ;; esac
done

# ---- summary ----
{
  echo "VCSCHK-SUMMARY version=1"
  echo "## vcs -ID (version lines only)"
  $VCS -ID 2>&1 | grep -i 'version' | head -n 5
  echo "## VCS_OPTS=$VCS_OPTS VCS_UCLI_OPTS=$VCS_UCLI_OPTS"
  echo "## VCSCHK_ONLY=${VCSCHK_ONLY:-(all)}"
  echo "## overview: run, exit code, number of Error- lines, VCSCHK-END line"
  for name in $DONE; do
    end=$(cat "$OUT/$name.log" "$OUT/$name.out" 2>/dev/null | grep '^VCSCHK-END' | head -n 1)
    err=$(grep -c 'Error-\[' "$OUT/$name.log" 2>/dev/null)
    echo "## $name exit=$(cat "$OUT/$name.exit" 2>/dev/null) errors=${err:-?} ${end:-(no VCSCHK-END)}"
  done
  for name in $DONE; do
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
      net*|sw|stop_*|nots_*|kw*|fl_*|inc|ce*|lib*|vcd*)
        echo "# last 15 lines of $(basename "$src"):"
        tail -n 15 "$src" 2>/dev/null
        ;;
    esac
    case $name in
      vcd*)
        # V-49/V-76: the VCD header up to $enddefinitions (at most 60 lines)
        echo "# VCD header of $name.vcd:"
        sed -n '1,/\$enddefinitions/p' "$OUT/$name.vcd" 2>/dev/null | head -n 60
        ;;
    esac
  done
} 2>&1 | sed -e "s#$OUT#<OUT>#g" -e "s#$HERE#<DIR>#g" \
             -e "s#${HOME:-/nonexistent-home-dir}#<HOME>#g" > "$OUT/summary.txt"
# Paths are shortened to <OUT>, <DIR> (this directory) and <HOME>.  Check
# summary.txt before sending it (README: nothing from your work environment).

echo "[run_vcs] done. Send back: $OUT/summary.txt (see README.md)"
