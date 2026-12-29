import json
import os
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
WORK = pathlib.Path(os.environ.get('WORK', '/tmp/eel-mmd')).resolve()
FOLDER = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else HERE / 'outputs').resolve()

jobs = [{'id': p.stem, 'svg': str(p), 'out': str(p.with_suffix('.png'))} for p in sorted(FOLDER.glob('*.svg'))]
(WORK / 'shots.json').write_text(json.dumps(jobs))
env = {**os.environ, 'TOOLS': str(WORK / 'tools'), 'PUPPETEER_CACHE_DIR': str(WORK / 'chrome'), 'SCALE': '2'}
subprocess.run(['node', str(HERE.parent / 'gallery' / 'shoot.mjs'), str(WORK / 'shots.json'), str(WORK / 'shot-failures.json')], env=env, check=True)
print((WORK / 'shot-failures.json').read_text())
