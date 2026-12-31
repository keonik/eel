# eel

Diagrams from text you already have, drawn without a browser or a database. eel reads Mermaid, SQL, migration folders, DBML, GraphQL, Graphviz DOT and JSON graphs, and writes SVG, PNG or an editable drawing file. It is a single binary (8.4 MB on macOS arm64) for developers who want diagrams rebuilt from source in CI, in the docs or for a pull request. It is not affiliated with the [Mermaid](https://mermaid.js.org) project.

## What it reads

| input | command | real example |
|---|---|---|
| Mermaid: [every diagram type in Mermaid 13](docs/mermaid-types.md) | `eel diagram.mmd -o diagram.svg` | [GitLab's architecture](docs/gallery.md#gitlab-architecture-flowchart) |
| SQL schemas and dumps: PostgreSQL, MySQL/MariaDB, SQLite | `eel schema.sql -o erd.svg` | [MusicBrainz](docs/gallery.md#musicbrainz-postgresql-371-tables), [Sakila](docs/gallery.md#sakila-mysql) |
| Migration folders: Prisma, Drizzle, Flyway, Supabase, golang-migrate, Diesel, dbmate, plain SQL | `eel migrations/ -o erd.svg` | [documenso](docs/gallery.md#documenso-prisma-migrations), [openstatus](docs/gallery.md#openstatus-drizzle-migrations), [Mattermost](docs/gallery.md#mattermost-golang-migrate-files) |
| DBML | `eel schema.dbml -o erd.svg` | [PeopleDepot](docs/gallery.md#peopledepot-55-tables) |
| GraphQL SDL | `eel schema.graphql -o schema.svg` | [Sourcegraph](docs/gallery.md#sourcegraph-the-public-graphql-schema) |
| Graphviz DOT | `eel deps.dot -o deps.svg` | [Unix family tree](docs/gallery.md#unix-family-tree) |
| JSON graphs: any boxes and arrows | `eel graph.json -o graph.svg` | [cal.com's packages](docs/gallery.md#calcom-workspace-package-dependencies) |

What is drawn from each is in [inputs](docs/inputs.md).

## What it writes

| output | for |
|---|---|
| `.svg`, `.png` | docs, CI artifacts, pull requests |
| `.excalidraw`, `.excalidraw.svg`, `.drawio`, `.tldr` | editing by hand in Excalidraw, draw.io or tldraw |
| `.md` | Markdown viewers that draw Mermaid themselves (Mermaid input only) |

Not every input or diagram type supports every output: see [outputs](docs/outputs.md).

## At real size

openstatus's database, 75 tables, drawn from its Drizzle migration files ([open the SVG](docs/images/gallery/openstatus-migrations.svg)):

![ER diagram of openstatus](docs/images/gallery/openstatus-migrations.png)

A DBML schema, eel beside dbml-renderer:

![DBML drawn by eel and by dbml-renderer](docs/images/gallery/refactor-platform-dbml.png)

A Mermaid gantt chart from GitLab's docs, eel beside Mermaid 13:

![gantt chart drawn by eel and by Mermaid](docs/images/gallery/gitlab-gantt.png)

More, including where it goes wrong, in the [gallery](docs/gallery.md).

## Speed

| input | eel | usual path |
|---|---|---|
| Mermaid ER, cal.com's 100 tables | 81 ms, 6 MB | `mmdc` 1.5 s, 884 MB; Mermaid 13 in Node 104 ms, 96 MB |
| Mermaid flowchart, GitLab's architecture | 4 ms, 4 MB | `mmdc` 678 ms, 602 MB; Mermaid 13 in Node 109 ms, 98 MB |
| Mermaid sequence, GitLab's diff loading | 2 ms, 3 MB | `mmdc` 344 ms, 463 MB; Mermaid 13 in Node 82 ms, 70 MB |
| Graphviz DOT, `world.gv` | 5 ms, 3 MB | `dot` 46 ms, 23 MB |
| DBML, 27 tables | 22 ms, 5 MB | dbml-renderer 223 ms, 108 MB |
| migration folder, documenso's 174 files | 29 ms, 6 MB | schema generators: see [the 0.7.0 run](bench/announce-v070.md) |
| SQL dump, MusicBrainz's 371 tables | 2.1 s, 12 MB | not compared |
| GraphQL, Sourcegraph's 273 boxes | 870 ms, 17 MB | not compared |

A new process per run, on one Mac: [benchmarks](docs/benchmarks.md) has all of it, with method. The cal.com, GitLab architecture and GitLab diff loading rows are the median of 15 with `mmdc` 12.2.0 ([results](bench/mermaid-one-shot/README.md); [diff loading and five more diagram types](bench/mermaid-one-shot/MORE-DIAGRAMS.md)). Their peak memory for eel and Node is the figure the kernel records, not a sample. The other rows are the median of 5 from an earlier run with `mmdc` 11.17.1, which sampled Node and `mmdc` memory every 20 ms and so can understate it. SQL dumps, GraphQL and JSON graphs are not compared with another tool.

## Quality, better and worse

- **Better:** fewer line crossings than Mermaid 13 on the two ER schemas compared here (15 against 29 on documenso's schema, 372 against 581 on cal.com's), in much less space, with no overlapping boxes.
- **Worse:** DOT is laid out by eel, not Graphviz, and can be clearly worse; ER lines are straight rather than right-angled; very large schemas turn into a hairball.
- **Different or missing:** some Mermaid types look different, and icons, images, click handlers, `direction` inside subgraphs and database views are not drawn.

The details, with pictures: [quality](docs/quality.md).

## Install

```sh
npm i -g @keonik/eel     # or run it once with: npx -y @keonik/eel
cargo install eel        # builds from source
```

Prebuilt binaries for Linux, macOS and Windows are also attached to each [release](https://github.com/keonik/eel/releases).

## Use

```sh
eel <in.mmd | in.sql | migrations/ | in.dbml | in.dot | in.gv | in.graphql | in.json | -> [--from mermaid|sql|json|dbml|dot|graphql] -o <out.svg | out.png | out.excalidraw | out.excalidraw.svg | out.drawio | out.tldr | out.md> [options]
```

| option | |
|---|---|
| `--from mermaid\|sql\|json\|dbml\|dot\|graphql` | what the input is; by default `.sql` is [SQL](docs/inputs.md#sql-schemas-and-dumps), a folder is [SQL migrations](docs/inputs.md#migration-folders), `.dbml` is [DBML](docs/inputs.md#dbml), `.dot` and `.gv` are [Graphviz DOT](docs/inputs.md#graphviz-dot), `.graphql`, `.graphqls` and `.gql` are [GraphQL](docs/inputs.md#graphql), `.json` (or stdin starting with `{`) a [graph](docs/inputs.md#json-graphs), anything else Mermaid |
| `--theme NAME\|FILE.json` | a [theme](docs/themes.md): a preset (default `paper`) or a company theme file |
| `--lines straight\|curved\|orthogonal` | the [shape of the lines](docs/lines.md) in flowcharts and ER diagrams (default `straight`) |
| `--fast` | one layout start and a short polish: about 3x quicker on big schemas, somewhat more crossings |
| `--scale N` | PNG zoom, default 2 (capped near 50 megapixels) |
| `--layout FILE` | pin table (or, for flowcharts, class and state diagrams, node) positions from a layout JSON, a previous SVG or an `.excalidraw` / `.excalidraw.svg` file |
| `--json FILE` | also write the layout as JSON |
| `--check` | print a JSON layout report (overlaps, edges through boxes, crossings) for ER, flowchart, DOT, class and state diagrams |

Every SVG carries its own layout, so you can move boxes and pass the file back with `--layout`: see [layout as data](docs/outputs.md#layout-as-data).

## Using eel from an AI agent

For requests such as "draw this flowchart", "diagram our database" or "turn this GraphQL schema into a picture". If `eel` is not installed, use `npx -y @keonik/eel` in its place.

| the user has | run |
|---|---|
| Mermaid text, any diagram type | `eel diagram.mmd -o diagram.svg` |
| a `.sql` schema file or dump | `eel schema.sql -o erd.svg` |
| a folder of SQL migrations | `eel path/to/migrations -o erd.svg` |
| `.dbml` | `eel schema.dbml -o erd.svg` |
| `.graphql`, `.graphqls`, `.gql` | `eel schema.graphql -o schema.svg` |
| `.dot`, `.gv` | `eel deps.dot -o deps.svg` |
| nothing in these formats, only boxes and arrows | write [graph JSON](docs/inputs.md#json-graphs), then `eel graph.json -o graph.svg` |

Mermaid types: ER, flowchart, class, state, sequence, gantt, git graph, requirement, C4, architecture, block, packet, JSON, YAML, use case, journey, timeline, kanban, event modeling, agentflow, sankey, ZenUML, pie, quadrant, XY chart, radar, mind map, treemap, tree view, Ishikawa, Wardley, Venn, Cynefin, railroad and info.

A schema that exists only as code has to become SQL first:

| the user has | run |
|---|---|
| a live database | `pg_dump --schema-only mydb \| eel - --from sql -o erd.svg` (also `mysqldump --no-data`, `sqlite3 app.db .schema`) |
| a Drizzle schema, no migrations | `npx drizzle-kit export \| eel - --from sql -o erd.svg` |
| a Prisma schema, no migrations (`prisma db push`) | `prisma migrate diff`, [piped into eel](docs/inputs.md#migration-folders) |

On standard input (`-`), pass `--from sql`, `dbml`, `graphql` or `dot`.

- **Read the output.** A failure exits non-zero with the reason on standard error. On success, pass on any `note:` or `warning:` line, for example a referenced table that was not defined and is drawn empty.
- **Line shape:** if the user asks for right-angled (elbow) or curved lines, add `--lines orthogonal` or `--lines curved`. It applies to flowchart and ER diagrams; a curve the diagram sets itself wins. ``unknown line shape `…` `` means the value was not one of `straight`, `curved`, `orthogonal`.
- **Check the layout** with `--check` and `-o x.svg`. The report goes to standard output and the exit status stays 0 whatever it finds, so read `overlaps`, plus `through_tables` (ER) or `through_boxes` (flowchart, DOT, class, state). Other diagram types print no report.
- **If the viewer draws Mermaid itself** (a GitHub README or PR) and the input is Mermaid, `-o diagram.md` writes the fenced block. It does not parse the diagram, so render an `.svg` first. SQL, migrations, DBML, GraphQL, DOT and JSON cannot be written as `.md`: use the `.svg`.
- **Pick the output** from `.svg`, `.png`, `.excalidraw`, `.excalidraw.svg`, `.drawio`, `.tldr` or `.md`; most Mermaid types other than ER, flowchart, class and state are `.svg` or `.png` only. For an ER diagram, an unknown one such as `.pdf` gets SVG text.

Tell the user about these instead of working around them:

| what you see | what it means |
|---|---|
| `DBML architecture diagrams (diagram_type: arch) are not supported` | the file describes servers, not tables; do not rewrite it as tables |
| `` `use` imports are not supported `` | the DBML needs a second file; do not drop the line |
| views, functions or triggers are missing, with no message | eel does not draw them from SQL or migrations |
| `no .sql migrations found` | no SQL to replay: `prisma db push` (use `prisma migrate diff`) or migrations written in code |
| tables or columns added by code migrations are missing | only SQL is replayed, not JavaScript or Ruby, nor SQL built as a string inside a function |
| `` `model` diagrams are not supported yet `` | you passed `schema.prisma`, which eel does not read; use `prisma migrate diff` |

## Every diagram type

Each type is a port of Mermaid 13's own grammar and model builder, checked against Mermaid's parser on its test corpus and on differential fuzzing (accept/reject and the model must match), and drawn after Mermaid's own geometry. Where a picture is approximated, the command prints a note; [each type is shown beside Mermaid 13](docs/mermaid-types.md), and [quality](docs/quality.md#where-the-drawing-differs-from-mermaid) lists the visible differences.

| group | types |
|---|---|
| data and code | erDiagram, classDiagram, stateDiagram, requirementDiagram, C4 (Context, Container, Component, Dynamic, Deployment) and c4-beta, architecture, block, packet, json, yaml, usecase |
| flows and time | flowchart, sequenceDiagram, gantt, gitGraph, journey, timeline, kanban, eventmodeling, agentflow, sankey, zenuml |
| charts | pie, quadrantChart, xychart, radar |
| trees and maps | mindmap, treemap, treeView, ishikawa, wardley, venn, cynefin, railroad |
| other | info |


## Limits

- SQL, DBML, GraphQL, DOT and JSON input are command line only for now: the string and WebAssembly API take Mermaid text.
- No PDF. What each input leaves out is listed in [quality](docs/quality.md#not-drawn).
- Tested on macOS locally; CI builds and smoke-tests Linux and Windows.

## Development

```sh
cargo test --release                  # unit tests, and the conformance tests below
cargo build --release
# bench/bench.py reads Mermaid ER text from schemas/*.mmd (not committed; generate them with prisma-erd-generator's .mmd output)
```

**Conformance.** `tests/conformance.rs` parses every case in `tests/corpus/er.json` and compares the result with what Mermaid 13's own parser built for it; `tests/render_corpus.rs` draws every accepted case and fails on an overlap or an edge through a table. For more than the corpus, `scripts/fuzz_parity.sh` mutates the corpus and compares against a live Mermaid install (see `tests/corpus/NOTICE.md`).

**Contributing.** Pull requests are squash-merged and the PR title becomes the commit message and the release note, so it must be a [Conventional Commit](https://www.conventionalcommits.org/) (`feat: …`, `fix(er): …`, `feat!: …`); a check enforces it.

MIT. The bundled Arimo font is under the SIL Open Font License (`assets/Arimo-OFL.txt`).
