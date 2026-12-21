//! Class and state diagrams as `.excalidraw`, `.drawio` and `.tldr`.
//!
//! For every diagram Mermaid's parser accepts (the class and state corpora): each of the three
//! files parses (JSON / XML), holds no NaN, keeps every shape inside the canvas, has the shapes
//! the diagram has (counted against the model and against the SVG of the same layout), and says
//! where each shape and each line is the same as the scene does, which is what the SVG draws.
//! The files are also checked against what the formats require of themselves (ids, parents,
//! bindings, arrowheads, the tldraw schema).

use eel::scene::{Align, ExportFormat, Kind, Scene};
use eel::scene_export::write;
use resvg::usvg::roxmltree;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const FORMATS: [(ExportFormat, &str); 3] = [(ExportFormat::Excalidraw, "excalidraw"), (ExportFormat::Drawio, "drawio"), (ExportFormat::Tldraw, "tldr")];
/// SVG numbers have one decimal and the files round to one decimal too
const TOL: f32 = 0.2;
/// diagrams whose SVG draws something past its own viewBox
static GREW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn cases(name: &str) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(format!("{}/tests/corpus/{name}.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let all: Vec<Value> = serde_json::from_str(&text).unwrap();
    all.iter().filter(|c| c["ok"].as_bool().unwrap_or(false)).map(|c| (c["id"].as_str().unwrap_or("?").to_string(), c["source"].as_str().unwrap().to_string())).collect()
}

fn scene_of(kind: &str, src: &str, theme: &str, fast: bool) -> Result<Scene, String> {
    match kind {
        "class" => eel::class::scene(src, theme, fast).map(|s| s.0),
        _ => eel::state::scene(src, theme, fast).map(|s| s.0),
    }
}

fn svg_of(kind: &str, src: &str, theme: &str, fast: bool) -> String {
    match kind {
        "class" => eel::class::render(src, theme, fast).unwrap().svg,
        _ => eel::state::render(src, theme, fast).unwrap().svg,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= TOL
}

fn num(v: &Value, what: &str) -> Result<f32, String> {
    match v.as_f64() {
        Some(f) if f.is_finite() => Ok(f as f32),
        _ => Err(format!("{what} is not a finite number: {v}")),
    }
}

/// the shape a link joins, as a box
fn box_of(k: &Kind) -> Option<(f32, f32, f32, f32)> {
    match k {
        Kind::Rect { x, y, w, h, .. } | Kind::Ellipse { x, y, w, h, .. } | Kind::Diamond { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
        _ => None,
    }
}

fn inside(s: &Scene, (x1, y1, x2, y2): (f32, f32, f32, f32), what: &str) -> Result<(), String> {
    let slack = 2.0;
    if x1 < s.x0 - slack || y1 < s.y0 - slack || x2 > s.x0 + s.w + slack || y2 > s.y0 + s.h + slack {
        return Err(format!("{what} ({x1:.1},{y1:.1})-({x2:.1},{y2:.1}) is outside the canvas ({:.1},{:.1},{:.1},{:.1})", s.x0, s.y0, s.w, s.h));
    }
    Ok(())
}

fn check_scene(s: &Scene) -> Result<(), String> {
    for (i, it) in s.items.iter().enumerate() {
        let e = Scene::extent(&it.kind);
        for v in [e.0, e.1, e.2, e.3] {
            if !v.is_finite() {
                return Err(format!("item {i} ({}) has a non-finite coordinate", it.role));
            }
        }
        inside(s, e, &format!("item {i} ({})", it.role))?;
        if let Kind::Link { from, to, pts, .. } = &it.kind {
            if pts.len() < 2 {
                return Err(format!("link {i} has {} points", pts.len()));
            }
            for t in [from, to].into_iter().flatten() {
                if *t >= s.items.len() {
                    return Err(format!("link {i} joins item {t}, which does not exist"));
                }
            }
        }
        if let Kind::Text { text, w, h, size, .. } = &it.kind {
            if text.is_empty() || *w < 0.0 || *h <= 0.0 || *size <= 0.0 {
                return Err(format!("text {i} is empty or has no size"));
            }
        }
        if it.group.is_some_and(|g| g >= s.groups) {
            return Err(format!("item {i} is in a group that does not exist"));
        }
    }
    Ok(())
}

const EX_HEADS: [&str; 8] = ["arrow", "bar", "circle", "circle_outline", "triangle", "triangle_outline", "diamond", "diamond_outline"];

fn check_excalidraw(text: &str, s: &Scene) -> Result<(), String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    if v["type"] != "excalidraw" || v["version"] != 2 || !v["files"].is_object() || !v["appState"].is_object() {
        return Err("not an excalidraw file".into());
    }
    let els = v["elements"].as_array().ok_or("no elements")?;
    let mut by_id: HashMap<&str, &Value> = HashMap::new();
    for e in els {
        let id = e["id"].as_str().ok_or("element without id")?;
        if by_id.insert(id, e).is_some() {
            return Err(format!("duplicate id {id}"));
        }
        // what every element must carry
        for k in ["x", "y", "width", "height", "angle", "strokeWidth", "opacity", "seed", "version", "versionNonce"] {
            num(&e[k], &format!("{id}.{k}"))?;
        }
        for k in ["strokeColor", "backgroundColor", "fillStyle", "strokeStyle", "type"] {
            e[k].as_str().ok_or(format!("{id}.{k} is not a string"))?;
        }
        if !e["groupIds"].is_array() || !e["isDeleted"].is_boolean() || !e["locked"].is_boolean() {
            return Err(format!("{id} lacks groupIds / isDeleted / locked"));
        }
        if !["solid", "dashed", "dotted"].contains(&e["strokeStyle"].as_str().unwrap()) {
            return Err(format!("{id} has strokeStyle {}", e["strokeStyle"]));
        }
        let (x, y, w, h) = (num(&e["x"], "x")?, num(&e["y"], "y")?, num(&e["width"], "w")?, num(&e["height"], "h")?);
        if w < 0.0 || h < 0.0 {
            return Err(format!("{id} has a negative size"));
        }
        if matches!(e["type"].as_str(), Some("line" | "arrow")) {
            // the element's origin is its first point; its box is the box of its points
            let mut b = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
            for p in e["points"].as_array().ok_or(format!("{id} has no points"))? {
                let (px, py) = (x + num(&p[0], "")?, y + num(&p[1], "")?);
                b = (b.0.min(px), b.1.min(py), b.2.max(px), b.3.max(py));
            }
            if !(close(b.2 - b.0, w) && close(b.3 - b.1, h)) {
                return Err(format!("{id}: width and height are not the box of the points"));
            }
            inside(s, b, id)?;
        } else {
            inside(s, (x, y, x + w, y + h), id)?;
        }
        match e["type"].as_str().unwrap() {
            "rectangle" | "ellipse" | "diamond" => {}
            "text" => {
                for k in ["text", "originalText", "textAlign", "verticalAlign"] {
                    e[k].as_str().ok_or(format!("{id}.{k} missing"))?;
                }
                if num(&e["fontSize"], "fontSize")? <= 0.0 || num(&e["lineHeight"], "lineHeight")? <= 0.0 {
                    return Err(format!("{id} has no font size"));
                }
            }
            "line" | "arrow" => {
                let pts = e["points"].as_array().ok_or(format!("{id} has no points"))?;
                if pts.len() < 2 || num(&pts[0][0], "")? != 0.0 || num(&pts[0][1], "")? != 0.0 {
                    return Err(format!("{id}: points must start at [0, 0] and hold two or more"));
                }
                for p in pts {
                    num(&p[0], "point x")?;
                    num(&p[1], "point y")?;
                }
                for k in ["startArrowhead", "endArrowhead"] {
                    if let Some(h) = e[k].as_str() {
                        if !EX_HEADS.contains(&h) {
                            return Err(format!("{id}.{k} = {h} is not an Excalidraw arrowhead"));
                        }
                    }
                }
            }
            other => return Err(format!("{id} has type {other}")),
        }
    }
    // bindings go both ways
    for e in els {
        for b in ["startBinding", "endBinding"] {
            let Some(t) = e[b]["elementId"].as_str() else { continue };
            let target = by_id.get(t).ok_or(format!("{} binds to {t}, which does not exist", e["id"]))?;
            let listed = target["boundElements"].as_array().is_some_and(|l| l.iter().any(|x| x["id"] == e["id"] && x["type"] == "arrow"));
            if !listed {
                return Err(format!("{} binds to {t}, which does not list it", e["id"]));
            }
        }
        for b in e["boundElements"].as_array().into_iter().flatten() {
            let id = b["id"].as_str().ok_or("bound element without id")?;
            let other = by_id.get(id).ok_or(format!("{} lists {id}, which does not exist", e["id"]))?;
            let back = other["startBinding"]["elementId"] == e["id"] || other["endBinding"]["elementId"] == e["id"] || other["containerId"] == e["id"];
            if !back {
                return Err(format!("{} lists {id}, which does not point back", e["id"]));
            }
        }
    }
    // the scene, shape by shape
    for (i, it) in s.items.iter().enumerate() {
        let id = format!("i{i}");
        let Some(e) = by_id.get(id.as_str()) else {
            if matches!(&it.kind, Kind::Link { pts, .. } if pts.len() < 2) {
                continue;
            }
            return Err(format!("{id} ({}) is missing", it.role));
        };
        let (x, y, w, h) = (num(&e["x"], "x")?, num(&e["y"], "y")?, num(&e["width"], "w")?, num(&e["height"], "h")?);
        match &it.kind {
            Kind::Rect { .. } | Kind::Ellipse { .. } | Kind::Diamond { .. } => {
                let (sx, sy, sw, sh) = box_of(&it.kind).unwrap();
                let want = match &it.kind {
                    Kind::Rect { .. } => "rectangle",
                    Kind::Ellipse { .. } => "ellipse",
                    _ => "diamond",
                };
                if e["type"] != want || !(close(x, sx) && close(y, sy) && close(w, sw) && close(h, sh)) {
                    return Err(format!("{id}: {} ({x},{y},{w},{h}) is not the scene's {want} ({sx},{sy},{sw},{sh})", e["type"]));
                }
            }
            Kind::Text { x: sx, y: sy, w: sw, text, .. } => {
                if e["type"] != "text" || e["text"] != text.as_str() || !(close(x, *sx) && close(y, *sy) && close(w, *sw)) {
                    return Err(format!("{id}: text {:?} is not the scene's {text:?} at ({sx},{sy})", e["text"]));
                }
            }
            Kind::Rule { x1, y1, x2, y2, .. } => {
                let end = &e["points"][1];
                if e["type"] != "line" || !(close(x, *x1) && close(y, *y1) && close(x + num(&end[0], "")?, *x2) && close(y + num(&end[1], "")?, *y2)) {
                    return Err(format!("{id}: line is not the scene's rule"));
                }
            }
            Kind::Link { pts, .. } => {
                let got = e["points"].as_array().unwrap();
                if e["type"] != "arrow" || got.len() != pts.len() {
                    return Err(format!("{id}: arrow has {} points, the scene's link {}", got.len(), pts.len()));
                }
                for (g, p) in got.iter().zip(pts) {
                    if !(close(x + num(&g[0], "")?, p.0) && close(y + num(&g[1], "")?, p.1)) {
                        return Err(format!("{id}: arrow point differs from the scene's route"));
                    }
                }
            }
        }
        // groups
        let gids = e["groupIds"].as_array().unwrap();
        if it.group.is_some() != !gids.is_empty() {
            return Err(format!("{id}: group mismatch"));
        }
    }
    if els.len() != s.items.len() {
        return Err(format!("{} elements for {} scene items", els.len(), s.items.len()));
    }
    Ok(())
}

fn attrs_f(n: roxmltree::Node, names: &[&str]) -> Result<Vec<f32>, String> {
    names
        .iter()
        .map(|k| {
            let v = n.attribute(*k).ok_or(format!("<{}> lacks {k}", n.tag_name().name()))?;
            let f: f32 = v.parse().map_err(|_| format!("{k}=\"{v}\" is not a number"))?;
            if f.is_finite() { Ok(f) } else { Err(format!("{k} is not finite")) }
        })
        .collect()
}

fn style_of(c: roxmltree::Node) -> HashMap<String, String> {
    c.attribute("style").unwrap_or("").split(';').filter(|p| !p.is_empty()).map(|p| match p.split_once('=') {
        Some((k, v)) => (k.to_string(), v.to_string()),
        None => (p.to_string(), String::new()),
    }).collect()
}

fn check_drawio(text: &str, s: &Scene) -> Result<(), String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| format!("not XML: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "mxfile" {
        return Err("root is not mxfile".into());
    }
    let model = root.descendants().find(|n| n.has_tag_name("mxGraphModel")).ok_or("no mxGraphModel")?;
    attrs_f(model, &["dx", "dy", "pageWidth", "pageHeight"])?;
    let cells: Vec<roxmltree::Node> = model.descendants().filter(|n| n.has_tag_name("mxCell")).collect();
    let mut by_id: HashMap<&str, roxmltree::Node> = HashMap::new();
    for c in &cells {
        let id = c.attribute("id").ok_or("cell without id")?;
        if by_id.insert(id, *c).is_some() {
            return Err(format!("duplicate id {id}"));
        }
    }
    if !by_id.contains_key("0") || by_id.get("1").and_then(|c| c.attribute("parent")) != Some("0") {
        return Err("the root cells 0 and 1 are missing".into());
    }
    for c in &cells {
        let id = c.attribute("id").unwrap();
        if id == "0" {
            continue;
        }
        let parent = c.attribute("parent").ok_or(format!("{id} has no parent"))?;
        if !by_id.contains_key(parent) {
            return Err(format!("{id}: parent {parent} names no cell"));
        }
        let is_v = c.attribute("vertex") == Some("1");
        let is_e = c.attribute("edge") == Some("1");
        if id != "1" && is_v == is_e {
            return Err(format!("{id} is neither a vertex nor an edge, or both"));
        }
        for k in ["source", "target"] {
            if let Some(t) = c.attribute(k) {
                let tc = by_id.get(t).ok_or(format!("{id}: {k} {t} names no cell"))?;
                if !is_e || tc.attribute("vertex") != Some("1") {
                    return Err(format!("{id}: {k} {t} is not a vertex joined by an edge"));
                }
            }
        }
        let geo = c.children().find(|n| n.has_tag_name("mxGeometry"));
        if is_v {
            let g = geo.ok_or(format!("{id}: vertex without geometry"))?;
            let [_, _, w, h] = attrs_f(g, &["x", "y", "width", "height"])?[..] else { unreachable!() };
            if w < 0.0 || h < 0.0 {
                return Err(format!("{id}: negative size"));
            }
        }
        if is_e {
            let g = geo.ok_or(format!("{id}: edge without geometry"))?;
            if g.attribute("relative") != Some("1") {
                return Err(format!("{id}: edge geometry is not relative"));
            }
            for p in g.descendants().filter(|n| n.has_tag_name("mxPoint")) {
                attrs_f(p, &["x", "y"])?;
            }
            // an end with no terminal needs its point
            for (k, pt) in [("source", "sourcePoint"), ("target", "targetPoint")] {
                if c.attribute(k).is_none() && !g.children().any(|n| n.has_tag_name("mxPoint") && n.attribute("as") == Some(pt)) {
                    return Err(format!("{id}: no {k} and no {pt}"));
                }
            }
        }
        // numeric style values
        for (k, v) in style_of(*c) {
            if ["strokeWidth", "fontSize", "arcSize", "exitX", "exitY", "entryX", "entryY"].contains(&k.as_str()) && !v.parse::<f32>().is_ok_and(|f| f.is_finite()) {
                return Err(format!("{id}: style {k}={v}"));
            }
        }
    }
    // absolute geometry of a vertex: its own plus its groups'
    let origin = |c: roxmltree::Node| -> (f32, f32) {
        let p = c.attribute("parent").unwrap();
        if p == "1" {
            return (0.0, 0.0);
        }
        let g = by_id[p].children().find(|n| n.has_tag_name("mxGeometry")).unwrap();
        (g.attribute("x").unwrap().parse().unwrap(), g.attribute("y").unwrap().parse().unwrap())
    };
    for (i, it) in s.items.iter().enumerate() {
        let id = format!("i{i}");
        let Some(c) = by_id.get(id.as_str()) else { return Err(format!("{id} ({}) is missing", it.role)) };
        if it.group.map(|g| format!("g{g}")).as_deref().unwrap_or("1") != c.attribute("parent").unwrap() && c.attribute("edge") != Some("1") {
            return Err(format!("{id}: wrong parent"));
        }
        let geo = c.children().find(|n| n.has_tag_name("mxGeometry")).unwrap();
        let st = style_of(*c);
        match &it.kind {
            Kind::Rect { .. } | Kind::Ellipse { .. } | Kind::Diamond { .. } | Kind::Text { .. } => {
                let (ox, oy) = origin(*c);
                let g = attrs_f(geo, &["x", "y", "width", "height"])?;
                let (x, y) = (g[0] + ox, g[1] + oy);
                inside(s, (x, y, x + g[2], y + g[3]), &id)?;
                let (sx, sy, sw, sh) = match &it.kind {
                    Kind::Text { x, y, w, h, .. } => (*x, *y, *w, *h),
                    k => box_of(k).unwrap(),
                };
                if !(close(x, sx) && close(y, sy) && close(g[2], sw) && close(g[3], sh)) {
                    return Err(format!("{id} ({x},{y},{},{}) is not the scene's ({sx},{sy},{sw},{sh})", g[2], g[3]));
                }
                if let Kind::Text { text, align, bold, italic, underline, .. } = &it.kind {
                    if c.attribute("value") != Some(text.as_str()) {
                        return Err(format!("{id}: text {:?} is not {text:?}", c.attribute("value")));
                    }
                    let fs: u8 = st["fontStyle"].parse().unwrap();
                    if fs != u8::from(*bold) | (u8::from(*italic) << 1) | (u8::from(*underline) << 2) {
                        return Err(format!("{id}: fontStyle {fs}"));
                    }
                    if st["align"] != if *align == Align::Center { "center" } else { "left" } {
                        return Err(format!("{id}: align"));
                    }
                }
            }
            Kind::Rule { x1, y1, x2, y2, .. } => {
                let (ox, oy) = origin(*c);
                let g = attrs_f(geo, &["x", "y", "width", "height"])?;
                let (mx, my) = (g[0] + ox + g[2] / 2.0, g[1] + oy + g[3] / 2.0);
                let horizontal = st["direction"] == "east";
                let ok = if horizontal { close(mx - g[2] / 2.0, x1.min(*x2)) && close(my, *y1) && close(g[2], (x2 - x1).abs()) } else { close(mx, *x1) && close(my - g[3] / 2.0, y1.min(*y2)) && close(g[3], (y2 - y1).abs()) };
                if !st.contains_key("line") || !ok {
                    return Err(format!("{id}: rule is not the scene's"));
                }
            }
            Kind::Link { pts, start, end, from, to, .. } => {
                // the route: first terminal, waypoints, last terminal
                let mut got: Vec<(f32, f32)> = vec![];
                let pin = |t: Option<&str>, kx: &str, ky: &str| -> Result<Option<(f32, f32)>, String> {
                    let Some(t) = t else { return Ok(None) };
                    let tc = by_id[t];
                    let g = attrs_f(tc.children().find(|n| n.has_tag_name("mxGeometry")).unwrap(), &["x", "y", "width", "height"])?;
                    let (ox, oy) = origin(tc);
                    let (fx, fy): (f32, f32) = (st[kx].parse().unwrap(), st[ky].parse().unwrap());
                    Ok(Some((g[0] + ox + g[2] * fx, g[1] + oy + g[3] * fy)))
                };
                let point = |name: &str| -> Option<(f32, f32)> { geo.children().find(|n| n.has_tag_name("mxPoint") && n.attribute("as") == Some(name)).map(|p| (p.attribute("x").unwrap().parse().unwrap(), p.attribute("y").unwrap().parse().unwrap())) };
                got.push(pin(c.attribute("source"), "exitX", "exitY")?.or_else(|| point("sourcePoint")).ok_or("no start")?);
                for p in geo.descendants().filter(|n| n.has_tag_name("mxPoint") && n.attribute("as").is_none()) {
                    got.push((p.attribute("x").unwrap().parse().unwrap(), p.attribute("y").unwrap().parse().unwrap()));
                }
                got.push(pin(c.attribute("target"), "entryX", "entryY")?.or_else(|| point("targetPoint")).ok_or("no end")?);
                if got.len() != pts.len() || !got.iter().zip(pts).all(|(a, b)| close(a.0, b.0) && close(a.1, b.1)) {
                    return Err(format!("{id}: route {got:?} is not the scene's {pts:?}"));
                }
                let bound = |t: &Option<usize>, a: Option<&str>| a.is_some() == (t.is_some_and(|t| box_of(&s.items[t].kind).is_some()) && from != to);
                if !bound(from, c.attribute("source")) || !bound(to, c.attribute("target")) {
                    return Err(format!("{id}: terminals differ from the scene's"));
                }
                let none = |h: &eel::scene::Head| *h == eel::scene::Head::None;
                if (st["startArrow"] == "none") != none(start) || (st["endArrow"] == "none") != none(end) {
                    return Err(format!("{id}: arrowheads differ"));
                }
            }
        }
    }
    let shapes = cells.iter().filter(|c| c.attribute("id").is_some_and(|i| i.starts_with('i'))).count();
    if shapes != s.items.len() {
        return Err(format!("{shapes} cells for {} scene items", s.items.len()));
    }
    Ok(())
}

const TL_HEADS: [&str; 9] = ["arrow", "triangle", "square", "dot", "pipe", "diamond", "inverted", "bar", "none"];
const TL_COLORS: [&str; 13] = ["black", "grey", "light-violet", "violet", "blue", "light-blue", "yellow", "orange", "green", "light-green", "light-red", "red", "white"];

fn check_tldraw(text: &str, s: &Scene) -> Result<(), String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    if v["tldrawFileFormatVersion"] != 1 || v["schema"]["schemaVersion"] != 2 || !v["schema"]["sequences"]["com.tldraw.shape.geo"].is_number() {
        return Err("no file format or schema".into());
    }
    let records = v["records"].as_array().ok_or("no records")?;
    let mut by_id: HashMap<&str, &Value> = HashMap::new();
    for r in records {
        let id = r["id"].as_str().ok_or("record without id")?;
        if by_id.insert(id, r).is_some() {
            return Err(format!("duplicate id {id}"));
        }
    }
    if !by_id.contains_key("document:document") || !by_id.contains_key("page:page") {
        return Err("no document or page record".into());
    }
    let mut indexes: HashSet<(String, String)> = HashSet::new();
    for r in records {
        let id = r["id"].as_str().unwrap();
        match r["typeName"].as_str() {
            Some("shape") => {
                let parent = r["parentId"].as_str().ok_or(format!("{id} has no parent"))?;
                let p = by_id.get(parent).ok_or(format!("{id}: parent {parent} does not exist"))?;
                if parent != "page:page" && p["type"] != "group" {
                    return Err(format!("{id}: parent {parent} is neither the page nor a group"));
                }
                let idx = r["index"].as_str().ok_or(format!("{id} has no index"))?.to_string();
                if !indexes.insert((parent.to_string(), idx.clone())) {
                    return Err(format!("{id}: index {idx} is used twice under {parent}"));
                }
                num(&r["x"], &format!("{id}.x"))?;
                num(&r["y"], &format!("{id}.y"))?;
                let props = &r["props"];
                if let Some(c) = props["color"].as_str() {
                    if !TL_COLORS.contains(&c) {
                        return Err(format!("{id}: colour {c}"));
                    }
                }
                match r["type"].as_str().unwrap() {
                    "geo" => {
                        num(&props["w"], "w")?;
                        num(&props["h"], "h")?;
                        if !["rectangle", "ellipse", "diamond"].contains(&props["geo"].as_str().unwrap_or("")) || !["none", "semi", "solid", "fill"].contains(&props["fill"].as_str().unwrap_or("")) {
                            return Err(format!("{id}: geo props {props}"));
                        }
                    }
                    "text" => {
                        num(&props["w"], "w")?;
                        if props["richText"]["type"] != "doc" || !["start", "middle"].contains(&props["textAlign"].as_str().unwrap_or("")) {
                            return Err(format!("{id}: text props"));
                        }
                    }
                    "line" => {
                        let pts = props["points"].as_object().ok_or("line without points")?;
                        if pts.len() < 2 || !pts.values().all(|p| p["x"].is_number() && p["y"].is_number() && p["index"].is_string()) {
                            return Err(format!("{id}: line points"));
                        }
                    }
                    "arrow" => {
                        for k in ["arrowheadStart", "arrowheadEnd"] {
                            if !TL_HEADS.contains(&props[k].as_str().unwrap_or("?")) {
                                return Err(format!("{id}.{k} = {}", props[k]));
                            }
                        }
                        num(&props["end"]["x"], "end.x")?;
                        num(&props["end"]["y"], "end.y")?;
                    }
                    "group" => {}
                    other => return Err(format!("{id}: type {other}")),
                }
            }
            Some("binding") => {
                for k in ["fromId", "toId"] {
                    if !by_id.contains_key(r[k].as_str().unwrap_or("")) {
                        return Err(format!("{id}: {k} names no shape"));
                    }
                }
                let a = &r["props"]["normalizedAnchor"];
                for k in ["x", "y"] {
                    let f = num(&a[k], "anchor")?;
                    if !(0.0..=1.0).contains(&f) {
                        return Err(format!("{id}: anchor {k} = {f}"));
                    }
                }
            }
            Some("document" | "page") => {}
            other => return Err(format!("{id}: typeName {other:?}")),
        }
    }
    // the scene
    let origin = |r: &Value| -> (f32, f32) {
        let p = r["parentId"].as_str().unwrap();
        if p == "page:page" { (0.0, 0.0) } else { (by_id[p]["x"].as_f64().unwrap() as f32, by_id[p]["y"].as_f64().unwrap() as f32) }
    };
    for (i, it) in s.items.iter().enumerate() {
        let id = format!("shape:i{i}");
        let want_parent = it.group.map(|g| format!("shape:g{g}")).unwrap_or("page:page".into());
        match &it.kind {
            Kind::Rect { .. } | Kind::Ellipse { .. } | Kind::Diamond { .. } => {
                let r = by_id.get(id.as_str()).ok_or(format!("{id} ({}) is missing", it.role))?;
                let (ox, oy) = origin(r);
                let (x, y) = (r["x"].as_f64().unwrap() as f32 + ox, r["y"].as_f64().unwrap() as f32 + oy);
                let (w, h) = (r["props"]["w"].as_f64().unwrap() as f32, r["props"]["h"].as_f64().unwrap() as f32);
                let (sx, sy, sw, sh) = box_of(&it.kind).unwrap();
                if r["parentId"] != want_parent.as_str() || !(close(x, sx) && close(y, sy) && close(w, sw) && close(h, sh)) {
                    return Err(format!("{id} ({x},{y},{w},{h}) is not the scene's ({sx},{sy},{sw},{sh})"));
                }
                inside(s, (x, y, x + w, y + h), &id)?;
            }
            Kind::Rule { x1, y1, x2, y2, .. } => {
                let r = by_id.get(id.as_str()).ok_or(format!("{id} is missing"))?;
                let (ox, oy) = origin(r);
                let (x, y) = (r["x"].as_f64().unwrap() as f32 + ox, r["y"].as_f64().unwrap() as f32 + oy);
                let b = &r["props"]["points"]["a2"];
                if !(close(x, *x1) && close(y, *y1) && close(x + b["x"].as_f64().unwrap() as f32, *x2) && close(y + b["y"].as_f64().unwrap() as f32, *y2)) {
                    return Err(format!("{id}: rule is not the scene's"));
                }
            }
            Kind::Text { text, bold, italic, .. } => {
                let lines: Vec<&str> = text.split('\n').collect();
                for (k, l) in lines.iter().enumerate() {
                    let sid = if lines.len() == 1 { id.clone() } else { format!("{id}-{k}") };
                    let r = by_id.get(sid.as_str()).ok_or(format!("{sid} is missing"))?;
                    let content = &r["props"]["richText"]["content"][0]["content"][0];
                    if l.is_empty() {
                        continue;
                    }
                    if content["text"] != *l || content["marks"].as_array().is_some_and(|m| m.iter().any(|x| x["type"] == "bold")) != *bold || content["marks"].as_array().is_some_and(|m| m.iter().any(|x| x["type"] == "italic")) != *italic {
                        return Err(format!("{sid}: text {content} is not {l:?} (bold {bold}, italic {italic})"));
                    }
                }
            }
            Kind::Link { pts, .. } => {
                for k in 0..pts.len() - 1 {
                    let sid = format!("shape:i{i}s{k}");
                    let r = by_id.get(sid.as_str()).ok_or(format!("{sid} is missing"))?;
                    let (x, y) = (r["x"].as_f64().unwrap() as f32, r["y"].as_f64().unwrap() as f32);
                    let e = &r["props"]["end"];
                    if !(close(x, pts[k].0) && close(y, pts[k].1) && close(x + e["x"].as_f64().unwrap() as f32, pts[k + 1].0) && close(y + e["y"].as_f64().unwrap() as f32, pts[k + 1].1)) {
                        return Err(format!("{sid} is not the scene's segment"));
                    }
                }
            }
        }
    }
    Ok(())
}

// the scene against the SVG of the same layout

fn check_against_svg(kind: &str, svg: &str, s: &Scene) -> Result<(), String> {
    let doc = roxmltree::Document::parse(svg).map_err(|e| format!("svg: {e}"))?;
    let f = |n: roxmltree::Node, k: &str| -> f32 { n.attribute(k).and_then(|v| v.parse().ok()).unwrap_or(f32::NAN) };
    let vb: Vec<f32> = doc.root_element().attribute("viewBox").unwrap().split_whitespace().map(|v| v.parse().unwrap()).collect();
    // the scene's canvas is the viewBox, grown to hold what the SVG draws past it
    // (the class SVG rounds its viewBox to whole units)
    if !(s.x0 <= vb[0] + 1.0 && s.y0 <= vb[1] + 1.0 && s.x0 + s.w >= vb[0] + vb[2] - 1.0 && s.y0 + s.h >= vb[1] + vb[3] - 1.0) {
        return Err(format!("viewBox {vb:?} is not inside the scene's canvas ({},{},{},{})", s.x0, s.y0, s.w, s.h));
    }
    if (s.x0 - vb[0]).abs() > TOL || (s.y0 - vb[1]).abs() > TOL || (s.w - vb[2]).abs() > 1.0 || (s.h - vb[3]).abs() > 1.0 {
        GREW.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    // rectangles: the SVG's, but its background, are the scene's
    let mut svg_rects: Vec<(f32, f32, f32, f32)> = doc.descendants().filter(|n| n.has_tag_name("rect")).map(|n| (f(n, "x"), f(n, "y"), f(n, "width"), f(n, "height"))).filter(|r| !(close(r.0, vb[0]) && close(r.1, vb[1]) && close(r.2, vb[2]) && close(r.3, vb[3]))).collect();
    let scene_rects: Vec<(f32, f32, f32, f32)> = s.items.iter().filter_map(|i| if let Kind::Rect { x, y, w, h, .. } = &i.kind { Some((*x, *y, *w, *h)) } else { None }).collect();
    if svg_rects.len() != scene_rects.len() {
        return Err(format!("{} rectangles in the SVG, {} in the scene", svg_rects.len(), scene_rects.len()));
    }
    for r in &scene_rects {
        let at = svg_rects.iter().position(|q| close(q.0, r.0) && close(q.1, r.1) && close(q.2, r.2) && close(q.3, r.3)).ok_or(format!("the scene's rectangle {r:?} is not in the SVG"))?;
        svg_rects.swap_remove(at);
    }
    // text: the same lines
    let mut svg_lines: Vec<String> = vec![];
    for t in doc.descendants().filter(|n| n.has_tag_name("text")) {
        let spans: Vec<_> = t.children().filter(|n| n.has_tag_name("tspan")).collect();
        if spans.is_empty() {
            svg_lines.push(t.text().unwrap_or("").to_string());
        } else {
            svg_lines.extend(spans.iter().map(|n| n.text().unwrap_or("").to_string()));
        }
    }
    let mut scene_lines: Vec<String> = s.items.iter().filter_map(|i| if let Kind::Text { text, .. } = &i.kind { Some(text.split('\n').map(str::to_string).collect::<Vec<_>>()) } else { None }).flatten().collect();
    // a line that is only white space is not seen in either
    svg_lines.retain(|l| !l.trim().is_empty());
    scene_lines.retain(|l| !l.trim().is_empty());
    for l in svg_lines.iter_mut().chain(scene_lines.iter_mut()) {
        *l = l.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    svg_lines.sort();
    scene_lines.sort();
    if svg_lines != scene_lines {
        return Err(format!("text differs: svg {svg_lines:?} vs scene {scene_lines:?}"));
    }
    if kind == "state" {
        let circles = doc.descendants().filter(|n| n.has_tag_name("circle")).count();
        let ellipses = s.items.iter().filter(|i| matches!(i.kind, Kind::Ellipse { .. })).count();
        if circles != ellipses {
            return Err(format!("{circles} circles in the SVG, {ellipses} ellipses in the scene"));
        }
        let links = doc.descendants().filter(|n| n.has_tag_name("path") && n.attribute("class") == Some("e")).count();
        let scene_links = s.items.iter().filter(|i| matches!(i.kind, Kind::Link { .. })).count();
        if links != scene_links {
            return Err(format!("{links} lines in the SVG, {scene_links} links in the scene"));
        }
        // each state, start, end, fork, choice and note is a node of the SVG
        let nodes = doc.descendants().filter(|n| n.has_tag_name("g") && n.attribute("class") == Some("node")).count();
        let mine = s.items.iter().filter(|i| ["state", "start", "fork", "choice", "note"].contains(&i.role) && !matches!(i.kind, Kind::Text { .. } | Kind::Rule { .. }) && !(i.role == "note" && !matches!(i.kind, Kind::Rect { .. }))).count() + s.items.iter().filter(|i| i.role == "end" && matches!(i.kind, Kind::Ellipse { .. })).count() / 2;
        if nodes != mine {
            return Err(format!("{nodes} nodes in the SVG, {mine} in the scene"));
        }
    } else {
        // lines: every relationship and every dotted line of a note
        let paths = doc.descendants().filter(|n| n.has_tag_name("path") && n.attribute("fill") == Some("none") && n.attribute("stroke-width") == Some("2") && n.attribute("d").is_some_and(|d| d.starts_with('M') && !d.contains('h'))).count();
        let scene_links = s.items.iter().filter(|i| matches!(i.kind, Kind::Link { .. })).count();
        // arrowheads are paths too (outlined ones), so the SVG has at least as many
        if paths < scene_links {
            return Err(format!("{paths} lines in the SVG, {scene_links} links in the scene"));
        }
    }
    Ok(())
}

fn counts_class(src: &str, s: &Scene) -> Result<(), String> {
    let doc = eel::class::parse_with(src, &eel::class::Limits::NONE)?;
    let n = |role: &str, pred: fn(&Kind) -> bool| s.items.iter().filter(|i| i.role == role && pred(&i.kind)).count();
    let rect = |k: &Kind| matches!(k, Kind::Rect { .. });
    let text = |k: &Kind| matches!(k, Kind::Text { .. });
    let link = |k: &Kind| matches!(k, Kind::Link { .. });
    for (what, got, want) in [
        ("classes", n("class", rect), doc.classes.len()),
        ("dividers", s.items.iter().filter(|i| i.role == "divider").count(), doc.classes.len() * 2),
        ("interfaces", n("interface", text), doc.interfaces.len()),
        ("notes", n("note", rect), doc.notes.len()),
        ("namespaces", n("namespace", rect), doc.namespaces.len()),
        ("relations", n("relation", link), doc.relations.len()),
        ("attributes", n("attribute", text), doc.classes.iter().map(|c| c.attributes.len()).sum()),
        ("methods", n("method", text), doc.classes.iter().map(|c| c.methods.len()).sum()),
        ("annotations", n("annotation", text), doc.classes.iter().filter(|c| !c.annotations.is_empty()).count()),
    ] {
        if got != want {
            return Err(format!("{got} {what} in the scene, {want} in the diagram"));
        }
    }
    // a class whose name draws as nothing has no title text (the SVG's text lines are compared one by one elsewhere)
    if n("title", text) > doc.classes.len() {
        return Err(format!("{} class titles in the scene for {} classes", n("title", text), doc.classes.len()));
    }
    let ends: usize = doc.relations.iter().map(|r| usize::from(r.start.multiplicity.as_deref().is_some_and(|m| !m.is_empty())) + usize::from(r.end.multiplicity.as_deref().is_some_and(|m| !m.is_empty()))).sum();
    // a line too short to say which way it runs has none (the SVG drops it too; the text check above compares them)
    if n("cardinality", text) > ends {
        return Err(format!("{} cardinalities in the scene, {ends} in the diagram", n("cardinality", text)));
    }
    let labels = doc.relations.iter().filter(|r| r.label.as_deref().is_some_and(|l| !l.is_empty())).count();
    if n("label", rect) != labels {
        return Err(format!("{} labels in the scene, {labels} in the diagram", n("label", rect)));
    }
    Ok(())
}

fn run(kind: &str, name: &str) {
    let all = cases(name);
    let (mut drawn, mut problems) = (0usize, vec![]);
    let themes = ["default", "forest", "dark", "neutral"];
    for (n, (id, src)) in all.iter().enumerate() {
        let fast = n % 2 == 1;
        let theme = themes[n % themes.len()];
        let scene = match scene_of(kind, src, theme, fast) {
            Ok(s) => s,
            Err(e) => {
                problems.push(format!("{id}: scene: {e}"));
                continue;
            }
        };
        let mut check = |what: &str, r: Result<(), String>| {
            if let Err(e) = r {
                problems.push(format!("{id}: {what}: {e}"));
            }
        };
        check("scene", check_scene(&scene));
        check("svg", check_against_svg(kind, &svg_of(kind, src, theme, fast), &scene));
        if kind == "class" {
            check("model", counts_class(src, &scene));
        }
        for (f, ext) in FORMATS {
            let text = write(&scene, f);
            if text.contains("NaN") || text.contains("inf,") || text.contains("inf\"") {
                check(ext, Err("NaN or inf in the file".into()));
            }
            check(
                ext,
                match f {
                    ExportFormat::Excalidraw => check_excalidraw(&text, &scene),
                    ExportFormat::Drawio => check_drawio(&text, &scene),
                    ExportFormat::Tldraw => check_tldraw(&text, &scene),
                },
            );
        }
        drawn += 1;
    }
    eprintln!("{name}: {drawn} diagrams, 3 formats each, {} problems; {} draw past their SVG viewBox", problems.len(), GREW.swap(0, std::sync::atomic::Ordering::Relaxed));
    assert!(drawn > 300, "only {drawn} diagrams drew");
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn every_class_diagram_exports_in_all_three_formats() {
    run("class", "class");
}

#[test]
fn every_state_diagram_exports_in_all_three_formats() {
    run("state", "state");
}

fn one(kind: &str, src: &str) -> Scene {
    scene_of(kind, src, "default", false).unwrap()
}

#[test]
fn class_relationships_carry_their_own_arrowheads() {
    use eel::scene::Head;
    let s = one("class", "classDiagram\n A <|-- B\n C *-- D\n E o-- F\n G ..> H\n I ..|> J\n K ()-- L\n M -- N\n");
    let heads: Vec<(Head, Head, bool)> = s
        .items
        .iter()
        .filter_map(|i| match &i.kind {
            Kind::Link { start, end, dash, .. } if i.role == "relation" => Some((*start, *end, *dash == eel::scene::Dash::Dotted)),
            _ => None,
        })
        .collect();
    assert_eq!(
        heads,
        [
            (Head::Hollow, Head::None, false),
            (Head::Diamond, Head::None, false),
            (Head::DiamondOpen, Head::None, false),
            (Head::None, Head::Filled, true),
            (Head::None, Head::Hollow, true),
            (Head::Circle, Head::None, false),
            (Head::None, Head::None, false),
        ]
    );
    // and in the files
    let ex: Value = serde_json::from_str(&write(&s, ExportFormat::Excalidraw)).unwrap();
    let ends: Vec<(String, String)> = ex["elements"].as_array().unwrap().iter().filter(|e| e["type"] == "arrow").map(|e| (e["startArrowhead"].as_str().unwrap_or("-").to_string(), e["endArrowhead"].as_str().unwrap_or("-").to_string())).collect();
    assert_eq!(ends[0].0, "triangle_outline");
    assert_eq!(ends[1].0, "diamond");
    assert_eq!(ends[2].0, "diamond_outline");
    assert_eq!(ends[3].1, "triangle");
    assert_eq!(ends[5].0, "circle_outline");
    let dx = write(&s, ExportFormat::Drawio);
    assert!(dx.contains("startArrow=block;startFill=0") && dx.contains("startArrow=diamond;startFill=1") && dx.contains("startArrow=diamond;startFill=0") && dx.contains("endArrow=block;endFill=1") && dx.contains("startArrow=oval"));
}

#[test]
fn a_class_box_is_a_group_of_rectangle_dividers_and_one_text_per_row() {
    let s = one("class", "classDiagram\n class Duck {\n <<abstract>>\n +int age\n +swim()*\n +fly()$\n }\n");
    let g = s.items[0].group.unwrap();
    let roles: Vec<&str> = s.items.iter().filter(|i| i.group == Some(g)).map(|i| i.role).collect();
    assert_eq!(roles, ["class", "divider", "divider", "annotation", "title", "attribute", "method", "method"]);
    // the rows keep their style: abstract italic, static underlined
    let styles: Vec<(bool, bool)> = s.items.iter().filter_map(|i| if let Kind::Text { italic, underline, .. } = &i.kind { Some((*italic, *underline)) } else { None }).collect();
    assert!(styles.contains(&(true, false)) && styles.contains(&(false, true)));
}

#[test]
fn state_markers_and_composites_are_shapes_of_their_own() {
    let s = one("state", "stateDiagram-v2\n [*] --> A\n state c <<choice>>\n state f <<fork>>\n A --> c\n c --> f\n f --> B\n state Comp {\n  [*] --> X\n  --\n  [*] --> Y\n }\n B --> Comp\n Comp --> [*]\n");
    let n = |role: &str| s.items.iter().filter(|i| i.role == role).count();
    assert_eq!(n("choice"), 1);
    assert_eq!(n("fork"), 1);
    assert!(n("start") >= 3 && n("end") == 2, "start {} end {}", n("start"), n("end"));
    assert_eq!(n("composite"), 2, "outer and body");
    assert_eq!(n("composite-title"), 1);
    assert_eq!(n("region-divider"), 1);
    assert!(s.items.iter().any(|i| i.role == "choice" && matches!(i.kind, Kind::Diamond { .. })));
    // a transition into the composite state is joined to it
    let comp = s.items.iter().position(|i| i.role == "composite" && matches!(i.kind, Kind::Rect { .. })).unwrap();
    assert!(s.items.iter().any(|i| matches!(&i.kind, Kind::Link { to: Some(t), .. } if *t == comp)));
}

#[test]
fn drawio_text_with_markup_characters_survives() {
    let s = one("class", "classDiagram\n class List~T~ {\n +get(int i) T\n }\n A --> B : \"a < b & c\"\n");
    let dx = write(&s, ExportFormat::Drawio);
    assert!(roxmltree::Document::parse(&dx).is_ok());
    let doc = roxmltree::Document::parse(&dx).unwrap();
    assert!(doc.descendants().any(|n| n.attribute("value").is_some_and(|v| v.contains("List<T>"))));
    assert!(doc.descendants().any(|n| n.attribute("value").is_some_and(|v| v.contains("a < b & c"))));
}

#[test]
fn the_command_line_writes_all_three_formats_for_both_diagrams() {
    let dir = std::env::temp_dir().join(format!("eel-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, src) in [("c", "classDiagram\n A <|-- B : x\n B : +int n\n"), ("s", "stateDiagram-v2\n [*] --> A\n A --> B : go\n B --> [*]\n")] {
        let input = dir.join(format!("{name}.mmd"));
        std::fs::write(&input, src).unwrap();
        for ext in ["excalidraw", "drawio", "tldr", "svg", "png"] {
            let out = dir.join(format!("{name}.{ext}"));
            let r = std::process::Command::new(env!("CARGO_BIN_EXE_eel")).arg(&input).arg("-o").arg(&out).output().unwrap();
            assert!(r.status.success(), "{name}.{ext}: {}", String::from_utf8_lossy(&r.stderr));
            let bytes = std::fs::read(&out).unwrap();
            assert!(!bytes.is_empty());
            match ext {
                "excalidraw" | "tldr" => assert!(serde_json::from_slice::<Value>(&bytes).is_ok(), "{name}.{ext} is not JSON"),
                "drawio" => assert!(roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).is_ok()),
                _ => {}
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn awkward_diagrams_export_cleanly() {
    let mut cases: Vec<(&str, String)> = vec![
        ("class", "classDiagram\n A\n".into()),
        ("class", "classDiagram\n A --> A\n A : +x\n".into()),
        ("class", "classDiagram\n class A {\n }\n".into()),
        ("state", "stateDiagram-v2\n [*] --> [*]\n".into()),
        ("state", "stateDiagram-v2\n A --> A : loop\n".into()),
        ("state", "stateDiagram-v2\n state A {\n state B {\n state C {\n [*] --> D\n }\n }\n }\n [*] --> A\n".into()),
    ];
    let mut big = String::from("classDiagram\n");
    for i in 0..300 {
        big += &format!("  C{i} <|-- C{} : r{i}\n  C{i} : +f{i}() int\n", i + 1);
    }
    cases.push(("class", big));
    let mut chain = String::from("stateDiagram-v2\n [*] --> S0\n");
    for i in 0..300 {
        chain += &format!("  S{i} --> S{} : t{i}\n", i + 1);
    }
    cases.push(("state", chain));
    let mut deep = String::from("stateDiagram-v2\n");
    for i in 0..25 {
        deep += &format!("{}state L{i} {{\n", " ".repeat(i));
    }
    deep += " [*] --> X\n";
    for _ in 0..25 {
        deep += "}\n";
    }
    cases.push(("state", deep));
    cases.push(("class", "classDiagram\n class `Wide Name With Spaces <&>` {\n +a_very_long_member_name_that_goes_on_and_on(int a, int b) : Map~String, List~int~~\n }\n".into()));
    for (kind, src) in &cases {
        let s = scene_of(kind, src, "dark", true).unwrap_or_else(|e| panic!("{kind}: {e}\n{src}"));
        check_scene(&s).unwrap();
        for (f, ext) in FORMATS {
            let text = write(&s, f);
            let r = match f {
                ExportFormat::Excalidraw => check_excalidraw(&text, &s),
                ExportFormat::Drawio => check_drawio(&text, &s),
                ExportFormat::Tldraw => check_tldraw(&text, &s),
            };
            r.unwrap_or_else(|e| panic!("{kind} {ext}: {e}\n{}", &src[..src.len().min(200)]));
        }
    }
}
