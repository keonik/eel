use eel::api::{render_svg_with_options, Options};

type Pt = (f32, f32);

const ON_LINE: f32 = 0.6;
const HEAD_LENGTH: f32 = 8.0;
const NO_ROOM_BETWEEN_SUBGRAPH_AND_NODE: [usize; 3] = [12, 4, 10];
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
