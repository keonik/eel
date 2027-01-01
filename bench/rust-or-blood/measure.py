import argparse
import csv
import ctypes
import datetime
import gzip
import hashlib
import importlib.util
import json
import os
import pathlib
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
WORK = pathlib.Path(os.environ.get('RVB_WORK', '/tmp/eel-rvb'))
RESULTS = HERE / os.environ.get('RVB_RESULTS', 'results')
BLOOD_REF = os.environ.get('BLOOD_REF', '59379d78375e31ccb1f006144071e554db8a0cb9')
BINARIES = {name: str(WORK / 'bin' / name) for name in ['rust', 'blood', 'rust-nopng', 'blood-nopng']}
BINARIES['blood'] = os.environ.get('RVB_BLOOD', BINARIES['blood'])
PAIR = ['rust', 'blood']
TOOLCHAIN_BIN = pathlib.Path.home() / '.blood' / 'toolchains' / os.environ.get('RVB_BLOOD_VERSION', 'v0.0.25') / 'blood'
sys.path.insert(0, str(HERE))
from guard import measured_phase, run_once  # noqa: E402


def load_module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


score = load_module('score', ROOT / 'blood' / 'scoreboard' / 'score.py')


def output(*argv):
    return subprocess.run(argv, capture_output=True, text=True).stdout.strip()


def save(name, data):
    RESULTS.mkdir(exist_ok=True)
    (RESULTS / f'{name}.json').write_text(json.dumps(data, indent=1) + '\n')


def environment():
    return {
        'machine': output('sysctl', '-n', 'machdep.cpu.brand_string'),
        'cores': int(output('sysctl', '-n', 'hw.ncpu')),
        'memory_gb': int(output('sysctl', '-n', 'hw.memsize')) >> 30,
        'macos': platform.mac_ver()[0],
        'power': output('pmset', '-g', 'batt').splitlines()[0],
        'rustc': output('rustc', '--version'),
        'blood': output(str(TOOLCHAIN_BIN), '--version'),
        'rust_ref': 'v0.8.0 ' + output('git', '-C', str(ROOT), 'rev-parse', 'v0.8.0^{commit}'),
        'blood_ref': output('git', '-C', str(ROOT), 'rev-parse', f'{BLOOD_REF}^{{commit}}'),
        'binary_sha256': {name: hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest() for name, path in BINARIES.items()},
        'BLOOD_THREADS': os.environ.get('BLOOD_THREADS', 'unset'),
    }


def sizes(_):
    table = {}
    for name in BINARIES:
        copy = WORK / f'stripped-{name}'
        shutil.copy(BINARIES[name], copy)
        subprocess.run(['strip', str(copy)], check=True, capture_output=True)
        packed = subprocess.run(['xz', '-9', '-c', str(copy)], check=True, capture_output=True).stdout
        with tempfile.TemporaryDirectory() as temp:
            done = subprocess.run([str(copy), str(ROOT / 'examples/shop.mmd'), '-o', f'{temp}/a.svg'], capture_output=True)
        table[name] = {'as_built': os.path.getsize(BINARIES[name]), 'stripped': copy.stat().st_size, 'xz9': len(packed), 'stripped_runs': done.returncode == 0}
    save('sizes', {'environment': environment(), 'bytes': table})
    print(json.dumps(table, indent=1))


def corpus_cases(png_per_type):
    score.PNG_PER_TYPE = png_per_type
    return [*score.cases(), *score.stdin_cases(), *score.layout_cases(BINARIES['rust']), *score.png_cases()]


def lay_out(case, base, index):
    _, _, files, argv = case
    directory = base / str(index)
    directory.mkdir()
    for name, content in files.items():
        (directory / ('.stdin' if name == score.STDIN else name)).write_bytes(content.encode('utf-8', 'surrogatepass'))
    return directory, {p.name for p in directory.iterdir()}, argv


def clean(directory, keep):
    for path in directory.iterdir():
        if path.name not in keep:
            shutil.rmtree(path) if path.is_dir() else path.unlink()


def corpus(args):
    label = args.label
    cases = corpus_cases(args.png_per_type)
    if args.only_png:
        cases = [c for c in cases if c[0] == 'png']
    with tempfile.TemporaryDirectory() as temp:
        base = pathlib.Path(temp)
        prepared = [lay_out(case, base, index) for index, case in enumerate(cases)]
        rows = [{name: {'ms': [], 'rss': [], 'code': None} for name in PAIR} for _ in cases]
        with measured_phase(label) as (guard, record):
            for round_number in range(args.rounds):
                for index, (directory, keep, argv) in enumerate(prepared):
                    guard.wait()
                    stdin = directory / '.stdin'
                    for name in PAIR if (round_number + index) % 2 == 0 else PAIR[::-1]:
                        ms, rss, code = run_once([BINARIES[name], *argv], directory, stdin if stdin.exists() else None)
                        clean(directory, keep)
                        row = rows[index][name]
                        row['ms'].append(ms)
                        row['rss'].append(rss)
                        row['code'] = code
                print(label, 'round', round_number + 1, 'of', args.rounds, 'done', flush=True)
        os.chdir(HERE)
    RESULTS.mkdir(exist_ok=True)
    with gzip.open(RESULTS / f'{label}.csv.gz', 'wt', newline='') as sink:
        writer = csv.writer(sink, lineterminator='\n')
        writer.writerow(['group', 'case', *[f'{n}_{f}' for n in PAIR for f in ['exit', 'ms', 'peak_rss_bytes']]])
        for case, row in zip(cases, rows):
            values = [[row[n]['code'], ' '.join(f'{v:.3f}' for v in row[n]['ms']), max(row[n]['rss'])] for n in PAIR]
            writer.writerow([case[0], case[1], *[v for group in values for v in group]])
    differing = [c[1] for c, r in zip(cases, rows) if r['rust']['code'] != r['blood']['code']]
    record.update(cases=len(cases), rounds=args.rounds, exit_status_differs=differing)
    save(label, {'environment': environment(), 'run': record})


SWEEP = {
    'flowchart-dag': lambda n: [sys.executable, str(ROOT / 'scripts/gen_flowcharts.py'), 'dag', str(n)],
    'flowchart-layers': lambda n: [sys.executable, str(ROOT / 'scripts/gen_flowcharts.py'), 'layers', str(n)],
    'flowchart-clusters': lambda n: [sys.executable, str(ROOT / 'scripts/gen_flowcharts.py'), 'clusters', str(n)],
    'class': lambda n: [sys.executable, str(ROOT / 'scripts/gen_class.py'), str(n)],
    'state': lambda n: [sys.executable, str(ROOT / 'scripts/gen_state.py'), str(n)],
    'er': lambda n: [sys.executable, str(HERE / 'gen_er.py'), str(n)],
}
SWEEP_SIZES = [100, 250, 500, 1000, 1500, 2000, 4000]
CEILING_SIZES = [8000, 16000, 32000, 64000]
PNG_SWEEP = ['flowchart-dag', 'er']


def rows_overlapping(label, window):
    data = json.loads((RESULTS / f'{label}.json').read_text())
    began, ended = (datetime.datetime.fromisoformat(t) for t in window.split('/'))
    samples = iter(data['run']['load_samples'][1:])
    touched = []
    for row in data['rows']:
        hit = False
        for name in PAIR:
            for ms in row.get(name, {}).get('ms', []):
                start = datetime.datetime.fromisoformat(next(samples)[0])
                hit |= start <= ended and start + datetime.timedelta(milliseconds=ms) >= began
        if hit:
            touched.append((row['kind'], row['nodes'], row['output']))
    assert next(samples, None) is None, 'samples and rows are out of step'
    return touched


def sweep(args):
    only = None if args.repeat_window is None else set(rows_overlapping('sweep', args.repeat_window))
    results = []
    with tempfile.TemporaryDirectory() as temp:
        directory = pathlib.Path(temp)
        with measured_phase('sweep') as (guard, record):
            for kind, generator in SWEEP.items():
                stopped = set()
                for nodes in SWEEP_SIZES + CEILING_SIZES:
                    source = subprocess.run(generator(nodes), capture_output=True, text=True, check=True).stdout
                    (directory / 'in.mmd').write_text(source)
                    for extension in ['svg', 'png'] if kind in PNG_SWEEP and nodes <= SWEEP_SIZES[-1] else ['svg']:
                        running = [n for n in PAIR if (n, extension) not in stopped]
                        if only is not None and (kind, nodes, extension) not in only:
                            continue
                        if not running:
                            continue
                        entry = {n: {'ms': [], 'rss': [], 'load': [], 'code': None} for n in running}
                        for round_number in range(args.rounds if nodes <= SWEEP_SIZES[-1] else 1):
                            for name in running if round_number % 2 == 0 else running[::-1]:
                                if entry[name]['code'] not in (None, 0):
                                    continue
                                guard.wait(force=True)
                                out = f'{name}.{extension}'
                                entry[name]['load'].append(round(os.getloadavg()[0], 2))
                                ms, rss, code = run_once([BINARIES[name], 'in.mmd', '-o', out], directory, limit=args.limit)
                                entry[name]['ms'].append(ms)
                                entry[name]['rss'].append(rss)
                                entry[name]['code'] = code
                        row = {'kind': kind, 'nodes': nodes, 'output': extension, 'source_bytes': len(source)}
                        for name in running:
                            row[name] = {'exit': entry[name]['code'], 'ms': [round(v, 3) for v in entry[name]['ms']], 'peak_rss_bytes': entry[name]['rss'], 'load': entry[name]['load'],
                                         'median_ms': round(statistics.median(entry[name]['ms']), 3), 'median_rss_bytes': statistics.median(entry[name]['rss'])}
                            if entry[name]['code'] != 0:
                                stopped.add((name, extension))
                        files = [directory / f'{n}.{extension}' for n in PAIR]
                        if all(f.exists() for f in files):
                            row['outputs_match'] = score.files_match(f'x.{extension}', files[0].read_bytes(), files[1].read_bytes())
                        for path in files:
                            path.unlink(missing_ok=True)
                        results.append(row)
                        print(kind, nodes, extension, {n: (row[n]['exit'], row[n]['median_ms'], row[n]['median_rss_bytes']) for n in running}, row.get('outputs_match'), flush=True)
        os.chdir(HERE)
    save(args.label if args.label != 'corpus' else 'sweep', {'environment': environment(), 'run': record, 'rows': results})


EDITS = {
    'rust': {'leaf': ('src/pie/parse.rs', 'not a pie chart', 'not a pie chart!'), 'core': ('src/layered.rs', 'const CL_FLAG: u32 = 1 << 31;', 'const CL_FLAG: u32 = 1 << 30;')},
    'blood': {'leaf': ('blood/src/pie.blood', 'not a pie chart', 'not a pie chart!'), 'core': ('blood/src/ly_types.blood', 'const LY_CL_FLAG: u32 = 2147483648', 'const LY_CL_FLAG: u32 = 1073741824')},
}


def timed(argv, directory, env):
    ms, rss, code = None, None, None
    before = dict(os.environ)
    os.environ.update(env)
    try:
        ms, rss, code = run_once(argv, directory, limit=1800)
    finally:
        os.environ.clear()
        os.environ.update(before)
    if code != 0:
        raise SystemExit(f'{argv} failed in {directory}: {code}')
    return round(ms / 1000, 3)


def build(args):
    scratch = WORK / 'build'
    shutil.rmtree(scratch, ignore_errors=True)
    scratch.mkdir(parents=True)
    ref = {'rust': ('v0.8.0', []), 'blood': (BLOOD_REF, ['blood', 'assets'])}
    for name, (commit, paths) in ref.items():
        (scratch / name).mkdir()
        archive = subprocess.run(['git', '-C', str(ROOT), 'archive', commit, *paths], capture_output=True, check=True).stdout
        subprocess.run(['tar', '-x', '-C', str(scratch / name)], input=archive, check=True)
    cargo = shutil.which('cargo')
    commands = {'rust': [cargo, 'build', '--release', '-q'], 'rust-nopng': [cargo, 'build', '--release', '-q', '--no-default-features'], 'blood': ['/bin/sh', 'blood/build.sh']}
    times = {name: {'clean': [], 'noop': [], 'leaf': [], 'core': []} for name in commands}
    path = f'{TOOLCHAIN_BIN.parent}:{os.environ["PATH"]}'
    loads = {name: {'clean': [], 'noop': [], 'leaf': [], 'core': []} for name in commands}

    def settings(name, round_number):
        fresh = scratch / f'{name}-cache-{round_number}'
        if name == 'blood':
            return scratch / 'blood', {'BLOOD_CACHE_DIR': str(fresh), 'PATH': path, 'BLOOD_TOOLCHAIN': 'local'}, fresh
        return scratch / 'rust', {'CARGO_TARGET_DIR': str(fresh)}, fresh

    with measured_phase('build') as (guard, record):
        for round_number in range(args.rounds):
            for name in commands if round_number % 2 == 0 else list(commands)[::-1]:
                directory, env, fresh = settings(name, round_number)
                shutil.rmtree(directory / 'blood' / 'out', ignore_errors=True)
                guard.wait(limit=6, force=True)
                for kind in ['clean', 'noop']:
                    loads[name][kind].append(round(os.getloadavg()[0], 2))
                    times[name][kind].append(timed(commands[name], directory, env))
                for kind, (file, old, new) in EDITS['blood' if name == 'blood' else 'rust'].items():
                    target = directory / file
                    original = target.read_text()
                    assert original.count(old) == 1, (file, old)
                    target.write_text(original.replace(old, new))
                    guard.wait(limit=6, force=True)
                    loads[name][kind].append(round(os.getloadavg()[0], 2))
                    times[name][kind].append(timed(commands[name], directory, env))
                    target.write_text(original)
                print(name, round_number, {k: v[-1] for k, v in times[name].items()}, flush=True)
                shutil.rmtree(fresh, ignore_errors=True)
    save('build', {'environment': environment(), 'run': record, 'seconds': times, 'load_1min': loads,
                   'edits': EDITS, 'commands': {'rust': 'cargo build --release', 'rust-nopng': 'cargo build --release --no-default-features', 'blood': 'blood/build.sh'}})


def flags(args):
    variants = ['rust', 'blood', 'blood-opt3', 'blood-ltothin', 'blood-ltofull', 'blood-opts']
    inputs = []
    with tempfile.TemporaryDirectory() as temp:
        directory = pathlib.Path(temp)
        for kind in ['flowchart-dag', 'er', 'class', 'state']:
            for nodes in [100, 1000]:
                name = f'{kind}-{nodes}.mmd'
                (directory / name).write_text(subprocess.run(SWEEP[kind](nodes), capture_output=True, text=True, check=True).stdout)
                inputs.append(name)
        shutil.copy(ROOT / 'examples/shop.mmd', directory / 'shop.mmd')
        inputs.append('shop.mmd')
        cells = {f'{i} {e}': {v: {'ms': [], 'rss': []} for v in variants} for i in inputs for e in ['svg', 'png'] if e == 'svg' or i == 'shop.mmd' or i.endswith('-100.mmd')}
        with measured_phase('flags') as (guard, record):
            for round_number in range(args.rounds):
                for cell, entry in cells.items():
                    source, extension = cell.split()
                    for variant in variants if round_number % 2 == 0 else variants[::-1]:
                        guard.wait()
                        ms, rss, code = run_once([str(WORK / 'bin' / variant), source, '-o', f'out.{extension}'], directory)
                        assert code == 0, (variant, cell, code)
                        entry[variant]['ms'].append(round(ms, 3))
                        entry[variant]['rss'].append(rss)
        os.chdir(HERE)
    bytes_ = {v: os.path.getsize(WORK / 'bin' / v) for v in variants}
    save('flags', {'environment': environment(), 'run': record, 'binary_bytes': bytes_, 'cells': cells})
    for variant in variants:
        total = sum(statistics.median(c[variant]['ms']) for c in cells.values())
        print(variant, 'sum of median ms', round(total, 1), 'sum of median rss MB', round(sum(statistics.median(c[variant]['rss']) for c in cells.values()) / 1e6, 1), bytes_[variant])


class TaskInfo(ctypes.Structure):
    _fields_ = [('sizes', ctypes.c_uint64 * 6), ('counts', ctypes.c_int32 * 12)]


def peak_threads(argv, directory):
    libproc = ctypes.CDLL('/usr/lib/libproc.dylib')
    process = subprocess.Popen(argv, cwd=directory, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    peak = 0
    while process.poll() is None:
        info = TaskInfo()
        if libproc.proc_pidinfo(process.pid, 4, 0, ctypes.byref(info), ctypes.sizeof(info)) == ctypes.sizeof(info):
            peak = max(peak, info.counts[9])
        time.sleep(0.0005)
    assert process.returncode == 0, argv
    return peak


def two_components(nodes):
    one = subprocess.run(SWEEP['flowchart-dag'](nodes), capture_output=True, text=True, check=True).stdout
    header, body = one.split('\n', 1)
    return f'{header}\n{body}{re.sub(r"\bn(\d+)", r"m\1", body)}'


def threads(args):
    inputs = {'er-500': lambda: SWEEP['er'](500), 'er-1000': lambda: SWEEP['er'](1000)}
    for kind, nodes in [('flowchart-dag', 32000), ('flowchart-clusters', 64000), ('flowchart-layers', 64000), ('class', 64000)]:
        inputs[f'{kind}-{nodes}'] = lambda kind=kind, nodes=nodes: SWEEP[kind](nodes)
    table = {}
    with tempfile.TemporaryDirectory() as temp:
        directory = pathlib.Path(temp)
        sources = {name: subprocess.run(generator(), capture_output=True, text=True, check=True).stdout for name, generator in inputs.items()}
        sources['two-components-of-4000'] = two_components(4000)
        with measured_phase('threads') as (guard, record):
            for name, source in sources.items():
                (directory / 'in.mmd').write_text(source)
                guard.wait(force=True)
                table[name] = {side: max(peak_threads([BINARIES[side], 'in.mmd', '-o', f'{side}.svg'], directory) for _ in range(3)) for side in PAIR}
                print(name, table[name], flush=True)
    save('threads', {'environment': environment(), 'run': record, 'peak_threads': table})


parser = argparse.ArgumentParser()
parser.add_argument('phase', choices=['sizes', 'flags', 'corpus', 'sweep', 'build', 'threads'])
parser.add_argument('--rounds', type=int, default=5)
parser.add_argument('--label', default='corpus')
parser.add_argument('--png-per-type', type=int, default=8)
parser.add_argument('--only-png', action='store_true')
parser.add_argument('--limit', type=int, default=120)
parser.add_argument('--repeat-window')
arguments = parser.parse_args()
{'sizes': sizes, 'flags': flags, 'corpus': corpus, 'sweep': sweep, 'build': build, 'threads': threads}[arguments.phase](arguments)
