import html
import json
import os
import pathlib
import re
import xml.etree.ElementTree as ET

HERE = pathlib.Path(__file__).resolve().parent
WORK = pathlib.Path(os.environ.get('WORK', '/tmp/eel-mmd'))


def drawn_text(path):
    return re.sub(r'\s+', '', ''.join(ET.fromstring(path.read_text()).itertext()))


def labels(diagram, source):
    if diagram == 'calcom-er':
        return sorted(set(re.findall(r'^\s*"?([A-Za-z_]\w*)"?\s*\{', source, re.M)))
    quoted = re.findall(r'[\[\(\{]+"?([^\]\)\}"|]+)"?[\]\)\}]+', source)
    return sorted({html.unescape(re.sub(r'<br\s*/?>', '', label)).strip() for label in quoted} - {''})


report = {}
for diagram in ['gitlab-flowchart', 'calcom-er']:
    expected = labels(diagram, (WORK / 'in' / f'{diagram}.mmd').read_text())
    for tool in ['eel', 'mermaid13-node', 'mermaid-cli']:
        path = WORK / 'out' / f'{diagram}.{tool}.svg'
        text = drawn_text(path)
        missing = [label for label in expected if re.sub(r'\s+', '', label) not in text]
        report[f'{diagram}/{tool}'] = {'labels_expected': len(expected), 'labels_missing': missing, 'svg_bytes': path.stat().st_size}
        print(diagram, tool, len(expected), 'missing', missing[:6])
(HERE / 'same-work.json').write_text(json.dumps(report, indent=1) + '\n')
