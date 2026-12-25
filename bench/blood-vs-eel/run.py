import json, os, statistics, sys, time

work = os.path.abspath(sys.argv[1])
runs = int(sys.argv[2])
sides = {
    "blood": lambda src, out: [f"{work}/app/mmd2svg"],
    "eel": lambda src, out: [f"{work}/eel-target/release/eel", src, "-o", out],
    "eel-fast": lambda src, out: [f"{work}/eel-target/release/eel", src, "-o", out, "--fast"],
}


def once(side, src, out):
    cmd = sides[side](src, out)
    stdout = out if side == "blood" else os.devnull
    write = os.O_WRONLY | os.O_CREAT | os.O_TRUNC
    actions = [
        (os.POSIX_SPAWN_OPEN, 0, src, os.O_RDONLY, 0),
        (os.POSIX_SPAWN_OPEN, 1, stdout, write, 0o644),
        (os.POSIX_SPAWN_OPEN, 2, os.devnull, os.O_WRONLY, 0),
    ]
    start = time.perf_counter()
    pid = os.posix_spawn(cmd[0], cmd, os.environ, file_actions=actions)
    _, status, usage = os.wait4(pid, 0)
    wall = time.perf_counter() - start
    return {
        "code": os.waitstatus_to_exitcode(status),
        "ms": wall * 1000,
        "cpu_ms": (usage.ru_utime + usage.ru_stime) * 1000,
        "rss_mb": usage.ru_maxrss / 1048576,
    }


results = {}
for file in sorted(os.listdir(f"{work}/inputs")):
    name = file.removesuffix(".mmd")
    src = f"{work}/inputs/{file}"
    while os.getloadavg()[1] > 6:
        print("paused, load", os.getloadavg()[1], flush=True)
        time.sleep(60)
    results[name] = {side: {"load5": os.getloadavg()[1], "runs": []} for side in sides}
    for side in sides:
        once(side, src, f"{work}/results/{name}.{side}.svg")
    for _ in range(runs):
        for side in sides:
            results[name][side]["runs"].append(once(side, src, f"{work}/results/{name}.{side}.svg"))
    for side in sides:
        rows = results[name][side]["runs"]
        codes = sorted({r["code"] for r in rows})
        print(name, side, "codes", codes, *[
            f"{key}={statistics.median(r[key] for r in rows):.2f}[{min(r[key] for r in rows):.2f}-{max(r[key] for r in rows):.2f}]"
            for key in ["ms", "cpu_ms", "rss_mb"]
        ], flush=True)
    json.dump(results, open(f"{work}/results/run.json", "w"))
