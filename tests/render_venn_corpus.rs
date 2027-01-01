//! Every venn diagram Mermaid's parser accepts must also draw: parse, solve, lay out and write an
//! SVG that is finite (no NaN), valid (resvg can read it) and has everything it draws inside its
//! viewBox, under several themes; and absurd inputs must not panic.

use serde_json::Value;

const THEMES: [&str; 4] = ["default", "dark", "midnight", "paper"];

fn corpus() -> Vec<Value> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus/venn.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn every_accepted_venn_diagram_draws_a_valid_svg() {
    let opt = resvg::usvg::Options::default();
    let (mut drawn, mut problems) = (0, vec![]);
    for case in &corpus() {
        if !case["ok"].as_bool().unwrap_or(false) {
            continue;
        }
        let id = case["id"].as_str().unwrap_or("?");
        let src = case["source"].as_str().unwrap();
        for theme in THEMES {
            match eel::venn::render(src, theme, false) {
                Err(e) => problems.push(format!("{id} [{theme}]: {e}")),
                Ok(r) => {
                    drawn += 1;
                    problems.extend(check(&r.svg, &opt).into_iter().map(|p| format!("{id} [{theme}]: {p}")));
                }
            }
        }
    }
    eprintln!("drew {drawn} diagrams, {} problems", problems.len());
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}

/// what is wrong with `svg`, if anything
fn check(svg: &str, opt: &resvg::usvg::Options) -> Vec<String> {
    let mut out = vec![];
    if non_finite(svg) {
        out.push("non-finite number in the SVG".into());
    }
    if let Err(e) = resvg::usvg::Tree::from_str(svg, opt, &Default::default()) {
        out.push(format!("invalid svg: {e}"));
        return out;
    }
    let vb = attr(svg, "viewBox").map(|v| v.split(' ').filter_map(|n| n.parse::<f64>().ok()).collect::<Vec<_>>()).unwrap_or_default();
    if vb.len() != 4 {
        out.push("no viewBox".into());
        return out;
    }
    let inside = |x: f64, y: f64| x >= vb[0] - 0.01 && y >= vb[1] - 0.01 && x <= vb[0] + vb[2] + 0.01 && y <= vb[1] + vb[3] + 0.01;
    // text anchors
    let mut at = 0;
    while let Some(p) = svg[at..].find("<tspan x=\"") {
        let s = at + p;
        let tag = &svg[s..s + svg[s..].find('>').unwrap()];
        let (x, y) = (attr(tag, "x").and_then(|v| v.parse::<f64>().ok()), attr(tag, "y").and_then(|v| v.parse::<f64>().ok()));
        // text lives under the chart group, which is moved down by the title row
        if let (Some(x), Some(y)) = (x, y) {
            if !inside(x, y) && !inside(x, y + 1000.0) {
                out.push(format!("text at {x},{y} outside the viewBox {vb:?}"));
            }
        }
        at = s + 10;
    }
    // path end points (the chart group is moved down by the title row: allow it)
    let shift = svg.find("translate(0,").and_then(|i| svg[i + 12..].split(')').next().and_then(|v| v.parse::<f64>().ok())).unwrap_or(0.0);
    let mut at = 0;
    while let Some(p) = svg[at..].find(" d=\"") {
        let s = at + p + 4;
        let e = s + svg[s..].find('"').unwrap();
        for (x, y) in path_points(&svg[s..e]) {
            if !inside(x, y + shift) {
                out.push(format!("path point {x},{y} outside the viewBox {vb:?}"));
                break;
            }
        }
        at = e;
    }
    out
}

fn attr<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let i = s.find(&key)? + key.len();
    s[i..].split('"').next()
}

/// the points of `M x,y A rx,ry rot large,sweep x,y ...`
fn path_points(d: &str) -> Vec<(f64, f64)> {
    let mut pts = vec![];
    let mut nums: Vec<f64> = vec![];
    let mut cmd = ' ';
    let mut cur = String::new();
    let flush = |cmd: char, nums: &mut Vec<f64>, pts: &mut Vec<(f64, f64)>| {
        match cmd {
            'M' if nums.len() == 2 => pts.push((nums[0], nums[1])),
            'A' if nums.len() == 7 => pts.push((nums[5], nums[6])),
            _ => {}
        }
        nums.clear();
    };
    for c in d.chars().chain(std::iter::once('Z')) {
        if c.is_ascii_alphabetic() {
            if !cur.is_empty() {
                nums.push(cur.parse().unwrap_or(f64::NAN));
                cur.clear();
            }
            flush(cmd, &mut nums, &mut pts);
            cmd = c;
        } else if c == ',' || c == ' ' {
            if !cur.is_empty() {
                nums.push(cur.parse().unwrap_or(f64::NAN));
                cur.clear();
            }
        } else {
            cur.push(c);
        }
    }
    pts
}

/// a number written as NaN or inf (a standalone word whose neighbours are not letters)
fn non_finite(svg: &str) -> bool {
    let b = svg.as_bytes();
    ["NaN", "inf"].iter().any(|w| {
        svg.match_indices(w).any(|(i, _)| {
            let before = i.checked_sub(1).map(|j| b[j]);
            let after = b.get(i + w.len()).copied();
            let word = |c: Option<u8>| c.is_some_and(|c| c.is_ascii_alphanumeric());
            !word(before) && !word(after) && matches!(before, Some(b'=' | b'"' | b',' | b' ' | b'-' | b'M' | b'A') | None) && matches!(after, Some(b'"' | b',' | b' ' | b'A' | b'Z') | None)
        })
    })
}

#[test]
fn absurd_inputs_do_not_panic_and_still_draw() {
    let opt = resvg::usvg::Options::default();
    let many_sets = (0..40).map(|i| format!("set S{i}:{}\n", 5 + i % 7)).collect::<String>();
    let many_unions = (0..39).map(|i| format!("union S{i},S{}:2\n", i + 1)).collect::<String>();
    let wide_union = format!("venn-beta\n{}union {}\n", (0..25).map(|i| format!("set W{i}\n")).collect::<String>(), (0..25).map(|i| format!("W{i}")).collect::<Vec<_>>().join(","));
    let long_text = "word ".repeat(4000);
    let cases: Vec<(&str, String)> = vec![
        ("empty", "venn-beta".into()),
        ("title only", "venn-beta\n title Just a title".into()),
        ("one set", "venn-beta\n set A".into()),
        ("one set with text nodes", format!("venn-beta\n set A\n{}", (0..300).map(|i| format!("  text t{i}[\"node {i}\"]\n")).collect::<String>())),
        ("zero size", "venn-beta\n set A:0\n set B\n union A,B".into()),
        ("negative size", "venn-beta\n set A:-5\n set B:3\n union A,B:1".into()),
        ("huge size", format!("venn-beta\n set A:{}\n set B:3", "9".repeat(400))),
        ("tiny size", "venn-beta\n set A:0.000000000000000000000000000000000001\n set B:1".into()),
        ("identical sets", "venn-beta\n set A\n set A\n set A\n union A,A".into()),
        ("disjoint", "venn-beta\n set A\n set B\n set C\n set D\n set E\n set F\n set G\n set H\n set I".into()),
        ("subset", "venn-beta\n set A:100\n set B:1\n union A,B:1".into()),
        ("many sets", format!("venn-beta\n{many_sets}{many_unions}")),
        ("wide union", wide_union),
        ("long label", format!("venn-beta\n set A[\"{long_text}\"]\n set B")),
        ("long title", format!("venn-beta\n title {long_text}\n set A")),
        ("numeric ids", "venn-beta\n set \"1\"\n set \"2\"\n set \"10\"\n union \"1\",\"2\"\n union \"2\",\"10\"".into()),
        ("unicode", "venn-beta\n set \"日本語\"\n set \"Ünï\"\n union \"日本語\",\"Ünï\"[\"😀\"]".into()),
        ("styles", "venn-beta\n set A\n set B\n union A,B\n style A fill: red, stroke-width: 12\n style A,B fill: #00f, color: white\n style A fill-opacity: 9, stroke: javascript".into()),
        ("tiny canvas", "---\nconfig:\n  venn:\n    width: 10\n    height: 10\n    padding: 100\n---\nvenn-beta\n set A\n set B\n union A,B\n title T".into()),
        ("huge canvas", "---\nconfig:\n  venn:\n    width: 100000\n    height: 100000\n---\nvenn-beta\n set A\n set B\n union A,B".into()),
        ("debug layout", "---\nconfig:\n  venn:\n    useDebugLayout: true\n---\nvenn-beta\n set A\n  text a\n set B\n union A,B\n  text ab".into()),
    ];
    for (name, src) in &cases {
        for theme in THEMES {
            let r = eel::venn::render(src, theme, false).unwrap_or_else(|e| panic!("{name} [{theme}]: {e}"));
            let problems = check(&r.svg, &opt);
            assert!(problems.is_empty(), "{name} [{theme}]: {problems:?}");
        }
    }
}

#[test]
fn rejected_text_is_an_error_not_a_panic() {
    for src in ["", "venn-alpha", "venn-beta\n union A,B", "graph TD\n A-->B", "venn-beta\n set", "venn-beta\n set A\n union A"] {
        assert!(eel::venn::render(src, "default", false).is_err(), "{src:?}");
    }
}

#[test]
fn style_values_that_could_break_out_of_an_attribute_are_dropped() {
    let r = eel::venn::render("venn-beta\n set A\n style A fill: \"red onload=x\", stroke: \"a<b\"", "default", false).unwrap();
    assert!(!r.svg.contains("onload"), "{}", r.svg);
}
