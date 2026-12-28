import datetime
import os
import signal
import time


def now():
    return datetime.datetime.now().astimezone().isoformat(timespec='seconds')


def run_once(argv, directory, limit=120):
    os.chdir(directory)
    sink = os.open(os.devnull, os.O_WRONLY)
    source = os.open(os.devnull, os.O_RDONLY)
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
