import json
import os
import pathlib
import re
import statistics
import subprocess
import sys
import tempfile
import time

EEL = os.environ["EEL"]
DOT = os.environ["DOT"]
LIMIT = float(os.environ.get("LIMIT", "60"))
NEAR_END = 30.0


def timed(command):
    start = time.perf_counter()
    try:
        done = subprocess.run(command, capture_output=True, timeout=LIMIT)
    except subprocess.TimeoutExpired:
        return None, "timeout", b""
    error = None if done.returncode == 0 else done.stderr.decode("utf-8", "replace")[-200:]
    return (time.perf_counter() - start) * 1000, error, done.stdout


def bezier(p):
    points = [p[0]]
    for i in range(0, len(p) - 3, 3):
        a, b, c, d = p[i : i + 4]
        for step in range(1, 7):
            t = step / 6
            u = 1 - t
            points.append(tuple(u * u * u * a[k] + 3 * u * u * t * b[k] + 3 * u * t * t * c[k] + t * t * t * d[k] for k in (0, 1)))
    return points


def spline(pos):
    lines = []
    for part in pos.split(";"):
        control = [tuple(map(float, w.split(",")[:2])) for w in part.split() if not w.startswith(("e,", "s,"))]
        if len(control) >= 4:
            lines.extend(bezier(control))
    return lines


def side(a, b, c):
    return (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])


def meeting(p, q, r, s):
    a, b = side(r, s, p), side(r, s, q)
    if side(p, q, r) * side(p, q, s) >= 0 or a * b >= 0:
        return None
    t = a / (a - b)
    return p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])


def beside_an_end(point, ends):
    return any((point[0] - x) ** 2 + (point[1] - y) ** 2 < NEAR_END**2 for x, y in ends)


def pair_crosses(a, b):
    for s in a[4]:
        for t in b[4]:
            point = meeting(*s, *t)
            if point and not (beside_an_end(point, a[5]) and beside_an_end(point, b[5])):
                return True
    return False


def crossings(routes):
    boxed = []
    for route in routes:
        if len(route) > 1:
            xs, ys = [p[0] for p in route], [p[1] for p in route]
            boxed.append((min(xs), max(xs), min(ys), max(ys), list(zip(route, route[1:])), (route[0], route[-1])))
    boxed.sort(key=lambda b: b[0])
    count = 0
    for i, a in enumerate(boxed):
        for b in boxed[i + 1 :]:
            if b[0] > a[1]:
                break
            if b[2] <= a[3] and a[2] <= b[3] and pair_crosses(a, b):
                count += 1
    return count


def measure(path, work):
    row = {"id": str(path), "bytes": path.stat().st_size}
    svg, layout = work / "eel.svg", work / "eel.json"
    for stale in (svg, layout):
        stale.unlink(missing_ok=True)
    row["eel_ms"], row["eel_error"], _ = timed([EEL, str(path), "-o", str(svg)])
    row["dot_ms"], row["dot_error"], _ = timed([DOT, "-q", "-Tsvg", str(path), "-o", str(work / "dot.svg")])
    if row["eel_ms"] is None or row["eel_error"] or row["dot_ms"] is None or row["dot_error"] or row["dot_ms"] > LIMIT * 500:
        return row
    timed([EEL, str(path), "-o", str(svg), "--json", str(layout)])
    _, _, out = timed([DOT, "-q", "-Tjson0", str(path)])
    try:
        ours = json.loads(layout.read_text())
        theirs, _ = json.JSONDecoder(strict=False).raw_decode(out.decode("utf-8", "replace").lstrip())
    except (OSError, ValueError):
        return row
    edges = [e for e in theirs.get("edges", []) if "pos" in e]
    size = re.search(r'width="([\d.]+)" height="([\d.]+)"', svg.read_text()[:600])
    box = [float(v) for v in theirs["bb"].split(",")]
    row["edges"] = len(edges)
    if len(edges) <= 6000:
        row["eel_crossings"] = crossings([e["route"] for e in ours["edges"]])
        row["dot_crossings"] = crossings([spline(e["pos"]) for e in edges])
    row["eel_area"] = float(size[1]) * float(size[2])
    row["dot_area"] = (box[2] - box[0]) * (box[3] - box[1])
    return row


def summary(rows):
    print(f"files {len(rows)}")
    for tool in ("eel", "dot"):
        slow = [r["id"] for r in rows if r[f"{tool}_ms"] is None]
        failed = [r["id"] for r in rows if r[f"{tool}_ms"] is not None and r[f"{tool}_error"]]
        print(f"{tool}: {len(slow)} over {LIMIT:.0f}s, {len(failed)} errors")
    both = [r for r in rows if all(r[f"{t}_ms"] is not None and not r[f"{t}_error"] for t in ("eel", "dot"))]
    print(f"both drew {len(both)}: median ms eel {statistics.median(r['eel_ms'] for r in both):.1f} dot {statistics.median(r['dot_ms'] for r in both):.1f}; total s eel {sum(r['eel_ms'] for r in both) / 1000:.1f} dot {sum(r['dot_ms'] for r in both) / 1000:.1f}")
    compared = [r for r in both if "eel_crossings" in r]
    ours, theirs = sum(r["eel_crossings"] for r in compared), sum(r["dot_crossings"] for r in compared)
    fewer = sum(r["eel_crossings"] < r["dot_crossings"] for r in compared)
    more = sum(r["eel_crossings"] > r["dot_crossings"] for r in compared)
    print(f"crossings on {len(compared)}: eel {ours} dot {theirs}; eel fewer on {fewer}, more on {more}, equal on {len(compared) - fewer - more}")
    for low, high in ((0, 20), (20, 60), (60, 200), (200, 1000), (1000, 6001)):
        band = [r for r in compared if low <= r["edges"] < high]
        areas = [r["eel_area"] / r["dot_area"] for r in band if r["dot_area"] > 0]
        print(f"edges {low}-{high - 1}: files {len(band)}, crossings eel {sum(r['eel_crossings'] for r in band)} dot {sum(r['dot_crossings'] for r in band)}, area eel/dot median {statistics.median(areas):.2f}")
    ratios = [r["eel_area"] / r["dot_area"] for r in compared if r["dot_area"] > 0]
    print(f"area eel/dot median {statistics.median(ratios):.2f}")


def main():
    out = pathlib.Path(sys.argv[1])
    paths = sorted(p for root in sys.argv[2:] for p in pathlib.Path(root).rglob("*") if p.suffix in (".gv", ".dot") and p.is_file())
    rows = []
    with tempfile.TemporaryDirectory() as temporary:
        for n, path in enumerate(paths):
            rows.append(measure(path, pathlib.Path(temporary)))
            out.write_text(json.dumps(rows))
            if n % 100 == 0:
                print(n, path.name, flush=True)
    summary(rows)


main()
