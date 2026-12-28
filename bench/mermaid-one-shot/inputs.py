import hashlib
import json
import pathlib
import re
import urllib.parse
import urllib.request

HERE = pathlib.Path(__file__).resolve().parent

for case in json.loads((HERE / 'diagrams.json').read_text()):
    url = f"https://raw.githubusercontent.com/{case['repository']}/{case['commit']}/{urllib.parse.quote(case['path'])}"
    text = urllib.request.urlopen(url).read().decode()
    found = list(re.finditer(r'^([ \t]*)```mermaid[^\n]*\n(.*?)^[ \t]*```', text, re.M | re.S))[case['block']]
    block = '\n'.join(line.removeprefix(found.group(1)) for line in found.group(2).split('\n'))
    target = HERE / 'inputs' / f"{case['id']}.mmd"
    target.write_text(block)
    print(case['id'], block.count('\n'), 'lines', hashlib.sha256(block.encode()).hexdigest())
