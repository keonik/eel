# eel 0.7.0: schema in, ER diagram out, against the usual paths (2026-12-25)

On four public projects, the released eel 0.7.0 drew the SVG in 6 to 111 ms with 3 to 7 MB peak memory. `prisma generate` with prisma-erd-generator's default Mermaid CLI renderer took 1.6 to 2.2 s and 1.1 to 1.4 GB on the two Prisma projects, and a DBML export plus dbml-renderer took 0.3 to 0.8 s and 150 to 286 MB on the two Drizzle ones.

## Time and memory

Median of 7 runs, spread in brackets. New process each run, warm file cache, SVG output.

| project (commit) | path | tables drawn | seconds | peak memory, MB |
|---|---|---|---|---|
| documenso (1af8027), 174 migrations | eel | 58 | 0.041 (0.039-0.044) | 6 |
| | generator, Mermaid CLI (default) | 58 | 1.61 (1.58-1.94) | 1,051 |
| | generator, `mermaid-v13` (no browser) | 58 | 0.85 (0.83-0.95) | 487 |
| | generator, `.mmd` text only | 58 | 0.76 (0.74-0.81) | 426 |
| cal.com (ae027bb), 595 migrations | eel | 102 | 0.111 (0.107-0.116) | 7 |
| | generator, Mermaid CLI (default) | 100 | 2.24 (2.17-2.31) | 1,403 |
| | generator, `mermaid-v13` (no browser) | 100 | 1.13 (1.08-1.59) | 716 |
| | generator, `.mmd` text only | 100 | 1.01 (0.97-1.22) | 644 |
| openstatus (705729f), 107 migrations | eel | 75 | 0.046 (0.044-0.177) | 6 |
| | drizzle-dbml-generator + dbml-renderer | 74 | 0.78 (0.74-0.98) | 286 |
| ixartz/Next-js-Boilerplate (bdb82ed), 1 migration | eel | 1 | 0.006 (0.005-0.007) | 3 |
| | drizzle-dbml-generator + dbml-renderer | 1 | 0.31 (0.30-0.38) | 150 |

Most of the generator's time is `prisma generate` itself: writing text only already takes 0.76 to 1.01 s.

## Install size

| path | added on top of what the project already has |
|---|---|
| eel | 4.2 MB download, 8.1 MB binary (macOS arm64) |
| generator + Mermaid CLI + Puppeteer | 555 MB of `node_modules` and 557 MB of Chrome |
| generator + `mermaid-v13` | 48 MB of `node_modules` |
| drizzle-dbml-generator + tsx + dbml-renderer | 22 MB of `node_modules` |

"Already has" is `prisma` and `@prisma/client` 6.19.3, or `drizzle-orm` 0.45.4. Chrome is both builds Puppeteer downloads (`chrome` and `chrome-headless-shell`).

## Same work?

| project | real database, after all migrations | eel on the migrations folder | other path |
|---|---|---|---|
| documenso | 58 tables, 73 foreign keys | 58, 73 (and the same from its `pg_dump`) | 58, 73 |
| cal.com | 102, 179 | 102, 179 (and the same from its `pg_dump`) | 100, 177 |
| openstatus | 75, 137 | 75, 137 | 74, 135 |

PostgreSQL 17 for documenso and cal.com, Drizzle's libSQL migrator for openstatus. The other paths read the schema the code declares, not the migrations, so they can miss what only the migrations hold.

The diagrams are not identical. eel lists enum values in column comments. The generator draws enums as boxes by default, so it ran with `ignoreEnums = true` (less work than its default), and cal.com's two `view` blocks were removed because eel does not draw views from migrations. The DBML diagrams are Graphviz drawings in another style.

## Settings

Apple M4 Max (16 cores, 128 GB), macOS 27.3, Node 24.24.0. The machine was shared: 5-minute load stayed at or below 6 at the start of each run.

eel 0.7.0 release binary, prisma-erd-generator 3.4.0, `prisma` 6.19.3 (the major both projects use), `@mermaid-js/mermaid-cli` 11.17.1 (the range the generator supports; 12.x exists), Puppeteer 24.43.1, `mermaid` 13.0.0, `@resvg/resvg-js` 2.6.2, drizzle-dbml-generator 0.10.0, `@softwaretechnik/dbml-renderer` 1.0.31, tsx 4.23.16.

Memory is `/usr/bin/time -l` for eel, a single process. For the Node paths it is the RSS of the whole process tree summed every 20 ms, which counts shared pages more than once and can miss short-lived processes.

## Not covered

- PNG output, Linux or Windows timings, first run with a cold file cache.
- `drizzle-kit studio`: an interactive page on a live database, with no file to compare.
- Projects without migrations. dub uses `prisma db push`, so `eel prisma/` has nothing to replay there; the README's `prisma migrate diff` pipe is needed.

## Rerun

The scripts in `announce_v070/` expect `/tmp/eel-v070/`: the four repos in `repos/`, the release binary in `dl/macos-arm64/`, the Node packages in `node/prisma` and `node/drizzle`. Write each schema with `prep.py <schema.prisma> <out.prisma> <default|mermaid-v13> <output>`, copy openstatus's `src/schema` and the starter's `Schema.ts` beside `run.sh`, then:

```sh
python3 -I jobs.py && python3 -I measure.py jobs.json 7 results.json
```

Raw runs: [`announce_v070/results.json`](announce_v070/results.json).
