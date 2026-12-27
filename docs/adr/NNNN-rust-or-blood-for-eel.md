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

"Open" means no evidence from the port yet. Points may split evenly; that is an acceptable answer.

| point | winner so far | reason |
|---|---|---|
| binary size | open | Blood's binary was 9.5x smaller, but it did a fraction of the work |
| memory across sizes | open | Blood used less on ordinary diagrams and 1.7x more at 1,500 nodes, with another layout |
| build time | open | Blood built 56-86x faster, but it was a fraction of the code |
| speed | open | Blood was 14-34% faster, with estimated text widths and another layout |
| coverage | Rust, narrowly | the command line is level (every scoreboard case matches); only Rust has the string API and the WebAssembly package |
| output fidelity | Rust, narrowly | eel is the reference; the port matches it except for anti-aliasing on a few PNGs and three line separator characters |
| maintenance | Rust | a stable language, and most of what eel needs comes from crates; Blood is pre-alpha and the port carries its own copies |
| ecosystem and tooling | Rust | SVG drawing, fonts and PNG rasterising are dependencies in Rust and code to own in Blood |

## Evidence

- The 1,500 node ceiling is a constant in `pkg/mermaid`, not the compiler or runtime
  ([note](../../blood/notes/mermaid-node-ceiling.md)).
- The port reuses no code from `pkg/mermaid`: its parsers, layout and text measurement differ from eel's, so none of it
  can produce eel's output.
- Toolchain: Blood 0.0.25, a pre-alpha with no compatibility promise before 1.0.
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
- Parallelism: eel runs parts of the layout on threads with the same result; the port is single-threaded, which the
  speed row has to be read with.
- Porting effort: class diagrams matched all 830 corpus cases after one fix to error-message quoting, and state
  diagrams matched all 445 on the first scored build.
- Fidelity: the same holds for Blood's `std.f64` `sin`, `cos`, `acos` and `atan2`. A difference in the last bit sent the
  venn circle optimiser to a slightly different solution, so the port calls libm for `f64` maths too. With that, every
  venn corpus case is byte-identical.
- Porting effort: usecase diagrams (about 3,600 lines of Rust) matched all 421 corpus cases on the first scored build.
