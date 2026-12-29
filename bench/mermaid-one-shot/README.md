# One command, Mermaid text to an SVG file: eel 0.8.0, Mermaid 13 in Node, mermaid-cli (2026-12-28)

On the two diagrams from the eel README, eel 0.8.0 was faster than Mermaid 13.0.0 in Node and used far less memory.
The time gap is large on GitLab's small flowchart (31x) and small on cal.com's 100 tables (Mermaid takes 29% longer).

| diagram | tool | wall time, median ms (min-max) | peak memory of the process tree, MB (min-max) |
|---|---|--:|--:|
| GitLab architecture flowchart | eel 0.8.0 | 3.5 (3.1-3.6) | 4.2 (4.2-4.4) |
| | Mermaid 13.0.0 in Node | 108.9 (104.2-117.9) | 98.5 (96.9-99.8) |
| | mermaid-cli 12.2.0, Mermaid 12.4.1, Chrome | 678 (665-702) | 602 (599-610) |
| cal.com ER, 100 tables | eel 0.8.0 | 81.0 (73.3-83.8) | 6.0 (5.8-6.1) |
| | Mermaid 13.0.0 in Node | 104.1 (101.5-112.2) | 96.4 (94.7-97.3) |
| | mermaid-cli 12.2.0, Mermaid 12.4.1, Chrome | 1,536 (1,520-1,624) | 884 (878-887) |

15 timed runs and 15 memory runs each, after 2 warm-ups. MB is 1,048,576 bytes, as in the earlier reports.

Against eel, Mermaid 13 in Node took 31x the time and 23x the memory on the flowchart, and 29% more time and 16x the
memory on cal.com. mermaid-cli took 195x and 19x the time and 142x and 148x the memory.

## Against earlier cal.com numbers

| source | eel | Mermaid 13 in Node | mermaid-cli |
|---|---|---|---|
| this run | 81 ms, 6 MB | 104 ms, 96 MB | 1,536 ms, 884 MB (12.2.0) |
| [the 0.8.0 run in pull request 36](https://github.com/keonik/eel/blob/02dda57d81cf0fb915d72432ffcdf06d022dc49d/bench/announce-v080.md) | 83 ms, 6 MB | 99 ms, 101 MB | 1,653 ms, 932 MB (12.2.0) |
| the eel README before this run, from [`gallery/results.md`](../gallery/results.md) | 88 ms, 6 MB | 129 ms, 82 MB | 1.3 s, 727 MB (11.17.1) |

This run agrees with the pull request 36 run within 8%. It replaces the older README row, which used mermaid-cli 11.17.1
rather than the current 12.2.0, and sampled Node's memory every 20 ms, which misses the peak of a process this short.
Its 129 ms for Node was not reproduced; that run had a load of 3.2 to 7.4, which may be why.

## What this does and does not support

Supported: on these two diagrams eel was faster than Mermaid 13 in Node (4 ms against 109 ms, and 81 ms against 104 ms)
and used 4 to 6 MB of memory against 96 to 99 MB.

Not supported: that eel is faster or uses less memory than Mermaid in general. Two diagrams were measured, neither of
them large. Nothing here is about install size, PNG output, Linux, Windows, or many diagrams drawn in one process.

## Method

- Each run is a new process with a warm file cache. Jobs alternate, forwards then backwards.
- Wall time is from `posix_spawn` to exit, in runs with no sampling.
- eel and Node are single processes, so their memory is the peak RSS the kernel records (`wait4`). mermaid-cli is six
  processes: the number is the largest sum of their RSS, sampled every 5 ms through `libproc`, Chrome's children
  included. A sum of RSS counts shared pages more than once. The sum of physical footprint, which mostly does not, was
  283 MB for the flowchart and 562 MB for cal.com.
- All three drew every label: 22 on the flowchart, 100 table names on cal.com ([`same-work.json`](same-work.json)).
  Layouts and styles differ. Mermaid in Node has no browser, so its text measurement is approximate.
- mermaid-cli 12.2.0 depends on Mermaid 12, so it cannot run Mermaid 13.0.0.

## Run record

Apple M4 Max (16 cores, 128 GB), macOS 27.3.1, AC power, Node 24.24.0, Puppeteer 25.19.0, chrome-headless-shell
158.0.8127.88. 2026-12-28 12:32:54 to 12:34:17 EST, with no other measurement running; 1-minute load 4.6 at the start,
median 5.1, largest 5.8.

## Inputs

- `gitlab-flowchart.mmd`: the second `mermaid` block of `doc/development/architecture.md`, gitlabhq at `d7b9a617`
  (214 lines, sha256 `c56ff2ac07b38cadea7cf202add0c1a47fdbe1910ab5688badbcbd21f4967438`).
- `calcom-er.mmd`: written by prisma-erd-generator 3.4.0 (prisma 6.19.3) from cal.com's `schema.prisma` at `ae027bb7`,
  enums off and `view` blocks removed (sha256 `5a629325dcb221474ceab1ab299896af58ad4525827d159295ebacda5a175f94`).

`prisma_er` and `mermaid_block` in [`../gallery/prepare.py`](../gallery/prepare.py) produce both.

## Commands

```sh
eel IN.mmd -o OUT.svg                                   # eel-v0.8.0-macos-arm64.tar.gz from the GitHub release
TOOLS=$WORK/tools node mermaid-node.mjs IN.mmd OUT.svg
node $WORK/tools/node_modules/@mermaid-js/mermaid-cli/src/cli.js -i IN.mmd -o OUT.svg -c mmdc.json -q
```

To rerun, put the inputs in `$WORK/in`, the release binary in `$WORK/release`, and install `package.json` (with its lock
file) in `$WORK/tools` with `PUPPETEER_CACHE_DIR=$WORK/chrome npm ci`. Then:

```sh
WORK=$WORK python3 -I measure.py
WORK=$WORK python3 -I same_work.py
```

Raw runs: [`results.json`](results.json).

Six more diagrams, one per type, with their pictures: [MORE-DIAGRAMS.md](MORE-DIAGRAMS.md).
