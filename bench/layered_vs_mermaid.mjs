#!/usr/bin/env node
// Compares eel's layered layout engine with Mermaid 13's flowchart layout on identical graphs.
//
//   cargo build --release --example layered_bench
//   node bench/layered_vs_mermaid.mjs [sizes=100,500,2000] [shapes=random,layered,tree,clusters,labels]
//
// What is measured, per graph (same node sizes and edges are fed to both engines):
//   mermaid layout  : the `layered` engine of Mermaid 13 called on its own (LayoutGraph -> LayoutModel)
//   mermaid render  : mermaid.render() of the equivalent flowchart text (parse + layout + SVG)
//   eel layout  : eel::layered::layout, best of 7 in-process runs (examples/layered_bench solve)
// and, on the two layouts' edge polylines, computed by the same code here:
//   crossings       : proper crossings between segments of edges that share no node
//   length          : summed polyline length
//   area            : bounding box area
//   pts/edge        : route points per edge
//
// Env: MERMAID_SRC (path to packages/core/src/layout/layered/index.ts), MERMAID_DIST (mermaid.core.mjs of
// an installed mermaid 13), RUNS (timing repetitions, default adaptive).
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';

const HOME = os.homedir();
const SRC = process.env.MERMAID_SRC ?? `${HOME}/Development/open-source-apps/mermaid/packages/core/src/layout/layered/index.ts`;
const DIST = process.env.MERMAID_DIST ?? `${HOME}/Development/experiments/erd-render-bench/node_modules/mermaid13/dist/mermaid.core.mjs`;
const ROOT = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..');
const BIN = `${ROOT}/target/release/examples/layered_bench`;
const sizes = (process.argv[2] ?? '100,500,2000').split(',').map(Number);
const shapes = (process.argv[3] ?? 'random,layered,tree,clusters,labels').split(',');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'layered-bench-'));

const { layered } = await import(SRC);
const mermaid = (await import(DIST)).default;
mermaid.initialize({ htmlLabels: false, maxTextSize: 9e7, maxEdges: 1e7, logLevel: 'fatal' });

const median = (a) => [...a].sort((x, y) => x - y)[a.length >> 1];

function toLayoutGraph(g) {
  const parentOf = new Map();
  g.clusters.forEach((c, i) => {
    c.nodes.forEach((v) => parentOf.set(`n${v}`, `c${i}`));
  });
  const groupParent = new Map();
  g.clusters.forEach((c, i) => c.children.forEach((d) => groupParent.set(`c${d}`, `c${i}`)));
  return {
    direction: 'TB',
    nodes: g.nodes.map(([w, h], i) => ({ id: `n${i}`, width: w, height: h, ...(parentOf.has(`n${i}`) ? { parent: parentOf.get(`n${i}`) } : {}) })),
    edges: g.edges.map(([a, b, l], i) => ({ id: `e${i}`, source: `n${a}`, target: `n${b}`, minLen: 1, ...(l ? { label: { width: l[0], height: l[1] } } : {}) })),
    groups: g.clusters.map((c, i) => ({
      id: `c${i}`,
      ...(groupParent.has(`c${i}`) ? { parent: groupParent.get(`c${i}`) } : {}),
      padding: { top: c.pad + c.title[1], right: c.pad, bottom: c.pad, left: c.pad },
      title: { width: c.title[0], height: c.title[1] },
    })),
    spacing: { node: 50, rank: 50, edge: 20 },
  };
}

function toMermaidText(g) {
  const lines = ['flowchart TB'];
  const inner = new Set();
  g.clusters.forEach((c) => c.children.forEach((d) => inner.add(d)));
  const emit = (i, ind) => {
    const c = g.clusters[i];
    lines.push(`${ind}subgraph c${i}["cluster ${i}"]`);
    c.nodes.forEach((v) => lines.push(`${ind}  n${v}["n${v}"]`));
    c.children.forEach((d) => emit(d, ind + '  '));
    lines.push(`${ind}end`);
  };
  g.clusters.forEach((_, i) => {
    if (!inner.has(i)) emit(i, '');
  });
  g.edges.forEach(([a, b, l]) => lines.push(l ? `n${a} -->|"label"| n${b}` : `n${a} --> n${b}`));
  return lines.join('\n');
}

function crossings(routes, ends) {
  const segs = [];
  routes.forEach((r, e) => {
    for (let i = 0; i + 1 < r.length; i++) segs.push([e, r[i][0], r[i][1], r[i + 1][0], r[i + 1][1]]);
  });
  const cell = 150;
  const grid = new Map();
  segs.forEach((s, i) => {
    const x0 = Math.floor(Math.min(s[1], s[3]) / cell), x1 = Math.floor(Math.max(s[1], s[3]) / cell);
    const y0 = Math.floor(Math.min(s[2], s[4]) / cell), y1 = Math.floor(Math.max(s[2], s[4]) / cell);
    for (let x = x0; x <= x1; x++) for (let y = y0; y <= y1; y++) {
      const k = x * 100003 + y;
      let l = grid.get(k);
      if (!l) grid.set(k, (l = []));
      l.push(i);
    }
  });
  let n = 0;
  for (const [k, list] of grid) {
    const cy = ((k % 100003) + 100003) % 100003, cx = (k - (k % 100003)) / 100003;
    for (let i = 0; i < list.length; i++) for (let j = i + 1; j < list.length; j++) {
      const a = segs[list[i]], b = segs[list[j]];
      if (a[0] === b[0]) continue;
      const [a0, a1] = ends[a[0]], [b0, b1] = ends[b[0]];
      if (a0 === b0 || a0 === b1 || a1 === b0 || a1 === b1) continue;
      const d = (a[3] - a[1]) * (b[4] - b[2]) - (a[4] - a[2]) * (b[3] - b[1]);
      if (Math.abs(d) < 1e-9) continue;
      const t = ((b[1] - a[1]) * (b[4] - b[2]) - (b[2] - a[2]) * (b[3] - b[1])) / d;
      const u = ((b[1] - a[1]) * (a[4] - a[2]) - (b[2] - a[2]) * (a[3] - a[1])) / d;
      if (t > 1e-4 && t < 1 - 1e-4 && u > 1e-4 && u < 1 - 1e-4) {
        const px = a[1] + t * (a[3] - a[1]), py = a[2] + t * (a[4] - a[2]);
        if (Math.floor(px / cell) === Math.floor(cx) && Math.floor(py / cell) === Math.floor(cy)) n++;
      }
    }
  }
  return n;
}

function stats(routes, ends, w, h) {
  let len = 0, pts = 0;
  for (const r of routes) {
    pts += r.length;
    for (let i = 0; i + 1 < r.length; i++) len += Math.hypot(r[i + 1][0] - r[i][0], r[i + 1][1] - r[i][1]);
  }
  return { crossings: crossings(routes, ends), length: Math.round(len), area: Math.round((w * h) / 1000), ptsPerEdge: +(pts / routes.length).toFixed(2) };
}

const rows = [];
for (const shape of shapes) {
  for (const n of sizes) {
    const gfile = `${tmp}/${shape}-${n}.json`;
    execFileSync(BIN, ['gen', shape, String(n), gfile]);
    const g = JSON.parse(fs.readFileSync(gfile, 'utf8'));
    const ends = g.edges.map(([a, b]) => [a, b]);
    const reps = Number(process.env.RUNS) || (n <= 500 ? 7 : 3);

    // mermaid layout only
    const lg = toLayoutGraph(g);
    let model, errL = null;
    const tl = [];
    try {
      model = layered(lg); // warm
      for (let i = 0; i < reps; i++) {
        const t = performance.now();
        model = layered(lg);
        tl.push(performance.now() - t);
      }
    } catch (e) {
      errL = String(e.message ?? e).slice(0, 80);
    }
    // mermaid render
    const text = toMermaidText(g);
    const tr = [];
    let errR = null;
    try {
      await mermaid.render('w' + shape + n, text);
      for (let i = 0; i < Math.max(2, reps >> 1); i++) {
        const t = performance.now();
        await mermaid.render(`r${shape}${n}_${i}`, text);
        tr.push(performance.now() - t);
      }
    } catch (e) {
      errR = String(e.message ?? e).slice(0, 80);
    }
    // ours
    const ofile = `${tmp}/${shape}-${n}.ours.json`;
    execFileSync(BIN, ['solve', gfile, ofile]);
    const ours = JSON.parse(fs.readFileSync(ofile, 'utf8'));
    const os_ = stats(ours.routes.map((r) => r), ends, ours.size[0], ours.size[1]);
    const row = { shape, n, edges: g.edges.length, ours_ms: +ours.ms.toFixed(2), ours: os_ };
    if (!errL) {
      const mroutes = g.edges.map((_, i) => model.edges.get(`e${i}`).points.map((p) => [p.x, p.y]));
      row.mermaid_layout_ms = +median(tl).toFixed(1);
      row.mermaid = stats(mroutes, ends, model.width, model.height);
    } else row.mermaid_layout_err = errL;
    if (!errR) row.mermaid_render_ms = +median(tr).toFixed(1);
    else row.mermaid_render_err = errR;
    rows.push(row);
    const f = (x) => (x === undefined ? '-' : x);
    console.log(
      `${shape.padEnd(9)} ${String(n).padStart(5)}n ${String(g.edges.length).padStart(5)}e | ours ${String(row.ours_ms).padStart(8)}ms | mermaid layout ${String(f(row.mermaid_layout_ms)).padStart(8)}ms render ${String(f(row.mermaid_render_ms)).padStart(8)}ms | speedup layout ${row.mermaid_layout_ms ? (row.mermaid_layout_ms / row.ours_ms).toFixed(0) + 'x' : '-'} render ${row.mermaid_render_ms ? (row.mermaid_render_ms / row.ours_ms).toFixed(0) + 'x' : '-'}\n` +
        `            crossings ours ${os_.crossings} vs mermaid ${row.mermaid?.crossings ?? '-'} | length ours ${os_.length} vs ${row.mermaid?.length ?? '-'} | area(k) ${os_.area} vs ${row.mermaid?.area ?? '-'} | pts/edge ${os_.ptsPerEdge} vs ${row.mermaid?.ptsPerEdge ?? '-'}`,
    );
  }
}
fs.writeFileSync(`${ROOT}/bench/layered-vs-mermaid.json`, JSON.stringify(rows, null, 1));
console.log(`wrote bench/layered-vs-mermaid.json`);
