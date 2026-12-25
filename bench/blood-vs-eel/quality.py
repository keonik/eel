import json, os, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from score import score

work = os.path.abspath(sys.argv[1])
repo = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
coverage = json.load(open(f"{work}/results/coverage.json"))
eel = f"{work}/eel-target/release/eel"
result = {}


def draw(source, name):
    paths = {side: f"{work}/results/{name}.{side}.svg" for side in ["eel", "blood"]}
    subprocess.run([eel, "-", "-o", paths["eel"]], input=source.encode(), capture_output=True, check=True)
    with open(paths["blood"], "wb") as out:
        subprocess.run([f"{work}/app/mmd2svg"], input=source.encode(), stdout=out, check=True)
    return {side: score(path, side) for side, path in paths.items()}


def summarize(rows):
    total = {"cases": len(rows)}
    for side in ["eel", "blood"]:
        total[f"{side}_crossings"] = sum(r[side]["crossings"] for r in rows)
        total[f"{side}_fewer_crossings"] = sum(
            r[side]["crossings"] < r["blood" if side == "eel" else "eel"]["crossings"] for r in rows)
    total["blood_cases_with_hidden_lines"] = sum(r["blood"]["hidden_behind_boxes"] > 0 for r in rows)
    total["eel_cases_with_lines_through_boxes"] = sum(r["eel_lines_through_boxes"] > 0 for r in rows)
    return total


for kind in ["flowchart", "state"]:
    sources = {c["id"]: c["source"] for c in json.load(open(f"{repo}/tests/corpus/{kind}.json"))}
    rows = []
    for r in coverage[kind]:
        source = sources[r["id"]]
        restyled = any(word in source for word in ["linkStyle", "theme", "classDef", "@{"])
        if r["mermaid_ok"] and r["eel"]["code"] == 0 and r["blood"]["code"] == 0 and not restyled:
            both = draw(source, "corpus")
            checked = subprocess.run(
                [eel, "-", "-o", f"{work}/results/corpus.eel.svg", "--check"],
                input=source.encode(), capture_output=True)
            report = json.loads(checked.stdout)
            both["eel_lines_through_boxes"] = len(report["through_boxes"])
            if both["eel"]["edge_length"] and both["blood"]["edge_length"]:
                rows.append(both)
    result[f"corpus-{kind}"] = summarize(rows)

for shape in ["layers", "dag", "tree", "clusters"]:
    for nodes in [100, 500]:
        source = subprocess.run(
            [sys.executable, "-I", f"{repo}/scripts/gen_flowcharts.py", shape, str(nodes), "1"],
            capture_output=True, text=True, check=True,
        ).stdout
        try:
            result[f"gen-{shape}-{nodes}"] = draw(source, "generated")
        except subprocess.CalledProcessError as error:
            result[f"gen-{shape}-{nodes}"] = {"failed": error.cmd[0].split("/")[-1]}

json.dump(result, open(f"{work}/results/quality.json", "w"), indent=1)
for name, row in result.items():
    print(name, row)
