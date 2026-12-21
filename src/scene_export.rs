//! A [`Scene`] as a file for another drawing tool: draw.io (`.drawio`), Excalidraw
//! (`.excalidraw`) or tldraw (`.tldr`). Class and state diagrams go through here; flowcharts and
//! ER diagrams have their own writers (`flow_export`, `excalidraw`, `drawio`, `tldraw`).
//!
//! Every format gets the same positions and sizes as the SVG. What a tool cannot say is
//! approximated, never dropped silently:
//!
//! * Excalidraw has no bold, italic or underline: the text is plain. Rounded corners are its own
//!   adaptive radius.
//! * tldraw has no rounded rectangles, no underline, and only 13 colours (the nearest is used;
//!   the exact one is kept in the shape's `meta`). Its text is its own font.
//! * draw.io keeps colours and styles as they are.
//! * Line ends are each tool's own (triangle, diamond, circle): placed at the same point, not
//!   the same pixels. Rounded corners of a route are the tool's own rounding (draw.io) or square.

use crate::scene::{Align, Dash, ExportFormat, Head, Kind, Scene};
use crate::tldraw as tl;
use serde_json::{json, Map, Value};
use std::fmt::Write;

pub fn write(s: &Scene, f: ExportFormat) -> String {
    match f {
        ExportFormat::Drawio => drawio(s),
        ExportFormat::Excalidraw => excalidraw(s),
        ExportFormat::Tldraw => tldraw(s),
    }
}

/// rounded to a tenth, as a number that prints short
fn r1d(v: f32) -> f64 {
    (v as f64 * 10.0).round() / 10.0
}

fn r1(v: f32) -> f32 {
    let v = if v.is_finite() { v } else { 0.0 };
    (v * 10.0).round() / 10.0
}

fn n1(v: f32) -> String {
    let v = r1(v);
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

/// the shapes a link can join
fn rect_of(k: &Kind) -> Option<(f32, f32, f32, f32)> {
    match k {
        Kind::Rect { x, y, w, h, .. } | Kind::Ellipse { x, y, w, h, .. } | Kind::Diamond { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
        _ => None,
    }
}

fn dash_style(d: Dash) -> &'static str {
    match d {
        Dash::Solid => "",
        Dash::Dotted => "dashed=1;dashPattern=2 3;",
        Dash::Dashed => "dashed=1;dashPattern=10 10;",
    }
}

fn drawio_head(h: Head) -> (&'static str, u8) {
    match h {
        Head::None => ("none", 0),
        Head::Filled => ("block", 1),
        Head::Hollow => ("block", 0),
        Head::Diamond => ("diamond", 1),
        Head::DiamondOpen => ("diamond", 0),
        Head::Circle => ("oval", 0),
    }
}

fn paint(fill: &Option<String>, stroke: &Option<String>, sw: f32) -> String {
    format!("fillColor={};strokeColor={};strokeWidth={};", fill.as_deref().unwrap_or("none"), stroke.as_deref().unwrap_or("none"), n1(sw))
}

pub fn drawio(s: &Scene) -> String {
    let mut o = String::with_capacity(1024 + s.items.len() * 360);
    let _ = write!(o, "<mxfile host=\"eel\" version=\"1\" type=\"device\"><diagram id=\"d\" name=\"{}\"><mxGraphModel dx=\"{}\" dy=\"{}\" grid=\"0\" gridSize=\"10\" guides=\"1\" tooltips=\"1\" connect=\"1\" arrows=\"1\" fold=\"1\" page=\"0\" pageScale=\"1\" pageWidth=\"{}\" pageHeight=\"{}\" background=\"{}\" math=\"0\" shadow=\"0\"><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>", s.title, n1(s.w + 40.0), n1(s.h + 40.0), n1(s.w + 40.0), n1(s.h + 40.0), xml(&s.bg));
    // a group cell per group, then the shapes in it at positions relative to it
    let mut origin = vec![(0.0f32, 0.0f32); s.groups];
    for g in 0..s.groups {
        let Some((x1, y1, x2, y2)) = s.group_extent(g) else { continue };
        origin[g] = (x1, y1);
        let _ = write!(o, "<mxCell id=\"g{g}\" value=\"\" style=\"group\" vertex=\"1\" connectable=\"0\" parent=\"1\"><mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"geometry\"/></mxCell>", n1(x1), n1(y1), n1(x2 - x1), n1(y2 - y1));
    }
    for (i, it) in s.items.iter().enumerate() {
        let (parent, (ox, oy)) = match it.group {
            Some(g) => (format!("g{g}"), origin[g]),
            None => ("1".to_string(), (0.0, 0.0)),
        };
        match &it.kind {
            Kind::Rect { x, y, w, h, radius, fill, stroke, sw, dash } => {
                let round = if *radius > 0.0 { format!("rounded=1;absoluteArcSize=1;arcSize={};", n1(radius * 2.0)) } else { "rounded=0;".to_string() };
                let _ = write!(o, "<mxCell id=\"i{i}\" value=\"\" style=\"{round}whiteSpace=wrap;html=1;{}{}\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"geometry\"/></mxCell>", paint(fill, stroke, *sw), dash_style(*dash), n1(x - ox), n1(y - oy), n1(*w), n1(*h));
            }
            Kind::Ellipse { x, y, w, h, fill, stroke, sw } | Kind::Diamond { x, y, w, h, fill, stroke, sw } => {
                let shape = if matches!(it.kind, Kind::Ellipse { .. }) { "ellipse" } else { "rhombus" };
                let _ = write!(o, "<mxCell id=\"i{i}\" value=\"\" style=\"{shape};whiteSpace=wrap;html=1;{}\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"geometry\"/></mxCell>", paint(fill, stroke, *sw), n1(x - ox), n1(y - oy), n1(*w), n1(*h));
            }
            Kind::Rule { x1, y1, x2, y2, stroke, sw, dash } => {
                // draw.io's `line` is drawn through the middle of its box
                let (x, y, w, h, dir) = if (y1 - y2).abs() < 0.01 { (x1.min(*x2), y1 - 1.0, (x2 - x1).abs(), 2.0, "east") } else { (x1 - 1.0, y1.min(*y2), 2.0, (y2 - y1).abs(), "south") };
                let _ = write!(o, "<mxCell id=\"i{i}\" value=\"\" style=\"line;direction={dir};html=1;fillColor=none;strokeColor={};strokeWidth={};{}\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"geometry\"/></mxCell>", xml(stroke), n1(*sw), dash_style(*dash), n1(x - ox), n1(y - oy), n1(w), n1(h));
            }
            Kind::Text { x, y, w, h, text, size, bold, italic, underline, align, color, .. } => {
                let font_style = u8::from(*bold) | (u8::from(*italic) << 1) | (u8::from(*underline) << 2);
                let a = if *align == Align::Center { "center" } else { "left" };
                let _ = write!(o, "<mxCell id=\"i{i}\" value=\"{}\" style=\"text;html=0;strokeColor=none;fillColor=none;align={a};verticalAlign=top;whiteSpace=nowrap;overflow=visible;spacing=0;spacingTop=0;spacingLeft=0;spacingRight=0;spacingBottom=0;fontSize={};fontColor={};fontStyle={font_style};\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"geometry\"/></mxCell>", xml(text), n1(*size), xml(color), n1(x - ox), n1(y - oy), n1(*w), n1(*h));
            }
            Kind::Link { pts, color, sw, dash, start, end, from, to, rounded } => {
                if pts.len() < 2 {
                    continue;
                }
                let (sa, sf) = drawio_head(*start);
                let (ea, ef) = drawio_head(*end);
                let rnd = if *rounded { "rounded=1;arcSize=5;" } else { "rounded=0;" };
                let mut style = format!("edgeStyle=none;html=1;{rnd}strokeColor={color};strokeWidth={};startArrow={sa};startFill={sf};endArrow={ea};endFill={ef};endSize=8;startSize=8;{}", n1(*sw), dash_style(*dash));
                let pin = |idx: usize, q: (f32, f32)| {
                    let (x, y, w, h) = rect_of(&s.items[idx].kind)?;
                    Some((((q.0 - x) / w.max(0.1)).clamp(0.0, 1.0), ((q.1 - y) / h.max(0.1)).clamp(0.0, 1.0)))
                };
                let linked = from != to;
                let src = from.filter(|_| linked).and_then(|f| pin(f, pts[0]).map(|p| (f, p)));
                let dst = to.filter(|_| linked).and_then(|t| pin(t, pts[pts.len() - 1]).map(|p| (t, p)));
                if let Some((_, (px, py))) = src {
                    let _ = write!(style, "exitX={px:.4};exitY={py:.4};exitDx=0;exitDy=0;exitPerimeter=0;");
                }
                if let Some((_, (px, py))) = dst {
                    let _ = write!(style, "entryX={px:.4};entryY={py:.4};entryDx=0;entryDy=0;entryPerimeter=0;");
                }
                let _ = write!(o, "<mxCell id=\"i{i}\" value=\"\" style=\"{}\" edge=\"1\" parent=\"1\"", xml(&style));
                if let Some((f, _)) = src {
                    let _ = write!(o, " source=\"i{f}\"");
                }
                if let Some((t, _)) = dst {
                    let _ = write!(o, " target=\"i{t}\"");
                }
                o.push_str("><mxGeometry relative=\"1\" as=\"geometry\">");
                if src.is_none() {
                    let _ = write!(o, "<mxPoint x=\"{}\" y=\"{}\" as=\"sourcePoint\"/>", n1(pts[0].0), n1(pts[0].1));
                }
                if dst.is_none() {
                    let l = pts[pts.len() - 1];
                    let _ = write!(o, "<mxPoint x=\"{}\" y=\"{}\" as=\"targetPoint\"/>", n1(l.0), n1(l.1));
                }
                if pts.len() > 2 {
                    o.push_str("<Array as=\"points\">");
                    for q in &pts[1..pts.len() - 1] {
                        let _ = write!(o, "<mxPoint x=\"{}\" y=\"{}\"/>", n1(q.0), n1(q.1));
                    }
                    o.push_str("</Array>");
                }
                o.push_str("</mxGeometry></mxCell>");
            }
        }
    }
    o.push_str("</root></mxGraphModel></diagram></mxfile>");
    o
}

fn seed(s: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in s.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    h & 0x7fff_ffff
}

fn ex_base(id: &str, kind: &str, x: f32, y: f32, w: f32, h: f32, stroke: &str, fill: &str, sw: f32, dash: Dash, group: Option<usize>) -> Map<String, Value> {
    let mut m = Map::new();
    let style = match dash {
        Dash::Solid => "solid",
        Dash::Dotted => "dotted",
        Dash::Dashed => "dashed",
    };
    for (k, v) in [
        ("id", json!(id)),
        ("type", json!(kind)),
        ("x", json!(r1(x))),
        ("y", json!(r1(y))),
        ("width", json!(r1(w))),
        ("height", json!(r1(h))),
        ("angle", json!(0)),
        ("strokeColor", json!(stroke)),
        ("backgroundColor", json!(fill)),
        ("fillStyle", json!("solid")),
        ("strokeWidth", json!(sw)),
        ("strokeStyle", json!(style)),
        ("roughness", json!(0)),
        ("opacity", json!(100)),
        ("groupIds", json!(group.map(|g| vec![format!("g{g}")]).unwrap_or_default())),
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

fn ex_head(h: Head) -> Value {
    match h {
        Head::None => Value::Null,
        Head::Filled => json!("triangle"),
        Head::Hollow => json!("triangle_outline"),
        Head::Diamond => json!("diamond"),
        Head::DiamondOpen => json!("diamond_outline"),
        Head::Circle => json!("circle_outline"),
    }
}

pub fn excalidraw(s: &Scene) -> String {
    let mut els: Vec<Map<String, Value>> = Vec::with_capacity(s.items.len());
    // arrows bound to each shape
    let mut bound: Vec<Vec<Value>> = vec![vec![]; s.items.len()];
    for (i, it) in s.items.iter().enumerate() {
        if let Kind::Link { from, to, pts, .. } = &it.kind {
            if pts.len() < 2 || from == to {
                continue;
            }
            for t in [from, to].into_iter().flatten() {
                if rect_of(&s.items[*t].kind).is_some() {
                    bound[*t].push(json!({"id": format!("i{i}"), "type": "arrow"}));
                }
            }
        }
    }
    for (i, it) in s.items.iter().enumerate() {
        let id = format!("i{i}");
        let mut meta = json!({"eel": {"role": it.role, "name": it.name}});
        if let Some((_, node, pos)) = s.pins.iter().find(|p| p.0 == i) {
            let e = Scene::extent(&it.kind);
            meta["eel"]["pin"] = json!({"id": node, "x": r1d(pos.0), "y": r1d(pos.1), "at": [r1d(e.0), r1d(e.1)]});
        }
        let mut m = match &it.kind {
            Kind::Rect { x, y, w, h, radius, fill, stroke, sw, dash } => {
                let mut m = ex_base(&id, "rectangle", *x, *y, *w, *h, stroke.as_deref().unwrap_or("transparent"), fill.as_deref().unwrap_or("transparent"), *sw, *dash, it.group);
                if *radius > 0.0 {
                    m.insert("roundness".into(), json!({"type": 3}));
                }
                m
            }
            Kind::Ellipse { x, y, w, h, fill, stroke, sw } => ex_base(&id, "ellipse", *x, *y, *w, *h, stroke.as_deref().unwrap_or("transparent"), fill.as_deref().unwrap_or("transparent"), *sw, Dash::Solid, it.group),
            Kind::Diamond { x, y, w, h, fill, stroke, sw } => ex_base(&id, "diamond", *x, *y, *w, *h, stroke.as_deref().unwrap_or("transparent"), fill.as_deref().unwrap_or("transparent"), *sw, Dash::Solid, it.group),
            Kind::Rule { x1, y1, x2, y2, stroke, sw, dash } => {
                let mut m = ex_base(&id, "line", *x1, *y1, (x2 - x1).abs(), (y2 - y1).abs(), stroke, "transparent", *sw, *dash, it.group);
                let last = json!([r1(x2 - x1), r1(y2 - y1)]);
                for (k, v) in [("points", json!([[0, 0], last.clone()])), ("lastCommittedPoint", last), ("startBinding", Value::Null), ("endBinding", Value::Null), ("startArrowhead", Value::Null), ("endArrowhead", Value::Null)] {
                    m.insert(k.into(), v);
                }
                m
            }
            Kind::Text { x, y, w, h, text, size, line_h, align, color, .. } => {
                let mut m = ex_base(&id, "text", *x, *y, *w, *h, color, "transparent", 1.0, Dash::Solid, it.group);
                for (k, v) in [
                    ("text", json!(text)),
                    ("originalText", json!(text)),
                    ("fontSize", json!(size)),
                    ("fontFamily", json!(2)),
                    ("textAlign", json!(if *align == Align::Center { "center" } else { "left" })),
                    ("verticalAlign", json!("top")),
                    ("containerId", Value::Null),
                    ("autoResize", json!(false)),
                    ("lineHeight", json!(r1(line_h / size * 100.0) / 100.0)),
                ] {
                    m.insert(k.into(), v);
                }
                m
            }
            Kind::Link { pts, color, sw, dash, start, end, from, to, rounded } => {
                if pts.len() < 2 {
                    continue;
                }
                let b = Scene::extent(&it.kind);
                let p0 = pts[0];
                let mut m = ex_base(&id, "arrow", p0.0, p0.1, b.2 - b.0, b.3 - b.1, color, "transparent", *sw, *dash, it.group);
                let rel: Vec<Value> = pts.iter().map(|q| json!([r1(q.0 - p0.0), r1(q.1 - p0.1)])).collect();
                let last = rel.last().cloned().unwrap_or(json!([0, 0]));
                let bind = |t: &Option<usize>| match t {
                    Some(t) if from != to && rect_of(&s.items[*t].kind).is_some() => json!({"elementId": format!("i{t}"), "focus": 0, "gap": 1}),
                    _ => Value::Null,
                };
                for (k, v) in [
                    ("points", Value::Array(rel)),
                    ("lastCommittedPoint", last),
                    ("startBinding", bind(from)),
                    ("endBinding", bind(to)),
                    ("startArrowhead", ex_head(*start)),
                    ("endArrowhead", ex_head(*end)),
                    ("elbowed", json!(false)),
                ] {
                    m.insert(k.into(), v);
                }
                if *rounded {
                    m.insert("roundness".into(), json!({"type": 2}));
                }
                m
            }
        };
        if !bound[i].is_empty() {
            m.insert("boundElements".into(), Value::Array(std::mem::take(&mut bound[i])));
        }
        m.insert("customData".into(), meta);
        els.push(m);
    }
    serde_json::to_string(&json!({"type": "excalidraw", "version": 2, "source": "eel", "elements": els, "appState": {"viewBackgroundColor": s.bg, "gridSize": null}, "files": {}})).expect("excalidraw json")
}

const BASE_FONT: f32 = 18.0;

/// tldraw's colour for `c`: its nearest, except that anything dark is black (a dark slate is not blue)
fn colour(c: &str) -> &'static str {
    let h = c.trim().strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii());
    if let Some(h) = h {
        if let (Ok(r), Ok(g), Ok(b)) = (u8::from_str_radix(&h[0..2], 16), u8::from_str_radix(&h[2..4], 16), u8::from_str_radix(&h[4..6], 16)) {
            if (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0 < 0.3 {
                return "black";
            }
        }
    }
    tl::nearest(c)
}

fn rich(text: &str, bold: bool, italic: bool) -> Value {
    let marks: Vec<Value> = [(bold, "bold"), (italic, "italic")].iter().filter(|m| m.0).map(|m| json!({"type": m.1})).collect();
    let paragraphs: Vec<Value> = text
        .split('\n')
        .map(|l| {
            if l.is_empty() {
                json!({"type": "paragraph"})
            } else if marks.is_empty() {
                json!({"type": "paragraph", "content": [{"type": "text", "text": l}]})
            } else {
                json!({"type": "paragraph", "content": [{"type": "text", "text": l, "marks": marks}]})
            }
        })
        .collect();
    json!({"type": "doc", "content": paragraphs})
}

fn tl_shape(id: &str, kind: &str, parent: &str, idx: String, x: f32, y: f32, props: Value, meta: Value) -> Value {
    json!({"x": r1(x), "y": r1(y), "rotation": 0, "isLocked": false, "opacity": 1, "meta": meta, "id": id, "type": kind, "parentId": parent, "index": idx, "props": props, "typeName": "shape"})
}

fn tl_dash(d: Dash) -> &'static str {
    match d {
        Dash::Solid => "solid",
        Dash::Dotted => "dotted",
        Dash::Dashed => "dashed",
    }
}

fn tl_head(h: Head) -> (&'static str, bool) {
    match h {
        Head::None => ("none", false),
        Head::Filled => ("triangle", true),
        Head::Hollow => ("triangle", false),
        Head::Diamond => ("diamond", true),
        Head::DiamondOpen => ("diamond", false),
        Head::Circle => ("dot", false),
    }
}

pub fn tldraw(s: &Scene) -> String {
    let mut ids = tl::Ids::new();
    let mut records: Vec<Value> = tl::file_header();
    let mut bindings: Vec<Value> = vec![];
    let mut origin = vec![(0.0f32, 0.0f32); s.groups];
    let mut emitted = vec![false; s.groups];
    for g in 0..s.groups {
        if let Some((x1, y1, _, _)) = s.group_extent(g) {
            origin[g] = (x1, y1);
        }
    }
    let scale = 14.0 / BASE_FONT;
    for (i, it) in s.items.iter().enumerate() {
        let (parent, (ox, oy)) = match it.group {
            Some(g) => (format!("shape:g{g}"), origin[g]),
            None => (tl::PAGE.to_string(), (0.0, 0.0)),
        };
        // a group takes its place in the paint order when its first shape does
        if let Some(g) = it.group.filter(|&g| !emitted[g]) {
            emitted[g] = true;
            records.push(tl_shape(&format!("shape:g{g}"), "group", tl::PAGE, ids.next(), origin[g].0, origin[g].1, json!({}), json!({"eel": {"role": "group"}})));
        }
        let id = format!("shape:i{i}");
        let meta = |extra: Value| json!({"eel": {"role": it.role, "name": it.name, "detail": extra}});
        let geo = |idx: String, kind: &str, x: f32, y: f32, w: f32, h: f32, fill: &Option<String>, stroke: &Option<String>, dash: Dash, sw: f32| {
            let base = stroke.as_deref().or(fill.as_deref()).unwrap_or("#000000");
            let solid = stroke.is_none() || fill.as_deref() == stroke.as_deref();
            let f = if fill.is_none() { "none" } else if solid { "fill" } else { "semi" };
            let mut v = tl::geo_shape(&id, &parent, idx, x - ox, y - oy, w, h, kind, "", colour(base), f, scale, "middle", meta(json!({"fill": fill, "stroke": stroke, "strokeWidth": sw})));
            v["props"]["dash"] = json!(tl_dash(dash));
            v
        };
        match &it.kind {
            Kind::Rect { x, y, w, h, fill, stroke, sw, dash, .. } => {
                let v = geo(ids.next(), "rectangle", *x, *y, *w, *h, fill, stroke, *dash, *sw);
                records.push(v);
            }
            Kind::Ellipse { x, y, w, h, fill, stroke, sw } => {
                let v = geo(ids.next(), "ellipse", *x, *y, *w, *h, fill, stroke, Dash::Solid, *sw);
                records.push(v);
            }
            Kind::Diamond { x, y, w, h, fill, stroke, sw } => {
                let v = geo(ids.next(), "diamond", *x, *y, *w, *h, fill, stroke, Dash::Solid, *sw);
                records.push(v);
            }
            Kind::Rule { x1, y1, x2, y2, stroke, dash, sw } => {
                let props = json!({"color": colour(stroke), "dash": tl_dash(*dash), "size": "s", "spline": "line", "scale": scale,
                    "points": {"a1": {"id": "a1", "index": "a1", "x": 0, "y": 0}, "a2": {"id": "a2", "index": "a2", "x": r1(x2 - x1), "y": r1(y2 - y1)}}});
                records.push(tl_shape(&id, "line", &parent, ids.next(), x1 - ox, y1 - oy, props, meta(json!({"stroke": stroke, "strokeWidth": sw}))));
            }
            Kind::Text { x, y, w, text, size, line_h, bold, italic, align, color, .. } => {
                // one text shape per line, so every line keeps its place whatever tldraw's line height is
                let sc = size / BASE_FONT;
                let own_h = BASE_FONT * 1.35 * sc;
                // tldraw's font is wider than Arimo: give each line room and align inside it
                let room = w * 1.3 + 12.0;
                let lines: Vec<&str> = text.split('\n').collect();
                for (k, line) in lines.iter().enumerate() {
                    let top = y + k as f32 * line_h + (line_h - own_h) / 2.0;
                    let (lx, textalign) = if *align == Align::Center { (x + w / 2.0 - room / 2.0, "middle") } else { (*x, "start") };
                    let sid = if lines.len() == 1 { id.clone() } else { format!("{id}-{k}") };
                    let props = json!({"color": colour(color), "size": "s", "font": "sans", "textAlign": textalign, "w": r1(room / sc), "richText": rich(line, *bold, *italic), "scale": sc, "autoSize": false});
                    records.push(tl_shape(&sid, "text", &parent, ids.next(), lx - ox, top - oy, props, meta(json!({"color": color, "bold": bold, "italic": italic}))));
                }
            }
            Kind::Link { pts, color, sw, dash, start, end, from, to, .. } => {
                if pts.len() < 2 {
                    continue;
                }
                let n = pts.len() - 1;
                let nearest = colour(color);
                for k in 0..n {
                    let sid = format!("shape:i{i}s{k}");
                    let (sh, sf) = if k == 0 { tl_head(*start) } else { ("none", false) };
                    let (eh, ef) = if k == n - 1 { tl_head(*end) } else { ("none", false) };
                    let mut v = tl::arrow_shape(&sid, ids.next(), pts[k], pts[k + 1], sh, eh, "", nearest, *dash != Dash::Solid, meta(json!({"color": color, "strokeWidth": sw})));
                    v["props"]["dash"] = json!(tl_dash(*dash));
                    v["props"]["scale"] = json!(0.6);
                    v["props"]["size"] = json!("l");
                    if (k == n - 1 && ef) || (k == 0 && sf && *end == Head::None) {
                        v["props"]["fill"] = json!("fill");
                    }
                    records.push(v);
                    for (terminal, target, q, on) in [("start", from, pts[k], k == 0), ("end", to, pts[k + 1], k == n - 1)] {
                        let Some(t) = target.filter(|_| on && from != to) else { continue };
                        let Some((x, y, w, h)) = rect_of(&s.items[t].kind) else { continue };
                        bindings.push(json!({"meta": {}, "id": format!("binding:i{i}{terminal}{k}"), "type": "arrow", "fromId": sid, "toId": format!("shape:i{t}"),
                            "props": {"isPrecise": true, "isExact": false, "normalizedAnchor": {"x": ((q.0 - x) / w.max(0.1)).clamp(0.0, 1.0), "y": ((q.1 - y) / h.max(0.1)).clamp(0.0, 1.0)}, "terminal": terminal, "snap": "none"}, "typeName": "binding"}));
                    }
                }
            }
        }
    }
    records.extend(bindings);
    tl::file(records)
}
