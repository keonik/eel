// Dumps what Mermaid 13's own parser makes of every ER case, as the expected side of the
// conformance test. Needs a Mermaid 13 install:  MERMAID_NODE_DIR=<dir with node_modules/mermaid13>
//   cases come from Mermaid's conformance corpus (MERMAID_REPO) and e2e fixtures (FIXTURES dir of .mmd)
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const nodeDir = process.env.MERMAID_NODE_DIR;
const repo = process.env.MERMAID_REPO;
if (!nodeDir || !repo) { console.error('set MERMAID_NODE_DIR and MERMAID_REPO'); process.exit(2); }
const req = createRequire(path.join(nodeDir, 'package.json'));
const mermaid = (await import(req.resolve(process.env.MERMAID_PKG || 'mermaid13'))).default;

const corpus = path.join(repo, 'packages/conformance/corpus');
const cases = [];
if (process.env.SOURCES_JSON) {
  // a plain array of source strings (used for differential fuzzing)
  JSON.parse(fs.readFileSync(process.env.SOURCES_JSON, 'utf8')).forEach((source, i) => cases.push({ id: 'fuzz/' + i, source }));
} else for (const f of ['er-cases.json', 'er-v12-specs.json']) {
  for (const c of JSON.parse(fs.readFileSync(path.join(corpus, f), 'utf8'))) cases.push({ id: c.id, source: c.source });
}
const fx = process.env.SOURCES_JSON ? undefined : process.env.FIXTURES;
if (fx) for (const f of fs.readdirSync(fx).sort()) if (f.endsWith('.mmd')) cases.push({ id: 'e2e/' + f, source: fs.readFileSync(path.join(fx, f), 'utf8') });

const walk = (dir) => fs.existsSync(dir) ? fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => e.name === 'node_modules' ? [] : e.isDirectory() ? walk(path.join(dir, e.name)) : e.name.endsWith('.md') ? [path.join(dir, e.name)] : []).sort() : [];
if (!process.env.SOURCES_JSON)
  for (const root of ['docs', 'packages/docs', 'v13/docs'])
    for (const f of walk(path.join(repo, root))) {
      let n = 0;
      for (const m of fs.readFileSync(f, 'utf8').matchAll(/```mermaid[^\n]*\n([\s\S]*?)```/g)) {
        if (/^\s*erDiagram/.test(m[1])) cases.push({ id: `doc/${path.relative(repo, f)}#${n}`, source: m[1] });
        n++;
      }
    }

const strip = (o) => JSON.parse(JSON.stringify(o, (k, v) => (k === 'id' || k === 'warnings' ? undefined : v)));
const seen = new Map();
const out = [];
for (const c of cases) {
  if (seen.has(c.source)) continue;
  seen.set(c.source, c.id);
  let r;
  try {
    const p = await mermaid.prepare(c.source);
    r = p.diagramType === 'er' ? { ok: true, model: strip(p.parse.model) } : { ok: false, error: 'not an er diagram: ' + p.diagramType };
  } catch (e) {
    r = { ok: false, error: String(e && e.message || e).split('\n')[0].slice(0, 160) };
  }
  out.push({ id: c.id, source: c.source, ...r });
}
fs.writeFileSync(process.argv[2] || 'tests/corpus/er.json', JSON.stringify(out));
const ok = out.filter((x) => x.ok).length;
console.error(`${out.length} unique cases (${cases.length} total): ${ok} accepted, ${out.length - ok} rejected`);
