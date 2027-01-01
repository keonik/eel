use eel::api::{render_svg_with_options, Options};

type Pt = (f32, f32);

const ON_LINE: f32 = 0.6;
const HEAD_LENGTH: f32 = 8.0;
const NO_ROOM_BETWEEN_SUBGRAPH_AND_NODE: [usize; 3] = [12, 0, 0];
const ER_BENDS: &str = include_str!("lines/er-bends.mmd");
const SHAPES: [&str; 3] = ["straight", "curved", "orthogonal"];

fn corpus(kind: &str) -> Vec<String> {
    let path = format!("{}/tests/corpus/{kind}.json", env!("CARGO_MANIFEST_DIR"));
    let cases: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    cases.as_array().unwrap().iter().filter(|c| c["ok"] == true).filter_map(|c| c["source"].as_str().map(str::to_string)).collect()
}

fn draw(src: &str, lines: &str) -> Option<String> {
    render_svg_with_options(src, &Options { lines, ..Default::default() }).ok()
}

fn numbers(s: &str) -> Vec<f32> {
    s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).filter_map(|n| n.parse().ok()).collect()
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let from = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    Some(&tag[from..from + tag[from..].find('"')?])
}

fn walk(d: &str) -> (Vec<Pt>, Pt, Pt) {
    let mut out: Vec<Pt> = Vec::new();
    let mut controls: Vec<Pt> = Vec::new();
    let starts: Vec<usize> = d.char_indices().filter(|(_, c)| "MLQC".contains(*c)).map(|(i, _)| i).collect();
    for (k, &i) in starts.iter().enumerate() {
        let n = numbers(&d[i + 1..starts.get(k + 1).copied().unwrap_or(d.len())]);
        let p: Vec<Pt> = n.chunks(2).map(|c| (c[0], c[1])).collect();
        controls.extend(&p);
        let mut hull = out.last().map_or(vec![], |&a| vec![a]);
        hull.extend(&p);
        if out.is_empty() {
            out.push(p[0]);
            continue;
        }
        for s in 1..=64 {
            let mut q = hull.clone();
            while q.len() > 1 {
                q = q.windows(2).map(|w| (w[0].0 + (w[1].0 - w[0].0) * s as f32 / 64.0, w[0].1 + (w[1].1 - w[0].1) * s as f32 / 64.0)).collect();
            }
            out.push(q[0]);
        }
    }
    let away = |mut it: Box<dyn Iterator<Item = &Pt>>| {
        let first = *it.next().unwrap();
        it.copied().find(|p| (p.0 - first.0).hypot(p.1 - first.1) > 0.3).unwrap_or(first)
    };
    let after_start = away(Box::new(controls.iter()));
    let before_end = away(Box::new(controls.iter().rev()));
    (out, after_start, before_end)
}

fn off(p: Pt, line: &[Pt]) -> f32 {
    line.windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
            (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dy * t)
        })
        .fold(f32::MAX, f32::min)
}

fn er_marks_off(svg: &str) -> (usize, usize) {
    let (mut marks, mut adrift) = (0, 0);
    for group in svg.split("<g class=\"relation\"").skip(1) {
        let group = &group[..group.find("</g>").unwrap()];
        let mut elements = group.split('<').skip(1);
        let line = walk(attr(elements.next().unwrap(), "d").unwrap()).0;
        for tag in elements {
            let on = if tag.starts_with("circle") {
                off((attr(tag, "cx").unwrap().parse().unwrap(), attr(tag, "cy").unwrap().parse().unwrap()), &line) <= ON_LINE
            } else {
                let n = numbers(attr(tag, "d").unwrap());
                let (a, b) = ((n[0], n[1]), (n[2], n[3]));
                off(a, &line) <= ON_LINE || off(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), &line) <= ON_LINE
            };
            marks += 1;
            adrift += usize::from(!on);
        }
    }
    (marks, adrift)
}

fn flow_heads_off(svg: &str) -> (usize, usize) {
    let (mut heads, mut adrift) = (0, 0);
    for tag in svg.split('<').filter(|t| t.starts_with("path d=") && t.contains(" marker-")) {
        let (line, after_start, before_end) = walk(attr(tag, "d").unwrap());
        let mut check = |line: &mut dyn Iterator<Item = &Pt>, toward: Pt| {
            let first = *line.next().unwrap();
            let (dx, dy) = (toward.0 - first.0, toward.1 - first.1);
            let l = dx.hypot(dy).max(1e-3);
            let far = (first.0 + dx / l * 1e4, first.1 + dy / l * 1e4);
            let mut walked = 0.0;
            let mut last = first;
            let mut on = true;
            for &p in line {
                walked += (p.0 - last.0).hypot(p.1 - last.1);
                last = p;
                if walked > HEAD_LENGTH {
                    break;
                }
                on &= off(p, &[first, far]) <= ON_LINE;
            }
            heads += 1;
            adrift += usize::from(!on);
        };
        if attr(tag, "marker-start").is_some() {
            check(&mut line.iter(), after_start);
        }
        if attr(tag, "marker-end").is_some() {
            check(&mut line.iter().rev(), before_end);
        }
    }
    (heads, adrift)
}

fn tally(sources: &[String], lines: &str, count: fn(&str) -> (usize, usize)) -> (usize, usize) {
    sources.iter().filter_map(|s| draw(s, lines)).map(|svg| count(&svg)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
}

fn tally_as(sources: &[String], kind: &str, lines: &str, count: fn(&str) -> (usize, usize)) -> (usize, usize) {
    let draw_one = |s: &String| match kind {
        "dot" => draw_dot(s, lines),
        _ => draw(s, lines),
    };
    sources.iter().filter_map(draw_one).map(|svg| count(&svg)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
}

#[test]
fn every_er_end_mark_lies_on_its_line() {
    let mut sources = corpus("er");
    sources.push(ER_BENDS.to_string());
    let found: Vec<_> = SHAPES.map(|lines| (lines, tally(&sources, lines, er_marks_off))).into();
    println!("ER (marks, off their line): {found:?}");
    assert!(found.iter().all(|(_, (marks, adrift))| *marks > 1000 && *adrift == 0), "{found:?}");
}

#[test]
fn every_routed_flowchart_head_lies_on_its_line() {
    let sources = corpus("flowchart");
    let found: Vec<_> = SHAPES.map(|lines| (lines, tally(&sources, lines, flow_heads_off))).into();
    println!("flowchart (heads, off their line): {found:?}");
    assert!(found.iter().zip(NO_ROOM_BETWEEN_SUBGRAPH_AND_NODE).all(|((_, (heads, adrift)), most)| *heads > 1000 && *adrift <= most), "{found:?}");
}

const LINE_AROUND_A_HEAD: f32 = 6.0;

fn head_length(marker: &str) -> f32 {
    match marker.strip_prefix("url(#m").and_then(|m| m.chars().next()) {
        Some('1') => 8.1,
        Some('2') => 9.0,
        _ => 9.2,
    }
}

fn straight_pieces(d: &str) -> (f32, f32) {
    let starts: Vec<usize> = d.char_indices().filter(|(_, c)| "MLQC".contains(*c)).map(|(i, _)| i).collect();
    let steps: Vec<(bool, Pt)> = starts
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            let n = numbers(&d[i + 1..starts.get(k + 1).copied().unwrap_or(d.len())]);
            let mut hull: Vec<Pt> = n.chunks(2).map(|c| (c[0], c[1])).collect();
            let end = hull[hull.len() - 1];
            if k > 0 {
                let before = numbers(&d[starts[k - 1] + 1..i]);
                hull.push((before[before.len() - 2], before[before.len() - 1]));
            }
            let from = hull[hull.len() - 1];
            let (dx, dy) = (end.0 - from.0, end.1 - from.1);
            let straight = hull.iter().all(|p| ((p.0 - from.0) * dy - (p.1 - from.1) * dx).abs() <= 0.1 * dx.hypot(dy).max(1.0));
            (straight, end)
        })
        .collect();
    let piece = |from: Pt, segments: &mut dyn Iterator<Item = (bool, Pt)>| {
        let (mut last, mut way, mut length) = (from, None::<Pt>, 0.0);
        for (straight, to) in segments {
            let (dx, dy) = (to.0 - last.0, to.1 - last.1);
            let l = dx.hypot(dy);
            if l < 0.05 {
                continue;
            }
            let heading = (dx / l, dy / l);
            if !straight || way.is_some_and(|w| w.0 * heading.0 + w.1 * heading.1 < 0.999) {
                break;
            }
            (last, way, length) = (to, Some(heading), length + l);
        }
        length
    };
    let first = piece(steps[0].1, &mut steps[1..].iter().copied());
    let end = steps[steps.len() - 1].1;
    let last = piece(end, &mut (1..steps.len()).rev().map(|i| (steps[i].0, steps[i - 1].1)));
    (first, last)
}

fn heads_without_line(svg: &str) -> (usize, usize) {
    let (mut heads, mut short) = (0, 0);
    for tag in svg.split('<').filter(|t| t.starts_with("path d=") && t.contains(" marker-")) {
        let (first, last) = straight_pieces(attr(tag, "d").unwrap());
        for (marker, piece) in [(attr(tag, "marker-start"), first), (attr(tag, "marker-end"), last)] {
            if let Some(marker) = marker {
                heads += 1;
                short += usize::from(piece < head_length(marker) + LINE_AROUND_A_HEAD - 0.15);
            }
        }
    }
    (heads, short)
}

#[test]
fn every_routed_head_has_line_before_it() {
    let dot = dot_corpus();
    let found: Vec<_> = [("flowchart", corpus("flowchart")), ("dot", dot)]
        .iter()
        .flat_map(|(kind, sources)| ["curved", "orthogonal"].map(|lines| (*kind, lines, tally_as(sources, kind, lines, heads_without_line))))
        .collect();
    println!("(corpus, shape, (heads, too little line before them)): {found:?}");
    assert!(found.iter().all(|(_, _, (_, short))| *short == 0), "{found:?}");
}

fn dot_corpus() -> Vec<String> {
    let dir = format!("{}/tests/corpus", env!("CARGO_MANIFEST_DIR"));
    let cases: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/dot.json")).unwrap()).unwrap();
    let source = |c: &serde_json::Value| match c["file"].as_str() {
        Some(file) => std::fs::read_to_string(format!("{dir}/dot-files/{file}")).ok(),
        None => c["source"].as_str().map(str::to_string),
    };
    cases.as_array().unwrap().iter().filter(|c| c["ok"] == true).filter_map(source).collect()
}

fn draw_dot(src: &str, lines: &str) -> Option<String> {
    let graph = eel::dot::parse(src.as_bytes()).ok()?;
    if graph.nodes.len() > 80 || graph.edges.len() > 160 {
        return None;
    }
    let metrics = eel::text::Metrics::new(include_bytes!("../assets/Arimo.ttf"));
    let mut look = eel::look::Look::by_name("paper").unwrap();
    look.lines = Some(eel::lines::Lines::parse(lines).unwrap());
    let (built, _) = eel::dot::built(&graph, &metrics);
    eel::flow::render_with(&built, &look, false, &metrics, eel::flow::Format::Svg).ok().map(|(svg, _)| svg)
}
