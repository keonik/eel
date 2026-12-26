use serde_json::Value;

fn load(name: &str) -> Vec<Value> {
    let path = format!("{}/tests/corpus/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).expect("corpus parses")
}

fn corpus() -> Vec<Value> {
    match std::env::var("EEL_CORPUS") {
        Ok(path) => serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap(),
        Err(_) => load("dbml.json"),
    }
}

fn key(v: &Value) -> String {
    match v.get("endpoints") {
        Some(e) => e.to_string(),
        None => serde_json::json!([v["schema"].as_str().unwrap_or(""), v["name"].as_str().unwrap_or("")]).to_string(),
    }
}

fn without_empty_strings(v: &mut Value) {
    match v {
        Value::Object(map) => {
            map.retain(|_, v| v.as_str() != Some(""));
            map.values_mut().for_each(without_empty_strings);
        }
        Value::Array(items) => items.iter_mut().for_each(without_empty_strings),
        _ => {}
    }
}

fn normalised(mut model: Value) -> Value {
    without_empty_strings(&mut model);
    for list in ["tables", "enums", "refs", "tableGroups", "notes"] {
        if let Some(items) = model.get_mut(list).and_then(Value::as_array_mut) {
            items.sort_by_key(key);
        }
    }
    if let Some(groups) = model.get_mut("tableGroups").and_then(Value::as_array_mut) {
        for g in groups {
            if let Some(tables) = g.get_mut("tables").and_then(Value::as_array_mut) {
                tables.sort_by_key(key);
            }
        }
    }
    model
}

#[test]
fn matches_dbml_core_on_the_whole_corpus() {
    let known: Vec<String> = if std::env::var("EEL_CORPUS").is_ok() { vec![] } else { load("dbml-divergences.json").iter().map(|d| d["id"].as_str().unwrap().to_string()).collect() };
    let (mut checked, mut failures) = (0, vec![]);
    for case in corpus() {
        let id = case["id"].as_str().unwrap();
        if known.iter().any(|k| k == id) {
            continue;
        }
        checked += 1;
        let ours = eel::dbml::parse(case["source"].as_str().unwrap());
        match (case["ok"].as_bool().unwrap(), ours) {
            (true, Ok(doc)) => {
                let (ours, theirs) = (normalised(serde_json::to_value(&doc).unwrap()), normalised(case["model"].clone()));
                if ours != theirs {
                    failures.push(format!("{id}: model\n   ours   {ours}\n   theirs {theirs}"));
                }
            }
            (true, Err(e)) => failures.push(format!("{id}: rejected, @dbml/core accepts: {e}")),
            (false, Ok(_)) => failures.push(format!("{id}: accepted, @dbml/core rejects: {}", case["error"])),
            (false, Err(_)) => {}
        }
    }
    let shown = std::env::var("EEL_SHOW").ok().and_then(|v| v.parse().ok()).unwrap_or(15);
    assert!(failures.is_empty(), "{}/{checked} differ:\n{}", failures.len(), failures.iter().take(shown).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn architecture_diagrams_are_refused_and_other_front_matter_is_not() {
    for src in ["---\ndiagram_type: arch\n---\nTable users { id int }", "---\ndiagram_type: arch\ndirection: down\n---\n\nServer api1\nDatabase db1\nLink: api1 > db1\n"] {
        let error = eel::dbml::parse(src).unwrap_err();
        assert!(error.contains("architecture diagrams"), "{error}");
    }
    assert!(eel::dbml::parse("---\ntitle: shop\n---\nTable users { id int }").is_ok());
}
