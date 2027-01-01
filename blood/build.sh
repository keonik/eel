#!/bin/sh
set -eu
cd "$(dirname "$0")"
python3 -I gen_font.py
mkdir -p out
blood build eel.main -o out/eel "$@"
