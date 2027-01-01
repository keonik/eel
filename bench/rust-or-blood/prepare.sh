#!/bin/sh
set -eu
repo=$(cd "$(dirname "$0")/../.." && pwd)
work=${RVB_WORK:-/tmp/eel-rvb}
rust_ref=${RUST_REF:-v0.8.0}
blood_ref=${BLOOD_REF:-59379d78375e31ccb1f006144071e554db8a0cb9}
reuse=${RVB_REUSE_RUST:-0}
rm -rf "$work/blood" "$work/blood-nopng"
mkdir -p "$work/blood" "$work/bin"
git -C "$repo" archive "$blood_ref" blood assets | tar -x -C "$work/blood"
cp -R "$work/blood" "$work/blood-nopng"
python3 -I - "$work/blood-nopng/blood/src/png_svg.blood" <<'PY'
import pathlib, sys
path = pathlib.Path(sys.argv[1])
head, rest = path.read_text().split("fn png_save(", 1)
signature, body = rest.split("{ Fail } {\n", 1)
tail = body.split("\n}\n", 1)[1]
path.write_text(f'{head}fn png_save({signature}{{ Fail }} {{\n    fail failure("built without PNG output")\n}}\n{tail}')
PY
"$work/blood/blood/build.sh"
"$work/blood-nopng/blood/build.sh"
cp "$work/blood/blood/out/eel" "$work/bin/blood"
cp "$work/blood-nopng/blood/out/eel" "$work/bin/blood-nopng"
if [ "$reuse" != 1 ]; then
  rm -rf "$work/rust"
  mkdir -p "$work/rust"
  git -C "$repo" archive "$rust_ref" | tar -x -C "$work/rust"
  (cd "$work/rust" && CARGO_TARGET_DIR="$work/target-png" cargo build --release -q)
  (cd "$work/rust" && CARGO_TARGET_DIR="$work/target-nopng" cargo build --release -q --no-default-features)
  cp "$work/target-png/release/eel" "$work/bin/rust"
  cp "$work/target-nopng/release/eel" "$work/bin/rust-nopng"
fi
