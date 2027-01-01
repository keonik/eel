# Outputs

**Opening it in other tools.** Pick the format by the extension of `-o`:

| format | opens in | notes |
|---|---|---|
| `.svg` | browsers, Figma, Inkscape, Illustrator, Canva, Miro and most others | text stays text; carries its own layout |
| `.png` | anywhere | 2x by default (`--scale`) |
| `.excalidraw` | [Excalidraw](https://excalidraw.com) | tables are groups and relations are arrows bound to them, so dragging a table drags its lines; round-trips with `--layout` |
| `.excalidraw.svg` | GitHub Markdown and browsers (as an image); [excalidraw.com](https://excalidraw.com), the VS Code and Obsidian Excalidraw tools (as the editable drawing) | eel's normal SVG with the `.excalidraw` scene embedded the way Excalidraw's own "embed scene" export does; ER, flowchart, class and state diagrams, other types are refused |
| `.drawio` | [draw.io / diagrams.net](https://app.diagrams.net), Confluence, VS Code, and tools that import its files | each table is one container with a cell per row and column; relations use draw.io's own ER arrow heads. Export only, no `--layout` round trip yet |
| `.tldr` | [tldraw](https://tldraw.com) | each table is a group; relations are arrows following the routed path, bound to their tables at both ends. Colours are the nearest of tldraw's 13 and the heads are tldraw's (`bar`, `dot`, `inverted`), not crow's feet; the exact cardinality is in each arrow's `meta`. Export only. Written for tldraw 5.7's schema, which older versions migrate |
| `.md` | GitHub, GitLab and other Markdown viewers that draw Mermaid | Mermaid input only, of any type: its text in a code block, not checked for syntax errors. The viewer draws it, so `--theme`, `--layout` and the other drawing options do nothing |

![flowchart sample](images/sample-flow.excalidraw.svg)

The picture above is a `.excalidraw.svg` ([download](images/sample-flow.excalidraw.svg), then drop it on excalidraw.com to edit it).

The `.drawio` output was checked by rendering it with draw.io's own viewer, and every file in the test corpus is checked for unique ids and resolved references. It has not been opened in the draw.io desktop app, Confluence or Lucidchart. The `.tldr` output is checked with tldraw's own schema (`scripts/validate_tldraw.mjs`, which needs `npm i tldraw`) and was rendered in tldraw itself.

## Layout as data

Every SVG carries its own layout: `data-*` attributes on each table and relation, and a JSON block in `<metadata id="erd-layout">`. Edit the x/y of a table and feed it back with `--layout`; only positions are read, so a person, a script or a model can adjust a diagram and the routes are recomputed. `--check` tells you whether an edit made things worse. The same works through Excalidraw: write `ERD.excalidraw`, drag tables around, then `--layout ERD.excalidraw`.

**Flowchart, class and state diagrams** work the same way. `--layout FILE` pins the nodes it names (by their Mermaid id, as `{"nodes":[{"id":"A","x":10,"y":20}]}`, the top-left corner) and lays out the rest as usual; every edge that touches a moved node, or that would now run through a box, is routed again as right angles around the boxes, and subgraphs are refitted. `--json FILE` writes the layout (and the SVG then carries it in `<metadata id="eel-layout">`; without `--layout` or `--json` the SVG is unchanged). The `.excalidraw` files tag each node with `customData.eel.pin`, so dragging nodes in Excalidraw and passing the file back works. `--check` on a flowchart, class or state diagram reports boxes that overlap, edges drawn through a box, ends off their box, lines hugging a border, ports shared by two lines (ends within 10 px on one box), lines that run alongside each other, crossings, bends, and how much longer the edges are than the shortest line in the diagram's own style (straight for a flowchart, right-angled for class and state), counted on the lines as drawn. Re-routed lines keep the normal layout's look: straight where nothing is in the way, otherwise the shortest way round the other boxes, each end on the side facing its target, ends spread along the side, labels near the source; class and state diagrams draw them right-angled (the lines a drag leaves alone stay as the normal layout draws them). If a pin puts something left of or above the origin the whole drawing is shifted back by the same amount. In the WebAssembly build, `render_svg_with_layout(src, theme, layout)`, `to_excalidraw_with_layout(src, layout)` and `to_excalidraw_svg_with_layout(src, theme, layout)` take the layout as text (any of the above; "" pins nothing), and an optional [line shape](lines.md) after it.
