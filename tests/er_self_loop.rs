use eel::api::render_svg;

const ONE_ROW: &str = "erDiagram\n  A |o--o{ A : parent\n  A { int id }\n";

fn numbers(s: &str) -> Vec<f32> {
    s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).filter_map(|n| n.parse().ok()).collect()
}

fn attr<'a>(tag: &'a str, name: &str) -> &'a str {
    let from = tag.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
    &tag[from..from + tag[from..].find('"').unwrap()]
}

fn self_loop_ends_off_their_box(svg: &str) -> Vec<String> {
    let mut out = Vec::new();
    for relation in svg.split("<g class=\"relation\"").skip(1) {
        let (from, to) = (attr(relation, "data-from"), attr(relation, "data-to"));
        if from != to {
            continue;
        }
        let table = svg.split("<g class=\"entity\"").find(|e| e.starts_with(&format!(" data-id=\"{from}\""))).unwrap();
        let (top, height): (f32, f32) = (attr(table, "data-y").parse().unwrap(), attr(table, "data-h").parse().unwrap());
        let route = numbers(attr(relation, "data-route"));
        for y in [route[1], route[route.len() - 1]] {
            if y < top - 0.1 || y > top + height + 0.1 {
                out.push(format!("{from}: end at {y}, box {top}..{}", top + height));
            }
        }
    }
    out
}

#[test]
fn a_self_relation_touches_a_table_that_is_only_a_header() {
    for src in ["erDiagram\n  A |o--o{ A : parent\n", "erDiagram\n  A |o--o{ A : parent\n  A ||--o{ A : child\n  A ||--|| A : twin\n"] {
        assert_eq!(self_loop_ends_off_their_box(&render_svg(src, "").unwrap()), Vec::<String>::new(), "{src}");
    }
}

#[test]
fn a_self_relation_on_a_tall_enough_table_stays_below_the_header() {
    let svg = render_svg(ONE_ROW, "").unwrap();
    let table = svg.split("<g class=\"entity\"").nth(1).unwrap();
    let top: f32 = attr(table, "data-y").parse().unwrap();
    let route = numbers(attr(svg.split("<g class=\"relation\"").nth(1).unwrap(), "data-route"));
    assert!((route[1] - top - 38.0).abs() < 0.11, "{route:?} {top}");
}

#[test]
fn every_self_relation_in_the_corpus_touches_its_table() {
    let cases: serde_json::Value = serde_json::from_str(include_str!("corpus/er.json")).unwrap();
    let off: Vec<String> = cases.as_array().unwrap().iter().filter_map(|c| render_svg(c["source"].as_str()?, "").ok()).flat_map(|svg| self_loop_ends_off_their_box(&svg)).collect();
    assert_eq!(off, Vec::<String>::new());
}

type Area = (f32, f32, f32, f32);

const MARK_HALF_WIDTH: f32 = 8.0;

fn overlap(a: Area, b: Area) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

fn loops_and_labels(svg: &str) -> (Vec<Area>, Vec<Area>) {
    let loops = svg
        .split("<g class=\"relation\"")
        .skip(1)
        .filter(|r| attr(r, "data-from") == attr(r, "data-to"))
        .map(|r| {
            let n = numbers(attr(r, "data-route"));
            let (xs, ys): (Vec<f32>, Vec<f32>) = n.chunks(2).map(|p| (p[0], p[1])).unzip();
            let least = |v: &[f32]| v.iter().copied().fold(f32::MAX, f32::min);
            let most = |v: &[f32]| v.iter().copied().fold(f32::MIN, f32::max);
            (least(&xs), least(&ys) - MARK_HALF_WIDTH, most(&xs), most(&ys) + MARK_HALF_WIDTH)
        })
        .collect();
    let labels = svg
        .split("<g class=\"label\"")
        .skip(1)
        .map(|l| {
            let [x, y, w, h] = ["x", "y", "width", "height"].map(|k| attr(l, k).parse::<f32>().unwrap());
            (x, y, x + w, y + h)
        })
        .collect();
    (loops, labels)
}

#[test]
fn several_self_relations_and_their_labels_do_not_overlap() {
    let relations = "erDiagram\n  A |o--o{ A : parent\n  A ||--o{ A : \"is the manager of\"\n  A }|--|{ A : twin\n";
    for (rows, count) in ["", "  A { int id }\n"].into_iter().flat_map(|rows| [(rows, 2), (rows, 3)]) {
        let src: String = relations.lines().take(count + 1).map(|l| format!("{l}\n")).collect::<String>() + rows;
        let svg = render_svg(&src, "").unwrap();
        assert_eq!(self_loop_ends_off_their_box(&svg), Vec::<String>::new(), "{src}");
        let (loops, labels) = loops_and_labels(&svg);
        assert_eq!((loops.len(), labels.len()), (count, count));
        let view = numbers(attr(&svg, "viewBox"));
        for (i, &label) in labels.iter().enumerate() {
            assert!(label.2 <= view[0] + view[2], "{src}label {i} is cut off");
            assert!(loops.iter().all(|&l| !overlap(label, l)), "{src}label {i} is on a loop");
            assert!(labels[i + 1..].iter().all(|&l| !overlap(label, l)), "{src}label {i} is on a label");
        }
        for (i, &a) in loops.iter().enumerate() {
            assert!(loops[i + 1..].iter().all(|&b| !overlap(a, b)), "{src}loop {i} is on a loop");
        }
    }
}
