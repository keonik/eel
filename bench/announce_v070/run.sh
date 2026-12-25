#!/bin/sh
set -e
cd "$(dirname "$0")"
node_modules/.bin/tsx dbml.ts "$1" "$2" "$3.dbml"
node_modules/.bin/dbml-renderer -i "$3.dbml" -o "$3"
