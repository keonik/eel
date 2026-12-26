# Every Mermaid diagram type

eel on the left, Mermaid 13.0.0 in Chromium on the right, on the same input, with `--theme default` so colours compare.
Without `--theme`, eel uses its own `paper` theme ([themes](themes.md)).
The inputs are examples from Mermaid's documentation and tests, held in `tests/corpus/`. They are small; large diagrams are in the [gallery](gallery.md), and known differences in [quality](quality.md).

## erDiagram

![erDiagram: eel and Mermaid](images/gallery/type-er.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/entityRelationshipDiagram.md#4` in [`tests/corpus/er.json`](../tests/corpus/er.json).

## flowchart

![flowchart: eel and Mermaid](images/gallery/type-flowchart.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/flowchart.md#8` in [`tests/corpus/flowchart.json`](../tests/corpus/flowchart.json).

## classDiagram

![classDiagram: eel and Mermaid](images/gallery/type-class.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/classDiagram.md#3` in [`tests/corpus/class.json`](../tests/corpus/class.json).

## stateDiagram

![stateDiagram: eel and Mermaid](images/gallery/type-state.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/stateDiagram.md#20` in [`tests/corpus/state.json`](../tests/corpus/state.json).
eel says: 3 style properties were not understood (only fill, stroke, stroke-width, color and stroke-dasharray are drawn).

## sequenceDiagram

![sequenceDiagram: eel and Mermaid](images/gallery/type-sequence.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `doc/packages/docs/community/plugin-makers-guide.md#0` in [`tests/corpus/sequence.json`](../tests/corpus/sequence.json).

## gantt

![gantt: eel and Mermaid](images/gallery/type-gantt.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/gantt.md#10` in [`tests/corpus/gantt.json`](../tests/corpus/gantt.json).

## gitGraph

![gitGraph: eel and Mermaid](images/gallery/type-gitgraph.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/gitgraph.md#14` in [`tests/corpus/gitgraph.json`](../tests/corpus/gitgraph.json).
eel says: the drop shadow behind branch labels and tags is not drawn.

## requirementDiagram

![requirementDiagram: eel and Mermaid](images/gallery/type-requirement.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/requirementDiagram.md#3` in [`tests/corpus/requirement.json`](../tests/corpus/requirement.json).

## C4

![C4: eel and Mermaid](images/gallery/type-c4.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/c4.md#5` in [`tests/corpus/c4.json`](../tests/corpus/c4.json).

## c4-beta

![c4-beta: eel and Mermaid](images/gallery/type-c4beta.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `e2e/c4beta/pr-check/tag-styles.mmd` in [`tests/corpus/c4beta.json`](../tests/corpus/c4beta.json).

## architecture

![architecture: eel and Mermaid](images/gallery/type-architecture.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/architecture.md#4` in [`tests/corpus/architecture.json`](../tests/corpus/architecture.json).

## block

![block: eel and Mermaid](images/gallery/type-block.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/block.md#23` in [`tests/corpus/block.json`](../tests/corpus/block.json).

## packet

![packet: eel and Mermaid](images/gallery/type-packet.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/packet.md#1` in [`tests/corpus/packet.json`](../tests/corpus/packet.json).

## json

![json: eel and Mermaid](images/gallery/type-jsondiagram.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `e2e/json/pr-check/fruits.mmd` in [`tests/corpus/jsondiagram.json`](../tests/corpus/jsondiagram.json).
eel says: the box drop shadow of Mermaid's redux themes is not drawn.

## yaml

![yaml: eel and Mermaid](images/gallery/type-yaml.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `e2e/yaml/baseline/scalars.mmd` in [`tests/corpus/yaml.json`](../tests/corpus/yaml.json).
eel says: the box drop shadow of Mermaid's redux themes is not drawn; alias edges are dashed lines that go round the boxes in the gaps between ranks; Mermaid's router also steers clear of the boxes in between.

## usecase

![usecase: eel and Mermaid](images/gallery/type-usecase.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/usecase.md#23` in [`tests/corpus/usecase.json`](../tests/corpus/usecase.json).

## journey

![journey: eel and Mermaid](images/gallery/type-journey.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/userJourney.md#1` in [`tests/corpus/journey.json`](../tests/corpus/journey.json).

## timeline

![timeline: eel and Mermaid](images/gallery/type-timeline.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/timeline.md#9` in [`tests/corpus/timeline.json`](../tests/corpus/timeline.json).

## kanban

![kanban: eel and Mermaid](images/gallery/type-kanban.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/kanban.md#3` in [`tests/corpus/kanban.json`](../tests/corpus/kanban.json).

## eventmodeling

![eventmodeling: eel and Mermaid](images/gallery/type-eventmodeling.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/eventmodeling.md#5` in [`tests/corpus/eventmodeling.json`](../tests/corpus/eventmodeling.json).

## agentflow

![agentflow: eel and Mermaid](images/gallery/type-agentflow.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/agentflow.md#3` in [`tests/corpus/agentflow.json`](../tests/corpus/agentflow.json).

## sankey

![sankey: eel and Mermaid](images/gallery/type-sankey.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/sankey.md#8` in [`tests/corpus/sankey.json`](../tests/corpus/sankey.json).

## zenuml

![zenuml: eel and Mermaid](images/gallery/type-zenuml.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `doc/packages/docs/syntax/zenuml.md#7` in [`tests/corpus/zenuml.json`](../tests/corpus/zenuml.json).
eel says: the participant drop shadows of Mermaid's redux themes are not drawn.

## pie

![pie: eel and Mermaid](images/gallery/type-pie.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/pie.md#2` in [`tests/corpus/pie.json`](../tests/corpus/pie.json).

## quadrantChart

![quadrantChart: eel and Mermaid](images/gallery/type-quadrant.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/quadrantChart.md#3` in [`tests/corpus/quadrant.json`](../tests/corpus/quadrant.json).

## xychart

![xychart: eel and Mermaid](images/gallery/type-xychart.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/xyChart.md#3` in [`tests/corpus/xychart.json`](../tests/corpus/xychart.json).

## radar

![radar: eel and Mermaid](images/gallery/type-radar.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/radar.md#3` in [`tests/corpus/radar.json`](../tests/corpus/radar.json).

## mindmap

![mindmap: eel and Mermaid](images/gallery/type-mindmap.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/mindmap.md#11` in [`tests/corpus/mindmap.json`](../tests/corpus/mindmap.json).

## treemap

![treemap: eel and Mermaid](images/gallery/type-treemap.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/treemap.md#7` in [`tests/corpus/treemap.json`](../tests/corpus/treemap.json).

## treeView

![treeView: eel and Mermaid](images/gallery/type-treeview.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/treeView.md#7` in [`tests/corpus/treeview.json`](../tests/corpus/treeview.json).
eel says: icons not drawn (no icon packs): material-icon-theme:react-ts, material-icon-theme:typescript, material-icon-theme:docker; each shows as a `?` square, as in Mermaid with no icons extension.

## ishikawa

![ishikawa: eel and Mermaid](images/gallery/type-ishikawa.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/ishikawa.md#1` in [`tests/corpus/ishikawa.json`](../tests/corpus/ishikawa.json).

## wardley

![wardley: eel and Mermaid](images/gallery/type-wardley.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/wardley.md#19` in [`tests/corpus/wardley.json`](../tests/corpus/wardley.json).

## venn

![venn: eel and Mermaid](images/gallery/type-venn.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/venn.md#2` in [`tests/corpus/venn.json`](../tests/corpus/venn.json).

## cynefin

![cynefin: eel and Mermaid](images/gallery/type-cynefin.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `cynefin-cases/docs-syntax-template` in [`tests/corpus/cynefin.json`](../tests/corpus/cynefin.json).

## railroad

![railroad: eel and Mermaid](images/gallery/type-railroad.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `v12-docs/railroad.md#14` in [`tests/corpus/railroad.json`](../tests/corpus/railroad.json).

## info

![info: eel and Mermaid](images/gallery/type-info.png)

`eel diagram.mmd --theme default -o diagram.svg`. Source: `e2e/state-diagram-v2/nightly-check/v2-should-render-a-simple-info.mmd` in [`tests/corpus/info.json`](../tests/corpus/info.json).
