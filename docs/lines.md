# Line shapes

`--lines` sets how the lines of a flowchart or ER diagram are drawn, whatever it was read from (Mermaid, SQL, DBML, GraphQL, DOT or JSON).

```sh
eel flow.mmd -o flow.svg --lines orthogonal
```

![One flowchart with straight, curved and orthogonal lines](images/lines.png)

| `--lines` | lines |
|---|---|
| `straight` (default) | direct from box to box, with a bend where the layout needs one to get past a box |
| `curved` | S-curves that leave and enter a box head on; where a curve would cross a box, the right-angled route with wide rounded corners |
| `orthogonal` | horizontal and vertical runs with rounded corners, around boxes, each on its own track where there is room |

In flowcharts a routed line stays at least 8 px from the boxes it does not join, bending more tightly where it has to, and group titles are drawn over the routed lines.

A routed line runs straight out of a box for the length of its end mark before it bends; before a flowchart arrowhead, circle or cross there is at least 6 px of line beyond the head itself.

With `curved` or `orthogonal` the boxes are spaced further apart where the lines need the room, so the drawing can be larger than the straight one.

In the library it is `Options { lines, .. }` with `render_svg_with_options`, `to_excalidraw_with_options` and `to_excalidraw_svg_with_options`; `""` means unset. In WebAssembly each of `render_svg`, `to_excalidraw`, `to_excalidraw_svg` and their `_with_layout` forms takes it as an optional last argument. The [playground](../playground) has a "Line shape" menu.

## Cost

Without the setting, time and memory match 0.8.0 within measurement noise. `curved` and `orthogonal` add up to about a third to the time on mid-sized schemas (cal.com: 92 ms straight, about 125 ms routed). On MusicBrainz, the largest measured, they take 5.7 s instead of 2.0 s and about 110 MB instead of 12 MB. Times: [`bench/lines-results.json`](../bench/lines-results.json), from `bench/lines_bench.py`; that memory figure: [`bench/lines-end-marks.json`](../bench/lines-end-marks.json). Keeping the gap came after those times: on the GitLab flowchart it adds about 15% to the instructions of `curved` and 5% to `orthogonal` ([`bench/lines-gap.json`](../bench/lines-gap.json)).

## Mermaid's names

Flowcharts take Mermaid 13's `curve` names everywhere Mermaid does: `config.flowchart.curve` and `config.curve` (front matter or an `init` directive), `linkStyle … interpolate`, and `e1@{ curve: … }` on one edge. A `--theme` file that is a Mermaid config can set `flowchart.curve` or `curve` too.

| Mermaid name | eel draws | simpler than Mermaid in that |
|---|---|---|
| `linear` | `straight` | |
| `basis`, `bumpX`, `bumpY`, `cardinal`, `catmullRom`, `monotoneX`, `monotoneY`, `natural` | `curved` | all eight give the same curve |
| `rounded` | `orthogonal` | |
| `step`, `stepBefore`, `stepAfter` | `orthogonal` | corners are rounded, and the step is not moved to the start or end |

When several are set, the first of these wins:

1. the edge's own: `linkStyle N interpolate` or `@{ curve }`
2. `linkStyle default interpolate`
3. `config.swimlane.curve` (`swimlane-beta` only)
4. `config.flowchart.curve`
5. `config.curve`
6. `--lines`
7. the `--theme` file's `flowchart.curve`, then its `curve`
8. `straight`

So a diagram's own choice beats `--lines`, as its own theme beats `--theme`. Mermaid 13 draws `rounded` (right angles) when nothing is set; eel draws straight lines.

A name eel does not know gives a `note:` on standard error. The lines it names take `--lines`, else the `--theme` file's curve, else they are straight; an unknown name does not hand over to the next diagram setting in the list.

## Where it does not apply

- **ER diagrams** take `--lines` but no Mermaid name, because Mermaid 13 has no curve setting for them.
- **Class and state diagrams** keep their right-angled lines.
- **All other diagram types** are drawn as usual. `--lines` on a class, state or other Mermaid type prints a note.
- **Exports:** `.excalidraw`, `.drawio` and `.tldr` get the route as points; corners and curves are as sharp or smooth as that tool draws points. In `.tldr` a bent line is several arrows.
