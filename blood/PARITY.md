# Parity of the Blood port with eel 0.8.0

The port lives in `blood/` and aims to be a drop-in replacement for the `eel` binary. The reference is the Rust binary
built from the same commit. Why this exists, and who wins what, is in
[the decision record](../docs/adr/NNNN-rust-or-blood-for-eel.md).

## What "matching" means

`scoreboard/score.py` runs both binaries with the same arguments on the same files, each in an empty folder. A case
matches when all of these hold:

| compared | rule |
|---|---|
| exit status | equal (so the port accepts and rejects exactly what eel does) |
| stdout, stderr | equal after timings are masked; numbers within 0.1 |
| files written | the same names |
| `.svg`, `.drawio` | the same XML tree: same elements, attributes and text in the same order; numbers within 0.1 (px) |
| `.excalidraw`, `.tldr`, layout `.json`, `.md` | equal text apart from numbers within 0.1 |
| `.excalidraw.svg` | as `.svg`, with the embedded Excalidraw scene decompressed before comparing: Blood's `std.compress.deflate` and `miniz_oxide` pack the same scene into different bytes |
| `.png` | same pixel size, mean channel difference at most 1 of 255, at most 0.5% of pixels off by more than 32 |

"Byte-identical" is counted beside it, since it is the stronger result.

The cases are every source in `tests/corpus/*.json` drawn to SVG, the SQL dumps and migration folders in `tests/sql`,
and a command-line matrix of outputs, themes, flags and errors. Unit-level oracles without a command-line form
(`gantt-dates`, `treemap-value-format`) are not counted.

The `layout` group feeds `--layout` what the Rust binary wrote for ER, flowchart, class, state and DOT sources: the
layout with every third box moved, the same layout with a bend point on each line, and for one source of each type the
layout unchanged, an SVG, an `.excalidraw`, an `.excalidraw.svg`, an unknown id and `{}`. It takes the first 40 corpus
sources of each type; `LAYOUT_PER_TYPE=1000` runs all of them.

The `png` group draws the first 8 corpus sources of each type to PNG with both binaries; `PNG_PER_TYPE=100000` draws
all of them. On 27 December 2026 the full PNG run had 16,462 of 16,498 pictures within tolerance. The 36 outside
it are the same pixel size and differ in anti-aliasing at the edges of strokes and text (most are just over one limit;
the worst is a 50,000 character label on a single 539,000 pixel wide line), except the labels holding U+2028, U+2029
or U+0085, where resvg stops drawing at the separator and the port draws on. A picture only a few dozen pixels high,
which takes `--scale` below 1, can also pass the mean limit.

The `stdin` group pipes each input type into `eel -`, with and without `--from`.

## Threads and file writes

eel lays out on `std::thread::scope` threads, with no flag or environment variable. The port runs the same parts on
Blood's `std.tasks` pool: the ER layout's seeded starts, connected components of 1,500 nodes or more, and, in very
large graphs, relabelling, the Brandes-Köpf passes and edge routing. The output is the same at any thread count.
`BLOOD_THREADS` sets the size of the port's pool, a runtime setting eel has no equivalent of. The pool is as wide as
the machine, so eel's twelve ER starts, one OS thread each, share it on machines with fewer cores.

Files are written like Rust's `std::fs::write`, with `std.sys.Fs.open_mode_os` and `std.sys.Fs.write_all`: no `fsync`
and no temporary file. `std.sys.Fs.write` does both.

## Run it

```sh
cargo build --release
blood/build.sh                                      # needs Blood on PATH and Python 3
python3 blood/scoreboard/score.py --write          # --group flowchart --show 10 to look at failures
```

PNG comparison needs Pillow; byte-identical PNGs pass without it.

## Scoreboard

<!-- scoreboard -->
| group | cases | same exit status | matching | byte-identical files | matching % |
|---|--:|--:|--:|--:|--:|
| agentflow | 616 | 616 | 616 | 616 | 100.0% |
| architecture | 294 | 294 | 294 | 294 | 100.0% |
| block | 345 | 345 | 345 | 345 | 100.0% |
| c4 | 423 | 423 | 423 | 423 | 100.0% |
| c4beta | 991 | 991 | 991 | 991 | 100.0% |
| class | 830 | 830 | 830 | 830 | 100.0% |
| cynefin | 233 | 233 | 233 | 233 | 100.0% |
| dbml | 1163 | 1163 | 1163 | 1163 | 100.0% |
| dot | 96 | 96 | 96 | 96 | 100.0% |
| er | 861 | 861 | 861 | 861 | 100.0% |
| eventmodeling | 316 | 316 | 316 | 316 | 100.0% |
| flags | 42 | 42 | 42 | 34 | 100.0% |
| flowchart | 1209 | 1209 | 1209 | 1209 | 100.0% |
| gantt | 505 | 505 | 505 | 505 | 100.0% |
| gitgraph | 367 | 367 | 367 | 367 | 100.0% |
| graphql | 278 | 278 | 278 | 278 | 100.0% |
| info | 122 | 122 | 122 | 122 | 100.0% |
| ishikawa | 183 | 183 | 183 | 183 | 100.0% |
| journey | 154 | 154 | 154 | 154 | 100.0% |
| json | 63 | 63 | 63 | 63 | 100.0% |
| kanban | 239 | 239 | 239 | 239 | 100.0% |
| layout | 303 | 303 | 303 | 303 | 100.0% |
| migrations | 6 | 6 | 6 | 6 | 100.0% |
| mindmap | 256 | 256 | 256 | 256 | 100.0% |
| outputs | 48 | 48 | 48 | 33 | 100.0% |
| packet | 219 | 219 | 219 | 219 | 100.0% |
| pie | 234 | 234 | 234 | 234 | 100.0% |
| png | 312 | 312 | 312 | 127 | 100.0% |
| quadrant | 228 | 228 | 228 | 228 | 100.0% |
| radar | 346 | 346 | 346 | 346 | 100.0% |
| railroad | 438 | 438 | 438 | 438 | 100.0% |
| requirement | 463 | 463 | 463 | 463 | 100.0% |
| sankey | 283 | 283 | 283 | 283 | 100.0% |
| sequence | 511 | 511 | 511 | 511 | 100.0% |
| sql | 3 | 3 | 3 | 3 | 100.0% |
| state | 445 | 445 | 445 | 445 | 100.0% |
| stdin | 26 | 26 | 26 | 26 | 100.0% |
| themes | 89 | 89 | 89 | 89 | 100.0% |
| timeline | 197 | 197 | 197 | 197 | 100.0% |
| treemap | 319 | 319 | 319 | 319 | 100.0% |
| treeview | 413 | 413 | 413 | 413 | 100.0% |
| usecase | 421 | 421 | 421 | 421 | 100.0% |
| venn | 370 | 370 | 370 | 370 | 100.0% |
| wardley | 292 | 292 | 292 | 292 | 100.0% |
| xychart | 304 | 304 | 304 | 304 | 100.0% |
| yaml | 1374 | 1374 | 1374 | 1374 | 100.0% |
| zenuml | 97 | 97 | 97 | 97 | 100.0% |
| **total** | 17327 | 17327 | 17327 | 17119 | 100.0% |
<!-- /scoreboard -->

## Inventory and checklist

A box is ticked when every scoreboard case for it matches.

### Command line

- [x] `eel <input|folder|-> -o <output>`, usage text and exit status 2
- [x] `--from mermaid|sql|json|dbml|dot|graphql`, guessed from the extension, `{` on stdin means JSON
- [x] `--theme NAME|FILE.json`
- [x] `--layout FILE` (layout JSON, previous SVG, `.excalidraw`, `.excalidraw.svg`)
- [x] `--json FILE`
- [x] `--check` (ER, flowchart, DOT, class, state)
- [x] `--fast`
- [x] `--scale N` (PNG, default 2, capped near 50 megapixels)
- [x] `note:` and `warning:` lines, summary line, every error message
- [x] output folders are created

### Inputs

- [x] Mermaid type detection (front matter, comments, directives, BOM)
- [x] SQL schemas and dumps: PostgreSQL, MySQL/MariaDB, SQLite
- [x] migration folders: Drizzle journal, Flyway, golang-migrate, dbmate, Diesel, Supabase, Prisma, plain SQL
- [x] Prisma (as eel does it: through its migration folders and SQL; `schema.prisma` is refused)
- [x] DBML
- [x] GraphQL SDL
- [x] Graphviz DOT
- [x] JSON graphs

### Mermaid diagram types

- [x] erDiagram
- [x] flowchart / graph / flowchart-elk / swimlane-beta
- [x] classDiagram
- [x] stateDiagram
- [x] sequenceDiagram
- [x] gantt
- [x] gitGraph
- [x] requirementDiagram
- [x] C4 (five kinds)
- [x] c4-beta
- [x] architecture
- [x] block
- [x] packet
- [x] json
- [x] yaml
- [x] usecase
- [x] journey
- [x] timeline
- [x] kanban
- [x] eventmodeling
- [x] agentflow
- [x] sankey
- [x] zenuml
- [x] pie
- [x] quadrantChart
- [x] xychart
- [x] radar
- [x] mindmap
- [x] treemap
- [x] treeView
- [x] ishikawa
- [x] wardley
- [x] venn
- [x] cynefin
- [x] railroad (four dialects)
- [x] info

### Outputs

- [x] SVG, with the layout in `data-*` attributes and `<metadata>`
- [x] PNG
- [x] `.excalidraw` (ER, flowchart, DOT, class, state)
- [x] `.excalidraw.svg`
- [x] `.drawio`
- [x] `.tldr`
- [x] `.md` (Mermaid input only)

### Text, fonts and looks

- [x] text measured from the bundled Arimo's real advances
- [x] PNG text drawn from Arimo's outlines
- [x] ten presets, theme files, design tokens, `themeVariables`, front matter and `%%{init}%%` config
- [x] contrast-checked derived colours

### Layout and limits

- [x] the layered layout, the ER layout, pinned layout and re-routing
- [x] eel's input limits (the same refusals at the same sizes), with no other ceiling
- [x] no cap on node count beyond eel's

### Not counted

The Rust crate's string API and the WebAssembly package `@keonik/eel` are not part of the binary.
