---
status: accepted
summary: The layered engine ranks and positions each cluster on its own level, as a rigid block of its parent, and lets edges run through a cluster instead of making room beside it.
governs:
  - src/layered.rs
---

# Layered clusters are ranked and placed as per-level rigid blocks

Subgraphs must stay compact and not be stretched by edges that pass through them. Like Mermaid's group layout, the engine solves every cluster on its own, innermost first, and then treats it as a rigid block of its parent, rather than laying out the flat graph and fixing the rectangles afterwards.

## Rules

- **Ranking** (`rank_levels`): an edge belongs to the level of the lowest cluster holding both ends, and constrains the entities (nodes or child clusters) that hold them, offset by the ends' ranks inside their bodies. A cluster is as tall as its own edges make it; external edges cannot stretch it. A body is stacked whole above what it points to; a plain node is one rank.
- **Ports**: a cluster's rank span comes from its real nodes. A dummy on a rank that a cluster covers, where the cluster holds one end of the edge, belongs to that cluster. The edge runs inside it, as through a port in its border, and the cluster does not make room beside the edge.
- **Ordering**: flat crossing minimisation ignores clusters and only seeds the hierarchical order. Then, level by level, innermost first, a cluster's members are ordered by their edges inside it only, and with its interior frozen, clusters move as blocks among their siblings.
- **x refinement** (`refine_hier`): each level minimises the length of its own edges under the separation constraints. Edges that leave the cluster are ignored at that level. An end inside a child block pulls toward the block's middle, keeping 0.15 of its real offset inside the block (`lam`; 0 would be the block's middle). A weak pull toward the middle of the level (`gam`, 0.1, against edge weights of 1 to 8) packs parts that have no edge between them.
- **Size limit**: refinement runs only up to 30,000 items (nodes plus dummies). Past that it would cost several times the rest of the layout, so huge graphs keep the plain `cluster_fix` (forward and backward solutions averaged, then borders tightened to content).
- **Orientation**: everything is computed in top-to-bottom space and transformed for `LR`, `RL`, `BT` at the very end (node sizes are swapped on the way in for `LR`/`RL`), so all four directions cost the same.

## Pinned by tests

Thread-count determinism, cluster minimum width, double ownership and reversed-edge `min_len` are in `tests/layered.rs`.
