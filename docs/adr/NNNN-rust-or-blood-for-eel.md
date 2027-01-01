---
status: accepted
summary: eel stays Rust while a Blood port in blood/ is built to parity so the team can choose on evidence; the choice is still open.
governs:
  - blood/**
---

# eel stays Rust while a Blood port gathers evidence

An earlier comparison (`bench/blood-vs-eel`) set three diagram types of Blood's `pkg/mermaid` against all of eel, which
could not answer whether eel should move. So `blood/` ports eel one to one ([parity spec](../../blood/PARITY.md)), and
the team decides from the table below. Until then eel ships from Rust, and the port changes nothing users get.

## Who wins

Points may split evenly; that is an acceptable answer. A gap counts as a win only at about 20% or more. The first four
rows are measured in [`bench/rust-or-blood`](../../bench/rust-or-blood/README.md).

| point | winner so far | reason |
|---|---|---|
| binary size | neither | Blood is 11% smaller with PNG (10% after xz) and 14% larger without it (15% after xz) |
| memory across sizes | Rust, narrowly | Blood takes 23% more on a typical SVG diagram (0.7 MB), 12% less on a typical PNG and up to 2.2x on large PNGs; on no sweep size is it 20% lower |
| build time | Blood | 14x faster from clean, 98x and 67x after a parser or layout edit, release builds; Rust's profile redoes link-time optimisation each time |
| speed | Rust on PNG and large graphs; level otherwise | the median case and the SVG corpus tie; Blood takes 99% more time on the 312 PNG cases and about 45% to 75% more on flowcharts, class and state diagrams of 4,000 nodes and up, layered flowcharts excepted; ER SVG within 5% |
| coverage | Rust, narrowly | the command line is level (every scoreboard case matches); only Rust has the string API and the WebAssembly package |
| output fidelity | Rust, narrowly | eel is the reference; the port matches it except for anti-aliasing on a few PNGs and three line separator characters |
| maintenance | Rust | a stable language, and most of what eel needs comes from crates; Blood is pre-alpha and the port carries its own copies |
| ecosystem and tooling | Rust | SVG drawing, fonts and PNG rasterising are dependencies in Rust and code to own in Blood |

## Evidence

- Size, memory, build time and speed, eel 0.8.0 against the port at `f1ab76f` built with Blood 0.0.28, measured
  31 December 2026 to 1 January 2027 on one Apple M4 Max ([tables](../../bench/rust-or-blood/results-blood-0.0.28.md),
  [old against new](../../bench/rust-or-blood/compare-blood-0.0.28.md)). On the 64,000-node class diagram Rust takes 30
  to 35 s across three runs of one binary and the port 61 s. Neither side has a node ceiling up to 64,000 nodes; both pass
  120 s on 2,000 ER entities. For what eel is sold on, memory and footprint, the numbers give no reason to move.
- History: the first run, on Blood 0.0.25 and before the port wrote files without `fsync` and laid out on threads, had it
  3.4x slower over the corpus ([first run](../../bench/rust-or-blood/first-run.md)). Threads cost the port memory on large graphs.
- Fidelity: on generated graphs of 1,500 nodes and more, some PNGs are outside the scoreboard's tolerance though the
  SVGs match.
- The 1,500 node ceiling is a constant in `pkg/mermaid`, not the compiler or runtime
  ([note](../../blood/notes/mermaid-node-ceiling.md)).
- The port reuses no code from `pkg/mermaid`: its parsers, layout and text measurement differ from eel's, so none of it
  can produce eel's output.
- Toolchain: Blood 0.0.28, a pre-alpha with no compatibility promise before 1.0. The port built with it unchanged; CI still
  pins 0.0.25.
- Ecosystem: eel's Rust build takes `resvg`, `ttf-parser`, `serde_json` and `miniz_oxide` from crates.io. For PNG
  alone the port needed about 2,400 lines of its own (font outlines and kerning, XML, rasteriser, PNG writer), using
  Blood's standard deflate. Its compressed bytes differ from `miniz_oxide`'s, so PNGs are compared by pixel.
- Fidelity: PNG edges match only after copying details of `tiny-skia` (edges snapped to quarter pixels, its integer
  blending). The pictures still outside tolerance are listed in the [parity spec](../../blood/PARITY.md).
- Size of the code: `blood/src` without the generated font file is about 94,000 lines and `src` about 114,000, counted
  on 27 December 2026, comments and inline tests included. It is a second copy of eel that every change would have to
  reach while both exist.
- Porting effort: pinned layout (`--layout`) matched 297 of 298 cases on its first scored build.
- Ecosystem: Blood documents `wasm32-wasip1` and `wasm32-unknown-unknown` targets. Building the port for them, which
  the `@keonik/eel` package and the playground would need, has not been tried.
- Fidelity: Blood's `std.f32.cos` and `sin` differ from the system libm by one ulp on some inputs, enough to change
  which ER layout wins a tie, so the port calls libm through FFI. With that, every ER corpus case is byte-identical.
- Fidelity: eel's layered layout sorts segments with Rust's unstable sort, and the order of tied keys reaches the
  float sums. The port copies that algorithm; with it every flowchart corpus case is byte-identical.
- Porting effort: parsers and the layered layout engine translated to Blood function by function and mostly
  type-checked and matched on the first scored build. Blood has no crates to lean on, so standard-library behaviour
  eel depends on (that sort, Unicode tables) is rewritten in the port.
- Parallelism: the port runs the same five parts of the layout on threads as eel, on Blood's `std.tasks` pool, with the
  same output at every thread count.
- Ecosystem: Blood's threads cover what eel needs, but the needed `Tasks` access has to be declared by every function
  down to `main` and the libm binding has to be marked `shareable`. Blood 0.0.28 cannot split one array into uneven
  mutable parts. Only the relabel step needs that, and it accounts for about 9% of the CPU time gap on the 64,000-node
  class diagram ([profile](../../bench/rust-or-blood/profile-blood-0.0.28.md)).
- Porting effort: class diagrams matched all 830 corpus cases after one fix to error-message quoting, and state
  diagrams matched all 445 on the first scored build.
- Fidelity: the same holds for Blood's `std.f64` `sin`, `cos`, `acos` and `atan2`. A difference in the last bit sent the
  venn circle optimiser to a slightly different solution, so the port calls libm for `f64` maths too. With that, every
  venn corpus case is byte-identical.
- Porting effort: usecase diagrams (about 3,600 lines of Rust) matched all 421 corpus cases on the first scored build.
