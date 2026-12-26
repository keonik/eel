import json
import os
import pathlib
import subprocess

from PIL import Image, ImageDraw, ImageFont

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
WORK = pathlib.Path(os.environ.get('GALLERY_DIR', '/tmp/eel-gallery'))
EEL = os.environ.get('EEL', str(ROOT / 'target/release/eel'))
SPEC = json.loads((HERE / 'cases.json').read_text())
TARGET = ROOT / 'docs/images/gallery'
NAMES = {'mermaid': 'Mermaid 13.0.0', 'dot': 'Graphviz dot 14.1.2', 'dbml-renderer': 'dbml-renderer 1.0.31'}
WIDE, PAIR, TALL = 1600, 900, 2000
FULL_SIZE = ('documenso-migrations', 'calcom-migrations', 'openstatus-migrations')
Image.MAX_IMAGE_PIXELS = None


def fitted(path, width):
    image = Image.open(path).convert('RGBA')
    flat = Image.new('RGB', image.size, 'white')
    flat.paste(image, mask=image.getchannel('A'))
    flat.thumbnail((width, TALL), Image.LANCZOS)
    return flat


def save(image, path):
    image.quantize(colors=128, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE).save(path, optimize=True)


def side_by_side(left, right, names, path):
    font = ImageFont.truetype(str(ROOT / 'assets/Arimo.ttf'), 22)
    images = [fitted(left, PAIR), fitted(right, PAIR) if right else None]
    widths = [max(i.width, 360) if i else 360 for i in images]
    canvas = Image.new('RGB', (sum(widths) + 48, max(i.height for i in images if i) + 56), 'white')
    draw = ImageDraw.Draw(canvas)
    x = 0
    for image, width, name in zip(images, widths, names):
        draw.text((x + 8, 12), name, fill='black', font=font)
        if image:
            canvas.paste(image, (x, 48))
        else:
            draw.text((x + 8, 60), 'did not draw this input', fill='#a00', font=font)
        x += width + 48
    draw.line([(widths[0] + 24, 0), (widths[0] + 24, canvas.height)], fill='#999', width=2)
    save(canvas, path)


def main():
    out = WORK / 'out'
    TARGET.mkdir(parents=True, exist_ok=True)
    drawn, shots = {}, []
    for case in SPEC['cases']:
        source, name = str(WORK / case['path']), case['id']
        png = out / f'{name}.eel.png'
        theme = ['--theme', 'default'] if case['reference'] == 'mermaid' else []
        done = subprocess.run([EEL, source, '-o', str(png), '--scale', '1', *theme], capture_output=True, text=True)
        check = subprocess.run([EEL, source, '-o', str(out / f'{name}.eel.svg'), '--check'], capture_output=True, text=True)
        report = json.loads(check.stdout) if check.stdout.strip() else {}
        drawn[name] = {
            'ok': done.returncode == 0,
            'messages': [line for line in done.stderr.splitlines() if not line.endswith(' ms') and 'ms, ' not in line],
            'summary': (done.stderr.strip().splitlines() or [''])[-1].split(' | ')[0].split(' ms, ')[0],
            'check': {k: len(v) if isinstance(v, list) else v for k, v in report.items() if k != 'worst_relations'},
        }
        if case['reference'] == 'mermaid':
            shots.append({'id': name, 'mermaid': source, 'out': str(out / f'{name}.ref.png')})
        elif case['reference'] == 'dot':
            subprocess.run([str(WORK / 'gv/bin/dot'), '-Tsvg', source, '-o', str(out / f'{name}.ref.svg')], check=True)
            shots.append({'id': name, 'svg': str(out / f'{name}.ref.svg'), 'out': str(out / f'{name}.ref.png')})
        elif case['reference'] == 'dbml-renderer':
            subprocess.run([str(WORK / 'tools/node_modules/.bin/dbml-renderer'), '-i', source, '-o', str(out / f'{name}.ref.svg')], capture_output=True)
            shots.append({'id': name, 'svg': str(out / f'{name}.ref.svg'), 'out': str(out / f'{name}.ref.png')})
    for shot in shots:
        pathlib.Path(shot['out']).unlink(missing_ok=True)
    (out / 'shots.json').write_text(json.dumps(shots))
    subprocess.run(['node', str(HERE / 'shoot.mjs'), str(out / 'shots.json'), str(out / 'shot-failures.json')],
                   env={**os.environ, 'TOOLS': str(WORK / 'tools'), 'PUPPETEER_CACHE_DIR': str(WORK / 'chrome')}, check=True)
    failures = json.loads((out / 'shot-failures.json').read_text())
    for case in SPEC['cases']:
        name = case['id']
        if not drawn[name]['ok']:
            continue
        png, reference, target = out / f'{name}.eel.png', out / f'{name}.ref.png', TARGET / f'{name}.png'
        if case['reference']:
            side_by_side(png, reference if reference.exists() else None, ['eel', NAMES[case['reference']]], target)
        else:
            save(fitted(png, WIDE), target)
        drawn[name]['reference_failure'] = failures.get(name)
        if name in FULL_SIZE:
            (TARGET / f'{name}.svg').write_bytes((out / f'{name}.eel.svg').read_bytes())
    (HERE / 'drawn.json').write_text(json.dumps(drawn, indent=1) + '\n')
    for name, result in drawn.items():
        print(name, result['ok'], result['summary'], result.get('reference_failure') or '', result['messages'] if not result['ok'] else '')


main()
