#!/bin/sh
# selftest-log-import.sh -- self test of emit-to-log.sh and import-from-log.sh
# (M1-T9c).  Builds sample result files, prints them with emit-to-log.sh,
# turns the output into a fake GitHub job log (BOM + time stamp in front of
# every line), restores it with import-from-log.sh --log and compares.
# No network, no Icarus.  Exit code 0 = all checks passed.
#
# Usage: scripts/difftest/selftest-log-import.sh

set -u
export LC_ALL=C
HERE=$(cd "$(dirname "$0")" && pwd) || exit 1
T=$(mktemp -d "${TMPDIR:-/tmp}/svsim-selftest.XXXXXX") || exit 1
trap 'rm -rf "$T"' EXIT
FAILS=0
check() { # check <description> <command...>
  d=$1
  shift
  if "$@"; then echo "ok   $d"; else echo "FAIL $d"; FAILS=$((FAILS + 1)); fi
}

# --- sample results (like target/difftest/icarus) ---
B=$T/base
mkdir -p "$B/alpha" "$B/beta" "$B/gamma"
printf 'alpha\tok\texpected=unchanged\nbeta\tok\texpected=uncreated\ngamma\tcompile-error (exit 1)\texpected=not-compared\nTOTAL designs=3 errors=1 uncreated=1 changed=0 result=PASS\n' > "$B/summary.txt"
# tabs, trailing blanks, a workflow-command look-alike, a marker look-alike,
# a time-stamp look-alike, and no newline at the end
printf 'x = 1\t \n::error::not a command\n@@SVSIM-FILE-END other\n2026-01-01T00:00:00.0000000Z kept\n\nlast line without newline' > "$B/alpha/expected.icarus.txt"
printf '$date\n$end\n$timescale 1ns $end\n#0\n0!\n#5\n1!\n' > "$B/alpha/expected.vcd.icarus"
: > "$B/beta/expected.icarus.txt"                      # empty file
printf 'ends with CRLF\r\n' > "$B/beta/vvp.stderr"
printf 'a\000b\n' > "$B/gamma/expected.icarus.txt"        # binary: skipped
head -c 3000 /dev/zero | tr '\000' 'z' > "$B/gamma/vvp.stderr"  # too large: skipped
printf 'compile error text\n' > "$B/gamma/iverilog.stderr"

sh "$HERE/emit-to-log.sh" --max-bytes 2048 "$B" summary.txt '*/expected.icarus.txt' \
  '*/expected.vcd.icarus' '*/vvp.stderr' '*/iverilog.stderr' 'nothing/*' > "$T/emit.txt"
check "emit exit code 0" [ $? = 0 ]
check "emit: workflow commands stopped" grep -q '^::stop-commands::' "$T/emit.txt"
check "emit: binary skipped" grep -q '^@@SVSIM-FILE-SKIP gamma/expected.icarus.txt 4 binary$' "$T/emit.txt"
check "emit: large skipped" grep -q '^@@SVSIM-FILE-SKIP gamma/vvp.stderr 3000 too-large$' "$T/emit.txt"

# --- fake GitHub log ---
printf '\357\273\277' > "$T/job.log"
awk '{ printf "2026-12-04T01:02:%02d.%07dZ %s\n", NR % 60, NR, $0 }' "$T/emit.txt" >> "$T/job.log"

sh "$HERE/import-from-log.sh" --log "$T/job.log" --out "$T/out" > "$T/import.txt" 2> "$T/import.err"
check "import exit code 0" [ $? = 0 ]
check "import prints the output dir" [ "$(cat "$T/import.txt")" = "$T/out" ]
for f in summary.txt alpha/expected.icarus.txt alpha/expected.vcd.icarus beta/expected.icarus.txt \
  beta/vvp.stderr gamma/iverilog.stderr; do
  check "restored $f" cmp -s "$B/$f" "$T/out/$f"
done
check "binary not restored" [ ! -e "$T/out/gamma/expected.icarus.txt" ]
check "large not restored" [ ! -e "$T/out/gamma/vvp.stderr" ]

# --- CRLF log ---
awk '{ printf "2026-12-04T01:02:03.0000000Z %s\r\n", $0 }' "$T/emit.txt" > "$T/crlf.log"
sh "$HERE/import-from-log.sh" --log "$T/crlf.log" --out "$T/out-crlf" > /dev/null 2>&1
check "CRLF log: exit code 0" [ $? = 0 ]
check "CRLF log: restored file with CR" cmp -s "$B/beta/vvp.stderr" "$T/out-crlf/beta/vvp.stderr"

# --- tampered log: sha256 / size mismatch -> exit 1, file not kept ---
sed 's/x = 1/x = 2/' "$T/job.log" > "$T/bad.log"
sh "$HERE/import-from-log.sh" --log "$T/bad.log" --out "$T/out-bad" > /dev/null 2> "$T/bad.err"
check "tampered: exit code 1" [ $? = 1 ]
check "tampered: reported" grep -q 'BAD sha256: alpha/expected.icarus.txt' "$T/bad.err"
check "tampered: bad file not kept" [ ! -e "$T/out-bad/alpha/expected.icarus.txt" ]
check "tampered: good files kept" cmp -s "$B/summary.txt" "$T/out-bad/summary.txt"
sed 's/^\(.*\) x = 1/\1 x = 1\n\1 extra/' "$T/job.log" > "$T/bad2.log"
sh "$HERE/import-from-log.sh" --log "$T/bad2.log" --out "$T/out-bad2" > /dev/null 2> "$T/bad2.err"
check "extra line: exit code 1" [ $? = 1 ]

# --- unsafe path in the log -> rejected ---
printf '@@SVSIM-FILE-BEGIN ../evil 2 %s\nx\n@@SVSIM-FILE-END ../evil\n' \
  "$(printf 'x\n' | sha256sum | cut -d ' ' -f 1)" > "$T/evil.log"
sh "$HERE/import-from-log.sh" --log "$T/evil.log" --out "$T/out-evil/sub" > /dev/null 2>&1
check "unsafe path: exit code 1" [ $? = 1 ]
check "unsafe path: not written" [ ! -e "$T/out-evil/evil" ]

# --- no blocks -> exit 1; non-empty --out -> exit 1 ---
echo "2026-12-04T01:02:03.0000000Z nothing here" > "$T/empty.log"
sh "$HERE/import-from-log.sh" --log "$T/empty.log" --out "$T/out-empty" > /dev/null 2>&1
check "no blocks: exit code 1" [ $? = 1 ]
sh "$HERE/import-from-log.sh" --log "$T/job.log" --out "$T/out" > /dev/null 2>&1
check "non-empty --out: exit code 1" [ $? = 1 ]

# --- --into-designs (into a fake design set) ---
mkdir -p "$T/designs/alpha" "$T/designs/gamma"
SVSIM_DESIGNS_DIR=$T/designs sh "$HERE/import-from-log.sh" --log "$T/job.log" --out "$T/out-into" \
  --into-designs > /dev/null 2>&1
check "into-designs: exit code 0" [ $? = 0 ]
check "into-designs: ok design copied" cmp -s "$B/alpha/expected.icarus.txt" "$T/designs/alpha/expected.icarus.txt"
check "into-designs: vcd copied" cmp -s "$B/alpha/expected.vcd.icarus" "$T/designs/alpha/expected.vcd.icarus"
check "into-designs: missing design dir not created" [ ! -e "$T/designs/beta" ]
check "into-designs: non-ok design not copied" [ -z "$(ls -A "$T/designs/gamma")" ]

if [ "$FAILS" = 0 ]; then
  echo "selftest-log-import: all passed"
  exit 0
fi
echo "selftest-log-import: $FAILS failure(s)"
exit 1
