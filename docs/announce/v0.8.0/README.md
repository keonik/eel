# eel 0.8.0 launch media

A 26 s silent video in two sizes and one infographic per platform. The MP4s are not in git; `build.sh` makes them.

| file | for | size |
|---|---|---|
| `eel-0.8.0-1920x1080.mp4` | either platform | 26 s, 5.0 MB |
| `eel-0.8.0-1080x1350.mp4` | mobile feeds | 26 s, 3.9 MB |
| [`eel-0.8.0-linkedin-1200x1200.png`](eel-0.8.0-linkedin-1200x1200.png) | LinkedIn | 286 KB |
| [`eel-0.8.0-x-1200x675.png`](eel-0.8.0-x-1200x675.png) | X | 183 KB |

```sh
EEL=/path/to/eel docs/announce/v0.8.0/build.sh /tmp/eel-film ~/Movies/eel-0.8.0
```

It needs macOS 15+ on Apple Silicon, Xcode, ffmpeg and ImageMagick, and takes about a minute. Bloodshot and cal.com are pinned by commit.

## Where each number comes from

| shown | source |
|---|---|
| cal.com 0.11 s, 7 MB against 2.24 s, 1.4 GB; documenso 0.041 s, 6 MB against 1.61 s, 1.05 GB | [`bench/announce-v070.md`](../../../bench/announce-v070.md), eel **0.7.0** |
| 555 MB of `node_modules` and 557 MB of Chrome | the same file |
| 8.4 MB installed | the 0.8.0 macOS arm64 binary, 8,406,848 bytes (0.7.0 was 8.1 MB) |
| "0.8.0 re-run: 0.10 s against 2.22 s" | [`rerun-eel-0.8.0.json`](rerun-eel-0.8.0.json), 2026-12-26 |
| 102 tables, 179 foreign keys, and every diagram | eel 0.8.0, run by `build.sh` |

The race is an animation of the medians at real speed, not a screen recording, and says so on screen.

The re-run used the bench's own `measure.py`, 7 runs each, on the same M4 Max, with Node 22.19.0 where the bench had 24.24.0:

| | eel 0.8.0 | prisma-erd-generator + Mermaid CLI |
|---|---|---|
| cal.com | 0.101 s (0.099-0.104), 7 MB | 2.218 s (2.170-2.265), 1,413 MB |
| documenso | 0.032 s (0.030-0.033), 6 MB | 1.553 s (1.536-1.579), 1,092 MB |

## Check before posting

- The post's timings match the bench file, but the file measured 0.7.0. Say "0.7.0" or use the re-run numbers.
- "For the same schema" needs a qualifier: eel reads the migrations (102 tables), the generator reads `schema.prisma` (100 tables).
- Most of the generator's time is `prisma generate` itself. Its browserless `mermaid-v13` renderer takes 1.13 s and 716 MB on cal.com.

## How the Blood videos are made

With [Bloodshot](https://github.com/anomalyco/bloodshot), the Blood team's own renderer, written in Blood. It is not Remotion, Motion Canvas or Revideo. It went public on 2026-12-25 under the MIT licence.

- Kit Langton, who posts the films, wrote ["rendered with BloodShot® btw"](https://x.com/kitlangton/status/2134837226488103358) on Dec 20 and ["rendered with blood. scored with blood."](https://x.com/kitlangton/status/2134888248149455314) on Dec 21.
- Its earlier name was blood-motion: ["like all my recent 3d posting, made with blood motion"](https://x.com/kitlangton/status/2132885807459713304), Dec 15.
- The [Bloodshot film](https://x.com/kitlangton/status/2136585468942893119) ends on "A film studio written in Blood."

Not confirmed: no post found says in so many words that the 3:43 BLOOD launch film of Dec 22 used it, though the dates and posts point that way. No official "BUILT WITH BLOOD" title card turned up either; the posts found with that phrase came from other people.

A film is a function from a time to a frame. `Painter.draw` gets `sample.t_ns` and draws text, panels, images or a path-traced 3D scene. It compiles to a native program that renders any frame on its own, so the same source gives the video, a still or another aspect ratio. Sound can be synthesised on the same clock.

To reuse it for the next release:

1. Change the numbers, times and text at the top of [`eel_launch.blood`](eel_launch.blood), and the files in `inputs/`.
2. Run `build.sh`. For quick looks, run `target/eel_launch --still out.png --at 5s` or `--preview` in the work directory's `bloodshot` folder.
3. Frames after 26 s are the infographic. `--size` picks its shape.

Things that cost time here: Homebrew's clang breaks the build, so Apple's must come first on `PATH`. Images have no mipmaps, so a large diagram needs pre-shrunk copies or it shimmers. `verify` reports 8 "pop-in" findings, which are the typed command and labels that switch on. Bloodshot is 0.1 and promises no backward compatibility, so keep the pinned commit.
