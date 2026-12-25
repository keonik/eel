#!/bin/sh
set -e
seed=${1:-1}; per=${2:-8}
tmp=$(mktemp -d)
python3 scripts/fuzz_sources_dbml.py "$per" "$seed" > "$tmp/sources.json"
SOURCES_JSON="$tmp/sources.json" node scripts/dbml_oracle.mjs "$tmp/oracle.json"
EEL_SHOW=100000 EEL_CORPUS="$tmp/oracle.json" cargo test --release --test conformance_dbml > "$tmp/fails.txt" 2>&1 || true
grep -E '^[0-9]+/[0-9]+ differ|test result' "$tmp/fails.txt"
echo "details in $tmp/fails.txt"
