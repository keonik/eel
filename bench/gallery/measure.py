import json
import os
import pathlib
import platform
import re
import signal
import statistics
import subprocess
import time

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
WORK = pathlib.Path(os.environ.get('GALLERY_DIR', '/tmp/eel-gallery'))
EEL = os.environ.get('EEL', str(ROOT / 'target/release/eel'))
SPEC = json.loads((HERE / 'cases.json').read_text())
REPEATS = int(os.environ.get('REPEATS', '5'))
LIMIT = float(os.environ.get('LIMIT', '180'))
QUIET_LOAD = 6
QUIET_WAIT = float(os.environ.get('QUIET_WAIT', '600'))
BIN = WORK / 'tools/node_modules/.bin'
ENV = {**os.environ, 'TOOLS': str(WORK / 'tools'), 'PUPPETEER_CACHE_DIR': str(WORK / 'chrome')}


def tree_rss_mb(root):
    listing = subprocess.run(['ps', '-A', '-o', 'pid=,ppid=,rss='], capture_output=True, text=True).stdout
    rows = [tuple(map(int, line.split())) for line in listing.split('\n') if line.strip()]
    family, grew = {root}, True
    while grew:
        grew = False
        for pid, parent, _ in rows:
            if parent in family and pid not in family:
                family.add(pid)
                grew = True
    return sum(rss for pid, _, rss in rows if pid in family) / 1024


def run(argv, out, single_process):
    out.unlink(missing_ok=True)
    start = time.perf_counter()
    if single_process:
        try:
            done = subprocess.run(['/usr/bin/time', '-l', *argv], env=ENV, capture_output=True, text=True, errors='replace', timeout=LIMIT)
        except subprocess.TimeoutExpired:
            return {'error': f'over {LIMIT:.0f} s'}
        seconds = time.perf_counter() - start
        peak = int(re.search(r'(\d+)\s+maximum resident set size', done.stderr).group(1)) / 1048576
        code, log = done.returncode, done.stderr
    else:
        log_path = out.with_suffix('.log')
        with open(log_path, 'w') as sink:
            process = subprocess.Popen(argv, env=ENV, stdout=sink, stderr=subprocess.STDOUT, start_new_session=True)
            peak = 0
            while process.poll() is None:
                if time.perf_counter() - start > LIMIT:
                    os.killpg(process.pid, signal.SIGKILL)
                    return {'error': f'over {LIMIT:.0f} s'}
                peak = max(peak, tree_rss_mb(process.pid))
                time.sleep(0.02)
        seconds = time.perf_counter() - start
        code, log = process.returncode, log_path.read_text(errors='replace')
    drawn = out.exists() and out.stat().st_size > 0
    text = out.read_text(errors='replace') if drawn else ''
    if code != 0 or not drawn or 'Maximum text size' in text or 'Syntax error in' in text:
        return {'error': next((line for line in log.splitlines() if 'rror' in line), 'no diagram')[:160]}
    return {'seconds': seconds, 'mb': peak}


def paths(case):
    source, name = str(WORK / case['path']), case['id']
    out = WORK / 'out/time'
    yield 'eel', [EEL, source, '-o', str(out / f'{name}.eel.svg')], out / f'{name}.eel.svg', True
    if case['reference'] == 'mermaid':
        target = out / f'{name}.mmdc.svg'
        yield 'mmdc', [str(BIN / 'mmdc'), '-i', source, '-o', str(target), '-c', str(HERE / 'mmdc.json'), '-q'], target, False
        target = out / f'{name}.node.svg'
        yield 'mermaid13-node', ['node', str(HERE / 'mermaid-node.mjs'), source, str(target)], target, False
    if case['reference'] == 'dot':
        target = out / f'{name}.dot.svg'
        yield 'dot', [str(WORK / 'gv/bin/dot'), '-Tsvg', source, '-o', str(target)], target, True
    if case['reference'] == 'dbml-renderer':
        target = out / f'{name}.dbml.svg'
        yield 'dbml-renderer', [str(BIN / 'dbml-renderer'), '-i', source, '-o', str(target)], target, False


def wait_for_quiet():
    deadline = time.time() + QUIET_WAIT
    while os.getloadavg()[1] > QUIET_LOAD and time.time() < deadline:
        time.sleep(15)


def main():
    (WORK / 'out/time').mkdir(parents=True, exist_ok=True)
    wait_for_quiet()
    results = {}
    for case in SPEC['cases']:
        for tool, argv, out, single in paths(case):
            warm_up = run(argv, out, single)
            runs = [warm_up] if 'error' in warm_up else [run(argv, out, single) for _ in range(REPEATS)]
            failed = next((r['error'] for r in runs if 'error' in r), None)
            seconds = [r.get('seconds', 0) for r in runs]
            entry = {'error': failed} if failed else {
                'seconds': round(statistics.median(seconds), 3),
                'spread': [round(min(seconds), 3), round(max(seconds), 3)],
                'mb': round(statistics.median(r['mb'] for r in runs)),
            }
            entry['load'] = round(os.getloadavg()[0], 1)
            results.setdefault(case['id'], {})[tool] = entry
            print(case['id'], tool, entry, flush=True)
            (HERE / 'results.json').write_text(json.dumps({
                'eel': subprocess.run(['git', '-C', str(ROOT), 'describe', '--tags', '--abbrev=0'], capture_output=True, text=True).stdout.strip(),
                'machine': platform.platform(), 'repeats': REPEATS, 'cases': results}, indent=1) + '\n')


main()
