import os, re, sys, collections
import xml.etree.ElementTree as ET
def words(p):
    c = collections.Counter()
    for el in ET.parse(p).getroot().iter():
        if el.tag.split('}')[-1] in ('text',):
            c.update(' '.join(el.itertext()).split())
    return c
for f in sorted(os.listdir(sys.argv[1] + '/inputs')):
    n = f[:-4]
    out = {}
    for side in ['eel', 'blood']:
        p = f'{sys.argv[1]}/results/words.{side}.svg'
        src = open(f'{sys.argv[1]}/inputs/{f}', 'rb')
        cmd = [f'{sys.argv[1]}/eel-target/release/eel', '-', '-o', p] if side == 'eel' else [f'{sys.argv[1]}/app/mmd2svg']
        import subprocess
        r = subprocess.run(cmd, stdin=src, capture_output=True)
        if r.returncode: break
        if side == 'blood': open(p, 'wb').write(r.stdout)
        out[side] = set(words(p))
    if len(out) == 2:
        print(n, 'only-eel', sorted(out['eel'] - out['blood'])[:8], 'only-blood', sorted(out['blood'] - out['eel'])[:8])
