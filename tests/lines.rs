use eel::api::{self, Options};
use eel::lines::Lines;

const FLOW: &str = include_str!("lines/flow.mmd");
const ER: &str = include_str!("lines/er.mmd");

fn svg(src: &str, lines: &str) -> String {
    api::render_svg_with_options(src, &Options { lines, ..Default::default() }).unwrap()
}

fn edge_paths(svg: &str) -> Vec<&str> {
    let body = svg.split("</defs>").last().unwrap();
    body.split("<path d=\"")
        .skip(1)
        .filter_map(|p| p.split_once('"'))
        .filter(|(d, rest)| rest.split_once('>').is_some_and(|(attrs, _)| !d.ends_with('Z') && !d.contains(['A', 'V', 'H']) && (attrs.starts_with(" fill=\"none\" stroke=") || attrs.is_empty() || attrs.starts_with(" stroke-dasharray") || attrs.starts_with('/'))))
        .map(|(d, _)| d)
        .collect()
}

fn commands(d: &str) -> Vec<(char, Vec<(f32, f32)>)> {
    let mut out: Vec<(char, Vec<f32>)> = Vec::new();
    let mut number = String::new();
    for c in d.chars().chain(['Z']) {
        if c.is_ascii_digit() || c == '.' || c == '-' {
            number.push(c);
            continue;
        }
        if !number.is_empty() {
            out.last_mut().unwrap().1.push(number.parse().unwrap());
            number.clear();
        }
        if c.is_ascii_uppercase() && c != 'Z' {
            out.push((c, Vec::new()));
        }
    }
    out.into_iter().map(|(c, n)| (c, n.chunks(2).map(|p| (p[0], p[1])).collect())).collect()
}

fn slanted_runs(svg: &str) -> Vec<String> {
    let mut out = Vec::new();
    for d in edge_paths(svg) {
        let mut at = (0.0, 0.0);
        for (c, points) in commands(d) {
            let end = *points.last().unwrap();
            if c == 'L' && (end.0 - at.0).abs() > 0.15 && (end.1 - at.1).abs() > 0.15 {
                out.push(d.to_string());
            }
            at = end;
        }
    }
    out
}

fn count(svg: &str, command: char) -> usize {
    edge_paths(svg).iter().map(|d| d.matches(command).count()).sum()
}

fn directions() -> impl Iterator<Item = String> {
    ["TD", "BT", "LR", "RL"].into_iter().map(|d| FLOW.replacen("TD", d, 1))
}

#[test]
fn without_a_setting_the_drawing_is_the_one_0_8_0_made() {
    assert_eq!(svg(FLOW, ""), include_str!("lines/flow-0.8.0.svg"));
    assert_eq!(svg(ER, ""), include_str!("lines/er-0.8.0.svg"));
}

#[test]
fn asking_for_straight_is_the_same_as_asking_for_nothing() {
    for src in [FLOW, ER] {
        assert_eq!(svg(src, "straight"), svg(src, ""));
    }
}

#[test]
fn right_angled_lines_have_no_slanted_run_in_any_direction() {
    for src in directions() {
        assert!(!slanted_runs(&svg(&src, "")).is_empty(), "the check can see a slanted run");
        let drawn = svg(&src, "orthogonal");
        assert_eq!(edge_paths(&drawn).len(), 9);
        assert_eq!(slanted_runs(&drawn), Vec::<String>::new(), "{src}");
        assert_eq!(count(&drawn, 'C'), 0);
    }
}

#[test]
fn curved_lines_are_drawn_with_curves_in_any_direction() {
    for src in directions() {
        assert!(count(&svg(&src, "curved"), 'C') > 2, "{src}");
    }
}

#[test]
fn shaped_lines_keep_heads_strokes_labels_and_stay_out_of_boxes() {
    let metrics = eel::text::Metrics::new(include_bytes!("../assets/Arimo.ttf"));
    for src in directions() {
        let built = eel::flow::build(&eel::flowchart::parse(&src).unwrap(), &metrics);
        for lines in [Lines::Curved, Lines::Orthogonal] {
            let mut look = eel::look::Look::by_name("paper").unwrap();
            look.lines = Some(lines);
            let check = eel::flow::check_with(&built, &metrics, false, None, &look);
            assert_eq!((check.through_boxes.len(), check.overlaps.len(), check.loose_ends), (0, 0, 0), "{lines:?} {src}");
        }
        for name in ["curved", "orthogonal"] {
            let drawn = svg(&src, name);
            assert_eq!(drawn.matches("marker-end=").count(), 9);
            assert_eq!(drawn.matches("stroke-width=\"3.5\"").count(), 1);
            assert_eq!(drawn.matches("stroke-dasharray=\"3 4\"").count(), 1);
            for label in ["yes", "no", "again"] {
                assert!(drawn.contains(&format!(">{label}</text>")), "{label}");
            }
        }
    }
}

#[test]
fn right_angled_er_lines_have_no_slanted_run_and_cross_no_table() {
    for lines in ["curved", "orthogonal"] {
        let drawn = svg(ER, lines);
        assert_eq!(drawn.matches("class=\"relation\"").count(), 6);
        assert_ne!(drawn, svg(ER, ""));
    }
    let drawn = svg(ER, "orthogonal");
    assert_eq!(slanted_runs(&drawn).into_iter().filter(|d| d.matches('L').count() > 1).collect::<Vec<_>>(), Vec::<String>::new());
    let model = eel::parse::parse(ER).unwrap();
    let job = eel::run::Job { lines: Some(Lines::Orthogonal), ..Default::default() };
    eel::run::lay_er(&model, &job, &Default::default(), &Default::default(), String::new(), |d| {
        let report = eel::check::check(&d.scene, d.metrics);
        assert!(report.through_tables.is_empty() && report.overlaps.is_empty());
        Ok(())
    })
    .unwrap();
}

fn flow_with(head: &str, tail: &str) -> String {
    format!("{head}flowchart TD\n  A e1@--> B\n  A --> C\n  B --> D\n  C --> D\n  A --> D\n{tail}")
}

fn shapes_of(src: &str, lines: &str) -> Vec<&'static str> {
    edge_paths(&svg(src, lines))
        .into_iter()
        .map(|d| if d.contains('C') { "curved" } else if d.contains('Q') { "orthogonal" } else { "straight" })
        .collect()
}

#[test]
fn every_place_mermaid_takes_a_curve_works() {
    let straight = svg(&flow_with("", ""), "");
    for head in [
        "---\nconfig:\n  flowchart:\n    curve: step\n---\n",
        "---\nconfig:\n  curve: step\n---\n",
        "%%{init: {\"flowchart\": {\"curve\": \"step\"}}}%%\n",
        "%%{init: {'curve': 'step'}}%%\n",
    ] {
        let drawn = svg(&flow_with(head, ""), "");
        assert_ne!(drawn, straight, "{head}");
        assert_eq!(drawn, svg(&flow_with("", ""), "orthogonal"), "{head}");
    }
    assert_eq!(svg(&flow_with("", "  linkStyle default interpolate step\n"), ""), svg(&flow_with("", ""), "orthogonal"));
    for tail in ["  linkStyle 0 interpolate basis\n", "  e1@{ curve: basis }\n"] {
        let shapes = shapes_of(&flow_with("", tail), "");
        assert_eq!(shapes.iter().filter(|s| **s == "curved").count(), 1, "{tail} {shapes:?}");
    }
}

#[test]
fn the_nearest_curve_wins() {
    let step = "---\nconfig:\n  curve: step\n---\n";
    let linear_for_flowcharts = "---\nconfig:\n  curve: step\n  flowchart:\n    curve: linear\n---\n";
    assert_eq!(svg(&flow_with(linear_for_flowcharts, ""), ""), svg(&flow_with("", ""), ""));
    assert_eq!(svg(&flow_with(step, ""), "curved"), svg(&flow_with(step, ""), ""), "the diagram beats --lines");
    let basis_by_default = flow_with(step, "  linkStyle default interpolate basis\n");
    assert_eq!(svg(&basis_by_default, ""), svg(&flow_with("", ""), "curved"));
    let one_linear = flow_with(step, "  linkStyle default interpolate basis\n  linkStyle 0 interpolate linear\n");
    let curved = |src: &str| shapes_of(src, "").iter().filter(|s| **s == "curved").count();
    assert_eq!(curved(&one_linear), curved(&basis_by_default) - 1);
}

#[test]
fn swimlane_curve_counts_only_for_swimlanes() {
    let head = "---\nconfig:\n  swimlane:\n    curve: step\n  flowchart:\n    curve: linear\n---\n";
    let body = "\n  A --> B\n  A --> C\n";
    assert_eq!(svg(&format!("{head}flowchart TD{body}"), ""), svg(&format!("flowchart TD{body}"), ""));
    assert_eq!(svg(&format!("{head}swimlane-beta TD{body}"), ""), svg(&format!("swimlane-beta TD{body}"), "orthogonal"));
}

#[test]
fn a_curve_nobody_knows_changes_nothing() {
    let plain = flow_with("", "");
    for asked in [
        flow_with("", "  linkStyle 0 interpolate wavy\n"),
        flow_with("", "  linkStyle default interpolate Basis\n"),
        flow_with("", "  e1@{ curve: \"<script>\" }\n"),
        flow_with("", "  e1@{ curve: 7 }\n"),
        flow_with("", "  e1@{ curve: \"\" }\n"),
        flow_with("---\nconfig:\n  curve: wavy\n---\n", ""),
        flow_with("---\nconfig:\n  flowchart:\n    curve: [step]\n---\n", ""),
        flow_with("%%{init: {\"flowchart\": {\"curve\": null}}}%%\n", ""),
    ] {
        for lines in ["", "orthogonal"] {
            assert_eq!(svg(&asked, lines), svg(&plain, lines), "{asked}");
        }
    }
}

#[test]
fn er_takes_no_mermaid_curve_as_mermaid_has_none_there() {
    let asked = format!("---\nconfig:\n  curve: step\n---\n{ER}");
    assert_eq!(svg(&asked, ""), svg(ER, ""));
}

#[test]
fn other_diagram_kinds_ignore_the_setting() {
    for src in ["classDiagram\n  A <|-- B\n  A --> C\n", "stateDiagram-v2\n  [*] --> A\n  A --> B\n  B --> A\n", "sequenceDiagram\n  A->>B: hi\n"] {
        for lines in ["curved", "orthogonal"] {
            assert_eq!(svg(src, lines), svg(src, ""), "{src}");
        }
    }
}

#[test]
fn a_setting_nobody_knows_is_an_error_that_lists_the_three() {
    for lines in ["wavy", "Curved", "linear"] {
        let error = api::render_svg_with_options(FLOW, &Options { lines, ..Default::default() }).unwrap_err();
        assert!(error.contains("straight, curved, orthogonal"), "{error}");
    }
}

#[test]
fn the_excalidraw_scene_follows_the_lines() {
    for src in [FLOW, ER] {
        let scene = |lines| api::to_excalidraw_with_options(src, &Options { lines, ..Default::default() }).unwrap();
        assert_eq!(scene(""), api::to_excalidraw(src).unwrap());
        for lines in ["curved", "orthogonal"] {
            assert_ne!(scene(lines), scene(""), "{lines}");
        }
    }
}

#[test]
fn a_dragged_box_keeps_right_angles() {
    let pins = r#"{"version":1,"nodes":[{"id":"C","x":400,"y":200}]}"#;
    let drawn = api::render_svg_with_options(FLOW, &Options { lines: "orthogonal", layout: Some(pins), ..Default::default() }).unwrap();
    assert_eq!(slanted_runs(&drawn), Vec::<String>::new());
}

#[test]
fn the_command_line_takes_the_setting_and_rejects_others() {
    let dir = std::env::temp_dir().join(format!("eel-lines-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("in.mmd");
    std::fs::write(&input, FLOW).unwrap();
    let run = |extra: &[&str], out: &str| std::process::Command::new(env!("CARGO_BIN_EXE_eel")).arg(&input).arg("-o").arg(dir.join(out)).args(extra).output().unwrap();
    assert!(run(&["--lines", "orthogonal"], "a.svg").status.success());
    assert_eq!(std::fs::read_to_string(dir.join("a.svg")).unwrap(), svg(FLOW, "orthogonal"));
    for extra in [&["--lines", "wavy"][..], &["--lines"]] {
        let out = run(extra, "b.svg");
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("straight, curved, orthogonal"));
    }
    let config = dir.join("config.json");
    std::fs::write(&config, r#"{"flowchart":{"curve":"step"}}"#).unwrap();
    assert!(run(&["--theme", config.to_str().unwrap()], "c.svg").status.success());
    assert_eq!(slanted_runs(&std::fs::read_to_string(dir.join("c.svg")).unwrap()), Vec::<String>::new());
    assert!(run(&["--theme", config.to_str().unwrap(), "--lines", "straight"], "d.svg").status.success());
    assert!(!slanted_runs(&std::fs::read_to_string(dir.join("d.svg")).unwrap()).is_empty());
    for out in ["e.drawio", "e.tldr", "e.excalidraw", "e.excalidraw.svg", "e.png"] {
        assert!(run(&["--lines", "curved"], out).status.success(), "{out}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

const GAP_FLOW: &str = include_str!("lines/flow-gap.mmd");

fn drawn_points(d: &str) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (c, p) in commands(d) {
        let from = out.last().copied().unwrap_or(p[0]);
        let mix = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        let bezier = |t: f32| {
            let mut hull = std::iter::once(from).chain(p.iter().copied()).collect::<Vec<_>>();
            while hull.len() > 1 {
                hull = hull.windows(2).map(|w| mix(w[0], w[1], t)).collect();
            }
            hull[0]
        };
        match c {
            'M' => out.push(p[0]),
            _ => out.extend((1..=200).map(|s| bezier(s as f32 / 200.0))),
        }
    }
    out
}

fn node_rects(svg: &str) -> Vec<[f32; 4]> {
    let attr = |tag: &str, name: &str| tag.split_once(&format!(" {name}=\"")).and_then(|(_, v)| v.split('"').next()).and_then(|v| v.parse::<f32>().ok()).unwrap();
    svg.split("<g class=\"node\"")
        .skip(1)
        .filter_map(|g| g.split_once("<rect").filter(|(before, _)| !before.contains("</g>")).and_then(|(_, r)| r.split_once('>')))
        .map(|(r, _)| {
            let (x, y) = (attr(r, "x"), attr(r, "y"));
            [x, y, x + attr(r, "width"), y + attr(r, "height")]
        })
        .collect()
}

#[test]
fn shaped_lines_keep_a_gap_from_boxes_they_do_not_join() {
    let from_box = |p: (f32, f32), r: &[f32; 4]| (r[0] - p.0).max(p.0 - r[2]).max(0.0).hypot((r[1] - p.1).max(p.1 - r[3]).max(0.0));
    for lines in ["curved", "orthogonal"] {
        let drawn = svg(GAP_FLOW, lines);
        let boxes = node_rects(&drawn);
        assert!(boxes.len() > 4, "the check can see the boxes");
        for d in edge_paths(&drawn) {
            let points = drawn_points(d);
            let (first, last) = (points[0], points[points.len() - 1]);
            for r in boxes.iter().filter(|r| from_box(first, r) > 2.0 && from_box(last, r) > 2.0) {
                let nearest = points.iter().map(|&p| from_box(p, r)).fold(f32::MAX, f32::min);
                assert!(nearest >= eel::lines::BOX_GAP - 0.1, "{lines}: {nearest} from {r:?}: {d}");
            }
        }
    }
}

#[test]
fn group_titles_are_drawn_over_shaped_lines_only() {
    let title = |drawn: &str| drawn.find(">Pipeline</text>").unwrap();
    let last_line = |drawn: &str| drawn.rfind("marker-end=").unwrap();
    let straight = svg(GAP_FLOW, "");
    assert!(title(&straight) < last_line(&straight));
    for lines in ["curved", "orthogonal"] {
        let drawn = svg(GAP_FLOW, lines);
        assert!(title(&drawn) > last_line(&drawn), "{lines}");
    }
}
