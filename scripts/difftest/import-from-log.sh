#!/bin/sh
# import-from-log.sh -- restore the files that emit-to-log.sh printed into a
# GitHub Actions job log (M1-T9c).  Uses only the REST API (gh api); the
# GraphQL based gh subcommands (gh run, gh workflow, ...) are not used.
#
# Usage:
#   scripts/difftest/import-from-log.sh --run RUN_ID --job JOB_NAME [--out DIR] [--into-designs]
#   scripts/difftest/import-from-log.sh --log FILE [--out DIR] [--into-designs]
#
#   --run RUN_ID     Workflow run id.  The job id is looked up with
#                    gh api repos/{owner}/{repo}/actions/runs/RUN_ID/jobs
#                    (run inside the repository so that gh fills {owner}/{repo}).
#   --job JOB_NAME   Job name (icarus-golden, icarus-designs, icarus-vcs-check).
#   --log FILE       Use a log file that is already downloaded (no network).
#   --out DIR        Where to restore the files.  Default: a new directory
#                    from mktemp -d (printed at the end).  Must be empty or new.
#   --into-designs   After restoring, copy expected.icarus.txt and
#                    expected.vcd.icarus of the designs whose line in the
#                    restored summary.txt says "ok" into tests/designs/<name>/
#                    (only designs that exist there).  Only when given.
#
# Every block is checked against the byte count and the sha256 in its BEGIN
# marker; any mismatch makes the exit code 1 (the bad file is not kept).
# The time stamp that GitHub puts in front of each log line
# ("2026-12-04T01:02:03.1234567Z ") and a leading BOM are removed.
# The log is untrusted data: paths are restricted to [A-Za-z0-9._/+-] without
# ".." and nothing from the log is executed.
# A log whose first line ends in CR is treated as CRLF (the CR is removed).
# Environment: SVSIM_DESIGNS_DIR overrides tests/designs for --into-designs
# (used by the self test).

set -u
export LC_ALL=C

RUN=""
JOB=""
LOG=""
OUT=""
INTO=0
while [ $# -gt 0 ]; do
  case $1 in
    --run) RUN=$2; shift 2 ;;
    --job) JOB=$2; shift 2 ;;
    --log) LOG=$2; shift 2 ;;
    --out) OUT=$2; shift 2 ;;
    --into-designs) INTO=1; shift ;;
    -h | --help) sed -n '2,30p' "$0"; exit 0 ;;
    *) echo "import-from-log.sh: unknown argument $1" >&2; exit 2 ;;
  esac
done

die() { echo "import-from-log.sh: $*" >&2; exit 1; }

if [ -n "$OUT" ]; then
  mkdir -p "$OUT" || die "cannot create $OUT"
  [ -z "$(ls -A "$OUT")" ] || die "$OUT is not empty"
else
  OUT=$(mktemp -d "${TMPDIR:-/tmp}/svsim-import.XXXXXX") || die "mktemp failed"
fi
OUT=$(cd "$OUT" && pwd) || exit 1
WORK=$(mktemp -d "${TMPDIR:-/tmp}/svsim-import-work.XXXXXX") || die "mktemp failed"
trap 'rm -rf "$WORK"' EXIT

if [ -z "$LOG" ]; then
  [ -n "$RUN" ] && [ -n "$JOB" ] || die "give --run and --job, or --log"
  case $RUN in *[!0-9]* | "") die "bad run id: $RUN" ;; esac
  case $JOB in *[!A-Za-z0-9._-]*) die "bad job name: $JOB" ;; esac
  JOBID=$(gh api "repos/{owner}/{repo}/actions/runs/$RUN/jobs?per_page=100" \
    --jq ".jobs[] | select(.name == \"$JOB\") | .id" | head -n 1) || die "gh api (jobs) failed"
  [ -n "$JOBID" ] || die "job $JOB not found in run $RUN"
  echo "[import-from-log] run $RUN job $JOB id $JOBID" >&2
  LOG=$WORK/job.log
  # Newer gh refuses output with terminal escape sequences unless asked (the job
  # log contains ANSI colours); older gh has no such flag.
  ESC_FLAG=""
  if gh api --help 2>/dev/null | grep -q -- '--allow-escape-sequences'; then
    ESC_FLAG="--allow-escape-sequences"
  fi
  # shellcheck disable=SC2086
  gh api $ESC_FLAG "repos/{owner}/{repo}/actions/jobs/$JOBID/logs" > "$LOG" || die "gh api (logs) failed"
fi
[ -f "$LOG" ] || die "no log file: $LOG"

# Split the blocks: WORK/blk<N> holds the raw lines (each with "\n"),
# WORK/manifest has "<N> <relpath> <bytes> <sha256>" per block.
awk -v dir="$WORK" '
  NR == 1 { sub(/^\357\273\277/, ""); if ($0 ~ /\r$/) crlf = 1 }
  {
    if (crlf) sub(/\r$/, "")
    sub(/^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9](\.[0-9]+)?Z /, "")
  }
  inblk && $0 == "@@SVSIM-FILE-END " rel { close(f); inblk = 0; next }
  inblk { printf "%s\n", $0 > f; next }
  /^@@SVSIM-FILE-BEGIN / && NF == 4 {
    n++; rel = $2; f = dir "/blk" n
    printf "" > f
    print n, $2, $3, $4 > (dir "/manifest")
    inblk = 1; next
  }
  /^@@SVSIM-FILE-SKIP / { print "[import-from-log] skipped in CI: " substr($0, 19) > "/dev/stderr" }
  END { if (inblk) print "[import-from-log] unterminated block: " rel > "/dev/stderr" }
' "$LOG" || die "awk failed"

if [ ! -f "$WORK/manifest" ]; then
  die "no @@SVSIM-FILE-BEGIN blocks in the log"
fi

BAD=0
COUNT=0
while read -r n rel size sum; do
  case $rel in
    /* | *..* | *[!A-Za-z0-9._/+-]* | "")
      echo "[import-from-log] BAD name: $rel" >&2; BAD=1; continue ;;
  esac
  case $size in *[!0-9]* | "") echo "[import-from-log] BAD size: $rel" >&2; BAD=1; continue ;; esac
  blk=$WORK/blk$n
  have=$(wc -c < "$blk" | tr -d ' ')
  # The emitter adds one newline when the file does not end with one.
  if [ "$have" != "$size" ] && [ "$have" != $((size + 1)) ]; then
    echo "[import-from-log] BAD size: $rel (log has $have bytes, marker says $size)" >&2
    BAD=1; continue
  fi
  head -c "$size" "$blk" > "$blk.out"
  got=$(sha256sum < "$blk.out" | cut -d ' ' -f 1)
  if [ "$got" != "$sum" ]; then
    echo "[import-from-log] BAD sha256: $rel" >&2
    BAD=1; continue
  fi
  mkdir -p "$OUT/$(dirname "$rel")" || die "mkdir failed"
  mv "$blk.out" "$OUT/$rel" || die "mv failed"
  COUNT=$((COUNT + 1))
done < "$WORK/manifest"

echo "[import-from-log] restored $COUNT file(s) into $OUT" >&2

if [ "$INTO" = 1 ]; then
  ROOT=$(cd "$(dirname "$0")/../.." && pwd) || exit 1
  DESIGNS=${SVSIM_DESIGNS_DIR:-$ROOT/tests/designs}
  [ -f "$OUT/summary.txt" ] || die "--into-designs: no summary.txt in the log"
  # summary.txt: "<name>\t<outcome>\texpected=<state>[\tFAIL]"
  awk -F '\t' '$2 == "ok" { print $1 }' "$OUT/summary.txt" | while read -r name; do
    case $name in */* | *..* | *[!A-Za-z0-9._+-]* | "") continue ;; esac
    dst=$DESIGNS/$name
    [ -d "$dst" ] || { echo "[import-from-log] no tests/designs/$name; skipped" >&2; continue; }
    for f in expected.icarus.txt expected.vcd.icarus; do
      if [ -f "$OUT/$name/$f" ]; then
        cp "$OUT/$name/$f" "$dst/$f" && echo "[import-from-log] wrote tests/designs/$name/$f" >&2
      fi
    done
  done
fi

echo "$OUT"
exit "$BAD"
