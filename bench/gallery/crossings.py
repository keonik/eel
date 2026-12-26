import json
import os
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(ROOT / 'bench'))
from metrics import from_json, from_v13, metrics

WORK = pathlib.Path(os.environ.get('GALLERY_DIR', '/tmp/eel-gallery'))
EEL = os.environ.get('EEL', str(ROOT / 'target/release/eel'))

out = WORK / 'out'
results = {}
for name in ('documenso-er', 'calcom-er'):
    source = str(WORK / f'in/{name}.mmd')
    layout, reference = out / f'{name}.layout.json', out / f'{name}.mermaid.svg'
    subprocess.run([EEL, source, '-o', str(out / f'{name}.m.svg'), '--json', str(layout)], check=True, capture_output=True)
    subprocess.run(['node', str(HERE / 'mermaid-node.mjs'), source, str(reference)], check=True, env={**os.environ, 'TOOLS': str(WORK / 'tools')})
    keep = ('boxes', 'edges', 'crossings', 'edges_through_other_boxes', 'box_density_pct', 'edge_len_per_sqrt_box_area')
    results[name] = {tool: {k: v for k, v in metrics(*parsed).items() if k in keep}
                     for tool, parsed in (('eel', from_json(layout)), ('mermaid13', from_v13(reference)))}
(HERE / 'crossings.json').write_text(json.dumps(results, indent=1) + '\n')
print(json.dumps(results, indent=1))
