---
status: accepted
summary: Flowchart and ER lines are straight unless --lines or a Mermaid curve asks otherwise, and the default output does not change.
governs:
  - src/lines.rs
  - src/flow.rs
  - src/render.rs
---

# A line shape routes lines only when asked

Mermaid 13 draws right angles by default, but existing eel users have straight lines and drawings they diff. So routing for `curved` and `orthogonal` runs after the usual layout, only for lines that ask for it, and a diagram that asks for nothing is drawn byte for byte as before.

## Rules

- A diagram's own curve beats `--lines`, which beats a theme file's curve.
- An unknown curve name is noted and ignored, never an error.
- A routed flowchart line keeps `BOX_GAP` from every box it does not join, and group titles are drawn over routed lines. Straight drawings take neither.
- A routed flowchart line shows `LINE_AROUND_A_HEAD` of straight line behind each head (`tests/end_marks.rs`).
- One curved shape and one right-angled shape stand for all of Mermaid's names (`Lines::from_mermaid`).
