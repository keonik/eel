use serde_json::Value;
use std::collections::HashSet;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const NOT_MERMAID_MODELS: [&str; 7] = ["dbml", "dot", "graphql", "gantt-dates", "gantt-render", "sankey-layout", "treemap-value-format"];

fn json(path: &std::path::Path) -> Vec<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_command_draws_every_valid_corpus_case_that_mermaid_draws() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    let mermaid_refuses_to_draw: HashSet<String> = json(&corpus.join("gantt-render.json")).iter().filter(|c| c.get("error").is_some()).map(|c| c["id"].as_str().unwrap().to_string()).collect();
    let mut cases = vec![];
    for entry in std::fs::read_dir(&corpus).unwrap() {
        let path = entry.unwrap().path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".json")) else { continue };
        if name.ends_with("divergences") || NOT_MERMAID_MODELS.contains(&name) {
            continue;
        }
        for case in json(&path) {
            let id = case["id"].as_str().unwrap().to_string();
            if case["ok"].as_bool().unwrap() && !(name == "gantt" && mermaid_refuses_to_draw.contains(&id)) {
                cases.push((format!("{name}: {id}"), case["source"].as_str().unwrap().to_string()));
            }
        }
    }
    assert!(cases.len() > 10_000, "only {} cases found", cases.len());
    let dir = std::env::temp_dir().join(format!("eel-cli-corpus-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (next, failures) = (AtomicUsize::new(0), Mutex::new(vec![]));
    std::thread::scope(|scope| {
        for worker in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
            let (dir, cases, next, failures) = (&dir, &cases, &next, &failures);
            scope.spawn(move || {
                let (input, output) = (dir.join(format!("{worker}.mmd")), dir.join(format!("{worker}.svg")));
                while let Some((id, source)) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    std::fs::write(&input, source).unwrap();
                    let done = Command::new(env!("CARGO_BIN_EXE_eel")).arg(&input).arg("-o").arg(&output).output().unwrap();
                    if !done.status.success() {
                        failures.lock().unwrap().push(format!("{id}: {}", String::from_utf8_lossy(&done.stderr).trim()));
                    }
                }
            });
        }
    });
    std::fs::remove_dir_all(&dir).unwrap();
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    assert!(failures.is_empty(), "the command refuses {} of {} cases:\n{}", failures.len(), cases.len(), failures[..failures.len().min(60)].join("\n"));
}
