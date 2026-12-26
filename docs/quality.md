# Quality: better, worse, different

What eel does well and badly next to the usual renderers. Pictures of each are in the [gallery](gallery.md) and
[every Mermaid type](mermaid-types.md).

## Where eel does better

- **Fewer crossings on ER diagrams.** Same Mermaid text, counted the same way ([`crossings.json`](../bench/gallery/crossings.json)):

  | schema | crossings, eel / Mermaid 13 | share of the canvas covered by tables, eel / Mermaid 13 |
  |---|---|---|
  | documenso, 58 tables | 15 / 29 | 35 % / 11 % |
  | cal.com, 100 tables | 372 / 581 | 32 % / 5 % |

  An earlier run over 8 schemas found 10 to 88 percent fewer crossings ([NOTES](NOTES.md#eight-real-schemas)).
- **No overlaps in the gallery.** `--check` reports no overlapping boxes, and no line through a box, on any ER, flowchart,
  class or state diagram there.
- **Flowchart subgraphs.** Over 28 generated graphs, about as many crossings as Mermaid 13 (662 / 686), 0.60 times the edge
  length and half the area ([NOTES](NOTES.md#subgraph-layout-layered-engine-2026-12-16)).
- **Newer types.** eel draws c4-beta, json, yaml, use case and agentflow, which `mmdc` 11.17.1's bundled Mermaid does not recognise.
- **No browser.** Speed, memory and size are in [benchmarks](benchmarks.md).

## Where eel does worse

- **Graphviz DOT.** eel uses its own layout. `rank=same` and other rank constraints, ports, `constraint`, positions and
  sizes are not applied, and record labels lose their field grid. On [`world.gv`](gallery.md#world-dynamics-model)
  Graphviz is clearly better.
- **ER lines are straight segments**, not right angles, and the layout ignores direction, so there is no top-down
  parent-to-child reading order. In dense areas lines are harder to trace than Mermaid's.
- **ER labels collide on large schemas.** `--check` counts 83 label collisions on documenso's 58 tables and 99 on cal.com's
  102. Room for labels is reserved only up to 60 relations.
- **Very large or hub-heavy graphs are hairballs:** 19,605 crossings on [MusicBrainz](gallery.md#musicbrainz-postgresql-371-tables),
  4,374 on Sourcegraph's GraphQL schema, 2,702 on cal.com's package graph. There is no option to draw only part of an input.
- **Large GraphQL schemas are slow:** GitHub's public schema (1,585 types) takes about two minutes.

## Where the drawing differs from Mermaid

- Themes: eel's default is its own `paper`; pass `--theme default` for Mermaid's colours. Even then, shades, line weights
  and shadows differ.
- [ZenUML](mermaid-types.md#zenuml) is visibly different: no frame or message numbers, and comments are drawn as notes.
- [Radar](mermaid-types.md#radar) curves are filled, where Mermaid 13.0.0 draws outlines.
- [`info`](mermaid-types.md#info) prints `v13.0.0-beta.6` where Mermaid 13.0.0 prints `v13.0.0`.
- Flowchart, class, state, C4 and use case diagrams use eel's own layout or routing, so boxes and lines can land elsewhere.

## Not drawn

### ER diagrams, from any input

`direction`, subgraph grouping (tables are drawn ungrouped and relations to a subgraph are skipped), the front matter
`title`, `accTitle`, `accDescr`, style properties other than `fill`, `stroke`, `stroke-width` and `color`, and `config`
other than `theme` and `themeVariables`.

### Mermaid

- Flowcharts: icons, images, click handlers, `direction` inside a subgraph, `config` in front matter; shapes with no
  drawing fall back to a rectangle.
- State: `direction` inside a composite state. Class: links, callbacks and tooltips.
- Everywhere: markdown in labels is plain text, icon packs are not bundled (they show as `?`), gantt dates are UTC only,
  `fontSize` is ignored.

### Other inputs

| input | left out |
|---|---|
| SQL and migrations | views, functions, triggers, other indexes, `INSERT`, `GRANT`, `DEFAULT`; partitions; changes made by code migrations or by SQL built as a string inside a function; relations with no declared foreign key |
| DBML | table groups, sticky notes, table notes, header colours; `use` imports and architecture diagrams are refused |
| GraphQL | scalars, arguments, directives, queries, mutations, fragments |
| DOT | every graph after the first in a file |

### Outputs

No PDF. Fonts are measured as Arimo, so a much wider `fontFamily` can crowd its box. PNG is capped near 50 megapixels.
The `.drawio` and `.tldr` checks are described in [outputs](outputs.md).
