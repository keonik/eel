import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const nodeDir = process.env.DBML_NODE_DIR;
const repo = process.env.DBML_REPO;
const sourcesJson = process.env.SOURCES_JSON;
if (!nodeDir || (!repo && !sourcesJson && !process.env.FIXTURES)) {
  console.error('set DBML_NODE_DIR and DBML_REPO (or SOURCES_JSON, or FIXTURES)');
  process.exit(2);
}
const req = createRequire(path.join(nodeDir, 'package.json'));
const { Parser } = await import(req.resolve('@dbml/core'));

const walk = (dir, keep) =>
  fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) return e.name === 'node_modules' ? [] : walk(p, keep);
    return keep(p) ? [p] : [];
  }).sort();

const literals = (text) => {
  const found = [];
  const re = /`((?:\\[\s\S]|[^`\\])*)`/g;
  for (let m = re.exec(text); m; m = re.exec(text)) {
    const body = m[1];
    if (body.includes('${') || !/^\s*(Table|Enum|Ref|TableGroup|TablePartial|Project|Note|Records)\b/i.test(body)) continue;
    found.push(body.replace(/\\([`\\$])/g, '$1'));
  }
  return found;
};

const cases = [];
if (sourcesJson) {
  JSON.parse(fs.readFileSync(sourcesJson, 'utf8')).forEach((source, i) => cases.push({ id: 'fuzz/' + i, source }));
} else {
  if (repo) {
    const packages = path.join(repo, 'packages');
    const snapshots = path.join(packages, 'dbml-parse/__tests__/snapshots');
    const inSnapshots = (p) => p.startsWith(snapshots + path.sep) && path.basename(path.dirname(p)) === 'input';
    const tests = ['dbml-parse/__tests__', 'dbml-core/__tests__'].map((d) => path.join(packages, d));
    const dbml = tests.flatMap((d) => walk(d, (p) => p.endsWith('.dbml')));
    for (const p of [...dbml.filter(inSnapshots), ...dbml.filter((p) => !inSnapshots(p))]) {
      cases.push({ id: path.relative(packages, p).split(path.sep).join('/'), source: fs.readFileSync(p, 'utf8') });
    }
    for (const p of tests.flatMap((d) => walk(d, (f) => f.endsWith('.test.ts')))) {
      literals(fs.readFileSync(p, 'utf8')).forEach((source, i) =>
        cases.push({ id: path.relative(packages, p).split(path.sep).join('/') + '#' + i, source }));
    }
  }
  const fixtures = process.env.FIXTURES;
  if (fixtures) for (const p of walk(fixtures, (f) => f.endsWith('.dbml'))) cases.push({ id: 'file/' + path.relative(fixtures, p), source: fs.readFileSync(p, 'utf8') });
}

const bare = (v) =>
  v === null || v === undefined || v === false || v === '' || (Array.isArray(v) && v.length === 0);
const lean = (o) => Object.fromEntries(Object.entries(o).filter(([, v]) => !bare(v)));
const schema = (s) => (s === 'public' ? undefined : s);
const key = (o) => JSON.stringify([o.schema ?? '', o.name ?? '']);
const sorted = (list, by = key) => [...list].sort((a, b) => (by(a) < by(b) ? -1 : by(a) > by(b) ? 1 : 0));

const normalise = (database) => {
  const db = database.export();
  const tables = [];
  const enums = [];
  const refs = [];
  const tableGroups = [];
  for (const s of db.schemas) {
    for (const t of s.tables) {
      tables.push(lean({
        schema: schema(s.name),
        name: t.name,
        alias: t.alias,
        note: t.note,
        headerColor: t.headerColor,
        partials: (t.partials ?? []).map((p) => p.name).sort(),
        fields: t.fields.map((f) => lean({
          name: f.name,
          typeSchema: schema(f.type.schemaName),
          type: f.type.type_name,
          pk: f.pk,
          unique: f.unique,
          notNull: f.not_null,
          increment: f.increment,
          default: f.dbdefault ? { type: f.dbdefault.type, value: String(f.dbdefault.value) } : undefined,
          note: f.note,
        })),
        indexes: (t.indexes ?? []).map((i) => lean({
          columns: i.columns.map((c) => ({ type: c.type, value: c.value })),
          pk: i.pk,
          unique: i.unique,
          name: i.name,
          type: i.type,
          note: i.note,
        })),
      }));
    }
    for (const e of s.enums) {
      enums.push(lean({ schema: schema(s.name), name: e.name, values: e.values.map((v) => lean({ name: v.name, note: v.note })) }));
    }
    for (const r of s.refs) {
      refs.push(lean({
        name: r.name,
        onDelete: r.onDelete,
        onUpdate: r.onUpdate,
        endpoints: r.endpoints.map((e) => lean({ schema: schema(e.schemaName), table: e.tableName, fields: e.fieldNames, relation: e.relation })),
      }));
    }
    for (const g of s.tableGroups) {
      tableGroups.push(lean({
        schema: schema(s.name),
        name: g.name,
        note: g.note,
        color: g.color,
        tables: sorted(g.tables.map((t) => lean({ schema: schema(t.schemaName), name: t.tableName }))),
      }));
    }
  }
  return lean({
    tables: sorted(tables),
    enums: sorted(enums),
    refs: sorted(refs, (r) => JSON.stringify(r.endpoints)),
    tableGroups: sorted(tableGroups),
    notes: sorted((db.notes ?? []).map((n) => lean({ name: n.name, content: n.content }))),
    project: database.name || database.databaseType || database.note ? lean({ name: database.name, databaseType: database.databaseType, note: database.note }) : undefined,
  });
};

const describe = (e) => {
  const first = e?.diags?.[0];
  return String(first ? `${first.message} (line ${first.location?.start?.line})` : e?.message ?? e).split('\n')[0].slice(0, 160).toWellFormed();
};

const seen = new Set();
const out = [];
for (const c of cases) {
  if (seen.has(c.source)) continue;
  seen.add(c.source);
  let r;
  try {
    r = { ok: true, model: normalise(new Parser().parse(c.source, 'dbmlv2')) };
  } catch (e) {
    r = { ok: false, error: describe(e) };
  }
  out.push({ id: c.id, source: c.source, ...r });
}
fs.writeFileSync(process.argv[2] || 'tests/corpus/dbml.json', JSON.stringify(out));
const ok = out.filter((x) => x.ok).length;
console.error(`${out.length} unique cases (${cases.length} total): ${ok} accepted, ${out.length - ok} rejected`);
