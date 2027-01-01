#!/bin/sh
set -eu
cd "$(dirname "$0")"
work=${RVB_WORK:-/tmp/eel-rvb028}
export RVB_WORK="$work" BLOOD_REF=f1ab76f RVB_RESULTS=results-blood-0.0.28 RVB_BLOOD_VERSION=v0.0.28
export BLOOD_TOOLCHAIN=local PATH="$HOME/.blood/toolchains/v0.0.28:$PATH"
mkdir -p "$RVB_RESULTS"
m='python3 -I measure.py'
case $1 in
  prepare)
    mkdir -p "$work/bin"
    RVB_REUSE_RUST=${RVB_REUSE_RUST:-0} sh prepare.sh
    python3 ../../blood/scoreboard/score.py --reference "$work/bin/rust" --port "$work/bin/blood" --jobs 1 --show 5 > "$RVB_RESULTS/scoreboard.md" 2>&1
    $m sizes ;;
  corpus)
    $m threads
    $m corpus --label corpus --rounds 5
    $m corpus --label png-all --png-per-type 100000 --only-png --rounds 1 ;;
  sweep) $m sweep --rounds 5 ;;
  build) $m build --rounds 5 ;;
  sweep-repeat) $m sweep --rounds 5 --label sweep-repeat --repeat-window 2026-12-31T19:36:50-05:00/2026-12-31T19:56:00-05:00 ;;
esac
