# Gallery

Real public projects, pinned to a commit, drawn by eel 0.8.0. Regenerate everything with [`bench/gallery/`](../bench/gallery/README.md). Times and memory are in [benchmarks](benchmarks.md); where the pictures fall short is in [quality](quality.md). Big diagrams are scaled down to fit here, so run the command to read them.

[Migrations](#migration-folders) · [SQL](#sql-schemas-and-dumps) · [DBML](#dbml) · [GraphQL](#graphql) · [DOT](#graphviz-dot) · [JSON](#json-graphs) · [Mermaid](#mermaid) · [every Mermaid type](mermaid-types.md)

## Migration folders

### documenso: Prisma migrations

```sh
eel packages/prisma/migrations -o erd.svg
```

Source: [documenso/documenso @ `1af8027`](https://github.com/documenso/documenso/blob/1af80278910157ec04783552cfeafd2ce017fbad/packages/prisma/migrations). Drawn: 58 entities, 73 relations; `--check` counts 20 crossings.

174 migration files replayed with no database.

[Open the SVG at full size](images/gallery/documenso-migrations.svg).

![documenso: Prisma migrations](images/gallery/documenso-migrations.png)

### cal.com: Prisma migrations

```sh
eel packages/prisma/migrations -o erd.svg
```

Source: [calcom/cal.com @ `ae027bb`](https://github.com/calcom/cal.com/blob/ae027bb70e694e2d2c44569f398d6cbcee0389b1/packages/prisma/migrations). Drawn: 102 entities, 179 relations; `--check` counts 364 crossings.

595 migration files. At this size it is a map to zoom into, not a poster to read.

[Open the SVG at full size](images/gallery/calcom-migrations.svg).

![cal.com: Prisma migrations](images/gallery/calcom-migrations.png)

### openstatus: Drizzle migrations

```sh
eel packages/db/drizzle -o erd.svg
```

Source: [openstatusHQ/openstatus @ `705729f`](https://github.com/openstatusHQ/openstatus/blob/705729fb6278f25c3e3d457abef384975a259e70/packages/db/drizzle). Drawn: 75 entities, 137 relations; `--check` counts 181 crossings.

The journal in `meta/` sets the order.

[Open the SVG at full size](images/gallery/openstatus-migrations.svg).

![openstatus: Drizzle migrations](images/gallery/openstatus-migrations.png)

### Mattermost: golang-migrate files

```sh
eel server/channels/db/migrations/postgres -o erd.svg
```

Source: [mattermost/mattermost @ `9af3ac3`](https://github.com/mattermost/mattermost/blob/9af3ac39243bc34db1b46cc40e199031cba0856a/server/channels/db/migrations/postgres). Drawn: 89 entities, 4 relations; `--check` counts 0 crossings.

Mattermost declares very few foreign keys, so there are very few lines. eel does not guess relations from column names.

![Mattermost: golang-migrate files](images/gallery/mattermost-migrations.png)

### Vaultwarden: Diesel migrations (SQLite)

```sh
eel migrations/sqlite -o erd.svg
```

Source: [dani-garcia/vaultwarden @ `7a10c27`](https://github.com/dani-garcia/vaultwarden/blob/7a10c27a9591567906f90071b7bf0f6370a3a64f/migrations/sqlite). Drawn: 31 entities, 36 relations; `--check` counts 2 crossings.

The `down.sql` files are left out.

![Vaultwarden: Diesel migrations (SQLite)](images/gallery/vaultwarden-migrations.png)

## SQL schemas and dumps

### MusicBrainz: PostgreSQL, 371 tables

```sh
cat CreateTables.sql CreatePrimaryKeys.sql CreateFKConstraints.sql | eel - --from sql -o erd.svg
```

Source: [metabrainz/musicbrainz-server @ `4ce1fbd`](https://github.com/metabrainz/musicbrainz-server/blob/4ce1fbd44e5c35a605a66fb9063833d5cff817b7/admin/sql/CreateTables.sql). Drawn: 371 entities, 764 relations; `--check` counts 19,605 crossings.

The weak case: with this many foreign keys the lines are a hairball. It is a fair picture of the coupling and not a usable reference.

![MusicBrainz: PostgreSQL, 371 tables](images/gallery/musicbrainz-postgres.png)

### Discourse: a pg_dump structure.sql

```sh
eel db/structure.sql -o erd.svg
```

Source: [discourse/discourse @ `0251c03`](https://github.com/discourse/discourse/blob/0251c030af58829c98771eb4434427f2b7f71fde/db/structure.sql). Drawn: 417 entities, 35 relations; `--check` counts 0 crossings.

A Rails app with few declared foreign keys: most of the 417 tables stand alone.

![Discourse: a pg_dump structure.sql](images/gallery/discourse-postgres.png)

### Sakila: MySQL

```sh
eel mysql-sakila-schema.sql -o erd.svg
```

Source: [jOOQ/sakila @ `e089a5b`](https://github.com/jOOQ/sakila/blob/e089a5b1ec9af0df7a9c6a5d47d49fa1736a4e84/mysql-sakila-db/mysql-sakila-schema.sql). Drawn: 16 entities, 22 relations; `--check` counts 2 crossings.

The MySQL sample database.

![Sakila: MySQL](images/gallery/sakila-mysql.png)

### Chinook: SQLite

```sh
eel Chinook_Sqlite.sql -o erd.svg
```

Source: [lerocha/chinook-database @ `7f67772`](https://github.com/lerocha/chinook-database/blob/7f67772503d71ba90f19283c38e93923addb43fa/ChinookDatabase/DataSources/Chinook_Sqlite.sql). Drawn: 11 entities, 11 relations; `--check` counts 0 crossings.

A small sample database; its `INSERT` statements are skipped.

![Chinook: SQLite](images/gallery/chinook-sqlite.png)

## DBML

### Refactor platform: eel and dbml-renderer

```sh
eel refactor_platform_rs.dbml -o erd.svg
```

Source: [refactor-group/refactor-platform-rs @ `23530ea`](https://github.com/refactor-group/refactor-platform-rs/blob/23530ea319e0a4e228f2500218b2d6d532b5a4e7/docs/db/refactor_platform_rs.dbml). Drawn: 27 entities, 45 relations; `--check` counts 12 crossings.

dbml-renderer lays tables out left to right with curved lines and draws enums as boxes. eel lists enum values in column comments and draws straight lines.

![Refactor platform: eel and dbml-renderer](images/gallery/refactor-platform-dbml.png)

### PeopleDepot: 55 tables

```sh
eel schema.dbml -o erd.svg
```

Source: [hackforla/peopledepot @ `aea20da`](https://github.com/hackforla/peopledepot/blob/aea20dafda3169e9333a7fd1baed60db98642f85/schema.dbml). Drawn: 55 entities, 79 relations; `--check` counts 20 crossings.

dbml-renderer 1.0.31 stops with a parse error on this file.

![PeopleDepot: 55 tables](images/gallery/peopledepot-dbml.png)

## GraphQL

### Sourcegraph: the public GraphQL schema

```sh
eel schema.graphql -o schema.svg
```

Source: [sourcegraph/sourcegraph-public-snapshot @ `c864f15`](https://github.com/sourcegraph/sourcegraph-public-snapshot/blob/c864f15af264f0f456a6d8a83290b5c940715349/cmd/frontend/graphqlbackend/schema.graphql). Drawn: 273 entities, 507 relations; `--check` counts 4,374 crossings.

273 boxes: useful for searching in a zoomable viewer, too dense to read whole. eel has no option to draw only part of a schema.

![Sourcegraph: the public GraphQL schema](images/gallery/sourcegraph-graphql.png)

## Graphviz DOT

eel reads DOT and lays it out itself, so these are not the pictures `dot` draws.

### Unix family tree

```sh
eel unix.gv -o unix.svg
```

Source: [graphviz/graphviz @ `26e85fc`](https://gitlab.com/graphviz/graphviz/-/blob/26e85fcc578400319fe0cd0235bea5d25b897580/graphs/directed/unix.gv). Drawn: 41 nodes, 49 edges; `--check` counts 6 crossings.

Close in content; `dot` is more compact.

![Unix family tree](images/gallery/graphviz-unix-dot.png)

### World dynamics model

```sh
eel world.gv -o world.svg
```

Source: [graphviz/graphviz @ `26e85fc`](https://gitlab.com/graphviz/graphviz/-/blob/26e85fcc578400319fe0cd0235bea5d25b897580/graphs/directed/world.gv). Drawn: 48 nodes, 69 edges; `--check` counts 90 crossings.

`dot` is clearly better here: the file relies on `rank=same`, which eel does not apply.

![World dynamics model](images/gallery/graphviz-world-dot.png)

## JSON graphs

### cal.com: workspace package dependencies

```sh
eel workspace.json -o deps.svg
```

Source: [calcom/cal.com @ `ae027bb`](https://github.com/calcom/cal.com/blob/ae027bb70e694e2d2c44569f398d6cbcee0389b1/package.json). Drawn: 114 entities, 282 relations; `--check` counts 2,702 crossings.

The graph JSON is written from the monorepo's `package.json` files by `bench/gallery/prepare.py`. A few packages that everything depends on make most of the tangle.

![cal.com: workspace package dependencies](images/gallery/calcom-workspace-json.png)

## Mermaid

Left: eel with `--theme default`. Right: Mermaid 13.0.0 in Chromium.

### cal.com schema as `erDiagram`

```sh
eel calcom-er.mmd --theme default -o erd.svg
```

Source: [calcom/cal.com @ `ae027bb`](https://github.com/calcom/cal.com/blob/ae027bb70e694e2d2c44569f398d6cbcee0389b1/packages/prisma/schema.prisma). Drawn: 100 entities, 177 relations; `--check` counts 372 crossings.

eel packs the tables far tighter. Mermaid routes lines at right angles; eel draws them straight.

![cal.com schema as `erDiagram`](images/gallery/calcom-er.png)

### documenso schema as `erDiagram`

```sh
eel documenso-er.mmd --theme default -o erd.svg
```

Source: [documenso/documenso @ `1af8027`](https://github.com/documenso/documenso/blob/1af80278910157ec04783552cfeafd2ce017fbad/packages/prisma/schema.prisma). Drawn: 58 entities, 73 relations; `--check` counts 15 crossings.

The same comparison at 58 tables.

![documenso schema as `erDiagram`](images/gallery/documenso-er.png)

### GitLab architecture: flowchart

```sh
eel diagram.mmd --theme default -o diagram.svg
```

Source: [gitlabhq/gitlabhq @ `d7b9a61`](https://github.com/gitlabhq/gitlabhq/blob/d7b9a6176ab4e279465ba3ee09922cde2b74de47/doc/development/architecture.md). Drawn: 40 nodes, 84 edges; `--check` counts 306 crossings.

Both are hard to follow. eel is more compact with bending lines; Mermaid keeps them at right angles.

![GitLab architecture: flowchart](images/gallery/gitlab-flowchart.png)

### GitLab diff loading: sequenceDiagram

```sh
eel diagram.mmd --theme default -o diagram.svg
```

Source: [gitlabhq/gitlabhq @ `d7b9a61`](https://github.com/gitlabhq/gitlabhq/blob/d7b9a6176ab4e279465ba3ee09922cde2b74de47/doc/development/merge_request_concepts/diffs/development.md).

Nearly the same picture.

![GitLab diff loading: sequenceDiagram](images/gallery/gitlab-sequence.png)

### GitLab Debian packages: erDiagram

```sh
eel diagram.mmd --theme default -o diagram.svg
```

Source: [gitlabhq/gitlabhq @ `d7b9a61`](https://github.com/gitlabhq/gitlabhq/blob/d7b9a6176ab4e279465ba3ee09922cde2b74de47/doc/development/packages/structure.md). Drawn: 16 entities, 20 relations; `--check` counts 2 crossings.

Different layouts of the same 16 entities.

![GitLab Debian packages: erDiagram](images/gallery/gitlab-er.png)

### GitLab wikis: classDiagram

```sh
eel diagram.mmd --theme default -o diagram.svg
```

Source: [gitlabhq/gitlabhq @ `d7b9a61`](https://github.com/gitlabhq/gitlabhq/blob/d7b9a6176ab4e279465ba3ee09922cde2b74de47/doc/development/wikis.md). Drawn: class; `--check` counts 0 crossings.

Same structure.

![GitLab wikis: classDiagram](images/gallery/gitlab-class.png)

### GitLab contribution mapping: stateDiagram

```sh
eel diagram.mmd --theme default -o diagram.svg
```

Source: [gitlabhq/gitlabhq @ `d7b9a61`](https://github.com/gitlabhq/gitlabhq/blob/d7b9a6176ab4e279465ba3ee09922cde2b74de47/doc/development/user_contribution_mapping.md). Drawn: state; `--check` counts 1 crossings.

Same structure.

![GitLab contribution mapping: stateDiagram](images/gallery/gitlab-state.png)

### GitLab multi-version deploys: gantt

```sh
eel diagram.mmd --theme default -o diagram.svg
```

Source: [gitlabhq/gitlabhq @ `d7b9a61`](https://github.com/gitlabhq/gitlabhq/blob/d7b9a6176ab4e279465ba3ee09922cde2b74de47/doc/development/multi_version_compatibility.md).

Nearly the same picture.

![GitLab multi-version deploys: gantt](images/gallery/gitlab-gantt.png)

### GitLab branching: gitGraph

```sh
eel diagram.mmd --theme default -o diagram.svg
```

Source: [gitlabhq/gitlabhq @ `d7b9a61`](https://github.com/gitlabhq/gitlabhq/blob/d7b9a6176ab4e279465ba3ee09922cde2b74de47/doc/user/project/repository/branches/strategies/_index.md).

Same geometry; eel leaves out the shadow behind labels.

![GitLab branching: gitGraph](images/gallery/gitlab-gitgraph.png)
