# Why eel took on DBML, DOT and GraphQL

Research dated 2026-12-25, done before any of the three parsers was written. It asked which input syntax eel should take on
next. It is kept as the record of why these were picked: DBML (#27), Graphviz DOT (#30) and GraphQL SDL (#31) have since
been added, with corpora of 1,163, 951 and 278 cases in `tests/corpus/`. The text below is what was known at the time, so
"eel" means eel 0.6.0, before any of them.

The rule: eel only takes on a new input syntax if there is a good test suite to validate against, the way it matches
Mermaid 13 on all 861 ER and 1,209 flowchart corpus cases. That parity rests on three things: many inputs, a
machine-readable model per input (accept/reject included), and a reference parser that can be run on mutated inputs.
The candidates are judged on those three.

## Recommendation at the time

1. **DBML**: a small grammar that maps straight onto eel's ER model, with checked-in expected models and a reference
   library that is easy to run.
2. **Graphviz DOT**: the largest demand and the clearest speed gap. The suite has many inputs but no expected models, so
   `dot` has to produce them.
3. **GraphQL SDL**: a tiny, formally specified grammar with a perfect oracle in `graphql-js`. Demand for *diagrams* of it
   is the least certain of the three.

After those: Structurizr DSL, GitHub Actions and Protobuf have usable suites but less demand. PlantUML
and D2 are worth a separate decision, because each is a project the size of several Mermaid types.

## Ranking

Suite quality and demand are 1 to 5. Effort is for a hand-written Rust parser in eel's style (S = 1, M = 2, L = 3,
XL = 4). Score = suite × demand ÷ effort. The scores are judgement calls, meant to order the list and not to be exact.
"Fails the rule" means there is nothing to validate a syntax against.

| rank | candidate | suite | demand | effort | score | verdict |
|---|---|---|---|---|---|---|
| 1 | DBML | 4 | 4 | S | 16 | take |
| 2 | GraphQL SDL | 4 | 3 | S | 12 | take |
| 3 | Graphviz DOT | 4 | 5 | M | 10 | take |
| 4 | docker-compose | 2 | 3 | S | 6 | oracle only, no data corpus |
| 5 | D2 | 5 | 3 | XL | 3.8 | best suite, very large language |
| 6 | PlantUML sequence | 3 | 5 | XL | 3.8 | huge, no grammar |
| 7 | Structurizr DSL | 4 | 2 | L | 2.7 | later |
| 7 | GitHub Actions | 4 | 2 | L | 2.7 | later; GitHub already draws the job graph |
| 9 | PlantUML class / component / activity | 2 | 5 | XL | 2.5 | thin per type |
| 10 | Protobuf | 4 | 1 | M | 2 | good suite, little demand for diagrams |
| 11 | PlantUML ER / IE | 1 | 3 | L | 1 | fails the rule in practice |
| - | dbt `manifest.json` | schema only | 4 | S | - | a JSON adapter, not a syntax |
| - | OpenAPI, JSON Schema, AsyncAPI | validation only | 3 | M | - | no diagram model to compare |
| - | Terraform/HCL | 1 | 3 | L | - | fails; `terraform graph` is covered by DOT |
| - | Kubernetes manifests | 0 | 3 | L | - | fails: no suite for relationships |
| - | Makefile / justfile | behaviour only | 1 | M | - | not worth it |
| - | package.json / Cargo / go.mod | behaviour only | 2 | S | - | ask the tool (`cargo metadata` and friends) |
| - | Excalidraw import | none | 1 | M | - | fails |

## Speed of the incumbents

Cold process, SVG, macOS arm64, median of up to 3 runs, eel 0.6.0 release binary, Graphviz 14.1.2 (conda-forge),
PlantUML 1.2026.10 (the native build, with no `dot` on `PATH`), D2 0.12.0. The machine was shared and its load varied,
so read these as orders of magnitude. The generated graphs have N nodes and about 1.25 N edges; eel read them as
Mermaid flowcharts.

| input | eel | `dot` | PlantUML (component) | D2 (dagre) |
|---|---|---|---|---|
| 50 nodes | 4 ms | 42 ms | 125 ms | 21 ms |
| 200 nodes | 5 ms | 50 ms | 235 ms | 30 ms |
| 1,000 nodes | 9 ms | 699 ms | 6.4 to 9.7 s | refused: over its 1,024 edge limit |

Memory: eel 3 to 6 MB, `dot` 22 to 34 MB, PlantUML 87 to 195 MB, D2 37 to 42 MB. PlantUML ER and sequence diagrams of 20
to 100 items took about 0.4 s.

Real files from Graphviz's own tests, `dot -Tsvg`, one run: `graphs/b100.gv` 15 s, `2108.dot` 21 s, `2095_1.dot` 24 s,
`1718.dot` 38 s, while `2064.dot` and `2646.dot` had not finished after 4 and 2 minutes. These are mostly files attached
to performance bugs, so they are the worst case and not the typical one. eel cannot read DOT, so there is no
side-by-side figure for them.

## Candidates

### DBML

- **Suite:** [`holistics/dbml`](https://github.com/holistics/dbml). `packages/dbml-parse/__tests__/snapshots` has 120
  input/expected pairs (lexer 13, parser 17, interpreter 44, binder 25, validator 21), and there are about 1,260 `it`/`test`
  blocks with inline sources under `packages/dbml-parse/__tests__/examples`. `packages/dbml-core/__tests__/examples`
  adds exporter and importer pairs (SQL both ways).
- **Licence:** Apache-2.0. **Tests:** parsing and model only, no rendering. **Machine-checkable:** yes, JSON.
- **Reference:** [`@dbml/core`](https://www.npmjs.com/package/@dbml/core) in Node.
- **Demand:** 3.7k stars, about 257k npm downloads a week. The DBML site claimed
  [1.4M users](https://dbml.dbdiagram.io/home) as of February 2025. The existing command-line renderer,
  [`dbml-renderer`](https://github.com/softwaretechnik-berlin/dbml-renderer) (about 50k downloads a week), goes through
  Graphviz compiled to JavaScript.
- **Needed syntax:** `Table`, columns and their settings, `Ref` (inline and top level), `Enum`, `TableGroup`, `Note`,
  schemas and aliases. `indexes`, `TablePartial`, `Records` and sticky notes parse but matter less for a drawing.
- **Effort:** S. eel already draws the ER model.

### Graphviz DOT

- **Suite:** [`graphviz/graphviz` `tests/`](https://gitlab.com/graphviz/graphviz/-/tree/main/tests): 879 `.gv`/`.dot`
  files, `test_regression.py` (387 tests) and `test_rtest.py` (134 layout cases). `nop -p` accepted 848 of the files up
  to 200 kB and rejected 7; the other 24 were skipped for size. [`ts-graphviz`](https://github.com/ts-graphviz/ts-graphviz)
  adds 42 files with AST snapshots (MIT).
- **Licence:** EPL-2.0. **Tests:** mostly crashes, layout and output regressions. Some reference `.xdot`/`.svg` outputs
  exist (59 under `regression_tests/shapes`). **Machine-checkable:** there are no expected parse models; `dot -Tjson0`
  or `-Tcanon` produces them.
- **Reference:** `dot` itself. The [grammar](https://graphviz.org/doc/info/lang.html) is one page.
- **Demand:** very high. About 496k weekly npm downloads for `@viz-js/viz`, 132k for `@hpcc-js/wasm`, 8.9M for the PyPI
  `graphviz` package. Many tools emit DOT, `terraform graph` among them.
- **Needed syntax:** the whole grammar is small. The work is in semantics: default attribute scoping, subgraphs and
  clusters, `rank=same`, ports, `record` shapes and HTML-like labels. Most of Graphviz's long list of attributes can be
  ignored with a note, as eel does for Mermaid.
- **Effort:** M. Layout parity is not a goal; eel draws with its own layered engine.

### GraphQL SDL

- **Suite:** [`graphql-js`](https://github.com/graphql/graphql-js/tree/main/src/language/__tests__): 141 `it` blocks in
  the lexer, parser and schema-parser tests, with expected ASTs and errors inline in TypeScript.
- **Licence:** MIT. **Tests:** parsing only. **Machine-checkable:** yes, once extracted by running the parser.
- **Reference:** `graphql-js` `parse` and `buildSchema`. The [spec](https://spec.graphql.org) is formal.
- **Demand:** 75M weekly downloads of `graphql` (the library, not diagram demand).
  [`graphql-voyager`](https://github.com/APIs-guru/graphql-voyager), the usual way to draw a schema, has 8.2k stars and
  about 57k downloads a week and runs in a browser.
- **Needed syntax:** type system definitions only: object, interface, union, enum, input, scalar, `extend`, directives.
  Operations are not needed.
- **Effort:** S.

### PlantUML (sequence, class, ER/IE, activity, component)

- **Suite:** [`src/test/resources/vega`](https://github.com/plantuml/plantuml/tree/master/src/test/resources/vega): 2,014
  `.puml` fixtures with 1,729 SVG and several hundred text references. Many are not UML (charts, math, preprocessor). Of
  the `@startuml` ones, a rough keyword sort gives sequence 320, class 160, state 80, component/deployment 70, activity 40,
  entity 8, and about 430 unsorted. [`plantuml/pdiff`](https://github.com/plantuml/pdiff) is the older comparison tool.
- **Licence:** GPL-3.0 by default, with [MIT and other builds](https://github.com/plantuml/plantuml/blob/master/LICENSES.md).
  Whether the fixtures are covered by the MIT option is not stated, so do not vendor them without asking upstream.
- **Tests:** rendering. **Machine-checkable:** partly. There is no model dump, but the SVG carries
  `data-qualified-name`, `data-entity-1`/`2` and `data-link-type`, so entities and links can be compared.
- **Reference:** `plantuml.jar` or the native build.
- **Demand:** very high (13.5k stars), and startup is slow: 125 ms for 50 boxes, seconds for 1,000.
- **Effort:** XL. There is no grammar; the parser is a long list of regular expressions per diagram type behind a
  preprocessor with functions and includes. A Go port, [`ekalinin/gopuml`](https://github.com/ekalinin/gopuml), reports
  1,003 of 1,050 cases passing, so it can be done, and someone is already doing it.

### D2

- **Suite:** [`d2lang/d2` `testdata/`](https://github.com/d2lang/d2/tree/master/testdata): 45 parser and 390 compiler
  cases, 75 of them errors, each with the full expected AST or graph as JSON.
- **Licence:** MPL-2.0. **Tests:** parsing and compiling. SVG references exist for some renderer features.
  **Machine-checkable:** yes, the best of any candidate.
- **Reference:** the `d2` Go packages (a small Go program is needed to dump the model).
- **Demand:** 26k stars, about 214k npm downloads a week. It is already one fast binary for normal sizes, so eel's pitch
  is weak apart from large graphs, where its bundled dagre refuses more than 1,024 edges.
- **Effort:** XL. Imports, variables, globs, classes, layers, scenarios, steps, SQL tables, classes and sequence diagrams.

### Structurizr DSL / C4

- **Suite:** [`structurizr/structurizr`](https://github.com/structurizr/structurizr) `structurizr-dsl`: 107 `.dsl`
  fixtures and about 860 `@Test` methods. The old `structurizr/java` repository is archived.
- **Licence:** Apache-2.0. **Tests:** parsing and model. **Machine-checkable:** yes through the JSON workspace export,
  though the expectations in the repository are Java assertions.
- **Reference:** the Java DSL parser. **Demand:** modest (630 stars); [C4-PlantUML](https://github.com/plantuml-stdlib/C4-PlantUML)
  has 7.5k but is PlantUML macros. **Effort:** L: implied relationships, views, includes, scripts. eel already draws C4.

### Protobuf

- **Suite:** [`bufbuild/protocompile`](https://github.com/bufbuild/protocompile) (about 100 parser cases under
  `experimental/parser/testdata`) and `parser_unittest.cc` in
  [`protocolbuffers/protobuf`](https://github.com/protocolbuffers/protobuf) (278 tests). The protobuf `conformance/`
  directory tests wire formats, not `.proto` parsing.
- **Licence:** Apache-2.0 and BSD-3-Clause. **Reference:** `protoc --descriptor_set_out`, an excellent oracle.
- **Demand:** large for Protobuf, small for drawing it. **Effort:** M.

### OpenAPI, JSON Schema, AsyncAPI

- [JSON-Schema-Test-Suite](https://github.com/json-schema-org/JSON-Schema-Test-Suite) (MIT, 755 groups and 3,119
  assertions) tests whether an instance validates, not which schemas refer to which.
- [OpenAPI-Specification](https://github.com/OAI/OpenAPI-Specification) keeps `tests/schema/pass` and `fail` files on its
  version branches (70 on `v3.2-dev`), again validation only. [openapi-directory](https://github.com/APIs-guru/openapi-directory)
  (CC0) is a large input corpus with no expectations.
- AsyncAPI has [19 examples](https://github.com/asyncapi/spec/tree/master/examples) and model tests written in TypeScript in
  [`parser-js`](https://github.com/asyncapi/parser-js).
- These are JSON or YAML, so there is no syntax to port. What to draw is eel's own design choice, and nothing can check it.

### dbt

`manifest.json` has a [published JSON schema](https://github.com/dbt-labs/dbt-core/tree/main/schemas/dbt/manifest) and
already contains the `ref` graph. Demand is high (5.3M weekly `dbt-core` downloads) and dbt's lineage view needs a
server. This is a small adapter onto eel's graph input, validated against `dbt ls`, and could be decided apart from this
rule.

### Terraform/HCL

The [HCL spec suite](https://github.com/hashicorp/hcl/tree/main/specsuite) has 15 cases (MPL-2.0). Terraform is under the
Business Source License, and its references are only known after evaluating modules and providers. `terraform graph`
prints DOT, so DOT support covers it.

### docker-compose

[`compose-go`](https://github.com/compose-spec/compose-go) (Apache-2.0) has about 530 Go test functions in `loader/`, with
expectations as Go structs. `docker compose config --format json` is a very good oracle, and
[awesome-compose](https://github.com/docker/awesome-compose) (CC0) is an input corpus. eel would have to own the choice of
what to draw (services, `depends_on`, networks, volumes).

### GitHub Actions

[`actions/languageservices`](https://github.com/actions/languageservices/tree/main/workflow-parser/testdata/reader) has 195
workflow cases with expected JSON (MIT), and [actionlint](https://github.com/rhysd/actionlint/tree/main/testdata) about 360
YAML files with expected diagnostics (MIT). eel would need a YAML reader that is faithful on these; it already ports one
for Mermaid's `yaml` diagrams (`src/yamldiagram/`).

### Kubernetes manifests

Schema validation exists ([kubeconform](https://github.com/yannh/kubeconform)). Nothing says which objects should be
connected, so there is nothing to match.

### Makefile, justfile, package manifests

GNU make's tests are Perl scripts about behaviour (GPL-3.0). [`just`](https://github.com/casey/just/tree/master/tests)
(CC0) has a large Rust suite and `just --dump --dump-format json`. `go.mod` has 15 golden pairs in
[`golang.org/x/mod`](https://github.com/golang/mod/tree/master/modfile/testdata), which test formatting. For all of these
the owning tool prints the graph, so a converter beats a parser.

### Excalidraw import

There is no syntax or conformance suite, only Excalidraw's own restore tests. eel already reads positions from
`.excalidraw` files.

## Plans proposed for the top three

These are the plans as proposed, not a description of the harnesses as built. All three follow the pattern already in the repository: `tests/corpus/<name>.json` holds `{id, source, ok, model}`
records built by the reference implementation, `scripts/<name>_oracle.mjs` builds them, `tests/conformance_<name>.rs`
compares, `tests/corpus/<name>-divergences.json` records deliberate differences, `scripts/fuzz_parity_<name>.sh` mutates
the corpus, and `tests/render_<name>_corpus.rs` fails on overlaps and lines through boxes. Reference versions are pinned.
`Cargo.toml`'s `include` already keeps `tests/` out of the published crate.

### 1. DBML

- **Harness:** a Node oracle over `@dbml/core` that writes a normalised model (schemas, tables, columns with type and
  settings, refs with both cardinalities, enums, groups, notes) with positions and ids removed. Errors compare as
  accept/reject first, with line numbers as a later step. Test the newer `dbmlv2` parser only.
- **Fixtures:** every `.dbml` under both packages' `__tests__`, sources extracted from the inline tests, and the examples
  in the DBML docs. Store the oracle's model, not upstream's snapshot JSON, which follows their internal AST.
- **Licence:** Apache-2.0 into an MIT repository is fine. Add its licence text and a statement of origin to
  `tests/corpus/NOTICE.md`, and mark any ported source files as derived from Apache-2.0 code.

### 2. Graphviz DOT

- **Harness:** run `dot -Tjson0` with a pinned Graphviz and keep only the parsed part: graphs, subgraph membership,
  nodes, edges with ports, and resolved attributes. Drop every coordinate and size, and the generated `_gvid` and anonymous
  subgraph names. Check `nop -p` for accept/reject. The suite has very few rejected inputs, so differential fuzzing has
  to carry error parity. Add a time budget test on the files `dot` struggles with.
- **Fixtures:** the `.gv`/`.dot` files up to a size cap, `ts-graphviz`'s 42, and the examples in the language reference and
  gallery. Fetch the very large files in the benchmark script and do not commit them.
- **Licence:** Graphviz is EPL-2.0. Keep its files unmodified in their own directory with the licence text and the source
  commit, or fetch them by pinned commit if EPL files in the repository are unwanted. Some were attached to bug reports
  by users, so their origin is less clear than Mermaid's examples. Write the parser from the published grammar; do not
  port `grammar.y` or `scan.l` into MIT code.

### 3. GraphQL SDL

- **Harness:** a Node oracle that prints the `graphql-js` AST as JSON with locations removed, comparing accept/reject and
  the definitions. A second, smaller check compares the drawn graph (types and field references) with `buildSchema`.
- **Fixtures:** the sources from `graphql-js`'s language tests (including `kitchenSinkSDL`), plus public schemas with a
  clear licence (GitHub's and Star Wars are candidates to check). 141 test blocks is small next to Mermaid's corpus, so the
  public schemas and fuzzing matter more here.
- **Licence:** MIT. Add the notice to `tests/corpus/NOTICE.md`.
- **Before starting:** confirm someone wants the diagram. This is the softest demand number of the three.

## What the research did not check

- Counts come from shallow clones on 2026-12-25 and count files or test declarations, not assertions that were run. No
  upstream suite was executed, apart from `nop -p` over the Graphviz files.
- The PlantUML split by diagram type is a keyword heuristic.
- The `@dbml/core`, `graphql-js` and D2 oracles were not tried; only `dot -Tjson0` output and PlantUML's SVG attributes
  were inspected.
- Download figures are npm and PyPI weekly counts, which include CI traffic.
