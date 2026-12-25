import { readFileSync, writeFileSync, readdirSync, statSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, relative } from 'node:path';

const require = createRequire(join(process.env.GRAPHQL_NODE_DIR, 'noop.js'));
const { parse, buildSchema, isObjectType, isInterfaceType, isInputObjectType, isUnionType, getNamedType } = require('graphql');

const files = (root) => readdirSync(root).sort().flatMap((entry) => {
  const path = join(root, entry);
  if (statSync(path).isDirectory()) return files(path);
  return /\.(graphql|graphqls|gql)$/.test(entry) ? [path] : [];
});

const BASES = {
  ObjectTypeExtension: 'type',
  InterfaceTypeExtension: 'interface',
  InputObjectTypeExtension: 'input',
  UnionTypeExtension: 'union',
  EnumTypeExtension: 'enum',
  ScalarTypeExtension: 'scalar',
};

const withMissingBases = (source) => {
  const { definitions } = parse(source);
  const defined = new Set(definitions.filter((d) => d.kind.endsWith('Definition')).map((d) => d.name?.value));
  const missing = new Map();
  for (const d of definitions) {
    if (BASES[d.kind] && !defined.has(d.name.value)) missing.set(d.name.value, `${BASES[d.kind]} ${d.name.value}`);
  }
  return [source, ...missing.values()].join('\n');
};

const drawnGraph = (source) => {
  let schema;
  try {
    schema = buildSchema(withMissingBases(source), { assumeValid: true, assumeValidSDL: true });
  } catch {
    return undefined;
  }
  const types = Object.values(schema.getTypeMap()).filter((t) => !t.name.startsWith('__')
    && (isObjectType(t) || isInterfaceType(t) || isInputObjectType(t) || isUnionType(t)));
  const names = new Set(types.map((t) => t.name));
  const links = new Set();
  const link = (from, to) => names.has(to) && links.add(`${from}>${to}`);
  for (const type of types) {
    if (isUnionType(type)) for (const member of type.getTypes()) link(type.name, member.name);
    else {
      for (const field of Object.values(type.getFields())) link(type.name, getNamedType(field.type)?.name);
      if (!isInputObjectType(type)) for (const other of type.getInterfaces()) link(type.name, other.name);
    }
  }
  return { types: [...names].sort(), links: [...links].sort() };
};

const expected = (source) => {
  try {
    const model = parse(source, { noLocation: true });
    return { ok: true, model, graph: drawnGraph(source) };
  } catch (error) {
    if (error.name !== 'GraphQLError') throw error;
    return { ok: false, error: error.message };
  }
};

let cases;
if (process.env.SOURCES_JSON) {
  cases = JSON.parse(readFileSync(process.env.SOURCES_JSON, 'utf8'));
} else if (process.env.FILES) {
  cases = files(process.env.FILES).map((path) => ({ id: relative(process.env.FILES, path), source: readFileSync(path, 'utf8') }));
} else {
  const recorded = readFileSync(process.env.RECORDED, 'utf8').trim().split('\n').map((line) => JSON.parse(line));
  cases = [...new Set(recorded)].map((source, n) => ({ id: `graphql-js/${n}`, source }));
}

const records = cases.map(({ id, source }) => {
  const text = source.toWellFormed();
  return { id, source: text, ...expected(text) };
});
writeFileSync(process.argv[2], `[\n${records.map((r) => JSON.stringify(r).toWellFormed()).join(',\n')}\n]\n`);
console.error(`${records.length} cases (${records.filter((r) => r.ok).length} accepted)`);
