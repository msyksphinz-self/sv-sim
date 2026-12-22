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

# ---- nets and strengths (V-79 and later, M2-T20) ----
both net        -g2005 vcs_check_net.v
both net_sv     -g2012 vcs_check_net.v
both sw         -g2005 vcs_check_sw.v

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

# M1-T32: one compile per case of vcs_check_ce.v (V-42..V-78; same runs as run_vcs.sh)
both ce43       -g2005 -DVCSCHK_CE43 vcs_check_ce.v
both ce43_sv    -g2012 -DVCSCHK_CE43 vcs_check_ce.v
both ce43r      -g2012 -DVCSCHK_CE43R vcs_check_ce.v
both ce45       -g2005 -DVCSCHK_CE45 vcs_check_ce.v
both ce47a      -g2005 -DVCSCHK_CE47A vcs_check_ce.v
both ce47b      -g2005 -DVCSCHK_CE47B vcs_check_ce.v
both ce48       -g2005 -DVCSCHK_CE48 vcs_check_ce.v
both ce50       -g2005 -DVCSCHK_CE50 vcs_check_ce.v
both ce51       -g2005 -DVCSCHK_CE51 vcs_check_ce.v
both ce52       -g2005 -DVCSCHK_CE52 vcs_check_ce.v
both ce53a      -g2005 -DVCSCHK_CE53A vcs_check_ce.v
both ce53b      -g2005 -DVCSCHK_CE53B vcs_check_ce.v
both ce54       -g2005 -DVCSCHK_CE54 vcs_check_ce.v
both ce55       -g2005 -DVCSCHK_CE55 vcs_check_ce.v
both ce60       -g2005 -DVCSCHK_CE60 vcs_check_ce.v
both ce61       -g2005 -DVCSCHK_CE61 vcs_check_ce.v
both ce62       -g2005 -DVCSCHK_CE62 vcs_check_ce.v
both ce64       -g2005 -DVCSCHK_CE64 vcs_check_ce.v
both ce65a      -g2012 -DVCSCHK_CE65A vcs_check_ce.v
both ce65b      -g2012 -DVCSCHK_CE65B vcs_check_ce.v
both ce66       -g2005 -DVCSCHK_CE66 vcs_check_ce.v
both ce67       -g2012 -DVCSCHK_CE67 vcs_check_ce.v
both ce68       -g2005 -DVCSCHK_CE68 vcs_check_ce.v
both ce69       -g2005 -DVCSCHK_CE69 vcs_check_ce.v
both ce70a      -g2005 -DVCSCHK_CE70A vcs_check_ce.v
both ce70b      -g2005 -DVCSCHK_CE70B vcs_check_ce.v
both ce70c      -g2005 -DVCSCHK_CE70C vcs_check_ce.v
both ce71       -g2005 -DVCSCHK_CE71 vcs_check_ce.v
both ce72       -g2005 -DVCSCHK_CE72 vcs_check_ce.v
both ce73       -g2005 -DVCSCHK_CE73 vcs_check_ce.v
both ce77a      -g2005 -DVCSCHK_CE77A vcs_check_ce.v
both ce77b      -g2005 -DVCSCHK_CE77B vcs_check_ce.v
both ce77c      -g2005 -DVCSCHK_CE77C vcs_check_ce.v
both ce77d      -g2005 -DVCSCHK_CE77D vcs_check_ce.v
both ce78       -g2005 -DVCSCHK_CE78 vcs_check_ce.v
# M2-T20: V-80 and later (M2 plan 11; same runs as run_vcs.sh).  +mindelays,
# +typdelays and +maxdelays are -Tmin, -Ttyp and -Tmax in iverilog.  Constructs
# Icarus may not support (trireg, net delays, ...) are among these runs, so a
# compile error here only loses that one case.
both ce80a      -g2005 -DVCSCHK_CE80A vcs_check_ce.v
both ce80b      -g2005 -DVCSCHK_CE80B vcs_check_ce.v
both ce84a      -g2005 -DVCSCHK_CE84A vcs_check_ce.v
both ce84c      -g2005 -DVCSCHK_CE84C vcs_check_ce.v
both ce84d      -g2005 -DVCSCHK_CE84D vcs_check_ce.v
both ce84f      -g2005 -DVCSCHK_CE84F vcs_check_ce.v
both ce84h      -g2005 -DVCSCHK_CE84H vcs_check_ce.v
both ce84j      -g2005 -DVCSCHK_CE84J vcs_check_ce.v
both ce85       -g2005 -DVCSCHK_CE85 vcs_check_ce.v
both ce86       -g2005 -DVCSCHK_CE86 vcs_check_ce.v
both ce88a1     -g2005 -DVCSCHK_CE88A1 vcs_check_ce.v
both ce88a2     -g2005 -DVCSCHK_CE88A2 vcs_check_ce.v
both ce88b1     -g2005 -DVCSCHK_CE88B1 vcs_check_ce.v
both ce88b2     -g2005 -DVCSCHK_CE88B2 vcs_check_ce.v
both ce88c1     -g2005 -DVCSCHK_CE88C1 vcs_check_ce.v
both ce88c2     -g2005 -DVCSCHK_CE88C2 vcs_check_ce.v
both ce88d1     -g2005 -DVCSCHK_CE88D1 vcs_check_ce.v
both ce88d2     -g2005 -DVCSCHK_CE88D2 vcs_check_ce.v
both ce88e1     -g2005 -DVCSCHK_CE88E1 vcs_check_ce.v
both ce88e2     -g2005 -DVCSCHK_CE88E2 vcs_check_ce.v
both ce88f1     -g2005 -DVCSCHK_CE88F1 vcs_check_ce.v
both ce88f2     -g2005 -DVCSCHK_CE88F2 vcs_check_ce.v
both ce88w1     -g2005 -DVCSCHK_CE88W1 vcs_check_ce.v
both ce88w2     -g2005 -DVCSCHK_CE88W2 vcs_check_ce.v
both ce89       -g2005 -DVCSCHK_CE89 vcs_check_ce.v
both ce91       -g2012 -DVCSCHK_CE91 vcs_check_ce.v
both ce92       -g2005 -DVCSCHK_CE92 vcs_check_ce.v
both ce100      -g2005 -DVCSCHK_CE100 vcs_check_ce.v
both ce107min   -g2005 -Tmin -DVCSCHK_CE107MIN vcs_check_ce.v
both ce107typ   -g2005 -Ttyp -DVCSCHK_CE107TYP vcs_check_ce.v
both ce107max   -g2005 -Tmax -DVCSCHK_CE107MAX vcs_check_ce.v
both ce107nmin  -g2005 -Tmin -DVCSCHK_CE107NMIN vcs_check_ce.v
both ce107ntyp  -g2005 -Ttyp -DVCSCHK_CE107NTYP vcs_check_ce.v
both ce107nmax  -g2005 -Tmax -DVCSCHK_CE107NMAX vcs_check_ce.v
both ce109      -g2005 -DVCSCHK_CE109 vcs_check_ce.v
both ce111      -g2005 -DVCSCHK_CE111 vcs_check_ce.v
both ce112a     -g2012 -DVCSCHK_CE112A vcs_check_ce.v
both ce112b     -g2012 -DVCSCHK_CE112B vcs_check_ce.v
both ce116      -g2005 -DVCSCHK_CE116 vcs_check_ce.v
both ce117d     -g2005 -DVCSCHK_CE117D vcs_check_ce.v
both ce119a     -g2005 -DVCSCHK_CE119A vcs_check_ce.v
both ce119b     -g2012 -DVCSCHK_CE119B vcs_check_ce.v
both ce119c     -g2005 -DVCSCHK_CE119C vcs_check_ce.v
both ce120a     -g2005 -DVCSCHK_CE120A vcs_check_ce.v
both ce120b     -g2005 -DVCSCHK_CE120B vcs_check_ce.v
both ce121a     -g2005 -DVCSCHK_CE121A vcs_check_ce.v
both ce121b     -g2005 -DVCSCHK_CE121B vcs_check_ce.v
both ce121c     -g2005 -DVCSCHK_CE121C vcs_check_ce.v
both ce121d     -g2005 -DVCSCHK_CE121D vcs_check_ce.v
# M2-T20b: V-84, V-90 additions, V-122 and later (same runs as run_vcs.sh)
both ce84k      -g2005 -DVCSCHK_CE84K vcs_check_ce.v
both ce84m      -g2005 -DVCSCHK_CE84M vcs_check_ce.v
both ce84n      -g2005 -DVCSCHK_CE84N vcs_check_ce.v
both ce90d      -g2005 -DVCSCHK_CE90D vcs_check_ce.v
both ce122a     -g2005 -DVCSCHK_CE122A vcs_check_ce.v
both ce122c     -g2005 -DVCSCHK_CE122C vcs_check_ce.v
both ce123a     -g2005 -DVCSCHK_CE123A vcs_check_ce.v
both ce123b     -g2005 -DVCSCHK_CE123B vcs_check_ce.v
both ce123c     -g2005 -DVCSCHK_CE123C vcs_check_ce.v
both ce124a     -g2005 -DVCSCHK_CE124A vcs_check_ce.v
both ce124c     -g2005 -DVCSCHK_CE124C vcs_check_ce.v
both ce125a     -g2005 -DVCSCHK_CE125A vcs_check_ce.v
both ce125g     -g2005 -DVCSCHK_CE125G vcs_check_ce.v
both ce125j     -g2005 -DVCSCHK_CE125J vcs_check_ce.v
both ce125m     -g2005 -DVCSCHK_CE125M vcs_check_ce.v
both ce125o     -g2005 -DVCSCHK_CE125O vcs_check_ce.v
both ce125p     -g2005 -DVCSCHK_CE125P vcs_check_ce.v
both ce129      -g2005 -DVCSCHK_CE129 vcs_check_ce.v
both ce130      -g2005 -DVCSCHK_CE130 vcs_check_ce.v
# V-124: force a = ~a may loop forever; stop it after 20 s
TMO_SAVED=$TMO
[ -n "$TMO" ] && TMO="timeout 20"
both ce124d     -g2005 -DVCSCHK_CE124D vcs_check_ce.v
TMO=$TMO_SAVED
# plusargs go after the .vvp file, so these call vvp directly
run_plus() {
  n=$1
  plus=$2
  shift 2
  compile "$n" "$@"
  if [ "$(cat "$OUT/$n.compile.exit")" != 0 ]; then
    echo "not run: $n did not compile" > "$OUT/$n.out"
    echo "-" > "$OUT/$n.exit"
    return
  fi
  echo "$VVP -n $OUT/$n.vvp $plus" >> "$OUT/$n.cmd"
  # shellcheck disable=SC2086
  $TMO "$VVP" -n "$OUT/$n.vvp" $plus > "$OUT/$n.out" 2>&1 < /dev/null
  echo $? > "$OUT/$n.exit"
}
run_plus ce74   "+v74=0xff" -g2005 -DVCSCHK_CE74 vcs_check_ce.v
run_plus vcd    "+vcdfile=$OUT/vcd.vcd" -g2005 vcs_check_vcd.v
run_plus vcd_sv "+vcdfile=$OUT/vcd_sv.vcd" -g2012 -DVCSCHK_VCD_SV vcs_check_vcd.v
# V-58/V-59: library files (-v is -l, -y is -y, +libext+.v is -Y .v in iverilog)
both lib58  -g2005 -DVCSCHK_L58 -l vcs_check_lib/l58lib.v vcs_check_lib/lib_top.v
both lib59a -g2005 -l vcs_check_lib/l59v.v -y vcs_check_lib/l59y -Y .v vcs_check_lib/lib_top.v
both lib59b -g2005 -DVCSCHK_L59B -y vcs_check_lib/l59y -Y .v -l vcs_check_lib/l59v.v vcs_check_lib/lib_top.v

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
