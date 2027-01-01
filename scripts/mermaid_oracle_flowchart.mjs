// Dumps what Mermaid 13's own parser makes of every flowchart case, as the expected side of the
// flowchart conformance test. Needs a Mermaid 13 install:
//   MERMAID_NODE_DIR=<dir with node_modules/mermaid13> MERMAID_REPO=<mermaid checkout> \
//     node scripts/mermaid_oracle_flowchart.mjs [out=tests/corpus/flowchart.json]
// Cases: Mermaid's conformance corpus (flowchart-*.json), its e2e fixtures, dev-diagrams and the
// docs' ```mermaid blocks (kept only when Mermaid detects a flowchart), the flowchart error
// corpus. With SOURCES_JSON (a JSON array of strings) it dumps just those (differential fuzzing).
// Each record: {id, source, ok, error | model, type}. `model` is `prepare(src).parse.model` with
// the AST ids (`ast`), `warnings` and the source `range`s of links and callbacks removed: they
// are offsets into the UTF-16 text, which a renderer has no use for.
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const nodeDir = process.env.MERMAID_NODE_DIR;
const repo = process.env.MERMAID_REPO;
if (!nodeDir || !repo) { console.error('set MERMAID_NODE_DIR and MERMAID_REPO'); process.exit(2); }
const req = createRequire(path.join(nodeDir, 'package.json'));
const mermaid = (await import(req.resolve(process.env.MERMAID_PKG || 'mermaid13'))).default;

const FLOW = new Set(['flowchart-v2', 'flowchart-elk', 'swimlane']);
const corpus = path.join(repo, 'packages/conformance/corpus');
const cases = []; // {id, source, always}
const walk = (dir, ext, out = []) => {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    if (e.name === 'node_modules' || e.name.startsWith('.')) continue;
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p, ext, out); else if (p.endsWith(ext)) out.push(p);
  }
  return out.sort();
};
if (process.env.SOURCES_JSON) {
  JSON.parse(fs.readFileSync(process.env.SOURCES_JSON, 'utf8')).forEach((source, i) => cases.push({ id: 'fuzz/' + i, source, always: true }));
} else {
  for (const f of ['flowchart-cases.json', 'flowchart-v12-specs.json'])
    for (const c of JSON.parse(fs.readFileSync(path.join(corpus, f), 'utf8'))) cases.push({ id: c.id, source: c.source, always: true });
  for (const f of walk(path.join(repo, 'e2e/diagrams/flowchart'), '.mmd'))
    cases.push({ id: 'e2e/' + path.relative(path.join(repo, 'e2e/diagrams/flowchart'), f), source: fs.readFileSync(f, 'utf8'), always: true });
  for (const f of walk(path.join(repo, 'dev-diagrams'), '.mmd'))
    cases.push({ id: 'dev/' + path.relative(path.join(repo, 'dev-diagrams'), f), source: fs.readFileSync(f, 'utf8') });
  for (const root of ['docs', 'packages/docs', 'v13/docs'])
    if (fs.existsSync(path.join(repo, root)))
      for (const f of walk(path.join(repo, root), '.md')) {
        const text = fs.readFileSync(f, 'utf8');
        let n = 0;
        for (const m of text.matchAll(/```mermaid[^\n]*\n([\s\S]*?)```/g))
          cases.push({ id: `doc/${path.relative(repo, f)}#${n++}`, source: m[1] });
      }
  try {
    const { FLOWCHART_ERRORS } = await import(path.join(repo, 'packages/conformance/src/flowchart/error-corpus.ts'));
    for (const [name, source] of FLOWCHART_ERRORS) cases.push({ id: 'err/' + name, source, always: true });
  } catch (e) { console.error('error corpus not loaded:', e.message); }
}

const strip = (o) => JSON.parse(JSON.stringify(o, (k, v) => (k === 'ast' || k === 'warnings' || k === 'range' ? undefined : v instanceof Map ? [...v] : v)));
const seen = new Set();
const out = [];
for (const c of cases) {
  if (seen.has(c.source)) continue;
  seen.add(c.source);
  let r;
  try {
    const p = await mermaid.prepare(c.source);
    if (FLOW.has(p.diagramType)) r = { ok: true, type: p.diagramType, model: strip(p.parse.model) };
    else if (c.always) r = { ok: false, error: 'not a flowchart: ' + p.diagramType };
    else continue;
  } catch (e) {
    r = { ok: false, error: String((e && e.message) || e).split('\n')[0].slice(0, 160) };
    if (!c.always && !/^\s*(%%.*\n|\s)*(graph|flowchart|swimlane)/.test(c.source.replace(/^---[\s\S]*?\n---\s*\n/, ''))) continue;
  }
  out.push({ id: c.id, source: c.source, ...r });
}
fs.writeFileSync(process.argv[2] || 'tests/corpus/flowchart.json', JSON.stringify(out));
const ok = out.filter((x) => x.ok).length;
console.error(`${out.length} unique cases (${cases.length} total): ${ok} accepted, ${out.length - ok} rejected`);
