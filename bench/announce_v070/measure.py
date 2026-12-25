import json, os, re, statistics, subprocess, sys, time


def tree_rss_mb(root):
    rows = [tuple(map(int, line.split())) for line in subprocess.run(
        ['ps', '-A', '-o', 'pid=,ppid=,rss='], capture_output=True, text=True).stdout.split('\n') if line.strip()]
    family = {root}
    grew = True
    while grew:
        grew = False
        for pid, parent, _ in rows:
            if parent in family and pid not in family:
                family.add(pid)
                grew = True
    return sum(rss for pid, _, rss in rows if pid in family) / 1024


def wait_for_quiet():
    while os.getloadavg()[1] > 6:
        time.sleep(15)


def run(job):
    wait_for_quiet()
    env = {**os.environ, **job.get('env', {})}
    if os.path.exists(job['out']):
        os.remove(job['out'])
    load = os.getloadavg()
    if job['single_process']:
        start = time.perf_counter()
        done = subprocess.run(['/usr/bin/time', '-l'] + job['argv'], cwd=job['cwd'], env=env, capture_output=True, text=True)
        seconds = time.perf_counter() - start
        peak = int(re.search(r'(\d+)\s+maximum resident set size', done.stderr).group(1)) / 1048576
        code, log = done.returncode, done.stdout + done.stderr
    else:
        with open(job['out'] + '.log', 'w+') as sink:
            start = time.perf_counter()
            process = subprocess.Popen(job['argv'], cwd=job['cwd'], env=env, stdout=sink, stderr=subprocess.STDOUT)
            peak = 0
            while process.poll() is None:
                peak = max(peak, tree_rss_mb(process.pid))
                time.sleep(0.02)
            seconds = time.perf_counter() - start
            sink.seek(0)
            code, log = process.returncode, sink.read()
    drawn = os.path.exists(job['out']) and os.path.getsize(job['out']) > 0
    if drawn and job['out'].endswith('.svg'):
        text = open(job['out']).read()
        drawn = 'Maximum text size' not in text and 'Syntax error in' not in text
    return {'seconds': round(seconds, 3), 'mb': round(peak, 1), 'ok': code == 0 and drawn, 'load': [round(x, 2) for x in load],
            'bytes': os.path.getsize(job['out']) if drawn else 0, 'log': '' if code == 0 and drawn else log[-1500:]}


jobs = json.load(open(sys.argv[1]))
repeats = int(sys.argv[2])
results_path = sys.argv[3]
results = {job['id']: [] for job in jobs}
for job in jobs:
    run(job)
for i in range(repeats):
    for job in jobs:
        if results[job['id']] and not results[job['id']][-1]['ok']:
            continue
        results[job['id']].append(run(job))
        json.dump(results, open(results_path, 'w'), indent=1)
for job in jobs:
    runs = results[job['id']]
    if not all(r['ok'] for r in runs):
        print(job['id'], 'FAILED', runs[-1]['log'])
        continue
    s = [r['seconds'] for r in runs]
    print(f"{job['id']}: {statistics.median(s):.3f}s [{min(s):.3f}-{max(s):.3f}] {statistics.median(r['mb'] for r in runs):.0f}MB n={len(runs)} bytes={runs[-1]['bytes']}")
