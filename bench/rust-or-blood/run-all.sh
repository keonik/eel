#!/bin/sh
set -eu
cd "$(dirname "$0")"
work=${RVB_WORK:-/tmp/eel-rvb}
m='python3 -I measure.py'
$m flags --rounds 7
$m corpus --label corpus --rounds 5
$m corpus --label png-all --png-per-type 100000 --only-png --rounds 1
$m sweep --rounds 5
$m build --rounds 5
python3 ../../blood/scoreboard/score.py --reference "$work/bin/rust" --port "$work/bin/blood" --show 5 > results/scoreboard.md 2>&1
./run-plain-write.sh
