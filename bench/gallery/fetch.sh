#!/bin/sh
set -ef
here=$(cd "$(dirname "$0")" && pwd)
work=${GALLERY_DIR:-/tmp/eel-gallery}
mkdir -p "$work/src" "$work/in" "$work/out" "$work/tools"
python3 -I -c 'import json,sys
for n, r in json.load(open(sys.argv[1]))["repositories"].items(): print(n, r["url"], r["commit"], " ".join(r["paths"]))' "$here/cases.json" |
while read -r name url commit paths; do
  [ -d "$work/src/$name" ] && continue
  git init -q "$work/src/$name"
  git -C "$work/src/$name" remote add origin "$url"
  git -C "$work/src/$name" sparse-checkout set --no-cone $paths
  git -C "$work/src/$name" fetch -q --depth 1 --filter=blob:none origin "$commit"
  git -C "$work/src/$name" checkout -q FETCH_HEAD </dev/null
done
cp "$here/package.json" "$work/tools/"
(cd "$work/tools" && PUPPETEER_CACHE_DIR="$work/chrome" npm install --silent --no-audit --no-fund)
[ -x "$work/gv/bin/dot" ] || conda create -q -y -p "$work/gv" -c conda-forge --override-channels graphviz=14.1.2
