# eel 0.8.0 launch media

A 43 s video about eel, with music and sound effects, in two sizes, and one infographic per platform. The posts are on hold until the main README is reworked. The MP4s are not in git; `build.sh` makes them.

| file | for | size |
|---|---|---|
| `eel-0.8.0-1920x1080.mp4` | either platform | 43 s, 5.6 MB |
| `eel-0.8.0-1080x1350.mp4` | mobile feeds | 43 s, 4.7 MB |
| [`eel-0.8.0-linkedin-1200x1200.png`](eel-0.8.0-linkedin-1200x1200.png) | LinkedIn | 327 KB |
| [`eel-0.8.0-x-1200x675.png`](eel-0.8.0-x-1200x675.png) | X | 207 KB |

The video, one point per screen: what eel is; what it reads, one item at a time; a small DBML, GraphQL and DOT file each turning into a diagram; cal.com's 595 migrations with time, then memory; a zoom into the result; the Mermaid CLI route at real speed; what it writes, one item at a time; the closing card.

```sh
EEL=/path/to/eel docs/announce/v0.8.0/build.sh /tmp/eel-film ~/Movies/eel-0.8.0
```

It needs macOS 15+ on Apple Silicon, Xcode, ffmpeg and ImageMagick, and takes about a minute. Bloodshot and cal.com are pinned by commit.

## Where each number comes from

Every number shown was measured on eel 0.8.0 on 2026-12-26, on an Apple M4 Max. The counter in the video is an animation of the median at real speed, not a screen recording, and says so on screen. Every diagram is eel's own output.

| | eel 0.8.0 | prisma-erd-generator + Mermaid CLI | same row for 0.7.0 in [the bench file](../../../bench/announce-v070.md) |
|---|---|---|---|
| cal.com | 0.101 s (0.099-0.104), 7 MB | 2.218 s (2.170-2.265), 1,413 MB | 0.111 s, 7 MB; 2.24 s, 1,403 MB |
| documenso | 0.032 s (0.030-0.033), 6 MB | 1.553 s (1.536-1.579), 1,092 MB | 0.041 s, 6 MB; 1.61 s, 1,051 MB |

Medians of 7 runs with the range in brackets, from the bench's own `measure.py`; raw runs in [`rerun-eel-0.8.0.json`](rerun-eel-0.8.0.json). Node was 22.19.0 where the bench had 24.24.0. "8.4 MB installed" is the macOS arm64 binary, 8,406,848 bytes.

## Sound

- **Music**: ["Chill lofi inspired"](https://opengameart.org/content/chill-lofi-inspired) by omfgdude, from OpenGameArt under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). CC0 asks for no credit. `build.sh` downloads it and checks its SHA-256; the file is not in git. The film uses the first 43 s, fading in over 1.5 s and out over 3.5 s.
- **Effects** (`soundtrack` in [`eel_launch.blood`](eel_launch.blood)): a soft whoosh on each scene change, a small bell for each list item, diagram and bar, and a low hit under 0.10 s, 7 MB and 8.4 MB. The film's code synthesises them with Bloodshot's `audio` package (MIT), so they use no samples.
- **Level**: -19.0 LUFS integrated in both finished MP4s. The audio is 192 kbit/s AAC.

The track runs at 79.02 BPM. One film beat (`BEAT_US`, 569.475 ms) is three quarters of a track beat, so every scene change lands on a beat of the music. For another track, change `BEAT_US` and `TICK_NOTES` in the film, and the music and time values in `build.sh`.

## Check before posting

- The drafted posts quote the 0.7.0 numbers (0.11 s, 2.24 s). They match the bench file, but this media shows the 0.8.0 ones.
- "For the same schema" needs a qualifier: eel reads the migrations (102 tables), the generator reads `schema.prisma` (100 tables).
- Most of the generator's time is `prisma generate` itself. Its browserless `mermaid-v13` renderer takes 1.13 s and 716 MB on cal.com.
- The main README still says "a single 3 MB binary". The 0.8.0 binary is 8.4 MB, or a 4.4 MB download.

## How the Blood videos are made

With [Bloodshot](https://github.com/anomalyco/bloodshot), the Blood team's own renderer, written in Blood. It is not Remotion, Motion Canvas or Revideo. It went public on 2026-12-25 under the MIT licence.

- Kit Langton, who posts the films, wrote ["rendered with BloodShot® btw"](https://x.com/kitlangton/status/2134837226488103358) on Dec 20 and ["rendered with blood. scored with blood."](https://x.com/kitlangton/status/2134888248149455314) on Dec 21.
- Its earlier name was blood-motion: ["like all my recent 3d posting, made with blood motion"](https://x.com/kitlangton/status/2132885807459713304), Dec 15.
- The [Bloodshot film](https://x.com/kitlangton/status/2136585468942893119) ends on "A film studio written in Blood."

Not confirmed: no post found says in so many words that the 3:43 BLOOD launch film of Dec 22 used it, though the dates and posts point that way. No official "BUILT WITH BLOOD" title card turned up either; the posts found with that phrase came from other people.

A film is a function from a time to a frame. `Painter.draw` gets `sample.t_ns` and draws text, panels, images or a path-traced 3D scene. It compiles to a native program that renders any frame on its own, so the same source gives the video, a still or another aspect ratio. Sound runs on the same clock.

To reuse it for the next release:

1. Change the numbers, times and text at the top of [`eel_launch.blood`](eel_launch.blood), and the files in `inputs/`.
2. Run `build.sh`. For quick looks, run `target/eel_launch --still out.png --at 5s --no-verify` or `--preview` in the work directory's `bloodshot` folder.
3. Frames after 43.28 s are the infographic. `--size` picks its shape.

Things that cost time here: Homebrew's clang breaks the build, so Apple's must come first on `PATH`. Images have no mipmaps, so a large diagram needs pre-shrunk copies or it shimmers. `verify` reports 2 "pop-in" findings, which are the time counter switching on. Bloodshot is 0.1 and promises no backward compatibility, so keep the pinned commit.
