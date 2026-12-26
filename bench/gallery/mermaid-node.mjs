import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(path.join(process.env.TOOLS, 'package.json'));
const mermaid = (await import(require.resolve('mermaid13'))).default;
mermaid.initialize({ maxTextSize: 1e9, maxEdges: 1e6 });
const { svg } = await mermaid.render('g', fs.readFileSync(process.argv[2], 'utf8'));
fs.writeFileSync(process.argv[3], svg);
