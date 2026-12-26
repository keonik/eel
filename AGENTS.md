# Build and test

```sh
cargo build --release                      # target/release/eel
cargo test --release                       # unit, conformance, render-corpus and CLI tests
cargo test --release --test conformance    # one suite (this one is ER)
scripts/build-wasm.sh pkg && node scripts/smoke-wasm.mjs pkg   # needs wasm32-unknown-unknown and a wasm-bindgen-cli matching Cargo.lock
```

# Where things live

- `src/main.rs` picks the input format, `src/flow.rs` (`detect`) the Mermaid diagram type, `src/run.rs` writes ER and flowchart output.
- Mermaid parsers are one folder per type under `src/`, except ER, which is `src/parse.rs`.
- Other inputs: `src/sql/` (`folder.rs` orders migrations), `src/dbml/`, `src/dot/`, `src/graphql/`, `src/graph.rs` (JSON).
- `src/api.rs` and `src/wasm.rs` are the string API, which takes Mermaid text only.

# Conformance

`tests/conformance*.rs` compare each parser with `tests/corpus/*.json`; `tests/render_*corpus.rs` draw the accepted cases.
The expected side comes from the `scripts/*_oracle*` scripts, so regenerate it rather than editing it. Each parser has a
`scripts/fuzz_parity*.sh`. For ER, with `<dir>` holding `npm i mermaid13@npm:mermaid@13.0.0` (`MERMAID_REPO` must be set, fuzzing does not read it):

```sh
MERMAID_NODE_DIR=<dir> MERMAID_REPO=<dir> scripts/fuzz_parity.sh 1 2    # seed, mutants per case
```

# Benchmarks and numbers in docs

```sh
python3 bench/flow_bench.py                # eel alone; set MERMAID_NODE_DIR to compare with Mermaid
python3 bench/class_bench.py               # also bench/state_bench.py; both need `cargo build --release --examples`
```

`bench/gallery/README.md` regenerates `docs/images/gallery/`, `docs/mermaid-types.md` and the timings against other renderers;
rerun it when a change to drawing would show there.

A speed, memory or size number you add or change in a doc must come from a file committed in `bench/`: measure, commit
the result, then quote it.

# Releases

PRs are squash-merged and the title becomes the changelog line, so it must be a Conventional Commit. On each push to
`main`, release-please updates a `chore: release X.Y.Z` PR; merging it tags, builds the binaries and publishes the crate
and `@keonik/eel` (`.github/workflows/release-please.yml`). Leave the version numbers and `CHANGELOG.md` to it.

# User-facing agent instructions

`README.md`, "Using eel from an AI agent", tells agents how to run eel for a user. Update it when input types, outputs,
`--check` or an error message change.

# Comments

No new comments. A reason goes in a name, a test name, an ADR or a `wiki/decision-*.md` page.
`scripts/comments.sh check` fails when a file has more comments than `comment-baseline.json` allows, or fewer (stale
baseline); then run `scripts/comments.sh baseline`. A renamed file carries its baseline entry by hand.

Before planning or editing, run `bun scripts/adrs.ts <paths>` and read what it lists; when you change a rule an ADR records, update that ADR in the same PR. `bun scripts/adrs.ts --check` verifies the `governs:` globs.
