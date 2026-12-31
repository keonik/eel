#!/usr/bin/env python3
"""Time and peak memory of eel before and after --lines, per shape.
   OLD=<0.8.0 eel> python3 -I bench/lines_bench.py
   Gallery inputs come from bench/gallery (fetch.sh, prepare.py) in $GALLERY_DIR; a missing one is skipped."""
import json, os, pathlib, platform, re, statistics, subprocess, tempfile, time
ROOT = pathlib.Path(__file__).resolve().parent.parent
WORK = pathlib.Path(os.environ.get('GALLERY_DIR', '/tmp/eel-gallery'))
NEW = os.environ.get('EEL', str(ROOT / 'target/release/eel'))
OLD = os.environ['OLD']
REPEATS = int(os.environ.get('REPEATS', '7'))
CORPUS_REPEATS = int(os.environ.get('CORPUS_REPEATS', '3'))
VARIANTS = [('0.8.0', OLD, []), ('unset', NEW, []), ('straight', NEW, ['--lines', 'straight']),
            ('curved', NEW, ['--lines', 'curved']), ('orthogonal', NEW, ['--lines', 'orthogonal'])]
CASES = ['openstatus-migrations', 'refactor-platform-dbml', 'documenso-migrations', 'calcom-migrations', 'mattermost-migrations',
         'discourse-postgres', 'musicbrainz-postgres', 'graphviz-world-dot', 'gitlab-er', 'gitlab-flowchart']
tmp = pathlib.Path(tempfile.mkdtemp(prefix='linesbench-'))


def run(argv):
    start = time.perf_counter()
    child = subprocess.Popen(argv, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    _, status, usage = os.wait4(child.pid, 0)
    child.returncode = os.waitstatus_to_exitcode(status)
    return (time.perf_counter() - start) * 1000, usage.ru_maxrss / (1048576 if platform.system() == 'Darwin' else 1024), child.returncode


def inputs():
    spec = {c['id']: c for c in json.loads((ROOT / 'bench/gallery/cases.json').read_text())['cases']}
    for name in CASES:
        case = spec[name]
        path = WORK / case['path']
        if 'block' in case and not path.exists():
            file, index = case['block']
            found = list(re.finditer(r'^([ \t]*)```mermaid[^\n]*\n(.*?)^[ \t]*```', (WORK / file).read_text(), re.M | re.S))[index]
            path.parent.mkdir(exist_ok=True)
            path.write_text('\n'.join(line.removeprefix(found.group(1)) for line in found.group(2).split('\n')))
        if path.exists():
            yield name, path
        else:
            print('skipped, no input:', name)


def diagrams():
    out = {}
    for name, path in inputs():
        samples = {v: [] for v, _, _ in VARIANTS}
        for n in range(REPEATS + 1):
            for variant, eel, flags in VARIANTS:
                ms, mb, code = run([eel, str(path), '-o', str(tmp / 'a.svg'), *flags])
                if code:
                    raise SystemExit(f'{name} {variant}: exit {code}')
                if n:
                    samples[variant].append((ms, mb))
        out[name] = {v: {'ms': round(statistics.median(x[0] for x in s), 2), 'peak_mb': round(statistics.median(x[1] for x in s), 1)} for v, s in samples.items()}
        out[name]['load_1m'] = round(os.getloadavg()[0], 1)
        print(name, out[name], flush=True)
    return out


def corpus(kind):
    files = []
    for i, case in enumerate(json.loads((ROOT / f'tests/corpus/{kind}.json').read_text())):
        if case.get('ok'):
            files.append(tmp / f'{kind}{i}.mmd')
            files[-1].write_text(case['source'])
    totals = {v: [] for v, _, _ in VARIANTS}
    peaks = {v: 0.0 for v, _, _ in VARIANTS}
    for _ in range(CORPUS_REPEATS):
        for variant, eel, flags in VARIANTS:
            total = 0.0
            for f in files:
                ms, mb, _ = run([eel, str(f), '-o', str(tmp / 'a.svg'), *flags])
                total += ms
                peaks[variant] = max(peaks[variant], mb)
            totals[variant].append(total)
    out = {v: {'total_ms': round(statistics.median(t)), 'largest_peak_mb': round(peaks[v], 1)} for v, t in totals.items()}
    out['files'] = len(files)
    out['load_1m'] = round(os.getloadavg()[0], 1)
    print(kind, out, flush=True)
    return out


results = {'date': time.strftime('%Y-%m-%d'), 'machine': platform.platform(), 'cpus': os.cpu_count(), 'repeats': REPEATS,
           'corpus_repeats': CORPUS_REPEATS, 'binary_bytes': {'0.8.0': os.path.getsize(OLD), 'new': os.path.getsize(NEW)},
           'diagrams': diagrams(), 'corpus': {k: corpus(k) for k in ('flowchart', 'er')}}
if os.environ.get('WASM_OLD') and os.environ.get('WASM_NEW'):
    results['wasm_bytes'] = {'0.8.0': os.path.getsize(os.environ['WASM_OLD']), 'new': os.path.getsize(os.environ['WASM_NEW'])}
(ROOT / 'bench/lines-results.json').write_text(json.dumps(results, indent=1) + '\n')
