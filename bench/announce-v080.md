# eel 0.8.0 against Mermaid: the same Mermaid text in, SVG out (2026-12-26)

eel 0.8.0 drew cal.com's 100 tables in 83 ms with 6 MB of memory. Mermaid 13.0.0 in Node took 99 ms and 101 MB, and mermaid-cli 12.2.0 took 1,653 ms and 932 MB. Against Mermaid 13 the time is close on this large schema; the clear difference is memory.

| schema | tool | median ms (range) | peak memory, MB |
|---|---|---|---|
| cal.com, 100 tables | eel 0.8.0 | 83 (76-84) | 6 |
| | Mermaid 13.0.0 in Node | 99 (97-100) | 101 |
| | mermaid-cli 12.2.0 (Mermaid 12.4.1, Chrome) | 1,653 (1,616-1,663) | 932 |
| documenso, 58 tables | eel 0.8.0 | 27 (26-28) | 5 |
| | Mermaid 13.0.0 in Node | 87 (86-92) | 89 |
| | mermaid-cli 12.2.0 (Mermaid 12.4.1, Chrome) | 1,033 (1,011-1,042) | 783 |

eel from the SQL migration folders, which Mermaid cannot read:

| project | median ms (range) | peak memory, MB |
|---|---|---|
| cal.com, 595 migrations, 102 tables | 100 (99-101) | 7 |
| documenso, 174 migrations, 58 tables | 32 (31-33) | 6 |

## Same work?

All three tools read the same `.mmd` file and write an SVG. Each SVG holds every table in the file: 100 for cal.com and 58 for documenso. The layouts and styles differ.

- **Mermaid 13 runs in Node, not in mermaid-cli.** 13.0.0 is the newest Mermaid, but mermaid-cli 12.2.0, the newest release, depends on Mermaid 12. Forcing 13.0.0 into it failed with `TypeError: "zenuml" is a first-party diagram id or type`. Node without a browser is also the quick way to run it, but its text measurement is approximate.
- **Start-up is included**, because a command run in CI pays for it each time. Not measured: many diagrams in one process, where Node or Chrome starts once.
- **PNG was not measured.** Neither were Linux and Windows.

## Method

Each run is a new process with a warm file cache: one unmeasured warm-up, then 7 runs with the tools taking turns. Apple M4 Max (16 cores, 128 GB), macOS 26.6.2, Node 24.24.0, on battery with automatic power mode, 1-minute load about 3.

Memory is `/usr/bin/time -l` for eel and Node, which are single processes. For mermaid-cli it is the RSS of the process tree summed every 20 ms, which counts shared pages more than once and can miss short-lived processes.

Versions: eel 0.8.0 release binary (macOS arm64), `mermaid` 13.0.0, `@mermaid-js/mermaid-cli` 12.2.0 with `mermaid` 12.4.1, Puppeteer 25.19.0 with Chrome 158.0.8127.88. cal.com is at ae027bb and documenso at 1af8027.

The Mermaid text comes from each project's `schema.prisma`, written by prisma-erd-generator 3.4.0 with enums off and `view` blocks removed. That step is not timed.

## Command lines

```sh
eel cal.com.mmd -o cal.com.svg
TOOLS=tools node bench/gallery/mermaid-node.mjs cal.com.mmd cal.com.svg
mmdc -i cal.com.mmd -o cal.com.svg -c bench/gallery/mmdc.json -q
eel cal.com/packages/prisma/migrations -o cal.com.svg
```

`mmdc.json` only lifts Mermaid's size limits.

## Rerun

Put the two Mermaid files in `$W/in/` as `cal.com.mmd` and `documenso.mmd`; `prisma_er` in [`gallery/prepare.py`](gallery/prepare.py) shows how they are made. `$REPOS` holds the two checkouts.

```sh
mkdir -p $W/tools && cp bench/announce_v080/package.json $W/tools/
(cd $W/tools && PUPPETEER_CACHE_DIR=$W/chrome npm install)
python3 -I bench/announce_v080/jobs.py $W /path/to/eel $REPOS
python3 -I bench/announce_v070/measure.py $W/jobs.json 7 results.json
```

Raw runs: [`announce_v080/results.json`](announce_v080/results.json).
