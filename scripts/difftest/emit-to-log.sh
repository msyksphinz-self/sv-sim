#!/bin/sh
# emit-to-log.sh -- print result files into the CI job log between markers so
# that they can be restored from the log with import-from-log.sh (M1-T9c).
#
# The artifact zips of GitHub Actions cannot be downloaded from the development
# environment, but the job log can (gh api .../actions/jobs/<id>/logs).
#
# Usage:
#   scripts/difftest/emit-to-log.sh [--max-bytes N] [--max-total N] BASE PATTERN...
#
#   BASE      Directory the files are taken from; marker paths are relative to it.
#   PATTERN   Shell glob relative to BASE (e.g. 'summary.txt' '*/expected.icarus.txt').
#             Quote it so that it is expanded here (inside BASE), not by the caller.
#   --max-bytes N   Per-file limit (default 1048576).  Larger files are skipped.
#   --max-total N   Limit for all printed files together (default 16777216).
#
# Format (one block per file):
#   @@SVSIM-FILE-BEGIN <relpath> <bytes> <sha256>
#   <file content; a newline is added when the file does not end with one>
#   @@SVSIM-FILE-END <relpath>
# Skipped files: "@@SVSIM-FILE-SKIP <relpath> <bytes> <reason>" (too-large,
# total-limit, binary (contains NUL), bad-name).
# Relative paths are restricted to [A-Za-z0-9._/+-] without "..".
#
# GitHub interprets log lines that start with "::" as workflow commands, so the
# file contents are printed between ::stop-commands:: and its resume token.
# The script always exits 0 (it is a diagnostic step).

set -u
export LC_ALL=C

MAX_BYTES=1048576
MAX_TOTAL=16777216
while [ $# -gt 0 ]; do
  case $1 in
    --max-bytes) MAX_BYTES=$2; shift 2 ;;
    --max-total) MAX_TOTAL=$2; shift 2 ;;
    --) shift; break ;;
    -*) echo "emit-to-log.sh: unknown option $1" >&2; exit 2 ;;
    *) break ;;
  esac
done
if [ $# -lt 2 ]; then
  echo "usage: emit-to-log.sh [--max-bytes N] [--max-total N] BASE PATTERN..." >&2
  exit 2
fi
BASE=$1
shift
if ! cd "$BASE" 2>/dev/null; then
  echo "@@SVSIM-FILE-NOBASE $BASE"
  exit 0
fi

TOKEN="svsim-$(date +%s)-$$"
echo "::stop-commands::$TOKEN"
TOTAL=0
for pat in "$@"; do
  # shellcheck disable=SC2086 # the glob is expanded on purpose
  for f in $pat; do
    [ -f "$f" ] || continue
    rel=${f#./}
    size=$(wc -c < "$f" | tr -d ' ')
    case $rel in
      /* | *..* | *[!A-Za-z0-9._/+-]*)
        echo "@@SVSIM-FILE-SKIP $(printf '%s' "$rel" | tr -c 'A-Za-z0-9._/+-' '_') $size bad-name"
        continue ;;
    esac
    if [ "$size" -gt "$MAX_BYTES" ]; then
      echo "@@SVSIM-FILE-SKIP $rel $size too-large"
      continue
    fi
    if [ $((TOTAL + size)) -gt "$MAX_TOTAL" ]; then
      echo "@@SVSIM-FILE-SKIP $rel $size total-limit"
      continue
    fi
    nonul=$(tr -d '\000' < "$f" | wc -c | tr -d ' ')
    if [ "$nonul" != "$size" ]; then
      echo "@@SVSIM-FILE-SKIP $rel $size binary"
      continue
    fi
    sum=$(sha256sum < "$f" | cut -d ' ' -f 1)
    TOTAL=$((TOTAL + size))
    echo "@@SVSIM-FILE-BEGIN $rel $size $sum"
    cat "$f"
    if [ "$size" -gt 0 ] && [ "$(tail -c 1 "$f" | od -An -c | tr -d ' ')" != '\n' ]; then
      echo
    fi
    echo "@@SVSIM-FILE-END $rel"
  done
done
echo "::$TOKEN::"
exit 0
