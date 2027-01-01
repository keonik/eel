# Where the time goes on the 64,000-node class diagram

eel 0.8.0 (Rust) and the port at `f1ab76f` built with Blood 0.0.28, on an Apple M4 Max, 1 January 2027, load 2 to 6.
One run each of `blood profile --sample --sampler=xctrace` on `scripts/gen_class.py 64000` to SVG. The Rust binary kept
its symbols (`CARGO_PROFILE_RELEASE_STRIP=false`, `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only`). Each CPU sample counts
once, for the innermost frame that falls in a group.

| group | Rust samples | Blood samples | share of the gap |
|---|--:|--:|--:|
| sorting (hier_sort, reorder_rank) | 8,286 | 25,511 | 70% |
| relabel (the threaded copy) | 7,612 | 9,897 | 9% |
| count_crossings | 5,280 | 6,678 | 6% |
| other layout | 4,185 | 5,979 | 7% |
| transpose | 3,129 | 3,961 | 3% |
| Brandes-Koepf | 3,951 | 3,747 | -1% |
| cluster_fix | 3,384 | 3,649 | 1% |
| edge routing (hits, push_seg) | 1,482 | 2,339 | 3% |
| outside layout | 697 | 827 | 1% |
| **all** | 38,006 | 62,588 | 100% |

The relabel step is the only one that needs an array split into uneven mutable parts, which Blood 0.0.28 cannot do:
`par_for_chunks_mut` takes one chunk length. The join of its per-thread pieces is inlined, so the profile cannot separate
it from the rest of the step. Sorting is the largest group: the port calls the stable `std.Vec.sort_by` where Rust sorts
unstably.
