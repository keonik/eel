use eel::{dot, flow, text};
use serde_json::Value;

#[test]
fn every_accepted_case_draws_without_overlaps() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/dot.json")).unwrap()).unwrap();
    let metrics = text::Metrics::new(include_bytes!("../assets/Arimo.ttf"));
    let (mut drawn, mut large, mut through, mut problems) = (0, 0, 0, vec![]);
    for case in cases.iter().filter(|c| c["ok"].as_bool().unwrap()) {
        let id = case["id"].as_str().unwrap();
        let source = match case["file"].as_str() {
            Some(file) => std::fs::read(format!("{dir}/dot-files/{file}")).unwrap(),
            None => case["source"].as_str().unwrap().as_bytes().to_vec(),
        };
        let graph = match dot::parse(&source) {
            Ok(g) => g,
            Err(e) => {
                problems.push(format!("{id}: {e}"));
                continue;
            }
        };
        if graph.nodes.len() > 80 || graph.edges.len() > 160 {
            large += 1;
            continue;
        }
        let (built, _) = dot::built(&graph, &metrics);
        let report = flow::check(&built, &metrics, true, None);
        drawn += 1;
        through += usize::from(!report.through_boxes.is_empty());
        if !report.overlaps.is_empty() {
            problems.push(format!("{id}: overlaps {:?}", &report.overlaps[..report.overlaps.len().min(3)]));
        }
    }
    eprintln!("drew {drawn} graphs ({large} large ones left out), {through} with a line through a box, {} problems", problems.len());
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}
