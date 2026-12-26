import json
import pathlib
import sys

work = pathlib.Path(sys.argv[1]).resolve()
eel, repos = sys.argv[2:4]
gallery = pathlib.Path(__file__).resolve().parent.parent / 'gallery'
env = {'TOOLS': str(work / 'tools'), 'PUPPETEER_CACHE_DIR': str(work / 'chrome')}
jobs = []


def add(name, tool, argv, single_process):
    out = str(work / 'out' / f'{name}-{tool}.svg')
    jobs.append({'id': f'{name}/{tool}', 'argv': [a.replace('OUT', out) for a in argv], 'cwd': str(work), 'env': env,
                 'out': out, 'single_process': single_process})


for name in ('cal.com', 'documenso'):
    text = str(work / 'in' / f'{name}.mmd')
    add(name, 'eel', [eel, text, '-o', 'OUT'], True)
    add(name, 'mermaid-13-node', ['node', str(gallery / 'mermaid-node.mjs'), text, 'OUT'], True)
    add(name, 'mermaid-cli-12', [str(work / 'tools/node_modules/.bin/mmdc'), '-i', text, '-o', 'OUT', '-c', str(gallery / 'mmdc.json'), '-q'], False)
    add(name, 'eel-migrations', [eel, f'{repos}/{name}/packages/prisma/migrations', '-o', 'OUT'], True)
(work / 'out').mkdir(exist_ok=True)
(work / 'jobs.json').write_text(json.dumps(jobs, indent=1))
