#!/usr/bin/env bash
set -euo pipefail

work=$1
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
rev=89b026e0179b12643bb6cb85d590802214e6ac05

git clone --filter=blob:none --no-checkout https://github.com/anomalyco/blood.git "$work/blood-src"
git -C "$work/blood-src" sparse-checkout set pkg/mermaid pkg/color pkg/xml
git -C "$work/blood-src" checkout "$rev"

mkdir -p "$work/ws/app" "$work/ws/pkg" "$work/app" "$work/results" "$work/sizes" "$work/eel-copy"
cp "$here/cli/workspace.blood" "$work/ws/"
cp "$here/cli/main.blood" "$here/cli/package.blood" "$work/ws/app/"
cp -R "$work/blood-src/pkg/mermaid" "$work/blood-src/pkg/color" "$work/blood-src/pkg/xml" "$work/ws/pkg/"
(cd "$work/ws" && "$HOME/.blood/bin/blood" build mmd2svg.main -o "$work/app/mmd2svg")

cd "$repo"
cp -R Cargo.toml Cargo.lock src assets README.md LICENSE "$work/eel-copy/"
cargo fetch
(cd "$work/eel-copy" && CARGO_TARGET_DIR="$work/eel-target" cargo build --release --offline)
