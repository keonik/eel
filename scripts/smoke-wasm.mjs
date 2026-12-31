// Smoke test for the wasm package: node scripts/smoke-wasm.mjs [pkg-dir]
import { createRequire } from "node:module";
import assert from "node:assert/strict";
import path from "node:path";
const require = createRequire(import.meta.url);
const eel = require(path.resolve(process.argv[2] ?? "pkg", "eel.js"));

const flow = "flowchart LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C[Done]\n";
const er = "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  CUSTOMER { int id PK }\n";

for (const [name, src] of [["flowchart", flow], ["er", er]]) {
  const svg = eel.render_svg(src, "paper");
  assert.match(svg, /^<svg/, `${name}: svg`);
  assert.match(eel.render_svg(src, "dark"), /^<svg/);
  assert.match(eel.to_excalidraw(src), /"elements"/, `${name}: excalidraw`);
  assert.match(eel.to_excalidraw_svg(src, ""), /^<svg/, `${name}: excalidraw.svg`);
}
// a dragged node: pin it with a layout and the SVG keeps it there
const scene = JSON.parse(eel.to_excalidraw(flow));
const node = scene.elements.find((e) => e.customData?.eel?.pin?.id === "B");
node.x += 30;
node.y += 90;
const moved = eel.render_svg_with_layout(flow, "paper", JSON.stringify(scene));
assert.match(moved, /<metadata id="eel-layout">/);
assert.match(eel.render_svg_with_layout(flow, "", ""), /<metadata id="eel-layout">/);
assert.match(eel.to_excalidraw_with_layout(flow, moved), /"elements"/);
assert.match(eel.to_excalidraw_svg_with_layout(flow, "", moved), /^<svg/);
assert.throws(() => eel.render_svg_with_layout(flow, "", "{"), /layout/);
assert.throws(() => eel.render_svg("erDiagram\n A ||--o{ B\n ???", ""), /line|parse|expected/i);
assert.throws(() => eel.render_svg(flow, "nope"), /unknown theme/);
const fork = `${flow}  A --> C\n`;
for (const lines of ["curved", "orthogonal"]) {
  assert.notEqual(eel.render_svg(fork, "", lines), eel.render_svg(fork, ""), lines);
  assert.match(eel.render_svg_with_layout(flow, "", "", lines), /<metadata id="eel-layout">/);
  assert.match(eel.to_excalidraw(er, lines), /"elements"/);
}
assert.equal(eel.render_svg(flow, "", "straight"), eel.render_svg(flow, ""));
assert.throws(() => eel.render_svg(flow, "", "wavy"), /straight, curved, orthogonal/);
console.log("wasm smoke test ok");
