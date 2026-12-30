# Six more diagrams, one per type (2026-12-29)

eel 0.8.0 took 2 to 4 ms and about 3 MB on each. Mermaid 13.0.0 in Node took 71 to 85 ms and 66 to 72 MB: 23x to 35x
the time and 21x to 24x the memory. The five new ones were chosen before either tool drew them; the sequence diagram is the README's ([why each](SELECTION.md); [sources and licences](inputs/NOTICE.md)).

| diagram | tool | wall time, median ms (min-max) | peak memory of the process tree, MB (min-max) |
|---|---|--:|--:|
| GitLab diff loading, sequence | eel 0.8.0 | 2.3 (2.2-4.6) | 3.2 (3.2-3.2) |
| | Mermaid 13.0.0 in Node | 81.7 (76.3-111.2) | 70.2 (69.8-71.5) |
| | mermaid-cli 12.2.0, Mermaid 12.4.1, Chrome | 344 (331-511) | 463 (461-467) |
| elastic-ingest-dotnet, class | eel 0.8.0 | 2.4 (1.8-3.6) | 3.2 (3.2-3.2) |
| | Mermaid 13.0.0 in Node | 82.9 (78.8-106.8) | 70.5 (70.2-71.0) |
| | mermaid-cli | 501 (493-878) | 557 (551-563) |
| undici lifecycle, state | eel 0.8.0 | 2.4 (2.3-3.7) | 3.4 (3.4-3.4) |
| | Mermaid 13.0.0 in Node | 84.7 (81.1-107.9) | 71.5 (71.2-72.3) |
| | mermaid-cli | 501 (494-759) | 560 (557-564) |
| Windows Terminal roadmap, gantt | eel 0.8.0 | 2.3 (2.1-2.9) | 3.2 (3.2-3.2) |
| | Mermaid 13.0.0 in Node | 74.2 (73.2-102.1) | 67.6 (67.4-68.4) |
| | mermaid-cli | 294 (288-638) | 449 (438-454) |
| FinOps toolkit branching, git graph | eel 0.8.0 | 2.2 (2.1-2.8) | 2.8 (2.8-2.8) |
| | Mermaid 13.0.0 in Node | 70.9 (68.4-127.0) | 66.4 (66.1-66.9) |
| | mermaid-cli | 358 (339-610) | 476 (473-479) |
| Shopify connector, ER | eel 0.8.0 | 3.5 (3.2-6.3) | 3.3 (3.3-3.3) |
| | Mermaid 13.0.0 in Node | 82.0 (77.1-116.5) | 69.4 (69.1-70.2) |
| | mermaid-cli | 477 (463-973) | 560 (553-564) |

15 timed runs and 15 memory runs each, after 2 warm-ups. MB is 1,048,576 bytes. Method and commands are those of
[README.md](README.md). Raw runs: [`results-more.json`](results-more.json).

## The GitLab diff loading row in the eel README

The direction holds and the numbers do not.

| | eel | Mermaid 13 in Node | `mmdc` |
|---|---|---|---|
| README before, from [`gallery/results.md`](../gallery/results.md) | 5 ms, 3 MB | 93 ms, 57 MB | 467 ms, 433 MB (11.17.1) |
| this run | 2 ms, 3 MB | 82 ms, 70 MB | 344 ms, 463 MB (12.2.0) |

The README now gives this run's figures. The peak memory of eel and Node is now the one the kernel records, where the
old figures were sampled every 20 ms; `mmdc`, which is six processes, is sampled every 5 ms.

## What the pictures show

Each `outputs/<id>.eel.svg` and `outputs/<id>.mermaid13-node.svg` is from the timed run, with a `.png` of each drawn by
the same headless Chrome. The words in the two SVGs match, count for count, on all six (leaving out styles and the
layout data eel embeds in the ER file). Arrows, markers, notes and order were compared by eye. Colours and shadows
differ throughout, and layouts differ for the state and ER diagrams.

| id | eel | Mermaid 13 |
|---|---|---|
| `gitlab-sequence` | nothing missing: 13 participants, notes, activations and the `opt` block agree. It does not use the `GitLab Sans` font the file asks for | nothing missing. It asks for `GitLab Sans` with no fallback, so where that font is absent, as here, the text is in a serif |
| `elastic-class` | nothing missing or wrong | nothing missing or wrong |
| `undici-state` | **drawn badly**: the `keepalive` label covers the arrowheads of `close` (through the fork) and `process` into `processing`, after the two lines merge, so it is hard to see that either enters it. Three transitions to `destroyed` also cut across the lower corners of the `processing` box | nothing missing or wrong |
| `terminal-gantt` | same bars, dates and milestones; bars are white where Mermaid's are grey. It prints a note that `0` is not a duration | same |
| `finops-gitgraph` | same branches, commits, merges and tags. The drop shadow behind branch labels and tags is not drawn, and it says so | nothing missing or wrong |
| `shopify-er` | all six entities, attributes, relationships and cardinalities. The `has` label sits against the `Item` box, though it belongs to `Product` to `Variant` | all present. On `maps by SystemId` and `maps to`, the "zero" circle floats below the line, which turns before reaching it |

The gantt's own title says "1.14-1.18" over releases 1.18 and 1.19. That is in the source file.

## Wording these numbers support

Each is one command, a new process, Mermaid text to an SVG file, on an Apple M4 Max.

- "GitLab's diff-loading sequence diagram: eel 2 ms and 3 MB, Mermaid 13 in Node 82 ms and 70 MB: 35x the time, 22x the memory."
- "An Elastic library's class diagram: eel 2 ms and 3 MB, Mermaid 13 in Node 83 ms and 70 MB: 35x the time, 22x the memory."
- "undici's state diagram: eel 2 ms and 3 MB, Mermaid 13 in Node 85 ms and 72 MB: 35x the time, 21x the memory. Mermaid's drawing is the clearer one."
- "Windows Terminal's roadmap gantt: eel 2 ms and 3 MB, Mermaid 13 in Node 74 ms and 68 MB: 33x the time, 21x the memory."
- "The FinOps toolkit's git graph: eel 2 ms and 3 MB, Mermaid 13 in Node 71 ms and 66 MB: 32x the time, 24x the memory."
- "A Shopify connector's ER diagram: eel 4 ms and 3 MB, Mermaid 13 in Node 82 ms and 69 MB: 23x the time, 21x the memory."

Not supported: that the pictures are identical; that eel is this far ahead on large diagrams (on cal.com's 100 tables
Mermaid took 29% longer, not 23x); anything about many diagrams drawn in one Node process, PNG output, Linux or
Windows. Most of Node's time on diagrams this small is likely starting up and loading Mermaid, which this run did not
separate out.

## Run record

The same machine and versions as the first run. 2026-12-29 03:11:19 to 03:16:33 EST, holding the machine's run lock
alone. 1-minute load 5.2 at the start, median 7.2 across timed samples, largest 9.3: higher than the first run, from
work outside the lock. The script paused between rounds seven times while load was above 8. Leaving out the samples
taken above 8 changes no median by more than 1.5%.

## Commands

```sh
python3 -I inputs.py                         # fetches inputs/ from the commits in diagrams.json
WORK=$WORK python3 -I measure.py more        # writes results-more.json and outputs/*.svg
WORK=$WORK python3 -I render_png.py          # writes outputs/*.png
```
