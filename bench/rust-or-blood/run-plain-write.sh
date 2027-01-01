#!/bin/sh
set -eu
cd "$(dirname "$0")"
work=${RVB_WORK:-/tmp/eel-rvb}
rm -rf "$work/blood-plainwrite"
cp -R "$work/blood" "$work/blood-plainwrite"
rm -rf "$work/blood-plainwrite/blood/out"
python3 -I plain-write.py "$work/blood-plainwrite/blood/src/os.blood"
"$work/blood-plainwrite/blood/build.sh"
cp "$work/blood-plainwrite/blood/out/eel" "$work/bin/blood-plainwrite"
export RVB_BLOOD="$work/bin/blood-plainwrite"
python3 -I measure.py corpus --label corpus-plainwrite --rounds 3
python3 -I measure.py sweep --label sweep-plainwrite --rounds 5
python3 ../../blood/scoreboard/score.py --reference "$work/bin/rust" --port "$RVB_BLOOD" --show 5 > results/scoreboard-plainwrite.md 2>&1 || true
