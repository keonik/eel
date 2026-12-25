import * as generators from 'drizzle-dbml-generator';

const [, , schemaPath, dialect, out] = process.argv;

async function main() {
  const schema = await import(schemaPath);
  (dialect === 'pg' ? generators.pgGenerate : generators.sqliteGenerate)({ schema, out, relational: false });
}

main();
