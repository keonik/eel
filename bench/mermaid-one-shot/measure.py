import json
import os
import pathlib
import platform
import re
import shutil
import signal
import statistics
import subprocess
import sys
import time

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from timing import now, run_once  # noqa: E402
from processes import family, memory  # noqa: E402

WORK = pathlib.Path(os.environ.get('WORK', '/tmp/eel-mmd')).resolve()
EEL = str(WORK / 'release' / 'eel')
for found in (WORK / 'release').rglob('eel'):
    if found.is_file():
        EEL = str(found)
NODE = subprocess.run(['node', '-p', 'process.execPath'], capture_output=True, text=True, check=True).stdout.strip()
TOOLS = WORK / 'tools'
CHROME = str(WORK / 'chrome')
os.environ.update(TOOLS=str(TOOLS), PUPPETEER_CACHE_DIR=CHROME)
WARM_UPS, RUNS = 2, 15
MORE = sys.argv[1:] == ['more']
DIAGRAMS = [c['id'] for c in json.loads((HERE / 'diagrams.json').read_text())] if MORE else ['gitlab-flowchart', 'calcom-er']
INPUTS = HERE / 'inputs' if MORE else WORK / 'in'
RESULTS = HERE / ('results-more.json' if MORE else 'results.json')
TOOL_NAMES = ['eel', 'mermaid13-node', 'mermaid-cli']


def command(tool, source, out):
    if tool == 'eel':
        return [EEL, source, '-o', out]
    if tool == 'mermaid13-node':
        return [NODE, str(HERE / 'mermaid-node.mjs'), source, out]
    return [NODE, str(TOOLS / 'node_modules/@mermaid-js/mermaid-cli/src/cli.js'), '-i', source, '-o', out, '-c', str(HERE / 'mmdc.json'), '-q']


def check(out):
    text = pathlib.Path(out).read_text(errors='replace')
    assert text and 'Maximum text size' not in text and 'Syntax error in' not in text, out
    return len(text.encode())


def timed(job):
    pathlib.Path(job['out']).unlink(missing_ok=True)
    ms, rss, code = run_once(job['argv'], WORK / 'out')
    assert code == 0, (job['id'], code)
    return {'ms': round(ms, 3), 'root_peak_rss_bytes': rss, 'svg_bytes': check(job['out']), 'load': round(os.getloadavg()[0], 2)}


def sampled(job):
    pathlib.Path(job['out']).unlink(missing_ok=True)
    peak_rss = peak_footprint = most = samples = 0
    known = set()
    process = subprocess.Popen(job['argv'], cwd=WORK / 'out', stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    while process.poll() is None:
        members = [m for m in (memory(pid) for pid in family(process.pid, CHROME, known)) if m]
        peak_rss = max(peak_rss, sum(m[0] for m in members))
        peak_footprint = max(peak_footprint, sum(m[1] for m in members))
        most = max(most, len(members))
        samples += 1
        time.sleep(0.005)
    assert process.returncode == 0, job['id']
    check(job['out'])
    return {'tree_peak_rss_bytes': peak_rss, 'tree_peak_footprint_bytes': peak_footprint, 'most_processes': most, 'samples': samples}


def wait_for_a_quiet_machine(pauses):
    while os.getloadavg()[0] > 8 or int(subprocess.run(['sysctl', '-n', 'kern.memorystatus_vm_pressure_level'], capture_output=True, text=True).stdout) >= 2:
        pauses.append({'at': now(), 'load': os.getloadavg()[0]})
        time.sleep(30)


def version_of(package):
    return json.loads((TOOLS / 'node_modules' / package / 'package.json').read_text())['version']


def environment():
    def output(*argv):
        return subprocess.run(argv, capture_output=True, text=True).stdout.strip()
    nested = TOOLS / 'node_modules/@mermaid-js/mermaid-cli/node_modules/mermaid/package.json'
    return {
        'machine': output('sysctl', '-n', 'machdep.cpu.brand_string'), 'cores': int(output('sysctl', '-n', 'hw.ncpu')),
        'memory_gb': int(output('sysctl', '-n', 'hw.memsize')) >> 30, 'macos': platform.mac_ver()[0],
        'power': output('pmset', '-g', 'batt').splitlines()[0], 'node': output(NODE, '--version'),
        'eel': 'v0.8.0 release asset eel-v0.8.0-macos-arm64.tar.gz', 'mermaid13': version_of('mermaid13'),
        'mermaid-cli': version_of('@mermaid-js/mermaid-cli'),
        'mermaid-in-mermaid-cli': json.loads(nested.read_text())['version'] if nested.exists() else version_of('mermaid'),
        'puppeteer': version_of('puppeteer'), 'chrome': sorted(p.name for p in (WORK / 'chrome/chrome-headless-shell').iterdir()),
    }


def main():
    (WORK / 'out').mkdir(exist_ok=True)
    jobs = [{'id': f'{d}/{t}', 'out': str(WORK / 'out' / f'{d}.{t}.svg'), 'argv': command(t, str(INPUTS / f'{d}.mmd'), str(WORK / 'out' / f'{d}.{t}.svg'))}
            for d in DIAGRAMS for t in TOOL_NAMES]
    results = {job['id']: {'argv': job['argv'], 'timed': [], 'sampled': []} for job in jobs}
    record = {'phase': 'one-shot', 'start': now(), 'load_at_start': list(os.getloadavg()), 'pauses': []}
    for job in jobs:
        for _ in range(WARM_UPS):
            timed(job)
    for kind, measure in [('timed', timed), ('sampled', sampled)]:
        for round_number in range(RUNS):
            wait_for_a_quiet_machine(record['pauses'])
            for job in jobs if round_number % 2 == 0 else jobs[::-1]:
                results[job['id']][kind].append(measure(job))
            print(kind, 'round', round_number + 1, flush=True)
    record.update(end=now(), load_at_end=list(os.getloadavg()))
    os.chdir(HERE)
    if MORE:
        (HERE / 'outputs').mkdir(exist_ok=True)
        for job in jobs:
            if not job['id'].endswith('mermaid-cli'):
                shutil.copy(job['out'], HERE / 'outputs')
    RESULTS.write_text(json.dumps({'environment': environment(), 'run': record, 'warm_ups': WARM_UPS, 'runs': RUNS, 'jobs': results}, indent=1) + '\n')
    for name, entry in results.items():
        single = not name.endswith('mermaid-cli')
        ms = [r['ms'] for r in entry['timed']]
        rss = [r['root_peak_rss_bytes'] for r in entry['timed']] if single else [r['tree_peak_rss_bytes'] for r in entry['sampled']]
        foot = [r['tree_peak_footprint_bytes'] for r in entry['sampled']]
        print(f"{name}: {statistics.median(ms):.1f} ms [{min(ms):.1f}-{max(ms):.1f}] rss {statistics.median(rss) / 1048576:.1f} MiB [{min(rss) / 1048576:.1f}-{max(rss) / 1048576:.1f}] "
              f"sampled footprint {statistics.median(foot) / 1048576:.1f} MiB processes {max(r['most_processes'] for r in entry['sampled'])}")


main()
