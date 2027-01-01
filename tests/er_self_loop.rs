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
