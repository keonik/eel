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
| `.png` | same pixel size, mean channel difference at most 1 of 255, at most 0.5% of pixels off by more than 32 |

"Byte-identical" is counted beside it, since it is the stronger result.

The cases are every source in `tests/corpus/*.json` drawn to SVG, the SQL dumps and migration folders in `tests/sql`,
and a command-line matrix of outputs, themes, flags and errors. Unit-level oracles without a command-line form
(`gantt-dates`, `treemap-value-format`) are not counted.

## Run it

```sh
cargo build --release
(cd blood && blood build eel.main -o out/eel)
python3 blood/scoreboard/score.py --write          # --group flowchart --show 10 to look at failures
```

`--png` comparison needs Pillow; byte-identical PNGs pass without it.

## Scoreboard

<!-- scoreboard -->
| group | cases | same exit status | matching | byte-identical files | matching % |
|---|--:|--:|--:|--:|--:|
| agentflow | 616 | 98 | 1 | 1 | 0.2% |
| architecture | 294 | 141 | 4 | 4 | 1.4% |
| block | 345 | 57 | 1 | 1 | 0.3% |
| c4 | 423 | 59 | 1 | 1 | 0.2% |
| c4beta | 991 | 852 | 0 | 0 | 0.0% |
| class | 830 | 74 | 5 | 5 | 0.6% |
| cynefin | 233 | 93 | 5 | 5 | 2.1% |
| dbml | 1163 | 337 | 0 | 0 | 0.0% |
| dot | 96 | 35 | 0 | 0 | 0.0% |
| er | 861 | 45 | 0 | 0 | 0.0% |
| eventmodeling | 316 | 126 | 1 | 1 | 0.3% |
| flags | 42 | 8 | 7 | 7 | 16.7% |
| flowchart | 1209 | 60 | 3 | 3 | 0.2% |
| gantt | 505 | 125 | 0 | 0 | 0.0% |
| gitgraph | 367 | 61 | 9 | 9 | 2.5% |
| graphql | 278 | 252 | 0 | 0 | 0.0% |
| info | 122 | 122 | 122 | 122 | 100.0% |
| ishikawa | 183 | 48 | 13 | 13 | 7.1% |
| journey | 154 | 39 | 0 | 0 | 0.0% |
| json | 63 | 26 | 18 | 18 | 28.6% |
| kanban | 239 | 62 | 0 | 0 | 0.0% |
| migrations | 6 | 0 | 0 | 0 | 0.0% |
| mindmap | 256 | 42 | 0 | 0 | 0.0% |
| outputs | 48 | 7 | 0 | 0 | 0.0% |
| packet | 219 | 80 | 2 | 2 | 0.9% |
| pie | 234 | 55 | 2 | 2 | 0.9% |
| quadrant | 228 | 93 | 14 | 14 | 6.1% |
| radar | 346 | 130 | 10 | 10 | 2.9% |
| railroad | 438 | 205 | 5 | 5 | 1.1% |
| requirement | 463 | 92 | 2 | 2 | 0.4% |
| sankey | 283 | 65 | 0 | 0 | 0.0% |
| sequence | 511 | 26 | 1 | 1 | 0.2% |
| sql | 3 | 0 | 0 | 0 | 0.0% |
| state | 445 | 49 | 3 | 3 | 0.7% |
| themes | 89 | 8 | 0 | 0 | 0.0% |
| timeline | 197 | 29 | 1 | 1 | 0.5% |
| treemap | 319 | 97 | 1 | 1 | 0.3% |
| treeview | 413 | 94 | 2 | 2 | 0.5% |
| usecase | 421 | 180 | 2 | 2 | 0.5% |
| venn | 370 | 149 | 5 | 5 | 1.4% |
| wardley | 292 | 130 | 1 | 1 | 0.3% |
| xychart | 304 | 134 | 3 | 3 | 1.0% |
| yaml | 1374 | 711 | 1 | 1 | 0.1% |
| zenuml | 97 | 40 | 26 | 26 | 26.8% |
| **total** | 16686 | 5136 | 271 | 271 | 1.6% |
<!-- /scoreboard -->

## Inventory and checklist

A box is ticked when every scoreboard case for it matches.

### Command line

- [ ] `eel <input|folder|-> -o <output>`, usage text and exit status 2
- [ ] `--from mermaid|sql|json|dbml|dot|graphql`, guessed from the extension, `{` on stdin means JSON
- [ ] `--theme NAME|FILE.json`
- [ ] `--layout FILE` (layout JSON, previous SVG, `.excalidraw`, `.excalidraw.svg`)
- [ ] `--json FILE`
- [ ] `--check` (ER, flowchart, DOT, class, state)
- [ ] `--fast`
- [ ] `--scale N` (PNG, default 2, capped near 50 megapixels)
- [ ] `note:` and `warning:` lines, summary line, every error message
- [ ] output folders are created

### Inputs

- [ ] Mermaid type detection (front matter, comments, directives, BOM)
- [ ] SQL schemas and dumps: PostgreSQL, MySQL/MariaDB, SQLite
- [ ] migration folders: Drizzle journal, Flyway, golang-migrate, dbmate, Diesel, Supabase, Prisma, plain SQL
- [ ] Prisma (as eel does it: through its migration folders and SQL; `schema.prisma` is refused)
- [ ] DBML
- [ ] GraphQL SDL
- [ ] Graphviz DOT
- [ ] JSON graphs

### Mermaid diagram types

- [ ] erDiagram
- [ ] flowchart / graph / flowchart-elk / swimlane-beta
- [ ] classDiagram
- [ ] stateDiagram
- [ ] sequenceDiagram
- [ ] gantt
- [ ] gitGraph
- [ ] requirementDiagram
- [ ] C4 (five kinds)
- [ ] c4-beta
- [ ] architecture
- [ ] block
- [ ] packet
- [ ] json
- [ ] yaml
- [ ] usecase
- [ ] journey
- [ ] timeline
- [ ] kanban
- [ ] eventmodeling
- [ ] agentflow
- [ ] sankey
- [ ] zenuml
- [ ] pie
- [ ] quadrantChart
- [ ] xychart
- [ ] radar
- [ ] mindmap
- [ ] treemap
- [ ] treeView
- [ ] ishikawa
- [ ] wardley
- [ ] venn
- [ ] cynefin
- [ ] railroad (four dialects)
- [ ] info

### Outputs

- [ ] SVG, with the layout in `data-*` attributes and `<metadata>`
- [ ] PNG
- [ ] `.excalidraw` (ER, flowchart, DOT, class, state)
- [ ] `.excalidraw.svg`
- [ ] `.drawio`
- [ ] `.tldr`
- [ ] `.md` (Mermaid input only)

### Text, fonts and looks

- [ ] text measured from the bundled Arimo's real advances
- [ ] PNG text drawn from Arimo's outlines
- [ ] ten presets, theme files, design tokens, `themeVariables`, front matter and `%%{init}%%` config
- [ ] contrast-checked derived colours

### Layout and limits

- [ ] the layered layout, the ER layout, pinned layout and re-routing
- [ ] eel's input limits (the same refusals at the same sizes), with no other ceiling
- [ ] no cap on node count beyond eel's

### Not counted

The Rust crate's string API and the WebAssembly package `@keonik/eel` are not part of the binary. Blood has no
WebAssembly target in this toolchain, which the decision record counts.
