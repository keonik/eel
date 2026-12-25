import collections, json, os, subprocess, sys

work = os.path.abspath(sys.argv[1])
repo = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
eel = f"{work}/eel-target/release/eel"
blood = f"{work}/app/mmd2svg"
out = f"{work}/results/coverage.json"
report = {}


def attempt(cmd, source):
    try:
        done = subprocess.run(cmd, input=source.encode(), capture_output=True, timeout=10)
    except subprocess.TimeoutExpired:
        return {"code": "timeout", "error": ""}
    return {"code": done.returncode, "error": done.stderr.decode(errors="replace").strip()[:200]}


for kind in ["flowchart", "sequence", "state"]:
    cases = json.load(open(f"{repo}/tests/corpus/{kind}.json"))
    rows = []
    for case in cases:
        rows.append({
            "id": case["id"],
            "mermaid_ok": case["ok"],
            "bytes": len(case["source"].encode()),
            "eel": attempt([eel, "-", "-o", f"{work}/results/coverage.svg"], case["source"]),
            "blood": attempt([blood], case["source"]),
        })
    report[kind] = rows
    for ok in [True, False]:
        subset = [r for r in rows if r["mermaid_ok"] is ok]
        for side in ["eel", "blood"]:
            codes = collections.Counter(str(r[side]["code"]) for r in subset)
            print(kind, "mermaid_ok" if ok else "mermaid_rejects", len(subset), side, dict(codes))

json.dump(report, open(out, "w"))
