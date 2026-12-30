# The diagrams for the second run, and why each was chosen

Written and committed on 2026-12-28, before either tool had drawn or timed any of the five new ones. None is to be swapped for
another because of its result.

The rule: one diagram of each type; a block that documents something real in a public project, not a syntax sample;
a licence that allows showing it in a video with attribution; the everyday constructs of its type, at a size a viewer
can read. The five new ones come from five repositories. None comes from this repository's gallery, whose results
were already known.

Candidates came from `gh search code` for each diagram keyword in the Markdown of well-known organisations. The pick
is a judgement among those read, not a random sample.

| id | source, at the pinned commit | licence | why it was chosen | passed over |
|---|---|---|---|---|
| `gitlab-sequence` | [GitLab, generating a HEAD diff](https://github.com/gitlabhq/gitlabhq/blob/d7b9a6176ab4e279465ba3ee09922cde2b74de47/doc/development/merge_request_concepts/diffs/development.md) | CC BY-SA 4.0 (`doc/`) | the eel README row being measured again: calls, returns, activations, notes and an `opt` block | none; fixed by the README |
| `elastic-class` | [elastic-ingest-dotnet, channel hierarchy](https://github.com/elastic/elastic-ingest-dotnet/blob/96ae25261146a22a63678b95b60c073ca0242345/docs/architecture/channel-hierarchy.md) | Apache-2.0 | a real inheritance chain with members, visibility marks and generic types | vercel/ai's provider diagrams (classes with no members); opentelemetry-dotnet's SDK diagram (one class) |
| `undici-state` | [undici, API lifecycle](https://github.com/nodejs/undici/blob/0f1f8903189d2353fd42be35e7bbc0aa9fb4b26f/docs/docs/api/api-lifecycle.md) | MIT | a connection lifecycle with start and end states, labelled transitions, a fork and a composite state | none read |
| `terminal-gantt` | [Windows Terminal, 2023 roadmap](https://github.com/microsoft/terminal/blob/3b5e5cf5f121395b3cacdcb60c3208488c4bd259/doc/roadmap-2023.md) | MIT | a release plan with sections, chained tasks and milestones | none read |
| `finops-gitgraph` | [FinOps toolkit, branching strategy](https://github.com/microsoft/finops-toolkit/blob/5320f693f90ba132366eeb8a4ffb4e7a200d890b/docs-wiki/Branching-strategy.md) | MIT | a branching model with feature branches, merges and release tags | tetragon's release template and semantic-kernel's decision record (not read) |
| `shopify-er` | [Business Central Shopify connector, products data model](https://github.com/microsoft/BCApps/blob/57bfb641f6acf2a76f20a6c39a8fe6a154ecae3d/src/Apps/W1/Shopify/App/src/Products/docs/data-model.md) | MIT | a small data model with typed attributes and labelled relationships of several cardinalities | otel-arrow's data model (too large for "small"); vsts retrospectives (attributes are file names) |

[`diagrams.json`](diagrams.json) pins each file and block; `python3 -I inputs.py` writes `inputs/`.
