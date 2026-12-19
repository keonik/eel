# Comments

No new comments. A reason goes in a name, a test name, an ADR or a `wiki/decision-*.md` page.
`scripts/comments.sh check` fails when a file has more comments than `comment-baseline.json` allows, or fewer (stale
baseline); then run `scripts/comments.sh baseline`. A renamed file carries its baseline entry by hand.

Before planning or editing, run `bun scripts/adrs.ts <paths>` and read what it lists; when you change a rule an ADR records, update that ADR in the same PR. `bun scripts/adrs.ts --check` verifies the `governs:` globs.
