//! Flowcharts as files for other drawing tools: draw.io (`.drawio`), Excalidraw (`.excalidraw`)
//! and tldraw (`.tldr`). Each takes the laid-out flowchart (the same inputs as the SVG drawing),
//! so every format shows the same picture: nodes as the tool's own shapes, relations as
//! arrows bound to their nodes, subgraphs as boxes behind them.

use crate::flowdraw::{final_route, Flow, Head, Palette, Placed, Shape, Sized, Stroke, FONT};
use crate::text::Metrics;
use serde_json::{json, Map, Value};
use std::fmt::Write;

fn r1(v: f32) -> String {
    let v = (v * 10.0).round() / 10.0;
    if v == v.trunc() { format!("{}", v as i64) } else { format!("{v}") }
}

fn xml(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\n' => o.push_str("&#xa;"),
            '\r' | '\t' => o.push(' '),
            c if (c as u32) < 0x20 => {}
            c => o.push(c),
        }
    }
    o
}

/// the draw.io style for a node's shape
fn drawio_shape(shape: Shape) -> &'static str {
    match shape {
        Shape::Rect | Shape::Text | Shape::Odd => "rounded=0;whiteSpace=wrap;html=1;",
        Shape::Round => "rounded=1;arcSize=20;whiteSpace=wrap;html=1;",
        Shape::Stadium => "rounded=1;arcSize=50;whiteSpace=wrap;html=1;",
        Shape::Subroutine => "shape=process;whiteSpace=wrap;html=1;",
        Shape::Cylinder => "shape=cylinder3;boundedLbl=1;whiteSpace=wrap;html=1;size=10;",
        Shape::Circle | Shape::Ellipse => "ellipse;whiteSpace=wrap;html=1;",
        Shape::DoubleCircle => "ellipse;shape=doubleEllipse;whiteSpace=wrap;html=1;",
        Shape::Diamond => "rhombus;whiteSpace=wrap;html=1;",
        Shape::Hexagon => "shape=hexagon;perimeter=hexagonPerimeter2;whiteSpace=wrap;html=1;size=0.25;",
        Shape::LeanRight => "shape=parallelogram;perimeter=parallelogramPerimeter;whiteSpace=wrap;html=1;size=0.25;",
        Shape::LeanLeft => "shape=parallelogram;perimeter=parallelogramPerimeter;whiteSpace=wrap;html=1;size=0.25;flipH=1;",
        Shape::Trapezoid => "shape=trapezoid;perimeter=trapezoidPerimeter;whiteSpace=wrap;html=1;size=0.25;flipV=1;",
        Shape::InvTrapezoid => "shape=trapezoid;perimeter=trapezoidPerimeter;whiteSpace=wrap;html=1;size=0.25;",
        Shape::SmallCircle | Shape::FilledCircle | Shape::FramedCircle => "ellipse;html=1;",
        Shape::Fork => "rounded=1;html=1;arcSize=30;",
        Shape::NotchRect => "shape=card;whiteSpace=wrap;html=1;",
        Shape::LinRect => "shape=process;whiteSpace=wrap;html=1;size=0.08;",
        Shape::Doc => "shape=document;whiteSpace=wrap;html=1;boundedLbl=1;",
        Shape::Delay => "shape=delay;whiteSpace=wrap;html=1;",
        Shape::HCyl => "shape=cylinder3;direction=south;whiteSpace=wrap;html=1;boundedLbl=1;size=10;",
        Shape::Tri => "triangle;whiteSpace=wrap;html=1;",
        Shape::FlipTri => "triangle;direction=south;whiteSpace=wrap;html=1;",
        Shape::CrossCirc => "shape=sumEllipse;perimeter=ellipsePerimeter;whiteSpace=wrap;html=1;",
        Shape::Hourglass => "shape=collate;html=1;",
        Shape::DivRect | Shape::WinPane | Shape::StRect | Shape::SlRect | Shape::NotchPent => "rounded=0;whiteSpace=wrap;html=1;",
    }
}

fn drawio_arrow(h: Head) -> &'static str {
    match h {
        Head::None => "none",
        Head::Arrow => "block",
        Head::Circle => "oval",
        Head::Cross => "cross",
    }
}

pub fn drawio(flow: &Flow, sized: &[Sized], placed: &Placed, p: &Palette) -> String {
    let (w, h) = placed.size;
    let mut o = String::with_capacity(1024 + flow.nodes.len() * 400 + flow.edges.len() * 500);
    let _ = write!(o, "<mxfile host=\"eel\" version=\"1\" type=\"device\"><diagram id=\"flow\" name=\"Flowchart\"><mxGraphModel dx=\"{}\" dy=\"{}\" grid=\"0\" gridSize=\"10\" guides=\"1\" tooltips=\"1\" connect=\"1\" arrows=\"1\" fold=\"1\" page=\"0\" pageScale=\"1\" pageWidth=\"{}\" pageHeight=\"{}\" background=\"{}\" math=\"0\" shadow=\"0\"><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>", r1(w + 40.0), r1(h + 40.0), r1(w + 40.0), r1(h + 40.0), p.bg);

    // subgraphs first (outermost first), so the nodes sit on top
    for (i, c) in flow.clusters.iter().enumerate() {
        let Some(&(x, y, cw, ch)) = placed.clusters.get(i) else { continue };
        let _ = write!(o, "<mxCell id=\"c{i}\" value=\"{}\" style=\"rounded=1;arcSize=3;whiteSpace=wrap;html=1;verticalAlign=top;fontStyle=1;fontSize={};fillColor={};strokeColor={};fontColor={};strokeWidth={};\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"geometry\"/></mxCell>", xml(&c.title), FONT as i32, c.style.fill.as_deref().unwrap_or(&p.cluster_fill), c.style.stroke.as_deref().unwrap_or(&p.cluster_stroke), c.style.color.as_deref().unwrap_or(&p.text), c.style.stroke_width.as_deref().unwrap_or("1"), r1(x), r1(y), r1(cw), r1(ch));
    }
    for (i, n) in flow.nodes.iter().enumerate() {
        let (x, y) = placed.pos[i];
        let sz = &sized[i];
        let filled = matches!(n.shape, Shape::SmallCircle | Shape::FilledCircle | Shape::FramedCircle | Shape::Fork);
        let stroke = n.style.stroke.as_deref().unwrap_or(&p.node_stroke);
        let fill = if filled { stroke } else { n.style.fill.as_deref().unwrap_or(&p.node_fill) };
        let mut style = format!("{}fillColor={fill};strokeColor={stroke};fontColor={};strokeWidth={};fontSize={};", drawio_shape(n.shape), n.style.color.as_deref().unwrap_or(&p.text), n.style.stroke_width.as_deref().unwrap_or("1.5"), FONT as i32);
        if n.style.dash.is_some() {
            style.push_str("dashed=1;");
        }
        let value = if filled { String::new() } else { xml(&joined(sz)) };
        let _ = write!(o, "<mxCell id=\"n{i}\" value=\"{value}\" style=\"{style}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"geometry\"/></mxCell>", r1(x), r1(y), r1(sz.w), r1(sz.h));
    }
    for (k, e) in flow.edges.iter().enumerate() {
        if e.stroke == Stroke::Invisible {
            continue;
        }
        let Some(pts) = final_route(flow, sized, placed, k) else { continue };
        let pin = |i: usize, q: (f32, f32)| {
            let (x, y) = placed.pos[i];
            let sz = &sized[i];
            (((q.0 - x) / sz.w).clamp(0.0, 1.0), ((q.1 - y) / sz.h).clamp(0.0, 1.0))
        };
        let color = e.style.stroke.as_deref().unwrap_or(&p.line);
        let width = e.style.stroke_width.as_deref().unwrap_or(if e.stroke == Stroke::Thick { "3.5" } else { "1.8" });
        let mut style = format!("edgeStyle=none;html=1;rounded=0;strokeColor={color};strokeWidth={width};fontColor={};fontSize={};labelBackgroundColor={};startArrow={};endArrow={};startFill=1;endFill=1;", p.text, (FONT - 1.0) as i32, p.label_bg, drawio_arrow(e.start), drawio_arrow(e.end));
        if e.stroke == Stroke::Dotted || e.style.dash.is_some() {
            style.push_str("dashed=1;dashPattern=3 4;");
        }
        let _ = write!(o, "<mxCell id=\"e{k}\" value=\"{}\" style=\"{style}", xml(&e.label));
        if e.from != e.to {
            let (ex, ey) = pin(e.from, pts[0]);
            let (nx, ny) = pin(e.to, *pts.last().unwrap());
            let _ = write!(o, "exitX={ex:.4};exitY={ey:.4};exitDx=0;exitDy=0;exitPerimeter=0;entryX={nx:.4};entryY={ny:.4};entryDx=0;entryDy=0;entryPerimeter=0;");
        }
        let _ = write!(o, "\" edge=\"1\" parent=\"1\" source=\"n{}\" target=\"n{}\"><mxGeometry relative=\"1\" as=\"geometry\">", e.from, e.to);
        if pts.len() > 2 {
            o.push_str("<Array as=\"points\">");
            for q in &pts[1..pts.len() - 1] {
                let _ = write!(o, "<mxPoint x=\"{}\" y=\"{}\"/>", r1(q.0), r1(q.1));
            }
            o.push_str("</Array>");
        }
        o.push_str("</mxGeometry></mxCell>");
    }
    o.push_str("</root></mxGraphModel></diagram></mxfile>");
    o
}

/// the label as one string with `\n` between the wrapped lines
fn joined(sz: &Sized) -> String {
    sz.lines.join("\n")
}

fn seed(s: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in s.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    h & 0x7fff_ffff
}

fn ex_base(id: &str, kind: &str, x: f32, y: f32, w: f32, h: f32, stroke: &str, fill: &str) -> Map<String, Value> {
    let r = |v: f32| (v * 10.0).round() / 10.0;
    let mut m = Map::new();
    for (k, v) in [
        ("id", json!(id)),
        ("type", json!(kind)),
        ("x", json!(r(x))),
        ("y", json!(r(y))),
        ("width", json!(r(w))),
        ("height", json!(r(h))),
        ("angle", json!(0)),
        ("strokeColor", json!(stroke)),
        ("backgroundColor", json!(fill)),
        ("fillStyle", json!("solid")),
        ("strokeWidth", json!(1.5)),
        ("strokeStyle", json!("solid")),
        ("roughness", json!(0)),
        ("opacity", json!(100)),
        ("groupIds", json!([])),
        ("frameId", Value::Null),
        ("roundness", Value::Null),
        ("seed", json!(seed(id))),
        ("version", json!(1)),
        ("versionNonce", json!(seed(id) ^ 0x5bd1e995)),
        ("isDeleted", json!(false)),
        ("boundElements", Value::Null),
        ("updated", json!(1)),
        ("link", Value::Null),
        ("locked", json!(false)),
    ] {
        m.insert(k.into(), v);
    }
    m
}

fn ex_text(id: &str, x: f32, y: f32, w: f32, h: f32, body: &str, size: f32, color: &str, container: Option<&str>) -> Map<String, Value> {
    let mut m = ex_base(id, "text", x, y, w, h, color, "transparent");
    for (k, v) in [
        ("text", json!(body)),
        ("originalText", json!(body)),
        ("fontSize", json!(size)),
        ("fontFamily", json!(2)),
        ("textAlign", json!("center")),
        ("verticalAlign", json!("middle")),
        ("containerId", json!(container)),
        ("autoResize", json!(true)),
        ("lineHeight", json!(1.25)),
    ] {
        m.insert(k.into(), v);
    }
    m
}

/// Excalidraw's own kind for a node: it draws rectangles, diamonds and ellipses
fn ex_kind(shape: Shape) -> (&'static str, bool) {
    match shape {
        Shape::Diamond => ("diamond", false),
        Shape::Circle | Shape::DoubleCircle | Shape::Ellipse | Shape::SmallCircle | Shape::FilledCircle | Shape::FramedCircle | Shape::CrossCirc => ("ellipse", false),
        Shape::Round | Shape::Stadium => ("rectangle", true),
        _ => ("rectangle", false),
    }
}

fn ex_head(h: Head) -> Value {
    match h {
        Head::None => Value::Null,
        Head::Arrow => json!("arrow"),
        Head::Circle => json!("circle"),
        Head::Cross => json!("bar"),
    }
}

pub fn excalidraw(flow: &Flow, sized: &[Sized], placed: &Placed, p: &Palette, m: &Metrics) -> String {
    let mut els: Vec<Value> = vec![];
    let mut bound: Vec<Vec<Value>> = vec![vec![]; flow.nodes.len()];
    let mut arrows: Vec<Map<String, Value>> = vec![];
    let mut labels: Vec<Map<String, Value>> = vec![];

    for (k, e) in flow.edges.iter().enumerate() {
        if e.stroke == Stroke::Invisible {
            continue;
        }
        let Some(pts) = final_route(flow, sized, placed, k) else { continue };
        let id = format!("rel{k}");
        let p0 = pts[0];
        let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for q in &pts {
            x0 = x0.min(q.0);
            y0 = y0.min(q.1);
            x1 = x1.max(q.0);
            y1 = y1.max(q.1);
        }
        let color = e.style.stroke.as_deref().unwrap_or(&p.line);
        let mut a = ex_base(&id, "arrow", p0.0, p0.1, x1 - x0, y1 - y0, color, "transparent");
        let rel: Vec<Value> = pts.iter().map(|q| json!([((q.0 - p0.0) * 10.0).round() / 10.0, ((q.1 - p0.1) * 10.0).round() / 10.0])).collect();
        let last = rel.last().cloned().unwrap_or(json!([0, 0]));
        for (key, v) in [
            ("points", Value::Array(rel)),
            ("lastCommittedPoint", last),
            ("startBinding", json!({"elementId": format!("n{}", e.from), "focus": 0, "gap": 1})),
            ("endBinding", json!({"elementId": format!("n{}", e.to), "focus": 0, "gap": 1})),
            ("startArrowhead", ex_head(e.start)),
            ("endArrowhead", ex_head(e.end)),
            ("elbowed", json!(false)),
            ("strokeWidth", json!(if e.stroke == Stroke::Thick { 3.5 } else { 1.5 })),
            ("strokeStyle", json!(if e.stroke == Stroke::Dotted || e.style.dash.is_some() { "dotted" } else { "solid" })),
        ] {
            a.insert(key.into(), v);
        }
        bound[e.from].push(json!({"id": id, "type": "arrow"}));
        bound[e.to].push(json!({"id": id, "type": "arrow"}));
        if let (false, Some(Some((lx, ly)))) = (e.label.is_empty(), placed.labels.get(k)) {
            let (tw, th) = crate::flowdraw::label_size(m, &e.label);
            let tid = format!("rel{k}-label");
            let t = ex_text(&tid, *lx, *ly, tw, th, &e.label, FONT - 1.0, &p.text, Some(&id));
            a.insert("boundElements".into(), json!([{"id": tid, "type": "text"}]));
            labels.push(t);
        }
        arrows.push(a);
    }

    // subgraphs, then arrows, then nodes on top
    for (i, c) in flow.clusters.iter().enumerate() {
        let Some(&(x, y, cw, ch)) = placed.clusters.get(i) else { continue };
        let mut r = ex_base(&format!("c{i}"), "rectangle", x, y, cw, ch, c.style.stroke.as_deref().unwrap_or(&p.cluster_stroke), c.style.fill.as_deref().unwrap_or(&p.cluster_fill));
        r.insert("strokeWidth".into(), json!(1));
        r.insert("roundness".into(), json!({"type": 3}));
        els.push(Value::Object(r));
        if !c.title.is_empty() {
            let tw = m.width(&c.title, FONT);
            els.push(Value::Object(ex_text(&format!("c{i}-title"), x + (cw - tw) / 2.0, y + 6.0, tw, 20.0, &c.title, FONT, c.style.color.as_deref().unwrap_or(&p.text), None)));
        }
    }
    for a in arrows {
        els.push(Value::Object(a));
    }
    for (i, n) in flow.nodes.iter().enumerate() {
        let (x, y) = placed.pos[i];
        let sz = &sized[i];
        let (kind, round) = ex_kind(n.shape);
        let filled = matches!(n.shape, Shape::SmallCircle | Shape::FilledCircle | Shape::FramedCircle | Shape::Fork);
        let stroke = n.style.stroke.as_deref().unwrap_or(&p.node_stroke);
        let fill = if filled { stroke } else { n.style.fill.as_deref().unwrap_or(&p.node_fill) };
        let id = format!("n{i}");
        let mut r = ex_base(&id, kind, x, y, sz.w, sz.h, stroke, fill);
        if round {
            r.insert("roundness".into(), json!({"type": 3}));
        }
        let mut be = std::mem::take(&mut bound[i]);
        let text = joined(sz);
        let has_text = !filled && !text.is_empty();
        if has_text {
            be.push(json!({"id": format!("{id}-text"), "type": "text"}));
        }
        r.insert("boundElements".into(), Value::Array(be));
        let (rx, ry) = ((x as f64 * 10.0).round() / 10.0, (y as f64 * 10.0).round() / 10.0);
        r.insert("customData".into(), json!({"eel": {"role": "node", "id": n.id, "pin": {"id": n.id, "x": rx, "y": ry, "at": [rx, ry]}}}));
        els.push(Value::Object(r));
        if has_text {
            els.push(Value::Object(ex_text(&format!("{id}-text"), x, y, sz.w, sz.h, &text, FONT, n.style.color.as_deref().unwrap_or(&p.text), Some(&id))));
        }
    }
    for l in labels {
        els.push(Value::Object(l));
    }
    serde_json::to_string(&json!({"type": "excalidraw", "version": 2, "source": "eel", "elements": els, "appState": {"viewBackgroundColor": p.bg, "gridSize": null}, "files": {}})).expect("excalidraw json")
}


/// tldraw's geometric shape for a node (its set is small: the rest are rectangles)
fn tl_geo(shape: Shape) -> &'static str {
    match shape {
        Shape::Diamond => "diamond",
        Shape::Circle | Shape::DoubleCircle | Shape::Ellipse | Shape::SmallCircle | Shape::FilledCircle | Shape::FramedCircle | Shape::CrossCirc => "ellipse",
        Shape::Stadium => "oval",
        Shape::Hexagon => "hexagon",
        Shape::LeanRight | Shape::LeanLeft => "rhombus",
        Shape::Trapezoid | Shape::InvTrapezoid => "trapezoid",
        Shape::Tri | Shape::FlipTri => "triangle",
        Shape::NotchPent => "pentagon",
        _ => "rectangle",
    }
}

pub fn tldraw(flow: &Flow, sized: &[Sized], placed: &Placed, p: &Palette) -> String {
    use crate::tldraw as t;
    let mut ids = t::Ids::new();
    let mut records: Vec<Value> = t::file_header();
    let mut bindings: Vec<Value> = vec![];
    let line = t::nearest(&p.line);
    let scale = FONT / 18.0;

    // relations first (underneath): a chain of arrows along the route, bound at both ends
    for (k, e) in flow.edges.iter().enumerate() {
        if e.stroke == Stroke::Invisible {
            continue;
        }
        let Some(pts) = final_route(flow, sized, placed, k) else { continue };
        let n = pts.len() - 1;
        let color = e.style.stroke.as_deref().map_or(line, t::nearest);
        let longest = (0..n).max_by(|&i, &j| {
            let len = |q: usize| (pts[q + 1].0 - pts[q].0).hypot(pts[q + 1].1 - pts[q].1);
            len(i).partial_cmp(&len(j)).unwrap()
        });
        for i in 0..n {
            let id = format!("shape:rel{k}s{i}");
            let head = |h: Head| match h {
                Head::None => "none",
                Head::Arrow => "arrow",
                Head::Circle => "dot",
                Head::Cross => "bar",
            };
            let (sh, eh) = (if i == 0 { head(e.start) } else { "none" }, if i == n - 1 { head(e.end) } else { "none" });
            let label = if Some(i) == longest { e.label.as_str() } else { "" };
            let dash = if e.stroke == Stroke::Dotted || e.style.dash.is_some() { "dotted" } else { "solid" };
            records.push(t::arrow_shape(&id, ids.next(), pts[i], pts[i + 1], sh, eh, label, color, dash == "dotted", json!({"eel": {"role": "relation", "from": flow.nodes[e.from].id, "to": flow.nodes[e.to].id}})));
            for (terminal, node, q, on) in [("start", e.from, pts[i], i == 0), ("end", e.to, pts[i + 1], i == n - 1)] {
                if !on || e.from == e.to {
                    continue;
                }
                let (x, y) = placed.pos[node];
                let sz = &sized[node];
                bindings.push(json!({"meta": {}, "id": format!("binding:rel{k}{terminal}"), "type": "arrow", "fromId": id, "toId": format!("shape:n{node}"),
                    "props": {"isPrecise": true, "isExact": false, "normalizedAnchor": {"x": ((q.0 - x) / sz.w).clamp(0.0, 1.0), "y": ((q.1 - y) / sz.h).clamp(0.0, 1.0)}, "terminal": terminal, "snap": "none"}, "typeName": "binding"}));
            }
        }
    }
    // subgraphs, then nodes
    for (i, c) in flow.clusters.iter().enumerate() {
        let Some(&(x, y, w, h)) = placed.clusters.get(i) else { continue };
        let stroke = c.style.stroke.as_deref().map_or_else(|| t::nearest(&p.cluster_stroke), t::nearest);
        records.push(t::geo_shape(&format!("shape:c{i}"), t::PAGE, ids.next(), x, y, w, h, "rectangle", &c.title, stroke, "none", scale, "start", json!({"eel": {"role": "subgraph"}})));
    }
    for (i, n) in flow.nodes.iter().enumerate() {
        let (x, y) = placed.pos[i];
        let sz = &sized[i];
        let filled = matches!(n.shape, Shape::SmallCircle | Shape::FilledCircle | Shape::FramedCircle | Shape::Fork);
        let stroke = n.style.stroke.as_deref().unwrap_or(&p.node_stroke);
        let label = if filled { String::new() } else { joined(sz) };
        let color = t::nearest(stroke);
        records.push(t::geo_shape(&format!("shape:n{i}"), t::PAGE, ids.next(), x, y, sz.w, sz.h, tl_geo(n.shape), &label, color, if filled { "solid" } else { "semi" }, scale, "middle", json!({"eel": {"role": "node", "id": n.id, "shape": format!("{:?}", n.shape)}})));
    }
    records.extend(bindings);
    t::file(records)
}
