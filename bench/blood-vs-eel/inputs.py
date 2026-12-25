import json, os, subprocess, sys

work = os.path.abspath(sys.argv[1])
repo = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
dest = f"{work}/inputs"
os.makedirs(dest, exist_ok=True)
coverage = json.load(open(f"{work}/results/coverage.json"))
chosen = {}

for kind in ["flowchart", "sequence", "state"]:
    sources = {c["id"]: c["source"] for c in json.load(open(f"{repo}/tests/corpus/{kind}.json"))}
    both = sorted(
        (r for r in coverage[kind] if r["mermaid_ok"] and r["eel"]["code"] == 0 and r["blood"]["code"] == 0),
        key=lambda r: (r["bytes"], r["id"]),
    )
    both = [r for r in both if "@{" not in sources[r["id"]]]
    docs = [r for r in both if r["id"].startswith("v12-docs/")]
    picks = {"small": docs[len(docs) // 2], "medium": docs[-1], "large": both[-1]}
    for size, row in picks.items():
        name = f"{kind}-{size}"
        chosen[name] = {"id": row["id"], "bytes": row["bytes"]}
        open(f"{dest}/{name}.mmd", "w").write(sources[row["id"]])

for nodes in [100, 500, 1500, 2000]:
    name = f"gen-layers-{nodes}"
    text = subprocess.run(
        [sys.executable, "-I", f"{repo}/scripts/gen_flowcharts.py", "layers", str(nodes), "1"],
        capture_output=True, text=True, check=True,
    ).stdout
    chosen[name] = {"id": f"scripts/gen_flowcharts.py layers {nodes} 1", "bytes": len(text.encode())}
    open(f"{dest}/{name}.mmd", "w").write(text)

json.dump(chosen, open(f"{work}/results/inputs.json", "w"), indent=1)
for name, row in chosen.items():
    print(name, row)
