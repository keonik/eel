# The 1,500 node ceiling in `pkg/mermaid`

A draft for the Blood maintainers. Not filed yet.

**Where it comes from.** It is a limit the package sets, not something the compiler or runtime imposes, and the eel
port does not inherit it. At `anomalyco/blood` commit `9c94a67`, `pkg/mermaid/types.blood` defines
`MAX_NODES_CEILING = 1_500` (line 11), `MAX_EDGES_CEILING = 4_000` (line 15) and `MAX_DUMMIES = 3_000` (line 27).
`Limits.clamped` (line 296) clamps what a caller asks for into those, so no caller can raise them.

**Check.** A copy of the package with only those constants raised (and `MAX_TOTAL_LABELS`), compiled with Blood 0.0.25,
drew generated flowcharts of 1,500, 2,000 and 5,000 nodes, each exiting 0 with a complete SVG. Nothing else stops at
1,500.

**Request.** Let a caller raise the ceilings, or document why they are fixed. `MAX_DUMMIES` is the one a dense graph
reaches first: in eel's earlier comparison a 500-node clustered graph failed on 3,000 dummy nodes
(`bench/blood-vs-eel/README.md`).

**Memory at 1,500 nodes.** The earlier comparison measured more peak memory in Blood than in eel there. Its cause is
not established; this note makes no claim about it.
