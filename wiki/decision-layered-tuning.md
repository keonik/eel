---
type: decision
summary: "Layered engine: size cutoffs, stall limits and ordering invariants in src/layered.rs, with the evidence for each."
status: active
date: 2026-12-19
---

# Layered engine tuning and invariants

Recorded 2026-12-19 from comments deleted in the comment-ratchet pass, for `src/layered.rs`. The cluster rules are in ADR 0001 ([docs/adr](../docs/adr/0001-layered-clusters-are-ranked-and-placed-as-per-level-rigid-blocks.md)). `long_edge_dags_take_the_big_graph_paths` in `tests/layered.rs` runs the big-graph paths below.

## Size cutoffs

- More than 100,000 items with `sweeps == 0`: skip the initial DFS order; the first barycentre sweep orders each rank from the one above.
- More than 30,000 items: renumber the items rank-major (`relabel`) so sweeps, crossing counts and alignments walk memory sequentially. Dummies are about 99% of the items on long-edge DAGs. The copy is stable within a rank and carries the initial order over, so it is the same ordering problem.
- More than 1,000,000 items with `sweeps == 0`: one barycentre round down and up, no transposition, no crossing counting. A single round gets about 97% of the gain.

## Stall limits

- An iteration that gains under 0.5% counts as a stall; later iterations rarely gain more.
- Hierarchical (per cluster level) ordering stops at a level's first stall: the flat order and the levels below already did most of the work, and more rounds gained about 0.3% for twice the time. The flat order only seeds the hierarchical one, so it also stops at its first stall.

## Invariants the code relies on

- A cluster gets placeholder items so every rank it spans has a member; that keeps its members one contiguous block per rank.
- A chain dummy has exactly one segment each way, so segment CSR arrays are sized by a counting pass and then filled in one pass.
- Local cluster ids are parents-first: cluster sums are pushed up to parents by walking ids children-first.
- Items go in rank order, so a group of entries that is neither active nor holds a cluster is already sorted.
- Sort keys are non-negative, so their `f32` bits sort like the values.
- Nested clusters that start on the same rank each need title room above the first rank; the room adds up.

## Legends for packed fields

- `kind` per item: 0 real node, 1 edge dummy, 2 label dummy, 3 cluster placeholder.
- Cluster `cl` is stored parents before children.
- The ordering scratch `entries` hold (parent slot, key, tie, id); `gcl` holds (group slot, start, number of cluster entries). While grouping, `ghi` is a fill pointer that ends at the group's end, and an item-only group is keyed by position, so it is already in order.

## Numerical choices in x refinement

- Each Jacobi step is a half step. The layered graph is bipartite between neighbouring ranks, so a full step oscillates and momentum would blow it up.
- The momentum point need not be feasible, but the current point always is; only the current point is written back.
- Averaging the forward and backward constraint solutions stays feasible because the feasible set is convex.
- The projection is the VPSC "satisfy" pass (Dwyer, Marriott, Stuckey 2006). A block only moves left once made, so what is already placed stays feasible.
