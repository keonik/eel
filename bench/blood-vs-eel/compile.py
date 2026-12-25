import json, os, shutil, subprocess, sys, time

work = os.path.abspath(sys.argv[1])
rounds = int(sys.argv[2])
blood = os.path.expanduser("~/.blood/bin/blood")
ws, eel, target = f"{work}/ws", f"{work}/eel-copy", f"{work}/eel-compile-target"


def load5():
    return os.getloadavg()[1]


def wait_for_quiet():
    while load5() > 6:
        print("paused, load", load5(), flush=True)
        time.sleep(60)


def timed(cmd, cwd, env=None):
    wait_for_quiet()
    before = load5()
    start = time.perf_counter()
    subprocess.run(cmd, cwd=cwd, env={**os.environ, **(env or {})}, check=True, capture_output=True)
    return {"s": round(time.perf_counter() - start, 3), "load5_before": round(before, 2)}


def edit(path, old, new):
    text = open(path).read()
    assert text.count(old) == 1, (path, old)
    open(path, "w").write(text.replace(old, new))
    return lambda: open(path, "w").write(text)


build_blood = [blood, "build", "mmd2svg.main", "-o", "mmd2svg"]
build_eel = ["cargo", "build", "--release", "--offline"]
eel_env = {"CARGO_TARGET_DIR": target}
results = {}


def record(key, value):
    results.setdefault(key, []).append(value)
    print(key, value, flush=True)
    json.dump(results, open(f"{work}/results/compile.json", "w"), indent=1)


for n in range(rounds):
    tag = int(time.time()) % 100000
    shutil.rmtree(f"{ws}/.blood", ignore_errors=True)
    record("blood/clean", timed(build_blood, ws, {"BLOOD_OBJ_CACHE": "0"}))
    shutil.rmtree(target, ignore_errors=True)
    record("eel/clean", timed(build_eel, eel, eel_env))
    subprocess.run(build_blood, cwd=ws, check=True, capture_output=True)
    for key, blood_edit, eel_edit in [
        ("rebuild-cli",
         ("app/main.blood", '"empty input"', f'"empty input {tag}"'),
         ("src/main.rs", "usage: eel <in.mmd>", f"usage {tag}: eel <in.mmd>")),
        ("rebuild-layout",
         ("pkg/mermaid/layout.blood", "LAY_SUB_PAD_X: f32 = 18.0", f"LAY_SUB_PAD_X: f32 = 18.{tag}"),
         ("src/flowdraw.rs", "const PAD_X: f32 = 16.0", f"const PAD_X: f32 = 16.{tag}")),
    ]:
        for side, root, (rel, old, new), cmd, env in [
            ("blood", ws, blood_edit, build_blood, None),
            ("eel", eel, eel_edit, build_eel, eel_env),
        ]:
            undo = edit(f"{root}/{rel}", old, new)
            try:
                record(f"{side}/{key}", timed(cmd, root, env))
            finally:
                undo()
