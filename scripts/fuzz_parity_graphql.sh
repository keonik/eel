#!/bin/sh
set -e
seed=${1:-1}; per=${2:-30}
tmp=$(mktemp -d)
python3 scripts/fuzz_sources_graphql.py "$per" "$seed" > "$tmp/sources.json"
python3 -c 'import json,sys; print(json.dumps([{"id": f"fuzz/{n}", "source": s} for n, s in enumerate(json.load(sys.stdin))]))' < "$tmp/sources.json" > "$tmp/cases.json"
SOURCES_JSON="$tmp/cases.json" node scripts/graphql_oracle.mjs "$tmp/oracle.json"
EEL_SHOW=100000 EEL_CORPUS="$tmp/oracle.json" cargo test --release --test conformance_graphql -- --nocapture > "$tmp/fails.txt" 2>&1 || true
grep -E '^[0-9]+/[0-9]+ match|test result' "$tmp/fails.txt"
echo "details in $tmp/fails.txt"
