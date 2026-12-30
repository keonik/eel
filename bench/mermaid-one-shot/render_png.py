import os
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
WORK = pathlib.Path(os.environ.get('WORK', '/tmp/eel-mmd')).resolve()
FOLDER = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else HERE / 'outputs').resolve()

env = {**os.environ, 'TOOLS': str(WORK / 'tools'), 'PUPPETEER_CACHE_DIR': str(WORK / 'chrome')}
subprocess.run(['node', str(HERE / 'shoot.mjs'), str(FOLDER)], env=env, check=True)
