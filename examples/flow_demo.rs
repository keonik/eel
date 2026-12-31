//! A hand-built flowchart through the layered layout and the flowchart renderer.
//!   cargo run --release --example flow_demo > demo.svg
use eel::flowdraw::*;
use eel::layered;
use eel::text::Metrics;

fn main() {
    let m = Metrics::new(include_bytes!("../assets/Arimo.ttf"));
    let n = |id: &str, label: &str, shape| Node { id: id.into(), label: label.into(), shape, style: Style::default() };
    let nodes = vec![
        n("A", "Start", Shape::Stadium), n("B", "Is it valid?", Shape::Diamond), n("C", "Parse input", Shape::Rect), n("D", "Reject", Shape::Round),
        n("E", "Store", Shape::Cylinder), n("F", "Notify the team about the long running job", Shape::Rect), n("G", "Done", Shape::DoubleCircle), n("H", "Retry", Shape::Hexagon),
    ];
    let e = |a, b, label: &str, stroke, end| Edge { from: a, to: b, stroke, start: Head::None, end, label: label.into(), style: Style::default(), from_cluster: None, to_cluster: None, min_len: 1, curve: None };
    let edges = vec![
        e(0, 1, "", Stroke::Normal, Head::Arrow), e(1, 2, "yes", Stroke::Normal, Head::Arrow), e(1, 3, "no", Stroke::Dotted, Head::Arrow), e(2, 4, "", Stroke::Thick, Head::Arrow),
        e(2, 5, "", Stroke::Normal, Head::Arrow), e(4, 6, "", Stroke::Normal, Head::Arrow), e(5, 6, "", Stroke::Normal, Head::Circle), e(3, 7, "again", Stroke::Normal, Head::Arrow), e(7, 1, "", Stroke::Dotted, Head::Cross),
    ];
    let flow = Flow { nodes, edges, clusters: vec![Cluster { title: "Pipeline".into(), style: Style::default() }] };
    let sized = size_nodes(&flow, &m);
    let ln: Vec<layered::Node> = sized.iter().map(|s| layered::Node { w: s.w, h: s.h }).collect();
    let le: Vec<layered::Edge> = flow.edges.iter().map(|e| layered::Edge { from: e.from, to: e.to, label: (!e.label.is_empty()).then(|| label_size(&m, &e.label)), min_len: e.min_len }).collect();
    let clusters = vec![layered::Cluster { nodes: vec![2, 4, 5], children: vec![], pad: 16.0, title: (80.0, 22.0) }];
    let t = std::time::Instant::now();
    let lay = layered::layout(&ln, &le, &clusters, &layered::Params::default());
    eprintln!("layout {:?}", t.elapsed());
    let placed = Placed { pos: &lay.pos, routes: &lay.routes, labels: &lay.labels, clusters: &lay.clusters, size: lay.size, drawn: &[], label_sizes: &[] };
    print!("{}", draw(&flow, &sized, &placed, &Palette::by_name("default").unwrap(), &m));
}
