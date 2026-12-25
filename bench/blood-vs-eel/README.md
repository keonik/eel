# Blood's `pkg/mermaid` against eel, 2026-12-25

Blood beats eel on size and compile time by a wide margin and on speed by too little to notice (about 0.3 ms per
diagram), and it reads far less Mermaid. **A Blood port of eel is not worth it on this evidence.**

The question was whether Blood wins on speed, memory or size by enough to justify a Blood eel. It would have been a yes
if Blood had been several times faster or lighter on ordinary diagrams while drawing them as faithfully.

| | Blood | eel | Result |
|---|---|---|---|
| Wall time, 9 corpus diagrams (median of each) | 1.35–1.72 ms | 1.62–2.08 ms | Blood 1.14–1.25x faster |
| Wall time, 100 / 500 / 1500 nodes | 1.73 / 3.58 / 7.63 ms | 2.19 / 4.62 / 10.18 ms | Blood 1.26–1.34x faster |
| Wall time, 2000 nodes | fails | 16.14 ms | Blood's node ceiling is 1500 |
| Peak RSS, corpus diagrams | 2.2–2.6 MB | 2.9–3.4 MB | Blood 0.7–0.9 MB less |
| Peak RSS, 1500 nodes | 14.1 MB | 8.5 MB | eel 1.7x less |
| Binary, stripped | 826 KB | 7.85 MB (5.89 MB without PNG) | Blood 9.5x smaller (7.1x) |
| Binary, `xz -9` | 303 KB | 2.76 MB (2.08 MB without PNG) | Blood 9.1x smaller (6.9x) |
| Clean release build | 1.67 s | 93.3 s | Blood 56x faster |
| Rebuild after a CLI edit | 0.54 s | 42.7 s | Blood 79x faster |
| Rebuild after a layout edit | 0.98 s | 84.7 s | Blood 86x faster |
| Mermaid-accepted corpus cases drawn | 1435 of 2022 (71%) | 2021 of 2022 | eel |
| Diagram types | 3 | every type in Mermaid 13 | eel |

The size and build rows compare a three-type, SVG-only library with a whole engine, so they overstate what a port would
keep. A Blood eel with the same types, exporters and fonts would be larger and slower to build than this.

## What was compared

| | Blood side | eel side |
|---|---|---|
| Code | [`pkg/mermaid`](https://github.com/anomalyco/blood/tree/89b026e0179b12643bb6cb85d590802214e6ac05/pkg/mermaid) at `89b026e` (HEAD on 2026-12-24) behind [`cli/main.blood`](cli/main.blood) | eel 0.6.0 at `4e5c242` |
| Compiler | Blood 0.0.22, the newest tag on 2026-12-25 | rustc 1.100.0 |
| Build | `blood build` (release by default; `--release --lto full --opt 3` gave an identical binary) | `cargo build --release`: `opt-level=3`, fat LTO, `codegen-units=1`, `panic=abort`, stripped |
| Settings | `Style.light()`, every limit raised to its ceiling | defaults; `--fast` timed separately |
| Input and output | stdin to SVG on stdout, into a file | file to SVG file |
| Text measurement | estimate, 7.8 pt per character | real font metrics |
| Standard library | precompiled, not part of a clean build | precompiled by rustup; dependencies compile |

The package's v0.0.22 tag only parses flowcharts. Sequence and state exist only on HEAD, which compiles with the 0.0.22
compiler.

Machine: Apple M4 Max, 16 cores, 128 GB, macOS 27.3.1. It is shared, so every measurement waited for a 5-minute load
average of 6 or less, which means it ran beside other work at a load of roughly 4–6.

## Runtime

A new process for every run, one diagram each, warm file cache, one untimed warm-up, 21 runs, sides alternated. Wall time
is from spawn to exit; peak RSS is `ru_maxrss` from `wait4`. Median (min–max), milliseconds.

| Input | Bytes | Blood ms | eel ms | eel `--fast` ms | Blood MB | eel MB | eel / Blood |
|---|--:|--:|--:|--:|--:|--:|--:|
| flowchart-small | 52 | 1.35 (1.27–1.56) | 1.62 (1.48–2.01) | 1.62 (1.53–1.88) | 2.2 | 2.9 | 1.20 |
| flowchart-medium | 474 | 1.53 (1.39–1.78) | 1.84 (1.71–2.19) | 1.84 (1.72–1.94) | 2.3 | 3.2 | 1.20 |
| flowchart-large | 5343 | 1.70 (1.48–1.92) | 2.06 (1.86–2.43) | 1.98 (1.77–2.39) | 2.6 | 3.4 | 1.21 |
| sequence-small | 178 | 1.65 (1.43–1.84) | 1.88 (1.66–2.30) | 1.87 (1.71–2.17) | 2.2 | 2.9 | 1.14 |
| sequence-medium | 446 | 1.59 (1.44–1.82) | 1.86 (1.68–2.11) | 1.80 (1.60–2.13) | 2.2 | 3.0 | 1.17 |
| sequence-large | 1613 | 1.66 (1.52–1.85) | 2.03 (1.88–2.22) | 2.01 (1.78–2.17) | 2.3 | 3.1 | 1.23 |
| state-small | 173 | 1.50 (1.27–1.70) | 1.79 (1.60–2.02) | 1.73 (1.52–1.96) | 2.3 | 3.1 | 1.19 |
| state-medium | 504 | 1.66 (1.57–1.84) | 2.08 (1.83–2.27) | 2.02 (1.83–2.31) | 2.4 | 3.1 | 1.25 |
| state-large | 1815 | 1.72 (1.54–1.90) | 2.02 (1.80–2.28) | 2.04 (1.72–2.42) | 2.5 | 3.4 | 1.17 |
| gen-layers-100 | 3263 | 1.73 (1.61–1.90) | 2.19 (2.06–2.34) | 2.06 (1.94–2.36) | 3.1 | 3.7 | 1.26 |
| gen-layers-500 | 18887 | 3.58 (3.30–4.01) | 4.62 (4.20–4.95) | 4.36 (3.87–8.96) | 5.3 | 5.1 | 1.29 |
| gen-layers-1500 | 59991 | 7.63 (7.38–7.94) | 10.18 (9.85–10.68) | 8.88 (8.71–9.38) | 14.1 | 8.5 | 1.34 |
| gen-layers-2000 | 81695 | fails: `limit 1500 exceeded` | 16.14 (15.85–18.34) | 11.75 (11.40–12.17) | – | 9.8 | – |

On the small inputs the two ranges overlap, though the medians keep the same order on every input. Most of each small run
is process start. Ids and sources of the inputs are in [`results/inputs.json`](results/inputs.json).

## Build time and size

Five rounds, sides alternated, seconds, median (min–max). Clean removes the Blood store with `BLOOD_OBJ_CACHE=0`, and the
Cargo target directory. The CLI edit changes a message string; the layout edit changes one padding constant.

| | Blood | eel |
|---|--:|--:|
| Clean | 1.67 (1.66–1.95) | 93.3 (89.4–105.5) |
| CLI edit | 0.54 (0.48–0.65) | 42.7 (39.5–43.5) |
| Layout edit | 0.98 (0.90–1.29) | 84.7 (76.8–86.6) |

eel's times are its shipping profile. Its dev profile, which is what an edit loop uses, was not measured.

Sizes in bytes are in [`results/sizes.json`](results/sizes.json). Both binaries link only `libSystem`. The same Blood
source built 914 KB when the package was a Git dependency and 831 KB as a workspace member; every number here uses the
workspace build.

## What Blood cannot read

Every case in `tests/corpus` for the three types, through both CLIs. "Drawn" means exit 0, not that the drawing is right.

| | Mermaid accepts | eel draws | Blood draws | Mermaid rejects | eel draws anyway | Blood draws anyway |
|---|--:|--:|--:|--:|--:|--:|
| flowchart | 1141 | 1140 | 713 (62%) | 68 | 9 | 26 |
| sequence | 485 | 485 | 381 (79%) | 26 | 0 | 12 |
| state | 396 | 396 | 341 (86%) | 49 | 1 | 12 |

The corpus is a conformance suite, so rare syntax weighs more than in everyday diagrams. The main gaps:

- **Flowchart:** `A@{ shape: … }` metadata (301 cases) and edge ids `e1@-->` (27). Another 56 are `swimlane-beta`.
- **Sequence:** `box` groups (34), `;` separators, `par_over` and the half arrows.

Some cases exit 0 and draw the wrong thing:

- `participant A@{ "type": "database" }` draws a participant whose name is that whole text.
- `autonumber 10 10` numbers from 1.
- `wrap:` and `nowrap:` appear in the note text.
- `<b>`, `<sub>` and Markdown appear literally in labels.
- `create` and `destroy` do not move or end a lifeline.

The first large sequence input hit the first of these, so it was replaced and every side was timed again.

## Drawing quality

eel draws real diagrams more faithfully. Blood draws large dense graphs more compactly, but runs lines behind boxes.

[`quality.py`](quality.py) counts crossings from both SVGs with one rule. It agrees with `eel --check` to within 2% on
eel's own output (118 against 116, 2112 against 2084). `eel --check` cannot read a Blood SVG, so "lines behind boxes" comes
from eel's own report for eel, and for Blood from a detector in [`score.py`](score.py) that finds an edge cut where it
enters a box and resumed on the far side. Those two are different instruments.

Corpus cases both draw, leaving out ones that restyle edges:

| | Cases | Crossings eel / Blood | Cases where eel / Blood has fewer | Cases with lines behind boxes eel / Blood |
|---|--:|--:|--:|--:|
| flowchart | 507 | 210 / 200 | 28 / 7 | 0 / 21 |
| state | 198 | 1 / 11 | 2 / 0 | 5 / 0 |

Generated flowcharts ([`scripts/gen_flowcharts.py`](../../scripts/gen_flowcharts.py), seed 1):

| Graph | Crossings eel / Blood | Width px eel / Blood | Total edge length eel / Blood | Blood lines behind boxes |
|---|--:|--:|--:|--:|
| layers 100 | 118 / 119 | 3954 / 1594 | 69663 / 23004 | 30 |
| layers 500 | 2112 / 1445 | 21604 / 4094 | 1151128 / 220819 | 477 |
| dag 100 | 240 / 126 | 5412 / 2759 | 104779 / 36567 | 45 |
| dag 500 | 4563 / 4434 | 20272 / 5675 | 1966503 / 656611 | 633 |
| tree 100 | 0 / 18 | 8213 / 8065 | 26014 / 30629 | 40 |
| tree 500 | 0 / 112 | 44564 / 41557 | 173229 / 275862 | 955 |
| clusters 100 | 0 / 1 | 407 / 362 | 15147 / 12641 | 0 |
| clusters 500 | fails in Blood: a fixed cap of 3000 layout dummy nodes | | | |

`eel --check` reports no lines through boxes on the layers and tree graphs. eel's weak spot is real and worth its own
work: on the layers graphs its drawing is 2.5 to 10 times wider than Blood's, with edges 3 to 8 times longer.

By eye:

| Blood | eel |
|---|---|
| ![](images/flowchart-large.blood.png) | ![](images/flowchart-large.eel.png) |
| ![](images/gen-layers-100.blood.png) | ![](images/gen-layers-100.eel.png) |
| ![](images/sequence-large.blood.png) | ![](images/sequence-large.eel.png) |

- **Flowchart:** close. Blood has half the crossings here; several of its edges break where they pass behind a box.
- **Large graph:** Blood is much easier to fit on a screen. eel keeps every line visible.
- **Sequence:** Blood is tidy, but ignores the autonumber start and step and the create and destroy positions.

The Blood images are rasterised by `sips`, the eel images by eel's own PNG output.

## What this does not show

- A Blood port of eel. This compares a young package with a finished engine.
- PNG output or other exporters, which Blood's package does not have.
- Linux, x86-64, WebAssembly, or a long-lived process drawing many diagrams.
- An idle machine. Times would be somewhat lower; the alternation keeps the ratios fair.

The answer would change if binary size or edit-compile time became the thing that matters, for instance embedding a
small renderer in a Blood program. There, use `pkg/mermaid` as it is; no port is needed.

## Rerun

Needs Blood 0.0.22 at `~/.blood`, Cargo, Python 3 and git. `$work` is an empty directory outside the repo.

```sh
bench/blood-vs-eel/setup.sh $work
python3 -I bench/blood-vs-eel/compile.py $work 5
python3 -I bench/blood-vs-eel/coverage.py $work
python3 -I bench/blood-vs-eel/inputs.py $work
python3 -I bench/blood-vs-eel/quality.py $work
python3 -I bench/blood-vs-eel/run.py $work 21
python3 -I bench/blood-vs-eel/score.py $work
python3 -I bench/blood-vs-eel/words.py $work
```

`words.py` lists the words that only one side drew for each timed input, as a check that both did the same work. Sizes
were taken with `strip`, an ad hoc `codesign`, then `gzip -9`, `xz -9` and `zstd -19`; the build without PNG is
`cargo build --release --no-default-features`. Raw output is in [`results/`](results/).
