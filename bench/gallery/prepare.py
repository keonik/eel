import json
import os
import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
WORK = pathlib.Path(os.environ.get('GALLERY_DIR', '/tmp/eel-gallery'))
SPEC = json.loads((HERE / 'cases.json').read_text())


def mermaid_block(path, index):
    text = (WORK / path).read_text()
    found = list(re.finditer(r'^([ \t]*)```mermaid[^\n]*\n(.*?)^[ \t]*```', text, re.M | re.S))[index]
    indent = found.group(1)
    return '\n'.join(line.removeprefix(indent) for line in found.group(2).split('\n'))


def corpus_example(kind):
    cases = json.loads((ROOT / 'tests/corpus' / f'{kind}.json').read_text())
    plain = [c for c in cases if c.get('ok') and len(c['source']) <= 1200 and not re.search(r'fail|invalid|error|theme|accessib|handdrawn|neo|redux', c['id'])]
    accepted = [c for c in plain if 'docs' in c['id']] or [c for c in plain if 'e2e' in c['id']]
    best = max(accepted, key=lambda c: (len(c['source'].strip().split('\n')), c['id']))
    return best['id'], best['source']


def workspace_graph():
    packages = {}
    for path in sorted((WORK / 'src/calcom').rglob('package.json')):
        if 'node_modules' not in path.parts and path.parent != WORK / 'src/calcom':
            data = json.loads(path.read_text())
            if 'name' in data:
                packages[data['name']] = data
    edges = sorted({(name, dependency)
                    for name, data in packages.items()
                    for key in ('dependencies', 'devDependencies')
                    for dependency in data.get(key, {})
                    if dependency in packages and dependency != name})
    linked = {node for edge in edges for node in edge}
    return {'format': 'erd-graph', 'nodes': sorted(linked), 'edges': [list(e) for e in edges]}


def prisma_er(name):
    schema = WORK / f'src/{name}/packages/prisma/schema.prisma'
    prisma = WORK / 'tools'
    target = WORK / f'in/{name}-er.mmd'
    wrapper = prisma / f'{name}.prisma'
    subprocess.run([sys.executable, '-I', str(ROOT / 'bench/announce_v070/prep.py'), str(schema), str(wrapper), 'default', str(target)], check=True)
    env = {**os.environ, 'CHECKPOINT_DISABLE': '1', 'PATH': f"{prisma}/node_modules/.bin:{os.environ['PATH']}"}
    for variable in re.findall(r'env\("(\w+)"\)', wrapper.read_text()):
        env[variable] = 'postgresql://x@localhost/x'
    subprocess.run(['prisma', 'generate', '--schema', str(wrapper)], cwd=prisma, env=env, check=True, capture_output=True)


(WORK / 'in').mkdir(exist_ok=True)
sql = WORK / 'src/musicbrainz/admin/sql'
(WORK / 'in/musicbrainz.sql').write_text(''.join((sql / f'Create{p}.sql').read_text() for p in ('Tables', 'PrimaryKeys', 'FKConstraints')))
(WORK / 'in/calcom-workspace.json').write_text(json.dumps(workspace_graph(), indent=1))
for name in ('documenso', 'calcom'):
    prisma_er(name)
picked = {}
for case in SPEC['cases']:
    if 'block' in case:
        (WORK / case['path']).write_text(mermaid_block(*case['block']))
    if 'corpus' in case:
        picked[case['id']], source = corpus_example(case['corpus'])
        (WORK / case['path']).write_text(source)
(HERE / 'corpus-picks.json').write_text(json.dumps(picked, indent=1))
