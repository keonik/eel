#!/usr/bin/env bash
set -euo pipefail

usage="usage: EEL=/path/to/eel-0.8.0 build.sh <work-dir> <out-dir>   (macOS 15+ on Apple Silicon, Xcode, ffmpeg, ImageMagick)"
[ $# -eq 2 ] && [ -x "${EEL:-}" ] || { echo "$usage" >&2; exit 2; }

bloodshot_commit=8613e1b2be8d854e224f47a7673864a2d613a6a6
calcom_commit=ae027bb70e694e2d2c44569f398d6cbcee0389b1
music=https://opengameart.org/sites/default/files/ChillLofiR_0.mp3
music_sha256=1796a480e3db0c02d5e58059b2ae7cfbeab344f95e0443496790da022cbe91b5
music_first_downbeat=0.052
film_seconds=43.28
infographic_at=43.9s
fonts=https://raw.githubusercontent.com/google/fonts/main/ofl/ibmplexmono

here=$(cd "$(dirname "$0")" && pwd)
eel=$(cd "$(dirname "$EEL")" && pwd)/$(basename "$EEL")
mkdir -p "$1" "$2"
work=$(cd "$1" && pwd)
out=$(cd "$2" && pwd)
apple_clang_before_homebrew_llvm=/usr/bin
export PATH=$apple_clang_before_homebrew_llvm:$PATH

fetch() {
  [ -d "$work/$1/.git" ] && return
  git init -q "$work/$1"
  git -C "$work/$1" remote add origin "https://github.com/$2"
  [ -z "${4:-}" ] || git -C "$work/$1" sparse-checkout set "$4"
  git -C "$work/$1" fetch -q --depth 1 --filter=blob:none origin "$3"
  git -C "$work/$1" checkout -q FETCH_HEAD
}
fetch bloodshot anomalyco/bloodshot "$bloodshot_commit"
fetch cal.com calcom/cal.com "$calcom_commit" packages/prisma/migrations

assets=$work/bloodshot/target/eel
mkdir -p "$assets"
cp "$here"/inputs/* "$assets"
for face in Regular SemiBold; do
  [ -s "$assets/IBMPlexMono-$face.ttf" ] || curl -fsSL "$fonts/IBMPlexMono-$face.ttf" -o "$assets/IBMPlexMono-$face.ttf"
done

[ -s "$work/music.mp3" ] || curl -fsSL "$music" -o "$work/music.mp3"
echo "$music_sha256  $work/music.mp3" | shasum -a 256 -c - >/dev/null
ffmpeg -v error -y -ss "$music_first_downbeat" -t "$film_seconds" -i "$work/music.mp3" -af volume=-3.7dB -ar 48000 -ac 2 -c:a pcm_s16le "$assets/music.wav"

"$eel" "$work/cal.com/packages/prisma/migrations" -o "$assets/cal-7730.png" --theme midnight --scale 1
magick "$assets/cal-7730.png" -resize 50% "$assets/cal-3865.png"
magick "$assets/cal-7730.png" -resize 25% "$assets/cal-1933.png"
"$eel" "$here/inputs/shop.dbml" -o "$assets/shop.png" --theme midnight --scale 2
for input in orders.dbml post.graphql ship.dot; do
  "$eel" "$here/inputs/$input" -o "$assets/${input%.*}.png" --theme midnight --scale 4
done

cd "$work/bloodshot"
./scripts/bloodshot setup
cp "$here/eel_launch.blood" src/examples/flagship/
./scripts/bloodshot build eel_launch

film=target/eel_launch
video() {
  "$film" -o "target/$1.mp4" --size "$2" --to "${film_seconds}s" --no-verify
  ffmpeg -v error -y -i "target/$1.mp4" -c:v libx264 -preset slow -crf 19 -pix_fmt yuv420p \
    -colorspace bt709 -color_primaries bt709 -color_trc bt709 -c:a aac -b:a 192k -ar 48000 -movflags +faststart "$out/$1.mp4"
}
video eel-0.8.0-1920x1080 1920x1080
video eel-0.8.0-1080x1350 1080x1350

"$film" --size 1200x1200 --still "$out/eel-0.8.0-linkedin-1200x1200.png" --at "$infographic_at" --no-verify
"$film" --size 1200x676 --still target/x-card.png --at "$infographic_at" --no-verify
magick target/x-card.png -gravity north -crop 1200x675+0+0 +repage "$out/eel-0.8.0-x-1200x675.png"
