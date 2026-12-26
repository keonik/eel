# Benchmarks

eel against the usual path for each input. Every number here comes from a file in [`bench/`](../bench) or from
[NOTES](NOTES.md). All are from one macOS arm64 machine.

| input | usual path compared with | where |
|---|---|---|
| Mermaid ER, flowchart, class, state | `mmdc`, Mermaid 13 | [gallery results](../bench/gallery/results.md), tables below |
| Mermaid ER, cal.com and documenso, against mermaid-cli 12.2.0 and Mermaid 13.0.0 | `mmdc`, Mermaid 13 | [announce-v080](../bench/announce-v080.md) |
| Every other Mermaid type | `mmdc`, Mermaid 13 | [gallery results](../bench/gallery/results.md#every-mermaid-type) |
| Graphviz DOT | `dot` | [gallery results](../bench/gallery/results.md) |
| DBML | dbml-renderer | [gallery results](../bench/gallery/results.md) |
| Migration folders | schema generators plus Mermaid CLI or dbml-renderer | [announce-v070](../bench/announce-v070.md) |
| SQL dumps, GraphQL SDL, JSON graphs | not measured against another tool | eel's own time is in [gallery results](../bench/gallery/results.md) |

## Size

The 0.8.0 macOS arm64 release is a 4.4 MB download holding an 8.4 MB binary ([`release-size.json`](../bench/gallery/release-size.json)). What the other paths install is in [announce-v070](../bench/announce-v070.md#install-size).

## ER diagrams from Mermaid text

Cold process, one run per invocation, macOS arm64 (16 cores), SVG, median. The inputs are Mermaid `erDiagram` text generated from real open-source Prisma schemas (eel only reads the text); peak memory in brackets.

| schema | entities | mmdc (Chromium) | Mermaid 13 + resvg (Node) | eel |
|---|---|---|---|---|
| hoppscotch | 27 | 684 ms (657 MB) | 93 ms (81 MB) | 8 ms (3 MB) |
| rallly | 62 | 987 ms | 99 ms | 16 ms |
| cal.com | 148 | 1923 ms (997 MB) | 127 ms (123 MB) | 98 ms (4 MB) |
| trigger.dev | 164 | 2266 ms (1069 MB) | 145 ms (123 MB) | 135 ms (5 MB) |

With `--fast`, cal.com is 62 ms and trigger.dev 85 ms. Layout restarts run on separate threads, so the default mode is slower on machines with few cores. PNG is dominated by rasterising: 200 to 750 ms here, against 570 to 1400 ms for Mermaid 13 and 700 to 1970 ms for `mmdc`.

The layout is usually less tangled as well. On 8 real schemas it has fewer edge crossings than Mermaid 13's layout (10 to 88 percent fewer), with no edge passing through an unrelated table. Full tables, methodology and the things that did not work are in [NOTES](NOTES.md); the raw numbers are in `bench/`. These are numbers from one machine and one family of schemas (web-app SaaS), so treat them as a signal.

## Generated flowcharts

Cold process, SVG, one run per invocation (`python3 bench/flow_bench.py`, macOS arm64, 16 cores), against Mermaid 13 in Node:

| nodes | eel | Mermaid 13 |
|---|---|---|
| 50 | 2 ms | 85 ms |
| 200 | 3 ms | 95 ms |
| 1,000 | 8 to 12 ms | 139 to 175 ms |

Most of Mermaid's time at small sizes is Node and library startup; in process, Mermaid 13 takes about 53 ms for the 1,000-node random graph where eel's parse, layout and drawing together take about 12 ms. On the same kind of graph with 5,000 nodes eel takes about 40 ms in all (25 ms of it layout) and with 20,000 about 280 ms; the cost there is the dummy nodes that long edges need. Layout quality is within a few percent of Mermaid's on plain graphs; with subgraphs it now has about as many crossings as Mermaid or fewer, and about half the area and 0.5 to 0.6 times the edge length (see `docs/NOTES.md`).

## Generated class and state diagrams

Cold process, SVG, generated diagrams, against Mermaid 13 in Node (`bench/class_bench.py`, `bench/state_bench.py`):

| size | class: eel / Mermaid | state: eel / Mermaid |
|---|---|---|
| 20 | 3 / 91 ms | 2 / 79 ms |
| 100 | 4 / 121 ms | 3 / 84 ms |
| 500 | 17 / 202 ms | 6 / 119 ms |
| 2,000 | 53 / 384 ms | 19 / 180 ms |

The 2,000 rows were measured after a layout speed-up, the smaller rows before it. In process and warm, Mermaid 13 takes about 32 ms for the 2,000-state machine; eel takes about 19 ms including process start.
