use eel::graphql;
use serde_json::Value;

fn first_difference(expected: &Value, got: &Value, path: &str) -> Option<String> {
    match (expected, got) {
        (Value::Object(a), Value::Object(b)) => a.keys().chain(b.keys()).find_map(|k| first_difference(a.get(k).unwrap_or(&Value::Null), b.get(k).unwrap_or(&Value::Null), &format!("{path}.{k}"))),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a.iter().zip(b).enumerate().find_map(|(i, (x, y))| first_difference(x, y, &format!("{path}[{i}]"))),
        _ => (expected != got).then(|| format!("{path}: expected {} got {}", expected.to_string().chars().take(120).collect::<String>(), got.to_string().chars().take(120).collect::<String>())),
    }
}

#[test]
fn parses_what_graphql_js_parses() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");
    let path = std::env::var("EEL_CORPUS").unwrap_or_else(|_| format!("{dir}/graphql.json"));
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (mut same, mut problems) = (0, vec![]);
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let ok = case["ok"].as_bool().unwrap();
        let problem = match graphql::parse(case["source"].as_str().unwrap()) {
            Ok(_) if !ok => Some("accepted, graphql-js rejects".to_string()),
            Err(e) if ok => Some(format!("rejected: {e}")),
            Ok(document) => first_difference(&case["model"], &document, ""),
            Err(_) => None,
        };
        match problem {
            None => same += 1,
            Some(p) => problems.push(format!("{id}: {p}")),
        }
    }
    eprintln!("{same}/{} match", cases.len());
    let show = std::env::var("EEL_SHOW").ok().and_then(|v| v.parse().ok()).unwrap_or(30);
    assert!(problems.is_empty(), "{} of {} differ:\n{}", problems.len(), cases.len(), problems.iter().take(show).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn draws_the_types_and_references_graphql_js_builds() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");
    let path = std::env::var("EEL_CORPUS").unwrap_or_else(|_| format!("{dir}/graphql.json"));
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (mut compared, mut problems) = (0, vec![]);
    for case in cases.iter().filter(|c| c["graph"]["types"].as_array().is_some_and(|t| !t.is_empty())) {
        let id = case["id"].as_str().unwrap();
        compared += 1;
        let model = match graphql::read(case["source"].as_str().unwrap()) {
            Ok(m) => m,
            Err(e) => {
                problems.push(format!("{id}: {e}"));
                continue;
            }
        };
        let names: Vec<&str> = model.entities.iter().map(|e| e.name.split(' ').next().unwrap()).collect();
        let mut types = names.clone();
        types.sort_unstable();
        let mut links: Vec<String> = model.rels.iter().map(|r| format!("{}>{}", names[r.a], names[r.b])).collect();
        links.sort_unstable();
        links.dedup();
        let got = serde_json::json!({"types": types, "links": links});
        if let Some(difference) = first_difference(&case["graph"], &got, "") {
            problems.push(format!("{id}: {difference}"));
        }
    }
    eprintln!("{compared} drawn graphs compared, {} differ", problems.len());
    assert!(problems.is_empty(), "{} of {compared} differ:\n{}", problems.len(), problems.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}
