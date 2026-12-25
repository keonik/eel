use eel::dot;
use serde_json::{Value, json};

const IGNORED: [&str; 17] = ["_gvid", "bb", "pos", "width", "height", "lp", "lheight", "lwidth", "rects", "head_lp", "tail_lp", "xlp", "name", "nodes", "edges", "subgraphs", "objects"];

fn clean(attrs: &Value) -> Value {
    Value::Object(attrs.as_object().unwrap().iter().filter(|(k, _)| !IGNORED.contains(&k.as_str()) && !["tail", "head", "strict", "directed", "_subgraph_cnt"].contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect())
}

fn sorted(mut items: Vec<Value>) -> Vec<Value> {
    items.sort_by_cached_key(Value::to_string);
    items
}

fn tree(subgraphs: &[Value], at: usize) -> Value {
    let s = &subgraphs[at];
    let children = s["children"].as_array().unwrap().iter().map(|c| tree(subgraphs, c.as_u64().unwrap() as usize)).collect();
    json!({"name": s["name"], "attrs": clean(&s["attrs"]), "nodes": s["nodes"], "children": sorted(children)})
}

fn normalised(model: &Value) -> Value {
    let items = |key: &str| model[key].as_array().unwrap();
    let subgraphs = items("subgraphs");
    let nested: std::collections::HashSet<u64> = subgraphs.iter().flat_map(|s| s["children"].as_array().unwrap()).filter_map(Value::as_u64).collect();
    let roots = (0..subgraphs.len()).filter(|i| !nested.contains(&(*i as u64))).map(|i| tree(subgraphs, i)).collect();
    let nodes = items("nodes").iter().map(|n| json!({"name": n["name"], "attrs": clean(&n["attrs"])})).collect();
    let undirected = model["directed"] == false;
    let edges = items("edges")
        .iter()
        .map(|e| {
            let (mut a, mut b) = (e["tail"].clone(), e["head"].clone());
            let mut attrs = clean(&e["attrs"]);
            if undirected && a.as_str() > b.as_str() {
                std::mem::swap(&mut a, &mut b);
                let map = attrs.as_object_mut().unwrap();
                let (tail, head) = (map.remove("tailport"), map.remove("headport"));
                if let Some(v) = tail {
                    map.insert("headport".into(), v);
                }
                if let Some(v) = head {
                    map.insert("tailport".into(), v);
                }
            }
            json!({"tail": a, "head": b, "attrs": attrs})
        })
        .collect();
    json!({"name": model["name"], "directed": model["directed"], "strict": model["strict"], "attrs": clean(&model["attrs"]), "nodes": sorted(nodes), "edges": sorted(edges), "subgraphs": sorted(roots)})
}

fn first_difference(a: &Value, b: &Value) -> String {
    for key in ["name", "directed", "strict", "attrs", "nodes", "edges", "subgraphs"] {
        if a[key] != b[key] {
            let short = |v: &Value| v.to_string().chars().take(300).collect::<String>();
            if let (Some(x), Some(y)) = (a[key].as_array(), b[key].as_array()) {
                let at = (0..x.len().max(y.len())).find(|&i| x.get(i) != y.get(i)).unwrap_or(0);
                return format!("{key}[{at}] of {}/{}: expected {} got {}", x.len(), y.len(), x.get(at).map(short).unwrap_or_default(), y.get(at).map(short).unwrap_or_default());
            }
            return format!("{key}: expected {} got {}", short(&a[key]), short(&b[key]));
        }
    }
    String::new()
}

#[test]
fn parses_what_graphviz_parses() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");
    let path = std::env::var("EEL_CORPUS").unwrap_or_else(|_| format!("{dir}/dot.json"));
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let known: Vec<String> = serde_json::from_str::<Vec<Value>>(&std::fs::read_to_string(format!("{dir}/dot-divergences.json")).unwrap()).unwrap().iter().map(|d| d["id"].as_str().unwrap().to_string()).collect();
    let (mut same, mut problems, mut total) = (0, vec![], 0);
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let source = match case["file"].as_str() {
            Some(file) => std::fs::read(std::path::Path::new(dir).join("dot-files").join(file)).unwrap(),
            None => case["source"].as_str().unwrap().as_bytes().to_vec(),
        };
        total += 1;
        let ok = case["ok"].as_bool().unwrap();
        let problem = match dot::parse(&source) {
            Ok(_) if !ok => Some("accepted, Graphviz rejects".to_string()),
            Err(e) if ok => Some(format!("rejected: {e}")),
            Ok(graph) => {
                let (expected, got) = (normalised(&case["model"]), normalised(&graph.to_json()));
                (expected != got).then(|| first_difference(&expected, &got))
            }
            Err(_) => None,
        };
        match problem {
            None => same += 1,
            Some(_) if known.iter().any(|k| k == id) => {}
            Some(p) => problems.push(format!("{id}: {p}")),
        }
    }
    eprintln!("{same}/{total} match");
    let show = std::env::var("EEL_SHOW").ok().and_then(|v| v.parse().ok()).unwrap_or(30);
    assert!(problems.is_empty(), "{} of {total} differ:\n{}", problems.len(), problems.iter().take(show).cloned().collect::<Vec<_>>().join("\n"));
}
