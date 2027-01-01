# Inputs

What eel reads, and what it draws from each. Examples at size are in the [gallery](gallery.md); what differs from other renderers is in [quality](quality.md).

## Mermaid

Any [Mermaid 13 diagram type](mermaid-types.md): the type is read from the header.

### ER diagrams

Drawn: entities, aliases, attributes with `PK`, `FK`, `UK` keys and comments, every cardinality and line form, relationship labels, and the `fill`, `stroke`, `stroke-width` and `color` of `classDef`, `class`, `style` and `:::`. The parser builds the same model as Mermaid 13's on all 861 cases of Mermaid's test corpus, and on about 33,000 mutated inputs, except that front matter is not validated as YAML: it reads only `title`. What is not drawn is in [quality](quality.md#er-diagrams-from-any-input).

### Flowcharts

```sh
eel flow.mmd -o flow.svg          # `flowchart` / `graph`; also .png, .excalidraw, .drawio, .tldr
```

The type is read from the header, so the same command draws `erDiagram` and `flowchart`/`graph` text. Flowcharts use a layered (Sugiyama-style) layout written for speed: ranking, crossing minimisation, Brandes–Köpf coordinates, and subgraphs as contiguous blocks, in `LR`, `RL`, `TB` and `BT`. The parser is a port of Mermaid's own flowchart grammar and builds the same model as Mermaid 13 on all 1,209 cases of its test corpus (`tests/conformance_flowchart.rs`). Drawn: every classic shape and most of the `@{ shape: ... }` names, solid, thick, dotted and invisible links, arrow, circle and cross heads at either end, link labels, subgraphs (nested, with titles, and links to them), and `style`, `classDef`, `class`, `:::` and `linkStyle` for fill, stroke, stroke-width, color and dash. Not yet drawn: icons, images and click handlers, shapes with no drawing here (they fall back to a rectangle), `direction` inside a subgraph, and `config` in front matter. Excalidraw, draw.io and tldraw files hold the flowchart as the tool's own shapes with arrows bound to them; the Excalidraw ones round-trip with `--layout` (see [Layout as data](outputs.md#layout-as-data)); draw.io and tldraw are export only. `--lines` and Mermaid's `curve` settings choose the [shape of the lines](lines.md).

### Class and state diagrams

```sh
eel classes.mmd -o classes.svg    # classDiagram; also .png, .excalidraw, .drawio and .tldr
eel states.mmd -o states.svg      # stateDiagram / stateDiagram-v2; also .png, .excalidraw, .drawio and .tldr
```

Both parsers are ports of Mermaid 13's own and build the same model on every case of its corpus (830 class, 445 state; `tests/conformance_class.rs`, `tests/conformance_state.rs`), with differential fuzzing against Mermaid finding no differences. Both use the layered layout.

- **Class:** boxes with annotation, generics, attribute and method compartments, visibility, static and abstract members; every relation with Mermaid's markers (inheritance, composition, aggregation, association, dependency, realization, links, lollipop), labels and cardinalities; notes; nested namespaces; `direction`; `classDef`, `style`, `cssClass`, `:::`.
- **State:** states with descriptions, `[*]` start and end, nested composite states with title bars, concurrent regions, fork/join, choice, notes, labelled transitions (into and out of composites too), styles.
- **Not yet:** `direction` inside a composite state (it follows the diagram's); links, callbacks and tooltips are not drawn for classes.

## SQL schemas and dumps

```sh
eel schema.sql -o ERD.svg
pg_dump --schema-only mydb | eel - --from sql -o ERD.svg
mysqldump --no-data mydb    | eel - --from sql -o ERD.svg
sqlite3 app.db .schema      | eel - --from sql -o ERD.svg
```

![the Pagila sample database, drawn from its pg_dump](images/sql-pagila.png)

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

## Migration folders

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

On top of [what one SQL file can say](#sql-schemas-and-dumps), the changes migrations make are applied: `ADD`, `DROP`, `RENAME`, `ALTER`, `MODIFY` and `CHANGE COLUMN`; `ADD`, `DROP` and `RENAME CONSTRAINT`, keys and indexes; `RENAME` and `DROP TABLE`; `CREATE`, `ALTER` and `DROP TYPE`; `DROP SCHEMA … CASCADE`. Only the schema is replayed: a change made by code (a Knex or Rails migration written in JavaScript or Ruby) or built as a string inside a function is not seen.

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

## DBML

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

## GraphQL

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

The parser accepts and rejects what `graphql-js` 17.1.0's `parse` does and builds the same syntax tree on the sources of its 141 lexer and parser tests; see [`tests/conformance_graphql.rs`](../tests/conformance_graphql.rs). Documents nested more than 500 deep are refused.

Large schemas are slow: around 500 types take a few seconds and around 950 about 10 s, and GitHub's full public schema (1,585 types) takes about two minutes.

## Graphviz DOT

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

Only the first graph of a file is drawn. The parser is checked against Graphviz 14.1.2 on its own test files: see [`tests/conformance_dot.rs`](../tests/conformance_dot.rs).

## JSON graphs

`eel graph.json -o graph.svg` draws any boxes-and-arrows graph. See [NOTES.md](NOTES.md#generic-box-and-edge-input) for the format.
