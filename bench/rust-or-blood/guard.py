import contextlib
import datetime
import os
import signal
import subprocess
import time

START_LOAD = 6
PAUSE_LOAD = 8
CHECK_EVERY_SECONDS = 15


def now():
    return datetime.datetime.now().astimezone().isoformat(timespec='seconds')


def output(*argv):
    return subprocess.run(argv, capture_output=True, text=True).stdout


def reason_to_wait(limit):
    minute = datetime.datetime.now().minute
    if minute >= 55 or minute < 10:
        return 'reserved hourly window (:55-:10)'
    if os.getloadavg()[0] > limit:
        return f'1-minute load over {limit}'
    if int(output('sysctl', '-n', 'kern.memorystatus_vm_pressure_level') or 1) >= 2:
        return 'memory pressure level 2 or higher'
    if 'Runner.Worker' in output('ps', '-axo', 'command='):
        return 'a CI job (Runner.Worker) is running'
    port = os.environ.get('RVB_BUSY_PORT')
    if port and 'ESTABLISHED' in output('lsof', '-nP', f'-iTCP:{port}'):
        return 'live local model request'
    return None


class Guard:
    def __init__(self):
        self.pauses = []
        self.checked = 0.0
        self.loads = []
        self.series = []

    def wait(self, limit=PAUSE_LOAD, force=False):
        if not force and time.monotonic() - self.checked < CHECK_EVERY_SECONDS:
            return
        reason = reason_to_wait(limit)
        if reason:
            pause = {'from': now(), 'reason': reason}
            print('pause:', reason, flush=True)
            while reason:
                time.sleep(30)
                reason = reason_to_wait(START_LOAD)
            pause['to'] = now()
            self.pauses.append(pause)
        self.loads.append(round(os.getloadavg()[0], 2))
        self.series.append([now(), self.loads[-1]])
        self.checked = time.monotonic()


@contextlib.contextmanager
def measured_phase(name):
    if os.environ.get('RUN_LOCK_HELD') != '1':
        raise SystemExit('run timed phases through with-lock.sh, which takes the shared run lock')
    guard = Guard()
    guard.wait(START_LOAD, force=True)
    record = {'phase': name, 'start': now(), 'load_at_start': list(os.getloadavg())}
    yield guard, record
    record.update(end=now(), load_at_end=list(os.getloadavg()), pauses=guard.pauses,
                  load_1min_median=sorted(guard.loads)[len(guard.loads) // 2], load_1min_max=max(guard.loads), load_samples=guard.series)


def run_once(argv, directory, stdin_path=None, limit=120):
    os.chdir(directory)
    sink = os.open(os.devnull, os.O_WRONLY)
    source = os.open(stdin_path or os.devnull, os.O_RDONLY)
    actions = [(os.POSIX_SPAWN_DUP2, source, 0), (os.POSIX_SPAWN_DUP2, sink, 1), (os.POSIX_SPAWN_DUP2, sink, 2)]
    started = time.perf_counter()
    pid = os.posix_spawn(argv[0], argv, os.environ, file_actions=actions)
    timed_out = []
    signal.signal(signal.SIGALRM, lambda *_: (timed_out.append(True), os.kill(pid, signal.SIGKILL)))
    signal.alarm(limit)
    _, status, usage = os.wait4(pid, 0)
    seconds = time.perf_counter() - started
    signal.alarm(0)
    os.close(sink)
    os.close(source)
    code = 'timeout' if timed_out else os.waitstatus_to_exitcode(status)
    return seconds * 1000, usage.ru_maxrss, code
