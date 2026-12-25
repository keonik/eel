use eel::{dbml, run};
use serde_json::Value;

#[test]
fn every_accepted_case_draws_without_overlaps() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus/dbml.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    let dir = std::env::temp_dir().join(format!("eel-corpus-dbml-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (mut drawn, mut problems) = (0, vec![]);
    for (n, case) in cases.iter().enumerate() {
        if !case["ok"].as_bool().unwrap() {
            continue;
        }
        let id = case["id"].as_str().unwrap();
        let model = match dbml::read(case["source"].as_str().unwrap()) {
            Ok(m) => m,
            Err(e) => {
                problems.push(format!("{id}: {e}"));
                continue;
            }
        };
        let file = if n % 40 == 0 { "x.png" } else { "x.svg" };
        let job = run::Job { output: dir.join(file).to_string_lossy().into_owned(), do_check: true, fast: true, ..Default::default() };
        match run::run(&model, &job) {
            Err(e) => problems.push(format!("{id}: {e}")),
            Ok(done) => {
                drawn += 1;
                let report: Value = serde_json::from_str(&done.report.unwrap_or_else(|| "{}".into())).unwrap();
                for key in ["overlaps", "through_tables"] {
                    if report[key].as_array().is_some_and(|a| !a.is_empty()) {
                        problems.push(format!("{id}: {key} {}", report[key]));
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!("drew {drawn} diagrams, {} problems", problems.len());
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}
