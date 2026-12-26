# eel

ER and other diagrams from the schema, migrations or diagram text you already have, drawn without a browser or a database. eel is a single binary; it is not affiliated with the [Mermaid](https://mermaid.js.org) project.

## What it solves

A schema diagram drawn by hand goes stale, and regenerating one often means a Node toolchain or a headless browser. eel is for developers who want that diagram rebuilt from source in CI, in the docs or for a pull request.

- **Start from what you have:** a [migrations folder](#using-eel-with-prisma-drizzle-and-migration-folders) (Prisma, Drizzle, Flyway, Supabase, plain SQL), a [SQL dump](#using-eel-with-sql), [DBML](#using-eel-with-dbml), [GraphQL](#using-eel-with-graphql), [Graphviz DOT](#using-eel-with-graphviz-dot), [boxes and arrows as JSON](#not-just-tables), or Mermaid text of [any type in Mermaid 13](#every-diagram-type).
- **Get a file you can commit or attach:** SVG, PNG, `.excalidraw`, `.excalidraw.svg`, `.drawio` or `.tldr`; for Mermaid input also `.md`, which the viewer draws. ([What each type supports](#use).)
- **Skip the browser:** no Puppeteer or Chromium. On four public projects, eel 0.7.0 drew the SVG from their migrations in 6 to 111 ms with 3 to 7 MB peak memory; `prisma generate` with prisma-erd-generator's default Mermaid CLI renderer took 1.6 to 2.2 s and 1.1 to 1.4 GB on the two Prisma ones. It is an 8.1 MB binary on macOS arm64, against 555 MB of `node_modules` and 557 MB of Chrome ([method](bench/announce-v070.md)).

AI coding agents: see [Using eel from an AI agent](#using-eel-from-an-ai-agent).

![shop schema, paper theme](docs/images/shop-paper.png)

```sh
eel prisma/migrations -o erd.svg   # the schema your migrations end at
eel schema.mmd -o ERD.svg          # also .png, .excalidraw, .excalidraw.svg, .drawio, .tldr and .md
```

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
| `--from mermaid\|sql\|json\|dbml\|dot\|graphql` | what the input is; by default `.sql` is [SQL](#using-eel-with-sql), a folder is [SQL migrations](#using-eel-with-prisma-drizzle-and-migration-folders), `.dbml` is [DBML](#using-eel-with-dbml), `.dot` and `.gv` are [Graphviz DOT](#using-eel-with-graphviz-dot), `.graphql`, `.graphqls` and `.gql` are [GraphQL](#using-eel-with-graphql), `.json` (or stdin starting with `{`) a [graph](#not-just-tables), anything else Mermaid |
| `--theme NAME\|FILE.json` | a [theme](#themes): a preset (default `paper`) or a company theme file |
| `--fast` | one layout start and a short polish: about 3x quicker on big schemas, somewhat more crossings |
| `--scale N` | PNG zoom, default 2 (capped near 50 megapixels) |
| `--layout FILE` | pin table (or, for flowcharts, class and state diagrams, node) positions from a layout JSON, a previous SVG or an `.excalidraw` / `.excalidraw.svg` file |
| `--json FILE` | also write the layout as JSON |
| `--check` | print a JSON layout report (overlaps, edges through boxes, crossings) for ER, flowchart, DOT, class and state diagrams |

### Layout as data

Every SVG carries its own layout: `data-*` attributes on each table and relation, and a JSON block in `<metadata id="erd-layout">`. Edit the x/y of a table and feed it back with `--layout`; only positions are read, so a person, a script or a model can adjust a diagram and the routes are recomputed. `--check` tells you whether an edit made things worse. The same works through Excalidraw: write `ERD.excalidraw`, drag tables around, then `--layout ERD.excalidraw`.

**Flowchart, class and state diagrams** work the same way. `--layout FILE` pins the nodes it names (by their Mermaid id, as `{"nodes":[{"id":"A","x":10,"y":20}]}`, the top-left corner) and lays out the rest as usual; every edge that touches a moved node, or that would now run through a box, is routed again as right angles around the boxes, and subgraphs are refitted. `--json FILE` writes the layout (and the SVG then carries it in `<metadata id="eel-layout">`; without `--layout` or `--json` the SVG is unchanged). The `.excalidraw` files tag each node with `customData.eel.pin`, so dragging nodes in Excalidraw and passing the file back works. `--check` on a flowchart, class or state diagram reports boxes that overlap, edges drawn through a box, ends off their box, lines hugging a border, ports shared by two lines (ends within 10 px on one box), lines that run alongside each other, crossings, bends, and how much longer the edges are than the shortest line in the diagram's own style (straight for a flowchart, right-angled for class and state), counted on the lines as drawn. Re-routed lines keep the normal layout's look: straight where nothing is in the way, otherwise the shortest way round the other boxes, each end on the side facing its target, ends spread along the side, labels near the source; class and state diagrams draw them right-angled (the lines a drag leaves alone stay as the normal layout draws them). If a pin puts something left of or above the origin the whole drawing is shifted back by the same amount. In the WebAssembly build, `render_svg_with_layout(src, theme, layout)`, `to_excalidraw_with_layout(src, layout)` and `to_excalidraw_svg_with_layout(src, theme, layout)` take the layout as text (any of the above; "" pins nothing).

**Opening it in other tools.** Pick the format by the extension of `-o`:

| format | opens in | notes |
|---|---|---|
| `.svg` | browsers, Figma, Inkscape, Illustrator, Canva, Miro and most others | text stays text; carries its own layout |
| `.png` | anywhere | 2x by default (`--scale`) |
| `.excalidraw` | [Excalidraw](https://excalidraw.com) | tables are groups and relations are arrows bound to them, so dragging a table drags its lines; round-trips with `--layout` |
| `.excalidraw.svg` | GitHub Markdown and browsers (as an image); [excalidraw.com](https://excalidraw.com), the VS Code and Obsidian Excalidraw tools (as the editable drawing) | eel's normal SVG with the `.excalidraw` scene embedded the way Excalidraw's own "embed scene" export does; ER, flowchart, class and state diagrams, other types are refused |
| `.drawio` | [draw.io / diagrams.net](https://app.diagrams.net), Confluence, VS Code, and tools that import its files | each table is one container with a cell per row and column; relations use draw.io's own ER arrow heads. Export only, no `--layout` round trip yet |
| `.tldr` | [tldraw](https://tldraw.com) | each table is a group; relations are arrows following the routed path, bound to their tables at both ends. Colours are the nearest of tldraw's 13 and the heads are tldraw's (`bar`, `dot`, `inverted`), not crow's feet; the exact cardinality is in each arrow's `meta`. Export only. Written for tldraw 5.7's schema, which older versions migrate |
| `.md` | GitHub, GitLab and other Markdown viewers that draw Mermaid | Mermaid input only, of any type: its text in a code block, not checked for syntax errors. The viewer draws it, so `--theme`, `--layout` and the other drawing options do nothing |

![flowchart sample](docs/images/sample-flow.excalidraw.svg)

The picture above is a `.excalidraw.svg` ([download](docs/images/sample-flow.excalidraw.svg), then drop it on excalidraw.com to edit it).

The `.drawio` output was checked by rendering it with draw.io's own viewer, and every file in the test corpus is checked for unique ids and resolved references. It has not been opened in the draw.io desktop app, Confluence or Lucidchart. The `.tldr` output is checked with tldraw's own schema (`scripts/validate_tldraw.mjs`, which needs `npm i tldraw`) and was rendered in tldraw itself.

### Not just tables

`eel graph.json -o graph.svg` draws any boxes-and-arrows graph. See [docs/NOTES.md](docs/NOTES.md#generic-box-and-edge-input) for the format.

## Using eel from an AI agent

For requests such as "draw my schema", "diagram this migrations folder" or "turn this GraphQL schema into an ERD". If `eel` is not installed, use `npx -y @keonik/eel` in its place.

| the user has | run |
|---|---|
| a migrations folder | `eel path/to/migrations -o erd.svg` |
| a `.sql` schema file or dump | `eel schema.sql -o erd.svg` |
| Drizzle schema, no migrations | `npx drizzle-kit export \| eel - --from sql -o erd.svg` |
| Prisma schema, no migrations (`prisma db push`) | `prisma migrate diff`, [piped into eel](#using-eel-with-prisma-drizzle-and-migration-folders) |
| `.graphql`, `.graphqls`, `.gql` | `eel schema.graphql -o erd.svg` |
| `.dbml` | `eel schema.dbml -o erd.svg` |
| `.dot`, `.gv` | `eel deps.dot -o deps.svg` |
| Mermaid text (`.mmd`) | `eel diagram.mmd -o diagram.svg` |
| nothing in these formats, only boxes and arrows | write [graph JSON](#not-just-tables), then `eel graph.json -o graph.svg` |

On standard input (`-`), pass `--from sql`, `dbml`, `graphql` or `dot`.

- **Read the output.** A failure exits non-zero with the reason on standard error. On success, pass on any `note:` or `warning:` line, for example a referenced table that was not defined and is drawn empty.
- **Check the layout** with `--check` and `-o x.svg`. The report goes to standard output and the exit status stays 0 whatever it finds, so read `overlaps`, plus `through_tables` (ER) or `through_boxes` (flowchart, DOT, class, state). Other diagram types print no report.
- **If the viewer draws Mermaid itself** (a GitHub README or PR) and the input is Mermaid, `-o diagram.md` writes the fenced block. It does not parse the diagram, so render an `.svg` first. SQL, migrations, DBML, GraphQL, DOT and JSON cannot be written as `.md`: use the `.svg`.
- **Use a listed extension.** For an ER diagram, an unknown one such as `.pdf` gets SVG text.

Tell the user about these instead of working around them:

| what you see | what it means |
|---|---|
| `DBML architecture diagrams (diagram_type: arch) are not supported` | the file describes servers, not tables; do not rewrite it as tables |
| `` `use` imports are not supported `` | the DBML needs a second file; do not drop the line |
| views, functions or triggers are missing, with no message | eel does not draw them from SQL or migrations |
| `no .sql migrations found` | no SQL to replay: `prisma db push` (use `prisma migrate diff`) or migrations written in code |
| tables or columns added by code migrations are missing | only SQL is replayed, not JavaScript or Ruby, nor SQL built as a string inside a function |
| `` `model` diagrams are not supported yet `` | you passed `schema.prisma`, which eel does not read; use `prisma migrate diff` |

## Using eel with Graphviz DOT

```sh
eel deps.dot -o deps.svg
terraform graph | eel - --from dot -o infra.svg
```

A `.dot` or `.gv` file, or any input with `--from dot`, is parsed as Graphviz's DOT language and laid out by eel's own flowchart layout, not by Graphviz's, so the picture differs from `dot`'s. Output is SVG, PNG, `.excalidraw`, `.excalidraw.svg`, `.drawio` or `.tldr`.

| in the DOT | in the drawing |
|---|---|
| `digraph`, `graph`, `strict` | arrows or plain lines; `strict` merges repeated edges |
| `rankdir` | the direction of the layout |
| `shape`, `style`, `color`, `fillcolor`, `fontcolor`, `penwidth` | eel's nearest shape and style; X11 colour names SVG lacks fall back to the closest base name or the theme's colour |
| `record` and `Mrecord` labels | one line per field; the field grid is not drawn |
| HTML-like labels | their text, one line per row |
| `subgraph cluster…` | a box around its nodes; `lhead` and `ltail` with `compound=true` |
| `dir`, `arrowhead`, `arrowtail`, `minlen` | arrow ends (arrow, circle, cross or none) and minimum edge length |
| `rank=same` and the other rank constraints | not applied, with a note |
| ports, `constraint`, `headlabel`, `taillabel`, positions and sizes | ignored |

Only the first graph of a file is drawn. The parser is checked against Graphviz 14.1.2 on its own test files: see [`tests/conformance_dot.rs`](tests/conformance_dot.rs).

## Using eel with GraphQL

```sh
eel schema.graphql -o schema.svg
```

A `.graphql`, `.graphqls` or `.gql` file, or any input with `--from graphql`, is read as GraphQL's schema definition language and drawn as an ER diagram, in any output format except `.md`:

| in the schema | in the diagram |
|---|---|
| `type`, `interface`, `input`, `union` | a table; all but `type` are labelled with their kind |
| a field | a row with its type, name and the first line of its description |
| a field whose type is drawn | a relation: `T!` exactly one, `T` zero or one, any list zero or more. Fields of one kind between the same two types share a line |
| `implements`, union members | dashed arrows |
| `enum` | its values beside the fields that use it |
| `extend` | merged into the type, or drawn on its own when the type is defined elsewhere |
| scalars, arguments, directives, queries, mutations and fragments | not drawn |

The parser accepts and rejects what `graphql-js` 17.1.0's `parse` does and builds the same syntax tree on the sources of its 141 lexer and parser tests; see [`tests/conformance_graphql.rs`](tests/conformance_graphql.rs). Documents nested more than 500 deep are refused.

Large schemas are slow: around 500 types take a few seconds and around 950 about 10 s, and GitHub's full public schema (1,585 types) takes about two minutes.

## Using eel with SQL

```sh
eel schema.sql -o ERD.svg
pg_dump --schema-only mydb | eel - --from sql -o ERD.svg
mysqldump --no-data mydb    | eel - --from sql -o ERD.svg
sqlite3 app.db .schema      | eel - --from sql -o ERD.svg
```

![the Pagila sample database, drawn from its pg_dump](docs/images/sql-pagila.png)

PostgreSQL, MySQL/MariaDB and SQLite schemas are read, hand-written or dumped. The diagram is the one the same tables would give as Mermaid `erDiagram` text, so every output format but `.md`, and `--theme`, `--layout` and `--check`, work as they do there.

| in the SQL | in the diagram |
|---|---|
| `CREATE TABLE` | a table with its columns and their types; `schema.table` only when two tables share a name (`public`, `dbo` and `main` count as no schema) |
| `CREATE UNIQUE INDEX` on plain columns | the same as `UNIQUE`; partial (`WHERE`) and expression indexes are skipped |
| `PRIMARY KEY`, `FOREIGN KEY`, `UNIQUE` on one column | `PK`, `FK`, `UK` marks. Inline, table-level, or added by `ALTER TABLE` |
| a foreign key whose columns are all `NOT NULL` or in the primary key | a relation from exactly one parent, labelled with the column names |
| any other foreign key | a relation from zero or one parent |
| a foreign key whose columns are unique (a primary key, `UNIQUE` set or unique index) | one-to-one, otherwise one-to-many |
| `CREATE TYPE … AS ENUM`, MySQL `enum(…)` and `set(…)` | the values in the column's comment, shortened when long |
| `COMMENT ON COLUMN`, MySQL `COMMENT '…'` | the column's comment |
| table partitions | not drawn; their foreign keys are drawn on the parent table |
| a referenced table the file does not define | an empty table, with a note |

Comments, `"x"`, `` `x` `` and `[x]` quoting, `COPY` data and MySQL's `DELIMITER` are understood. Everything else is skipped: other indexes, views, functions, triggers, `INSERT`, `GRANT` and `DEFAULT` values.

## Using eel with DBML

```sh
eel schema.dbml -o ERD.svg
```

A file ending in `.dbml`, or any input with `--from dbml`, is read as [DBML](https://dbml.dbdiagram.io), the language of dbdiagram.io, and drawn as an ER diagram in any output format except `.md`:

- Tables are named `schema.name` outside the `public` schema. Columns carry `PK`, `FK` and `UK`; a composite primary key marks each of its columns.
- Refs, inline or standalone, become relations with crow's feet for `1`, `0..1`, `0..*` and `*`, labelled with the ref's name or its child columns.
- A column's note is its comment; a column of an enum type without a note lists the enum's values.
- Table partials are expanded into the tables that inject them.
- Table groups, sticky notes, table notes and header colours are not drawn.

The parser is checked against `@dbml/core` 13.1.1's `dbmlv2` parser: it accepts and rejects the same input and reads the same model on all 1163 cases taken from DBML's own tests. `use` imports, which need a second file, are rejected, and so are DBML architecture diagrams (front matter `diagram_type: arch`), which describe servers rather than tables.

## Using eel with Prisma, Drizzle and migration folders

Give eel the folder your migrations live in. It replays them in order and draws the schema they end at, with no database.

```sh
eel prisma/migrations -o erd.svg
eel drizzle/ -o erd.svg
eel supabase/ -o erd.svg
```

| layout | order | left out |
|---|---|---|
| a `meta/_journal.json` (Drizzle) | the journal's `idx` | `.sql` files the journal does not list |
| `V1__x.sql`, `V2.1__y.sql` (Flyway) | version number, then `R__` files by description; the newest `B` baseline replaces the versions up to it | `U` undo scripts and other files |
| anything else: Prisma's `<timestamp>_name/migration.sql`, Supabase, golang-migrate, dbmate, Knex- or Rails-style timestamped files | file path, numbers compared as numbers | `*.down.sql`, `down.sql`, and everything under a `-- migrate:down`, `-- +goose Down` or `-- +migrate Down` line |

If the folder you name has a `migrations` folder inside, that is read, so `prisma/` and `supabase/` work and a seed script beside it is ignored. Folders called `meta`, `node_modules` or `target` and hidden ones are skipped.

On top of [what one SQL file can say](#using-eel-with-sql), the changes migrations make are applied: `ADD`, `DROP`, `RENAME`, `ALTER`, `MODIFY` and `CHANGE COLUMN`; `ADD`, `DROP` and `RENAME CONSTRAINT`, keys and indexes; `RENAME` and `DROP TABLE`; `CREATE`, `ALTER` and `DROP TYPE`; `DROP SCHEMA … CASCADE`. Only the schema is replayed: a change made by code (a Knex or Rails migration written in JavaScript or Ruby) or built as a string inside a function is not seen.

**Drizzle without migrations** (`drizzle-kit push`): export the schema your code declares and pipe it in.

```sh
npx drizzle-kit export | eel - --from sql -o erd.svg
```

**Prisma without migrations** (`prisma db push`), with Prisma 6:

```sh
npx prisma migrate diff --from-empty --to-schema-datamodel prisma/schema.prisma --script | eel - --from sql -o erd.svg
```

eel does not read `schema.prisma` itself. To draw a diagram on every `prisma generate`, use [prisma-erd-generator](https://github.com/keonik/prisma-erd-generator), which turns the schema into Mermaid ER text and can hand it to eel:

```prisma
generator erd {
  provider = "prisma-erd-generator"
  renderer = "eel"
  output   = "../docs/ERD.svg"
}
```

Install eel next to it with `npm i -D @keonik/eel` (or `cargo install eel`, or put a release binary on your PATH).

## How it compares

Cold process, one run per invocation, macOS arm64 (16 cores), SVG, median. The inputs are Mermaid `erDiagram` text generated from real open-source Prisma schemas (eel only reads the text); peak memory in brackets.

| schema | entities | mmdc (Chromium) | Mermaid 13 + resvg (Node) | eel |
|---|---|---|---|---|
| hoppscotch | 27 | 684 ms (657 MB) | 93 ms (81 MB) | 8 ms (3 MB) |
| rallly | 62 | 987 ms | 99 ms | 16 ms |
| cal.com | 148 | 1923 ms (997 MB) | 127 ms (123 MB) | 98 ms (4 MB) |
| trigger.dev | 164 | 2266 ms (1069 MB) | 145 ms (123 MB) | 135 ms (5 MB) |

With `--fast`, cal.com is 62 ms and trigger.dev 85 ms. Layout restarts run on separate threads, so the default mode is slower on machines with few cores. PNG is dominated by rasterising: 200 to 750 ms here, against 570 to 1400 ms for Mermaid 13 and 700 to 1970 ms for `mmdc`.

The layout is usually less tangled as well. On 8 real schemas it has fewer edge crossings than Mermaid 13's layout (10 to 88 percent fewer), with no edge passing through an unrelated table. Full tables, methodology and the things that did not work are in [docs/NOTES.md](docs/NOTES.md); the raw numbers are in `bench/`. These are numbers from one machine and one family of schemas (web-app SaaS), so treat them as a signal.

## Flowcharts

```sh
eel flow.mmd -o flow.svg          # `flowchart` / `graph`; also .png, .excalidraw, .drawio, .tldr
```

The type is read from the header, so the same command draws `erDiagram` and `flowchart`/`graph` text. Flowcharts use a layered (Sugiyama-style) layout written for speed: ranking, crossing minimisation, Brandes–Köpf coordinates, and subgraphs as contiguous blocks, in `LR`, `RL`, `TB` and `BT`. The parser is a port of Mermaid's own flowchart grammar and builds the same model as Mermaid 13 on all 1,209 cases of its test corpus (`tests/conformance_flowchart.rs`). Drawn: every classic shape and most of the `@{ shape: ... }` names, solid, thick, dotted and invisible links, arrow, circle and cross heads at either end, link labels, subgraphs (nested, with titles, and links to them), and `style`, `classDef`, `class`, `:::` and `linkStyle` for fill, stroke, stroke-width, color and dash. Not yet drawn: icons, images and click handlers, shapes with no drawing here (they fall back to a rectangle), `direction` inside a subgraph, and `config` in front matter. Excalidraw, draw.io and tldraw files hold the flowchart as the tool's own shapes with arrows bound to them; the Excalidraw ones round-trip with `--layout` (see [Layout as data](#layout-as-data)); draw.io and tldraw are export only.

Cold process, SVG, one run per invocation (`python3 bench/flow_bench.py`, macOS arm64, 16 cores), against Mermaid 13 in Node:

| nodes | eel | Mermaid 13 |
|---|---|---|
| 50 | 2 ms | 85 ms |
| 200 | 3 ms | 95 ms |
| 1,000 | 8 to 12 ms | 139 to 175 ms |

Most of Mermaid's time at small sizes is Node and library startup; in process, Mermaid 13 takes about 53 ms for the 1,000-node random graph where eel's parse, layout and drawing together take about 12 ms. On the same kind of graph with 5,000 nodes eel takes about 40 ms in all (25 ms of it layout) and with 20,000 about 280 ms; the cost there is the dummy nodes that long edges need. Layout quality is within a few percent of Mermaid's on plain graphs; with subgraphs it now has about as many crossings as Mermaid or fewer, and about half the area and 0.5 to 0.6 times the edge length (see `docs/NOTES.md`).

## Class and state diagrams

```sh
eel classes.mmd -o classes.svg    # classDiagram; also .png, .excalidraw, .drawio and .tldr
eel states.mmd -o states.svg      # stateDiagram / stateDiagram-v2; also .png, .excalidraw, .drawio and .tldr
```

Both parsers are ports of Mermaid 13's own and build the same model on every case of its corpus (830 class, 445 state; `tests/conformance_class.rs`, `tests/conformance_state.rs`), with differential fuzzing against Mermaid finding no differences. Both use the layered layout.

- **Class:** boxes with annotation, generics, attribute and method compartments, visibility, static and abstract members; every relation with Mermaid's markers (inheritance, composition, aggregation, association, dependency, realization, links, lollipop), labels and cardinalities; notes; nested namespaces; `direction`; `classDef`, `style`, `cssClass`, `:::`.
- **State:** states with descriptions, `[*]` start and end, nested composite states with title bars, concurrent regions, fork/join, choice, notes, labelled transitions (into and out of composites too), styles.
- **Not yet:** `direction` inside a composite state (it follows the diagram's); links, callbacks and tooltips are not drawn for classes.

Cold process, SVG, generated diagrams, against Mermaid 13 in Node (`bench/class_bench.py`, `bench/state_bench.py`):

| size | class: eel / Mermaid | state: eel / Mermaid |
|---|---|---|
| 20 | 3 / 91 ms | 2 / 79 ms |
| 100 | 4 / 121 ms | 3 / 84 ms |
| 500 | 17 / 202 ms | 6 / 119 ms |
| 2,000 | 53 / 384 ms | 19 / 180 ms |

The 2,000 rows were measured after a layout speed-up, the smaller rows before it. In process and warm, Mermaid 13 takes about 32 ms for the 2,000-state machine; eel takes about 19 ms including process start.

## Themes

Six presets, plus Mermaid 13's four (`default`, `forest`, `dark`, `neutral`) so existing diagrams keep their look:

| | | |
|---|---|---|
| **paper** (default): white cards, slate ink, a colour per table | **midnight**: deep navy, raised cards, bright accents | **blueprint**: drafting blue, white linework |
| ![paper](docs/images/themes/er-paper.png) | ![midnight](docs/images/themes/er-midnight.png) | ![blueprint](docs/images/themes/er-blueprint.png) |
| **sage**: warm paper, botanical greens and clays | **ember**: cream, tangerine outlines, sunset accents | **mono**: black on white, for print and diffs |
| ![sage](docs/images/themes/er-sage.png) | ![ember](docs/images/themes/er-ember.png) | ![mono](docs/images/themes/er-mono.png) |

Every diagram type uses the same theme, so an ERD, a flowchart and a state machine in one doc match.

### Your company's theme

A theme file is a Mermaid config: `theme` plus `themeVariables`, under the names Mermaid uses (`primaryColor`, `primaryTextColor`, `primaryBorderColor`, `lineColor`, `background`, `textColor`, `edgeLabelBackground`, `clusterBkg`, `clusterBorder`, `noteBkgColor`, `attributeBackgroundColorOdd`/`Even`, `fontFamily`, …). A `config.json` you already hand to `mmdc -c` works as is. Two additions:

- `tokens`: CSS files (`--brand-600: #…`) or design-token JSON (W3C / Style Dictionary, `{"color": {"brand": {"$value": "#…"}}}`) to read. Any variable can then be `var(--brand-600)`, `var(--x, #fallback)` or `{color.brand}`, so diagrams follow the design system instead of copying hex codes out of it.
- `accents`: a list of colours dealt out to ER tables and class boxes in diagram order (`"none"` for one colour throughout).

[`examples/themes/brand/`](examples/themes/brand) is a full example for a fictional company, Halyard: its `tokens.css` is the stylesheet the web app would import, and `eel-theme.json` maps it onto diagrams:

```json
{
  "theme": "base",
  "tokens": "tokens.css",
  "themeVariables": {
    "fontFamily": "Inter",
    "background": "var(--surface-page)",
    "textColor": "var(--text-primary)",
    "primaryColor": "var(--brand-primary)",
    "primaryTextColor": "var(--halyard-white)",
    "lineColor": "var(--text-muted)",
    "clusterBkg": "var(--surface-sunken)",
    "accents": ["var(--halyard-navy-700)", "var(--halyard-coral-500)", "var(--halyard-teal-500)"]
  }
}
```

```sh
eel flow.mmd -o flow.svg --theme examples/themes/brand/eel-theme.json
```

![Halyard flowchart](docs/images/themes/halyard-flow.png)

| | |
|---|---|
| ![Halyard ERD](docs/images/themes/halyard-er.png) | ![Halyard class diagram](docs/images/themes/halyard-class.png) |

What a theme leaves out is derived from what it sets: `{"theme": "base", "themeVariables": {"primaryColor": "#0057ff"}}` alone gives bold blue nodes with white text, matching borders, tinted tables and clusters, and slate lines. Derived colours are checked against WCAG contrast (7:1 for text in tables, 4.5:1 elsewhere) and darkened or lightened until they pass; colours you set are used exactly. `fontFamily` goes into the SVG with Arimo as the fallback; text is measured with Arimo, so a much wider font can crowd its box.

A diagram can still choose for itself, as in Mermaid: its front matter `config` or a `%%{init: {"theme": "midnight", "themeVariables": {...}}}%%` directive applies on top of `--theme`.

## Every diagram type

Each type is a port of Mermaid 13's own grammar and model builder, checked against Mermaid's parser on its test corpus and on differential fuzzing (accept/reject and the model must match), and drawn in the same geometry. Where a picture is approximated, the command prints a note.

| group | types |
|---|---|
| data and code | erDiagram, classDiagram, stateDiagram, requirementDiagram, C4 (Context, Container, Component, Dynamic, Deployment) and c4-beta, architecture, block, packet, json, yaml, usecase |
| flows and time | flowchart, sequenceDiagram, gantt, gitGraph, journey, timeline, kanban, eventmodeling, agentflow, sankey, zenuml |
| charts | pie, quadrantChart, xychart, radar |
| trees and maps | mindmap, treemap, treeView, ishikawa, wardley, venn, cynefin, railroad |
| other | info |

Known gaps are in each module's docs: markdown inside labels is drawn as plain text, icon packs are not bundled, and gantt dates are UTC only.

## Limits

- SQL, DBML, GraphQL, DOT and JSON input are command line only for now: the string and WebAssembly API take Mermaid text.
- The Mermaid parser is a port of Mermaid's own ER grammar. It builds the same model as Mermaid 13's parser on all 861 cases of Mermaid's test corpus (accepting and rejecting the same text), and on about 33,000 mutated inputs, except that front matter is not validated as YAML: it reads only `title`. It draws everything Mermaid's ER diagrams contain except what is listed here.
- Drawn: entities, aliases, attributes with `PK`, `FK`, `UK` keys and comments, every cardinality and line form, relationship labels, and the `fill`, `stroke`, `stroke-width` and `color` of `classDef`, `class`, `style` and `:::`. Read but not drawn (the command says so): `direction` (the layout has no direction), subgraph grouping (tables are drawn ungrouped; relations to a subgraph are skipped), the front matter `title`, `accTitle`/`accDescr`, other style properties, and `config` other than `theme` and `themeVariables`.
- No PDF. Of Mermaid's config, only `theme` and `themeVariables` are read (`fontSize` is ignored).
- The layout ignores edge direction, so it is not a layered top-down layout. On diagrams up to 60 relations the layout leaves room for each relation's label; bigger ones do not, so labels there can sit on a table's edge.
- Tested on macOS locally; CI builds and smoke-tests Linux and Windows.

## Development

```sh
cargo test --release                  # unit tests, and the conformance tests below
cargo build --release
# bench/bench.py reads Mermaid ER text from schemas/*.mmd (not committed; generate them with prisma-erd-generator's .mmd output)
```

**Conformance.** `tests/conformance.rs` parses every case in `tests/corpus/er.json` and compares the result with what Mermaid 13's own parser built for it; `tests/render_corpus.rs` draws every accepted case and fails on an overlap or an edge through a table. For more than the corpus, `scripts/fuzz_parity.sh` mutates the corpus and compares against a live Mermaid install (see `tests/corpus/NOTICE.md`).

The Mermaid 13 comparison lives in the [prisma-erd-generator](https://github.com/keonik/prisma-erd-generator) `mermaid-v13` renderer ([#349](https://github.com/keonik/prisma-erd-generator/pull/349), tracked in [#348](https://github.com/keonik/prisma-erd-generator/issues/348)).

**Contributing.** Pull requests are squash-merged and the PR title becomes the commit message and the release note, so it must be a [Conventional Commit](https://www.conventionalcommits.org/) (`feat: …`, `fix(er): …`, `feat!: …`); a check enforces it.

MIT. The bundled Arimo font is under the SIL Open Font License (`assets/Arimo-OFL.txt`).
