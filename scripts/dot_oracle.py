import codecs
import concurrent.futures
import json
import os
import pathlib
import shutil
import subprocess
import sys

BIN = pathlib.Path(os.environ["GRAPHVIZ_BIN"])
TIMEOUT = float(os.environ.get("DOT_TIMEOUT", "30"))
SIZE_CAP = int(os.environ.get("SIZE_CAP", str(16 * 1024)))
LAYOUT = {"_gvid", "bb", "pos", "width", "height", "lp", "lheight", "lwidth", "rects", "head_lp", "tail_lp", "xlp"}
STRUCTURE = {"name", "nodes", "edges", "subgraphs", "objects", "_subgraph_cnt", "directed", "strict", "tail", "head"}

INLINE = [
    'digraph{a;node[color=red];b;a;c[color=""]}', 'digraph{a;b[color=blue];node[color=red];c}',
    'digraph{a->b;edge[color=red];a->b;c->d[color=x]}', 'digraph{subgraph s{node[color=red];a}b;subgraph s{c}subgraph t{a}}',
    'digraph{x=1;subgraph s{y=2;subgraph{a}}x=3;z=4}', 'digraph{a;subgraph s{node[color=red];a;b}}',
    'digraph{node[label=L];a;{node[shape=box];b} c}', 'digraph{a[label=<<b>x</b>>];"q\\"r\\\\n" [k="a" + "b"]; "li\\\nne"; -.5 -> 1.2.3}',
    'strict graph{a--b[x=1];b--a[y=2];a--a;a--a}', 'digraph{a->b[key=k,x=1];a->b[key=k,y=2];a->b}',
    'digraph{a:p->b:q:ne; c:n->d:_[tailport=zz]; e:s:t->f:"x y":w}', 'digraph{a:p; a:q[x=1]}',
    'digraph{subgraph c{} {a b}->{c d}->e[w=1]; subgraph cluster{f}->g}', 'digraph G{a}digraph H{b}', 'digraph{a} junk',
    'graph{a->b}', 'digraph{a--b}', 'digraph{a [x];b}', 'DiGraph { Node [a=1]; STRICT }', 'digraph{ node; }', 'digraph{123abc}',
    'digraph{a\n# hash line\n /* c */ b // d\n}', 'digraph{a#b c\nd}', '', 'digraph "a" + "b" { "n" + <h> }',
    'digraph{"a\\\\\\\\" -> b}', 'digraph{a[label="x\\\ny\\l\\N\\\\"]}', 'digraph{edge[dir=back] graph[a=1] subgraph s {graph[a=2]} subgraph t{}}',
    'digraph{subgraph s{a} x=3}', 'digraph{a->b; node[c=1] edge[d=2]}', 'digraph{node[k=0]; subgraph s{x} node[k=1]; subgraph s{z} y}',
    'digraph{node[k=1]; a; node[k=2]; a; a[j=3]}', 'digraph{graph[g=1]; subgraph s{}; g=2; subgraph t{}; subgraph s{a}}',
    'digraph{b[y=1 z=2;w=3,]}', 'digraph{a[][x=1][]; a->b->c[y=2]}', 'strict digraph{a->b:n[x=1]; a:s->b[y=2]}',
    'digraph{subgraph s{a->b} edge[q=1] subgraph s{c->d} a->b}', 'strict digraph{subgraph s{edge[q=1] a->b} a->b; subgraph t{edge[r=1] a->b}}',
    'digraph{subgraph cluster_a{x} subgraph cluster_b{x}}', 'digraph{;}', 'digraph{a;;}', 'digraph{a,b -> c,d [x=1]}', 'digraph{a,}',
    'digraph{{c},d}', 'digraph{a->node}', 'digraph{subgraph node {a}}', 'digraph{node=1}', 'digraph{subgraph s; a}', 'digraph{a:n:s:e}',
    'digraph{a:n[x=1] -> b}', 'digraph{subgraph o{subgraph s{x}} subgraph s{y}}', 'digraph{a->b->a; subgraph s{node[q=1]; edge[r=1]; b->a}}',
    'digraph{a [x="1\n2" , y=<a<b>c</b>>, z="a" + <b>]}', 'digraph{a [x=b + c]}', 'strict digraph{a->b[key=1] a->b[key=2]}',
    'graph{a--b[key=k] b--a[key=k,x=1] a--b}', 'digraph{a->b [tailport=e headport="w"] a:s -> b:n [tailport=""] }',
    'digraph{a_1 éé ü->_2}', 'digraph{a$}', 'digraph{a-b}', 'digraph{-a}', 'digraph{.}', 'digraph{a /* b }', 'digraph{a "unterminated}',
    'digraph{<a}', 'graph G{}', 'strict{a}', 'digraph { a } }', 'digraph{a[x=1]a[x=""]}', '\ufeffdigraph{a}', 'xx digraph{a}', ';digraph{a}',
    'digraph{a} "', 'digraph{a} /*', 'digraph{a b=1 c}', 'digraph{a [x=1,,y=2]}', 'digraph{a [x=1;]}', 'digraph{graph node edge}',
    'digraph{node [] edge[] graph[]}', 'digraph{a->}', 'digraph{a=}', 'digraph{subgraph{}->{}; {}->a}', 'digraph{"a" + b}',
    'digraph{<a> + "b"}', 'digraph{"" -> a:""}', 'digraph{n [label=""] m[shape=""] node[label=Z] q}', 'digraph{a [x = -.5e3]}',
    'digraph{a [x=12ab=3]}', 'strict graph{a:n--b:s; b:w--a:e}', 'digraph{subgraph{a}[x=1]}', 'digraph{a->{edge[x=1] b c->d}}',
    'digraph{edge[tailport=w]; a:n->b; a->b}', 'digraph{a->a}', 'graph{a--{b c}--d}', 'digraph{1--2}', 'digraph{a[x=1][y=2]; node[x=3]; a; b}',
]


codecs.register_error("latin1-fallback", lambda e: (e.object[e.start:e.end].decode("latin-1"), e.end))


def run(tool, args, data):
    try:
        return subprocess.run([str(BIN / tool), *args], input=data, capture_output=True, timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        return None


def attributes(obj, keeps_empty_label):
    return {k: v for k, v in obj.items() if k not in LAYOUT | STRUCTURE and (v != "" or (keeps_empty_label and k == "label"))}


def normalise(graph):
    objects = graph.get("objects", [])
    count = graph.get("_subgraph_cnt", 0)
    names = {o["_gvid"]: o.get("name", "") for o in objects}

    def named(name):
        return None if name.startswith("%") else name

    nodes = []
    for o in objects[count:]:
        attrs = attributes(o, True)
        if attrs.get("label") == "\\N":
            del attrs["label"]
        nodes.append({"name": o.get("name", ""), "attrs": attrs})
    subgraphs = [
        {"name": named(o.get("name", "")), "attrs": attributes(o, False), "nodes": sorted(names[n] for n in o.get("nodes", [])), "children": o.get("subgraphs", [])}
        for o in objects[:count]
    ]
    edges = [{"tail": names[e["tail"]], "head": names[e["head"]], "attrs": attributes(e, False)} for e in graph.get("edges", [])]
    return {
        "name": named(graph.get("name", "")),
        "directed": graph["directed"],
        "strict": graph["strict"],
        "attrs": attributes(graph, False),
        "nodes": nodes,
        "edges": edges,
        "subgraphs": subgraphs,
    }


def expected(data):
    done = run("dot", ["-q", "-Kosage", "-Tjson0"], data)
    if done is None:
        return None
    text = done.stdout.decode("utf-8", "latin1-fallback").lstrip()
    if text:
        try:
            graph, _ = json.JSONDecoder(strict=False).raw_decode(text)
            return {"ok": True, "model": normalise(graph)}
        except (json.JSONDecodeError, KeyError):
            return None
    checked = run("nop", ["-p"], data)
    if checked is None or (checked.returncode == 0 and data.strip()):
        return None
    return {"ok": False}


def main():
    out = pathlib.Path(sys.argv[1])
    vendor = pathlib.Path(sys.argv[2]) if len(sys.argv) > 2 else None
    cases = []
    if os.environ.get("SOURCES_JSON"):
        cases = [(c["id"], c["source"].encode("utf-8", "replace"), None) for c in json.loads(pathlib.Path(os.environ["SOURCES_JSON"]).read_text())]
    else:
        cases = [(f"inline/{n}", s.encode(), None) for n, s in enumerate(INLINE)]
        for entry in os.environ.get("FIXTURES", "").split(os.pathsep):
            if entry:
                prefix, root = entry.split("=", 1)
                base = pathlib.Path(root)
                for path in sorted(p for p in base.rglob("*") if p.suffix in (".gv", ".dot") and p.is_file()):
                    cases.append((f"{prefix}/{path.relative_to(base)}", path.read_bytes(), path))
    with concurrent.futures.ThreadPoolExecutor(int(os.environ.get("JOBS", "4"))) as pool:
        results = list(pool.map(lambda c: expected(c[1]), cases))
    records, skipped = [], []
    for (ident, data, path), result in zip(cases, results):
        if result is None:
            skipped.append(ident)
            continue
        record = {"id": ident}
        if path is None:
            record["source"] = data.decode("utf-8", "replace")
        elif vendor is None:
            record["file"] = str(path.resolve())
        elif len(data) <= SIZE_CAP:
            target = vendor / ident
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, target)
            record["file"] = ident
        else:
            continue
        records.append(record | result)
    out.write_text("[\n" + ",\n".join(json.dumps(r, ensure_ascii=False, sort_keys=True) for r in records) + "\n]\n")
    print(f"{len(records)} cases ({sum(r['ok'] for r in records)} accepted), {len(skipped)} skipped: {skipped[:40]}", file=sys.stderr)


main()
