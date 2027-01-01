#!/bin/sh
set -eu
cd "$(dirname "$0")"
work=${RVB_WORK:-/tmp/eel-rvb}
export BLOOD_REF=f1ab76f RVB_RESULTS=results-f1ab76f
mkdir -p "$RVB_RESULTS"
m='python3 -I measure.py'
case $1 in
  corpus)
    python3 ../../blood/scoreboard/score.py --reference "$work/bin/rust" --port "$work/bin/blood" --show 5 > "$RVB_RESULTS/scoreboard.md" 2>&1
    $m threads
    $m corpus --label corpus --rounds 5
    $m corpus --label png-all --png-per-type 100000 --only-png --rounds 1 ;;
  sweep) $m sweep --rounds 5 ;;
  build) $m build --rounds 5 ;;
esac
