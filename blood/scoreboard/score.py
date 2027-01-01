#!/usr/bin/env python3
import argparse
import base64
import concurrent.futures
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zlib
from xml.sax.saxutils import escape

ROOT = pathlib.Path(__file__).resolve().parents[2]
CORPUS = ROOT / "tests" / "corpus"
NUMBER = re.compile(r"-?\d+(?:\.\d+)?(?:[eE]-?\d+)?")
TIMING = re.compile(r"(parse\+build|measure|layout|svg) \d+\.\d( ms)?")
TOLERANCE = 0.1
PAYLOAD = re.compile(rb"(<!-- payload-start -->)([A-Za-z0-9+/=]+)(<!-- payload-end -->)")
GROUPS = {
    "er": "er", "flowchart": "flowchart", "class": "class", "state": "state", "sequence": "sequence",
    "gantt": "gantt", "gantt-render": "gantt", "gitgraph": "gitgraph", "requirement": "requirement",
    "c4": "c4", "c4beta": "c4beta", "architecture": "architecture", "block": "block", "packet": "packet",
    "jsondiagram": "json", "yaml": "yaml", "usecase": "usecase", "journey": "journey",
    "timeline": "timeline", "kanban": "kanban", "eventmodeling": "eventmodeling", "agentflow": "agentflow",
    "sankey": "sankey", "sankey-layout": "sankey", "zenuml": "zenuml", "pie": "pie", "quadrant": "quadrant",
    "xychart": "xychart", "radar": "radar", "mindmap": "mindmap", "treemap": "treemap",
    "treeview": "treeview", "ishikawa": "ishikawa", "wardley": "wardley", "venn": "venn",
    "cynefin": "cynefin", "railroad": "railroad", "info": "info", "dbml": "dbml", "dot": "dot",
    "graphql": "graphql",
}
EXTENSION = {"dbml": "dbml", "dot": "dot", "graphql": "graphql"}
FLOW_OUTPUTS = ["png", "excalidraw", "excalidraw.svg", "drawio", "tldr", "md"]


def cases():
    for stem, group in GROUPS.items():
        path = CORPUS / f"{stem}.json"
        if not path.exists():
            continue
        for case in json.loads(path.read_text()):
            source = case.get("source")
            if source is None:
                continue
            name = f"input.{EXTENSION.get(stem, 'mmd')}"
            yield group, f"{stem}/{case['id']}", {name: source}, [name, "-o", "out.svg"]
    yield from cli_cases()


def cli_cases():
    shop = (ROOT / "examples" / "shop.mmd").read_text()
    samples = {
        "er": ("input.mmd", shop),
        "flowchart": ("input.mmd", "flowchart LR\n A[Start]-->|go|B{Pick}\n subgraph S\n  B-->C((End))\n end\n"),
        "class": ("input.mmd", "classDiagram\n class A{\n +int x\n +run() void\n }\n A <|-- B\n"),
        "state": ("input.mmd", "stateDiagram-v2\n [*] --> A\n A --> B : go\n B --> [*]\n"),
        "sequence": ("input.mmd", "sequenceDiagram\n A->>B: hi\n B-->>A: yo\n"),
        "dot": ("input.dot", "digraph{rankdir=LR a->b->c a->c}"),
        "json": ("input.json", '{"nodes":[{"id":"a"},{"id":"b"}],"edges":[{"from":"a","to":"b"}]}'),
        "sql": ("input.sql", "create table a(id int primary key);\ncreate table b(id int primary key, a_id int not null references a(id));\n"),
    }
    for kind, (name, source) in samples.items():
        files = {name: source}
        for output in FLOW_OUTPUTS:
            yield "outputs", f"cli/{kind}/{output}", files, [name, "-o", f"out.{output}"]
        for theme in ["paper", "midnight", "blueprint", "sage", "ember", "mono", "default", "forest", "dark", "neutral", "nope"]:
            yield "themes", f"cli/{kind}/theme-{theme}", files, [name, "-o", "out.svg", "--theme", theme]
        yield "flags", f"cli/{kind}/check", files, [name, "-o", "out.svg", "--check"]
        yield "flags", f"cli/{kind}/json", files, [name, "-o", "out.svg", "--json", "layout.json"]
        yield "flags", f"cli/{kind}/fast", files, [name, "-o", "out.svg", "--fast"]
        yield "flags", f"cli/{kind}/scale", files, [name, "-o", "out.png", "--scale", "1"]
    er = {"input.mmd": shop}
    for label, argv in {
        "no-args": [], "no-output": ["input.mmd"], "no-input": ["-o", "out.svg"],
        "bad-from": ["input.mmd", "-o", "out.svg", "--from", "yaml"],
        "missing-input": ["absent.mmd", "-o", "out.svg"],
        "missing-layout": ["input.mmd", "-o", "out.svg", "--layout", "absent.json"],
        "unknown-extension": ["input.mmd", "-o", "out.pdf"],
        "new-directory": ["input.mmd", "-o", "deep/er/out.svg"],
    }.items():
        yield "flags", f"cli/{label}", er, argv
    yield "flags", "cli/empty", {"input.mmd": ""}, ["input.mmd", "-o", "out.svg"]
    yield "flags", "cli/unsupported", {"input.mmd": "nothing here\n"}, ["input.mmd", "-o", "out.svg"]
    for theme in sorted((ROOT / "examples" / "themes").rglob("*.json")):
        files = {p.name: p.read_text() for p in theme.parent.iterdir() if p.suffix in (".json", ".css")}
        files["input.mmd"] = shop
        yield "themes", f"cli/theme-file/{theme.relative_to(ROOT)}", files, ["input.mmd", "-o", "out.svg", "--theme", theme.name]
    for fixture in sorted((ROOT / "tests" / "sql").glob("*.sql")):
        yield "sql", f"sql/{fixture.name}", {}, [str(fixture), "-o", "out.svg"]
    for folder in sorted(p for p in (ROOT / "tests" / "sql").iterdir() if p.is_dir() and p.name != "expected"):
        yield "migrations", f"sql/{folder.name}", {}, [str(folder), "-o", "out.svg"]


LAYOUT_PER_TYPE = int(os.environ.get("LAYOUT_PER_TYPE", "40"))


def moved_layout(text):
    layout = json.loads(text)
    nodes = layout.get("entities") if layout.get("format") == "erd-layout" else layout.get("nodes")
    if not nodes:
        return None
    for index, node in enumerate(nodes):
        if index % 3 == 0:
            node["x"] += 140
            node["y"] += 60
        elif index % 5 == 1:
            node["x"] = max(node["x"] - 90, -30)
    return layout


def bent_layout(text):
    layout = json.loads(text)
    for edge in layout.get("edges", []):
        route = edge["route"]
        if len(route) >= 2 and edge["from"] != edge["to"]:
            (x0, y0), (x1, y1) = route[0], route[-1]
            if edge.get("ortho"):
                edge["via"] = [[x0, round((y0 + y1) / 2, 1)], [x1, round((y0 + y1) / 2, 1)]]
            else:
                edge["via"] = [[round((x0 + x1) / 2 + 25, 1), round((y0 + y1) / 2 + 15, 1)]]
    return layout


def corpus_sources():
    for stem in ["er", "flowchart", "class", "state", "dot"]:
        path = CORPUS / f"{stem}.json"
        name = f"input.{EXTENSION.get(stem, 'mmd')}"
        taken = 0
        for case in json.loads(path.read_text()):
            if taken >= LAYOUT_PER_TYPE:
                break
            source = case.get("source")
            if source is None or source.count("\n") < 3:
                continue
            taken += 1
            yield stem, str(case["id"]), name, source


def layout_cases(reference):
    shop = (ROOT / "examples" / "shop.mmd").read_text()
    samples = [
        ("er", "shop", "input.mmd", shop),
        ("flowchart", "sample", "input.mmd", "flowchart LR\n A[Start]-->|go|B{Pick}\n subgraph S\n  B-->C((End))\n  B-->D\n end\n D-->A\n A-->C\n"),
        ("class", "sample", "input.mmd", "classDiagram\n class A{\n +int x\n }\n A <|-- B : is\n A --> C\n C ..> B : uses\n note for A \"n\"\n"),
        ("state", "sample", "input.mmd", "stateDiagram-v2\n [*] --> A\n A --> B : go\n state P {\n [*] --> C\n C --> D\n }\n B --> P\n P --> [*]\n"),
        ("dot", "sample", "input.dot", "digraph{rankdir=LR a->b->c a->c subgraph cluster_0{d->e} c->d}"),
    ]
    for kind, ident, name, source in [*samples, *corpus_sources()]:
        code, _, _, written = run(reference, {name: source}, [name, "-o", "out.svg", "--json", "layout.json"])
        if code != 0 or "layout.json" not in written:
            continue
        text = written["layout.json"].decode()
        moved = moved_layout(text)
        if moved is None:
            continue
        argv = [name, "-o", "out.svg", "--layout", "layout.json", "--json", "again.json"]
        yield "layout", f"layout/{kind}/{ident}/moved", {name: source, "layout.json": json.dumps(moved)}, [*argv, "--check"]
        yield "layout", f"layout/{kind}/{ident}/bent", {name: source, "layout.json": json.dumps(bent_layout(text))}, argv
        if ident not in ("shop", "sample"):
            continue
        previous = written["out.svg"].decode()
        inputs = {
            "same": ("layout.json", text),
            "svg": ("previous.svg", previous),
            "unknown": ("layout.json", json.dumps({"nodes": [{"id": "zz", "x": 1, "y": 2}], "entities": [{"id": "zz", "x": 1, "y": 2}]})),
            "not-a-layout": ("layout.json", "{}"),
        }
        for label, (file, content) in inputs.items():
            yield "layout", f"layout/{kind}/{ident}/{label}", {name: source, file: content}, [name, "-o", "out.svg", "--layout", file]
        _, _, _, drawn = run(reference, {name: source}, [name, "-o", "out.excalidraw.svg"])
        if "out.excalidraw.svg" in drawn:
            files = {name: source, "scene.excalidraw.svg": drawn["out.excalidraw.svg"].decode()}
            yield "layout", f"layout/{kind}/{ident}/excalidraw-svg", files, [name, "-o", "out.svg", "--layout", "scene.excalidraw.svg"]
        _, _, _, scene = run(reference, {name: source}, [name, "-o", "out.excalidraw"])
        if "out.excalidraw" in scene:
            files = {name: source, "scene.excalidraw": scene["out.excalidraw"].decode()}
            yield "layout", f"layout/{kind}/{ident}/excalidraw-input", files, [name, "-o", "out.svg", "--layout", "scene.excalidraw"]
        for output in ["excalidraw", "drawio", "tldr"]:
            yield "layout", f"layout/{kind}/{ident}/{output}", {name: source, "layout.json": json.dumps(moved)}, [name, "-o", f"out.{output}", "--layout", "layout.json"]


STDIN = "<stdin>"
PIPED = {
    "er": "erDiagram\n A ||--o{ B : has\n",
    "flowchart": "flowchart LR\n a --> b\n",
    "json": "  {\"nodes\": [{\"id\": \"a\"}, {\"id\": \"b\"}], \"edges\": [{\"from\": \"a\", \"to\": \"b\"}]}",
    "dot": "digraph { a -> b }",
    "sql": "create table a (id int primary key);\ncreate table b (id int, a int references a(id));\n",
    "dbml": "Table a {\n id int [pk]\n}\nTable b {\n a int [ref: > a.id]\n}\n",
    "graphql": "type A { b: B }\ntype B { id: ID! }\n",
    "empty": "",
}


def stdin_cases():
    for label, source in PIPED.items():
        for extra in [[], ["--from", label]] if label not in ("empty", "er", "flowchart") else [[]]:
            name = "-".join(["stdin", label, *extra[1:]])
            for output in ["out.svg", None]:
                argv = ["-", *extra, *(["-o", output] if output else ["--check"])]
                yield "stdin", f"stdin/{name}/{output or 'check'}", {STDIN: source}, argv


PNG_PER_TYPE = int(os.environ.get("PNG_PER_TYPE", "8"))


def png_cases():
    taken = {}
    for group, ident, files, argv in cases():
        if not files or not argv or argv[-1] != "out.svg" or group in ("flags", "themes"):
            continue
        if taken.get(group, 0) < PNG_PER_TYPE:
            taken[group] = taken.get(group, 0) + 1
            yield "png", f"png/{ident}", files, [*argv[:-1], "out.png"]


def outputs(directory, inputs):
    found = {}
    for path in sorted(directory.rglob("*")):
        relative = str(path.relative_to(directory))
        if path.is_file() and relative not in inputs:
            found[relative] = path.read_bytes()
    return found


def run(binary, files, argv):
    with tempfile.TemporaryDirectory() as temp:
        directory = pathlib.Path(temp)
        piped = files.get(STDIN)
        for name, content in files.items():
            if name == STDIN:
                continue
            (directory / name).write_bytes(content.encode("utf-8", "surrogatepass"))
        try:
            done = subprocess.run([binary, *argv], cwd=directory, capture_output=True, timeout=120, **({"stdin": subprocess.DEVNULL} if piped is None else {"input": piped.encode()}))
            code, out, err = done.returncode, done.stdout, done.stderr
        except subprocess.TimeoutExpired:
            code, out, err = "timeout", b"", b""
        return code, out.decode("utf-8", "replace"), TIMING.sub(r"\1 T", err.decode("utf-8", "replace")), outputs(directory, files)


def numbers_match(a, b):
    if a == b:
        return True
    if a is None or b is None or NUMBER.sub("#", a) != NUMBER.sub("#", b):
        return False
    return all(abs(float(x) - float(y)) <= TOLERANCE for x, y in zip(NUMBER.findall(a), NUMBER.findall(b)))


def trees_match(a, b):
    if a.tag != b.tag or set(a.attrib) != set(b.attrib) or len(a) != len(b):
        return False
    if not all(numbers_match(value, b.attrib[key]) for key, value in a.attrib.items()):
        return False
    if not numbers_match((a.text or "").strip(), (b.text or "").strip()) or (a.tail or "").strip() != (b.tail or "").strip():
        return False
    return all(trees_match(x, y) for x, y in zip(a, b))


def pixels_match(a, b):
    from PIL import Image, ImageChops
    import io
    left, right = Image.open(io.BytesIO(a)).convert("RGBA"), Image.open(io.BytesIO(b)).convert("RGBA")
    if left.size != right.size:
        return False
    bands = ImageChops.difference(left, right).split()
    worst = bands[0]
    for band in bands[1:]:
        worst = ImageChops.lighter(worst, band)
    histogram = worst.histogram()
    total = left.size[0] * left.size[1]
    mean = sum(level * count for level, count in enumerate(histogram)) / total
    return mean <= 1.0 and sum(histogram[33:]) <= total * 0.005


def inflate_scene(svg):
    def scene(match):
        wrapper = json.loads(base64.b64decode(match[2]).decode("latin-1"))
        if (wrapper["version"], wrapper["encoding"], wrapper["compressed"]) != ("1", "bstring", True):
            raise ValueError("unexpected Excalidraw payload wrapper")
        text = zlib.decompress(wrapper["encoded"].encode("latin-1")).decode()
        return escape(text).encode()

    return PAYLOAD.sub(scene, svg)


def files_match(name, a, b):
    if a == b:
        return True
    try:
        if name.endswith(".png"):
            return pixels_match(a, b)
        if name.endswith(".excalidraw.svg"):
            a, b = inflate_scene(a), inflate_scene(b)
        if name.endswith(".svg") or name.endswith(".drawio"):
            return trees_match(ET.fromstring(a), ET.fromstring(b))
        return numbers_match(a.decode(), b.decode())
    except (ET.ParseError, UnicodeDecodeError, ValueError, KeyError, zlib.error):
        return False


def compare(reference, port, case):
    group, ident, files, argv = case
    a = run(reference, files, argv)
    b = run(port, files, argv)
    accept = a[0] == b[0]
    reason = None
    if not accept:
        reason = f"exit {a[0]} vs {b[0]}: {b[2].strip()[:160]}"
    elif not numbers_match(a[1], b[1]):
        reason = "stdout"
    elif not numbers_match(a[2], b[2]):
        reason = f"stderr: {a[2].strip()[:80]!r} vs {b[2].strip()[:80]!r}"
    elif set(a[3]) != set(b[3]):
        reason = f"files {sorted(a[3])} vs {sorted(b[3])}"
    else:
        for name, content in a[3].items():
            if not files_match(name, content, b[3][name]):
                reason = f"content of {name}"
                break
    identical = reason is None and a[3] == b[3]
    return group, ident, accept, reason, identical


def table(results):
    groups = {}
    for group, _, accept, reason, identical in results:
        row = groups.setdefault(group, [0, 0, 0, 0])
        row[0] += 1
        row[1] += accept
        row[2] += reason is None
        row[3] += identical
    total = [sum(row[i] for row in groups.values()) for i in range(4)]
    lines = ["| group | cases | same exit status | matching | byte-identical files | matching % |", "|---|--:|--:|--:|--:|--:|"]
    for group, row in [*sorted(groups.items()), ("**total**", total)]:
        lines.append(f"| {group} | {row[0]} | {row[1]} | {row[2]} | {row[3]} | {100 * row[2] / row[0]:.1f}% |")
    return "\n".join(lines), total


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--reference", default=str(ROOT / "target" / "release" / "eel"))
    parser.add_argument("--port", default=str(ROOT / "blood" / "out" / "eel"))
    parser.add_argument("--group", action="append")
    parser.add_argument("--show", type=int, default=0)
    parser.add_argument("--write", action="store_true")
    parser.add_argument("--min-matching", type=int)
    parser.add_argument("--jobs", type=int, default=4)
    args = parser.parse_args()
    reference, port = os.path.abspath(args.reference), os.path.abspath(args.port)
    every = [*cases(), *stdin_cases(), *(layout_cases(reference) if not args.group or "layout" in args.group else [])]
    every += png_cases() if not args.group or "png" in args.group else []
    selected = [c for c in every if not args.group or c[0] in args.group]
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        results = list(pool.map(lambda c: compare(reference, port, c), selected))
    text, total = table(results)
    print(text)
    for _, ident, _, reason, _ in [r for r in results if r[3]][: args.show]:
        print(f"{ident}: {reason}")
    if args.write:
        parity = ROOT / "blood" / "PARITY.md"
        start, end = "<!-- scoreboard -->", "<!-- /scoreboard -->"
        head, rest = parity.read_text().split(start)
        parity.write_text(f"{head}{start}\n{text}\n{end}{rest.split(end)[1]}")
    if args.min_matching is not None and total[2] < args.min_matching:
        print(f"matching fell to {total[2]}, the floor is {args.min_matching}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
