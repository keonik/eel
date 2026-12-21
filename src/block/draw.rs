//! Block diagrams end to end: Mermaid text -> model -> grid layout -> SVG.
//!
//! Follows what Mermaid 13 draws: blocks in a grid whose cells are as wide as the widest block and
//! as tall as the tallest, the flowchart shapes (square, round, circle, diamond, hexagon, stadium,
//! subroutine, cylinder, lean and trapezoid shapes, double circle, odd), block arrows, composites as
//! tinted frames around their children, and edges as straight lines between block outlines with
//! Mermaid's arrowheads and label tags.

use std::collections::HashMap;
use std::fmt::Write;

use serde_json::Value;

use super::layout::{G, place_grid, size_grid};
use super::model::{Block, Document};
use super::{Limits, parse_with};
use crate::flowdraw::Style;
use crate::look::{Look, mix};
use crate::sankey::util::{MAX_LEN, Tm, config_section, esc, js_num, length, n2, plain};
use crate::text::Metrics;

const FONT: f32 = 16.0;
/// the height of a line of text at 16 px
const LH: f64 = 16.1;
/// the baseline of a line below its centre
const BASE: f64 = 4.62;
const MARGIN: f64 = 10.0;
const MAX_SIDE: f64 = 2.0e7;
const MAX_SIZINGS: usize = 16;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out or changes
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    Rect,
    Round,
    Stadium,
    Subroutine,
    Cylinder,
    Circle,
    DoubleCircle,
    Diamond,
    Hexagon,
    Odd,
    LeanRight,
    LeanLeft,
    Trapezoid,
    InvTrapezoid,
    Arrow,
    Composite,
}

fn shape_of(t: &str) -> Shape {
    match t {
        "round" => Shape::Round,
        "stadium" => Shape::Stadium,
        "subroutine" => Shape::Subroutine,
        "cylinder" => Shape::Cylinder,
        "circle" => Shape::Circle,
        "doublecircle" => Shape::DoubleCircle,
        "diamond" => Shape::Diamond,
        "hexagon" => Shape::Hexagon,
        "rect_left_inv_arrow" => Shape::Odd,
        "lean_right" => Shape::LeanRight,
        "lean_left" => Shape::LeanLeft,
        "trapezoid" => Shape::Trapezoid,
        "inv_trapezoid" => Shape::InvTrapezoid,
        "block_arrow" => Shape::Arrow,
        "composite" => Shape::Composite,
        _ => Shape::Rect,
    }
}

#[derive(Clone, Debug)]
enum Outline {
    Rect { w: f64, h: f64, rx: f64 },
    Ellipse { r: f64 },
    Poly(Vec<(f64, f64)>),
    Cyl { w: f64, h: f64, ry: f64 },
}

/// the sides of a block arrow, from its written directions
fn arrow_key(dirs: &[String]) -> [bool; 4] {
    // right, left, up, down
    let mut s = [false; 4];
    for d in dirs {
        match d.as_str() {
            "x" => {
                s[0] = true;
                s[1] = true;
            }
            "y" => {
                s[2] = true;
                s[3] = true;
            }
            "right" => s[0] = true,
            "left" => s[1] = true,
            "up" => s[2] = true,
            "down" => s[3] = true,
            _ => {}
        }
    }
    s
}

/// Mermaid's block arrow polygon for the written directions; `w` wide, `h` tall, in a box whose
/// bottom left is the origin and y grows upward (negative)
fn arrow_points(sides: [bool; 4], h: f64, mid: f64, pad: f64, w: f64) -> Vec<(f64, f64)> {
    let [r, l, u, d] = sides;
    let p = |x: f64, y: f64| (x, y);
    match (r, l, u, d) {
        (true, true, true, true) => vec![
            p(0.0, 0.0), p(mid, 0.0), p(w / 2.0, 2.0 * pad), p(w - mid, 0.0), p(w, 0.0), p(w, -h / 3.0), p(w + 2.0 * pad, -h / 2.0), p(w, -2.0 * h / 3.0), p(w, -h), p(w - mid, -h), p(w / 2.0, -h - 2.0 * pad), p(mid, -h), p(0.0, -h), p(0.0, -2.0 * h / 3.0), p(-2.0 * pad, -h / 2.0), p(0.0, -h / 3.0),
        ],
        (true, true, true, false) => vec![p(mid, 0.0), p(w - mid, 0.0), p(w, -h / 2.0), p(w - mid, -h), p(mid, -h), p(0.0, -h / 2.0)],
        (true, true, false, true) => vec![p(0.0, 0.0), p(mid, -h), p(w - mid, -h), p(w, 0.0)],
        (true, false, true, true) => vec![p(0.0, 0.0), p(w, -mid), p(w, -h + mid), p(0.0, -h)],
        (false, true, true, true) => vec![p(w, 0.0), p(0.0, -mid), p(0.0, -h + mid), p(w, -h)],
        (true, true, false, false) => vec![p(mid, 0.0), p(mid, -pad), p(w - mid, -pad), p(w - mid, 0.0), p(w, -h / 2.0), p(w - mid, -h), p(w - mid, -h + pad), p(mid, -h + pad), p(mid, -h), p(0.0, -h / 2.0)],
        (false, false, true, true) => vec![p(w / 2.0, 0.0), p(0.0, -pad), p(mid, -pad), p(mid, -h + pad), p(0.0, -h + pad), p(w / 2.0, -h), p(w, -h + pad), p(w - mid, -h + pad), p(w - mid, -pad), p(w, -pad)],
        (true, false, true, false) => vec![p(0.0, 0.0), p(w, -mid), p(0.0, -h)],
        (true, false, false, true) => vec![p(0.0, 0.0), p(w, 0.0), p(0.0, -h)],
        (false, true, true, false) => vec![p(w, 0.0), p(0.0, -mid), p(w, -h)],
        (false, true, false, true) => vec![p(w, 0.0), p(0.0, 0.0), p(w, -h)],
        (true, false, false, false) => vec![p(mid, -pad), p(mid, -pad), p(w - mid, -pad), p(w - mid, 0.0), p(w, -h / 2.0), p(w - mid, -h), p(w - mid, -h + pad), p(mid, -h + pad), p(mid, -h + pad)],
        (false, true, false, false) => vec![p(mid, 0.0), p(mid, -pad), p(w - mid, -pad), p(w - mid, -h + pad), p(mid, -h + pad), p(mid, -h), p(0.0, -h / 2.0)],
        (false, false, true, false) => vec![p(mid, -pad), p(mid, -h + pad), p(0.0, -h + pad), p(w / 2.0, -h), p(w, -h + pad), p(w - mid, -h + pad), p(w - mid, -pad)],
        (false, false, false, true) => vec![p(w / 2.0, 0.0), p(0.0, -pad), p(mid, -pad), p(mid, -h + pad), p(w - mid, -h + pad), p(w - mid, -pad), p(w, -pad)],
        (false, false, false, false) => vec![p(0.0, 0.0)],
    }
}

struct Item<'a> {
    g: usize,
    block: &'a Block,
    /// for a space: the cell index
    space: bool,
    shape: Shape,
    /// natural size and the label's lines and size
    nat_w: f64,
    nat_h: f64,
    dy: f64,
    lines: Vec<String>,
    th: f64,
    cx: f64,
    cy: f64,
    outline: Option<Outline>,
    label: (f64, f64),
}

fn rect(w: f64, h: f64, rx: f64) -> Outline {
    Outline::Rect { w, h, rx: rx.min(w / 2.0).min(h / 2.0).max(0.0) }
}

/// where a ray from the origin along (dx, dy) leaves the outline
fn clip(o: &Outline, dx: f64, dy: f64) -> (f64, f64) {
    let len = dx.hypot(dy);
    if len == 0.0 {
        return (0.0, 0.0);
    }
    let (ux, uy) = (dx / len, dy / len);
    let t = match o {
        Outline::Rect { w, h, .. } | Outline::Cyl { w, h, .. } => {
            let tx = if ux.abs() > 1e-12 { (w / 2.0) / ux.abs() } else { f64::INFINITY };
            let ty = if uy.abs() > 1e-12 { (h / 2.0) / uy.abs() } else { f64::INFINITY };
            tx.min(ty)
        }
        Outline::Ellipse { r } => *r,
        Outline::Poly(pts) => {
            let mut best = f64::INFINITY;
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                // solve origin + t*u = a + s*(b-a)
                let (ex, ey) = (b.0 - a.0, b.1 - a.1);
                let det = ux * (-ey) - uy * (-ex);
                if det.abs() < 1e-12 {
                    continue;
                }
                let t = (a.0 * (-ey) - a.1 * (-ex)) / det;
                let s = (ux * a.1 - uy * a.0) / det;
                if t >= 0.0 && (-1e-9..=1.0 + 1e-9).contains(&s) && t < best {
                    best = t;
                }
            }
            if best.is_finite() { best } else { 0.0 }
        }
    };
    (ux * t, uy * t)
}

struct Cfg {
    padding: f64,
}

fn read_config(src: &str, notes: &mut Vec<String>) -> Cfg {
    let mut c = Cfg { padding: 8.0 };
    let s = config_section(src, "block");
    if let Some(v) = s.get("padding") {
        match v {
            Value::Number(_) => match length(v, 0.0) {
                Some(n) => c.padding = n.min(1000.0),
                None => notes.push(format!("block.padding is {v}, not a finite number of 0 or more; using 8")),
            },
            _ => notes.push(format!("block.padding is {v}, not a finite number of 0 or more; using 8")),
        }
    }
    let _ = MAX_LEN;
    c
}

pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_with(src, &Limits::NONE)?;
    let mut notes = Vec::new();
    let cfg = read_config(src, &mut notes);
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics, FONT);
    let t1 = crate::clock::Instant::now();
    let pad = cfg.padding;

    let mut g: Vec<G> = vec![G { space: false, span: 1.0, columns: Some(doc.columns), band: 0.0, kids: Vec::new(), w: 0.0, h: 0.0, x: 0.0, y: 0.0 }];
    let mut items: Vec<Item> = Vec::new();
    let mut stack: Vec<(&Block, usize)> = doc.blocks.iter().rev().map(|b| (b, 0usize)).collect();
    while let Some((b, parent)) = stack.pop() {
        if b.r#type == "space" {
            for _ in 0..(b.cells.unwrap_or(1.0).max(0.0) as usize) {
                let gi = g.len();
                g.push(G { space: true, span: 1.0, columns: None, band: 0.0, kids: Vec::new(), w: 0.0, h: 0.0, x: 0.0, y: 0.0 });
                g[parent].kids.push(gi);
                items.push(Item { g: gi, block: b, space: true, shape: Shape::Rect, nat_w: 0.0, nat_h: 0.0, dy: 0.0, lines: Vec::new(), th: 0.0, cx: 0.0, cy: 0.0, outline: None, label: (0.0, 0.0) });
            }
            continue;
        }
        let shape = shape_of(b.r#type);
        let text = plain(if b.markdown && b.label.len() >= 2 { &b.label[1..b.label.len() - 1] } else { &b.label }).into_owned();
        let has_label = !(shape == Shape::Composite && b.label.is_empty());
        let lines: Vec<String> = if has_label { text.split('\n').map(str::to_string).collect() } else { Vec::new() };
        let tw = lines.iter().map(|l| tm.w(l) as f64).fold(0.0, f64::max);
        let th = lines.len() as f64 * LH;
        let (nw, nh, dy, band) = natural(shape, tw, th, pad, &b.directions.clone().unwrap_or_default());
        let gi = g.len();
        g.push(G { space: false, span: b.span, columns: b.columns, band, kids: Vec::new(), w: nw, h: nh, x: 0.0, y: 0.0 });
        g[parent].kids.push(gi);
        items.push(Item { g: gi, block: b, space: false, shape, nat_w: nw, nat_h: nh, dy, lines, th, cx: 0.0, cy: 0.0, outline: None, label: (0.0, 0.0) });
        for c in b.children.iter().rev() {
            stack.push((c, gi));
        }
    }
    size_grid(&mut g, 0, pad, MAX_SIZINGS);
    place_grid(&mut g, 0, pad);
    if g[0].w > MAX_SIDE || g[0].h > MAX_SIDE || !g[0].w.is_finite() || !g[0].h.is_finite() {
        return Err("The diagram is too large to draw.".into());
    }

    let mut by_id: HashMap<&str, usize> = HashMap::new();
    for i in 0..items.len() {
        let gn = &g[items[i].g];
        let (cx, cy, cw, ch) = (gn.x, gn.y, gn.w, gn.h);
        items[i].cx = cx;
        items[i].cy = cy;
        if items[i].space {
            continue;
        }
        let block: &Block = items[i].block;
        by_id.entry(block.id.as_str()).or_insert(i);
        let (outline, label) = outline_of(&items[i], cw, ch, pad);
        items[i].outline = Some(outline);
        items[i].label = label;
    }

    struct E {
        pts: Vec<(f64, f64)>,
        mid: (f64, f64),
        lp: bool,
        label: Option<(Vec<String>, f64, f64)>,
    }
    let mut edges: Vec<(usize, E)> = Vec::new();
    for (ei, e) in doc.edges.iter().enumerate() {
        let (Some(&ai), Some(&bi)) = (by_id.get(e.start.as_str()), by_id.get(e.end.as_str())) else { continue };
        let (a, b) = (&items[ai], &items[bi]);
        let (oa, ob) = (a.outline.as_ref().unwrap(), b.outline.as_ref().unwrap());
        let (pts, mid, lp) = if ai == bi {
            let ang = 30f64.to_radians();
            let (u1x, u1y) = (ang.sin(), -ang.cos());
            let (u2x, u2y) = (ang.cos(), -ang.sin());
            let c1 = clip(oa, u1x, u1y);
            let c2 = clip(oa, u2x, u2y);
            let s = (a.cx + c1.0, a.cy + c1.1);
            let t = (a.cx + c2.0, a.cy + c2.1);
            let k1 = (s.0 + 24.0 * u1x, s.1 + 24.0 * u1y);
            let k2 = (t.0 + 24.0 * u2x, t.1 + 24.0 * u2y);
            let mid = (0.125 * (s.0 + t.0) + 0.375 * (k1.0 + k2.0), 0.125 * (s.1 + t.1) + 0.375 * (k1.1 + k2.1));
            (vec![s, k1, k2, t], mid, true)
        } else {
            let (mut dx, mut dy) = (b.cx - a.cx, b.cy - a.cy);
            let same = dx == 0.0 && dy == 0.0;
            if same {
                dx = 0.0;
                dy = 1.0;
            }
            let c1 = clip(oa, dx, dy);
            let c2 = if same { clip(ob, dx, dy) } else { clip(ob, -dx, -dy) };
            let s = (a.cx + c1.0, a.cy + c1.1);
            let t = (b.cx + c2.0, b.cy + c2.1);
            let mut mid = ((a.cx + b.cx) / 2.0, (a.cy + b.cy) / 2.0);
            let proj = |p: (f64, f64)| (p.0 - a.cx) * dx + (p.1 - a.cy) * dy;
            let (ls, lm, lt) = (proj(s), proj(mid), proj(t));
            if !(ls.min(lt) <= lm && lm <= ls.max(lt)) {
                mid = ((s.0 + t.0) / 2.0, (s.1 + t.1) / 2.0);
            }
            (vec![s, t], mid, false)
        };
        let label = if e.label.is_empty() {
            None
        } else {
            let t = plain(if e.markdown && e.label.len() >= 2 { &e.label[1..e.label.len() - 1] } else { &e.label }).into_owned();
            let lines: Vec<String> = t.split('\n').map(str::to_string).collect();
            if lines.iter().all(|l| l.trim().is_empty()) {
                None
            } else {
                let w = lines.iter().map(|l| tm.w(l) as f64).fold(0.0, f64::max) + 8.0;
                let h = lines.len() as f64 * LH + 8.0;
                Some((lines, w, h))
            }
        };
        edges.push((ei, E { pts, mid, lp, label }));
    }

    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut grow = |a: f64, b: f64, c: f64, d: f64| {
        x0 = x0.min(a);
        y0 = y0.min(b);
        x1 = x1.max(c);
        y1 = y1.max(d);
    };
    for it in &items {
        let Some(o) = &it.outline else { continue };
        let (hw, hh) = match o {
            Outline::Rect { w, h, .. } | Outline::Cyl { w, h, .. } => (w / 2.0, h / 2.0),
            Outline::Ellipse { r } => (*r, *r),
            Outline::Poly(p) => (p.iter().map(|q| q.0.abs()).fold(0.0, f64::max), p.iter().map(|q| q.1.abs()).fold(0.0, f64::max)),
        };
        grow(it.cx - hw, it.cy - hh, it.cx + hw, it.cy + hh);
        let w = it.lines.iter().map(|l| tm.w(l) as f64).fold(0.0, f64::max);
        grow(it.cx + it.label.0 - w / 2.0, it.cy + it.label.1 - it.th / 2.0, it.cx + it.label.0 + w / 2.0, it.cy + it.label.1 + it.th / 2.0);
    }
    for (_, e) in &edges {
        for p in &e.pts {
            grow(p.0, p.1, p.0, p.1);
        }
        if e.lp {
            grow(e.mid.0, e.mid.1, e.mid.0, e.mid.1);
        }
        if let Some((_, w, h)) = &e.label {
            grow(e.mid.0 - w / 2.0, e.mid.1 - h / 2.0, e.mid.0 + w / 2.0, e.mid.1 + h / 2.0);
        }
    }
    if !x0.is_finite() {
        (x0, y0, x1, y1) = (0.0, 0.0, 0.0, 0.0);
    }
    // arrowheads and strokes stick out a little
    let (vx, vy, vw, vh) = (x0 - MARGIN - 6.0, y0 - MARGIN - 6.0, x1 - x0 + 2.0 * (MARGIN + 6.0), y1 - y0 + 2.0 * (MARGIN + 6.0));

    let mut o = String::with_capacity(512 + items.len() * 220 + edges.len() * 300);
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"");
    for (k, v) in [vx, vy, vw, vh].into_iter().enumerate() {
        if k > 0 {
            o.push(' ');
        }
        n2(&mut o, v);
    }
    o.push_str("\" width=\"");
    n2(&mut o, vw);
    o.push_str("\" height=\"");
    n2(&mut o, vh);
    let _ = write!(o, "\" font-family=\"{}\" font-size=\"{FONT}\" role=\"img\" aria-roledescription=\"block\" stroke-width=\"2\">", look.font);
    let _ = write!(o, "<rect x=\"");
    n2(&mut o, vx);
    o.push_str("\" y=\"");
    n2(&mut o, vy);
    o.push_str("\" width=\"");
    n2(&mut o, vw);
    o.push_str("\" height=\"");
    n2(&mut o, vh);
    let _ = write!(o, "\" fill=\"{}\" stroke=\"none\"/>", look.bg);

    let class_defs: HashMap<&str, Vec<String>> = doc.class_defs.iter().map(|c| (c.id.as_str(), c.styles.iter().chain(&c.text_styles).cloned().collect())).collect();
    let mut skipped = 0;
    for it in &items {
        let Some(outline) = &it.outline else { continue };
        let b = it.block;
        let (fill, stroke) = if it.shape == Shape::Composite {
            let s = look.series(b.color_index.unwrap_or(0));
            (mix(&s, &look.bg, if look.dark { 0.2 } else { 0.12 }), s)
        } else {
            (look.node_fill.clone(), look.node_stroke.clone())
        };
        let mut st = Style::default();
        let mut lines: Vec<String> = Vec::new();
        for c in &b.classes {
            if let Some(d) = class_defs.get(c.as_str()) {
                lines.extend(d.iter().flat_map(|s| s.split(',').map(str::to_string)).collect::<Vec<_>>());
            }
        }
        lines.extend(b.styles.iter().cloned());
        skipped += st.apply(&lines);
        let fill = st.fill.clone().unwrap_or(fill);
        let stroke = st.stroke.clone().unwrap_or(stroke);
        let sw = st.stroke_width.clone();
        let text_color = st.color.clone().unwrap_or_else(|| match (&st.fill, it.shape) {
            (Some(f), _) if crate::look::parse_color(f).is_some() => look.on(&crate::look::parse_color(f).unwrap_or_default()),
            (_, Shape::Composite) => look.text.clone(),
            _ => look.node_text.clone(),
        });
        let attrs = {
            let mut a = format!(" fill=\"{fill}\" stroke=\"{stroke}\"");
            if let Some(w) = &sw {
                let _ = write!(a, " stroke-width=\"{w}\"");
            }
            if let Some(d) = &st.dash {
                let _ = write!(a, " stroke-dasharray=\"{d}\"");
            }
            a
        };
        let _ = write!(o, "<g transform=\"translate(");
        n2(&mut o, it.cx);
        o.push(',');
        n2(&mut o, it.cy);
        o.push_str(")\">");
        match outline {
            Outline::Rect { w, h, rx } => {
                o.push_str("<rect x=\"");
                n2(&mut o, -w / 2.0);
                o.push_str("\" y=\"");
                n2(&mut o, -h / 2.0);
                o.push_str("\" width=\"");
                n2(&mut o, *w);
                o.push_str("\" height=\"");
                n2(&mut o, *h);
                if *rx > 0.0 {
                    o.push_str("\" rx=\"");
                    n2(&mut o, *rx);
                }
                let _ = write!(o, "\"{attrs}/>");
                if it.shape == Shape::Subroutine {
                    let x = w / 2.0 - 8.0;
                    let _ = write!(o, "<path d=\"M{},{}L{},{}M{},{}L{},{}\" fill=\"none\" stroke=\"{stroke}\"/>", js_num((-x * 100.0).round() / 100.0), js_num((-h / 2.0 * 100.0).round() / 100.0), js_num((-x * 100.0).round() / 100.0), js_num((h / 2.0 * 100.0).round() / 100.0), js_num((x * 100.0).round() / 100.0), js_num((-h / 2.0 * 100.0).round() / 100.0), js_num((x * 100.0).round() / 100.0), js_num((h / 2.0 * 100.0).round() / 100.0));
                }
            }
            Outline::Ellipse { r } => {
                o.push_str("<circle r=\"");
                n2(&mut o, *r);
                let _ = write!(o, "\"{attrs}/>");
                if it.shape == Shape::DoubleCircle {
                    o.push_str("<circle r=\"");
                    n2(&mut o, (r - 16.6).max(0.0));
                    let _ = write!(o, "\" fill=\"none\" stroke=\"{stroke}\"/>");
                }
            }
            Outline::Poly(pts) => {
                o.push_str("<polygon points=\"");
                for (k, p) in pts.iter().enumerate() {
                    if k > 0 {
                        o.push(' ');
                    }
                    n2(&mut o, p.0);
                    o.push(',');
                    n2(&mut o, p.1);
                }
                let _ = write!(o, "\"{attrs}/>");
            }
            Outline::Cyl { w, h, ry } => {
                let (rx, top) = (w / 2.0, h / 2.0 - ry);
                let _ = write!(o, "<path d=\"M{x},{t}A{rx},{ry} 0 0,1 {rx},{t}L{rx},{b}A{rx},{ry} 0 0,1 {x},{b}Z\"{attrs}/>", x = js_num((-rx * 100.0).round() / 100.0), t = js_num((-top * 100.0).round() / 100.0), rx = js_num((rx * 100.0).round() / 100.0), ry = js_num((ry * 100.0).round() / 100.0), b = js_num((top * 100.0).round() / 100.0));
                let _ = write!(o, "<path d=\"M{x},{t}A{rx},{ry} 0 0,0 {rx},{t}\" fill=\"none\" stroke=\"{stroke}\"/>", x = js_num((-rx * 100.0).round() / 100.0), t = js_num((-top * 100.0).round() / 100.0), rx = js_num((rx * 100.0).round() / 100.0), ry = js_num((ry * 100.0).round() / 100.0));
            }
        }
        // label
        let n = it.lines.len();
        for (k, line) in it.lines.iter().enumerate() {
            let cy = it.label.1 - (n as f64 * LH) / 2.0 + (k as f64 + 0.5) * LH;
            o.push_str("<text x=\"");
            n2(&mut o, it.label.0);
            o.push_str("\" y=\"");
            n2(&mut o, cy + BASE + (it.dy - it.dy));
            let _ = write!(o, "\" text-anchor=\"middle\" fill=\"{text_color}\" stroke=\"none\">");
            esc(line, &mut o);
            o.push_str("</text>");
        }
        o.push_str("</g>");
    }
    if skipped > 0 {
        notes.push(format!("{skipped} entries in style and classDef lines are not drawn (fill, stroke, stroke-width, color and stroke-dasharray are)"));
    }

    // edges over the blocks
    for (ei, e) in &edges {
        let de = &doc.edges[*ei];
        let thick = de.thickness == "thick";
        let sw = if thick { 3.5 } else { 2.0 };
        let (mut pts, lp) = (e.pts.clone(), e.lp);
        // the line stops where an arrowhead begins
        let shorten = |from: (f64, f64), to: (f64, f64), by: f64| -> (f64, f64) {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let len = dx.hypot(dy);
            if len < 1e-9 || len <= by {
                return to;
            }
            (to.0 - dx / len * by, to.1 - dy / len * by)
        };
        let last = pts.len() - 1;
        let tip_end = pts[last];
        let dir_end = (pts[last].0 - pts[last - 1].0, pts[last].1 - pts[last - 1].1);
        let tip_start = pts[0];
        let dir_start = (pts[0].0 - pts[1].0, pts[0].1 - pts[1].1);
        let by = |kind: &str| match kind {
            "arrow_point" => 9.5,
            "arrow_circle" | "arrow_cross" => 6.0,
            _ => 0.0,
        };
        let eb = by(de.arrow_type_end);
        let sb = by(de.arrow_type_start);
        if eb > 0.0 {
            pts[last] = shorten(pts[last - 1], pts[last], eb);
        }
        if sb > 0.0 {
            pts[0] = shorten(pts[1], pts[0], sb);
        }
        let dash = if de.pattern == "dotted" { " stroke-dasharray=\"2\" stroke-linecap=\"butt\"" } else { " stroke-linecap=\"round\"" };
        o.push_str("<path d=\"M");
        n2(&mut o, pts[0].0);
        o.push(',');
        n2(&mut o, pts[0].1);
        if lp {
            o.push('C');
            for (k, p) in pts[1..].iter().enumerate() {
                if k > 0 {
                    o.push(' ');
                }
                n2(&mut o, p.0);
                o.push(',');
                n2(&mut o, p.1);
            }
        } else {
            o.push('L');
            n2(&mut o, pts[last].0);
            o.push(',');
            n2(&mut o, pts[last].1);
        }
        let _ = write!(o, "\" fill=\"none\" stroke=\"{}\" stroke-width=\"{sw}\"{dash}/>", look.line);
        for (kind, tip, dir) in [(de.arrow_type_end, tip_end, dir_end), (de.arrow_type_start, tip_start, dir_start)] {
            let len = dir.0.hypot(dir.1);
            if len < 1e-9 {
                continue;
            }
            let (ux, uy) = (dir.0 / len, dir.1 / len);
            let (nx, ny) = (-uy, ux);
            match kind {
                "arrow_point" => {
                    let b = (tip.0 - ux * 10.5, tip.1 - uy * 10.5);
                    let _ = write!(o, "<path d=\"M{},{}L{},{}L{},{}Z\" fill=\"{}\" stroke=\"none\"/>", js_num(r2(tip.0)), js_num(r2(tip.1)), js_num(r2(b.0 + nx * 6.4)), js_num(r2(b.1 + ny * 6.4)), js_num(r2(b.0 - nx * 6.4)), js_num(r2(b.1 - ny * 6.4)), look.line);
                }
                "arrow_circle" => {
                    let c = (tip.0 - ux * 5.0, tip.1 - uy * 5.0);
                    let _ = write!(o, "<circle cx=\"{}\" cy=\"{}\" r=\"5\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1\"/>", js_num(r2(c.0)), js_num(r2(c.1)), look.bg, look.line);
                }
                "arrow_cross" => {
                    let c = (tip.0 - ux * 5.0, tip.1 - uy * 5.0);
                    let _ = write!(o, "<path d=\"M{},{}L{},{}M{},{}L{},{}\" stroke=\"{}\" stroke-width=\"2\" stroke-linecap=\"round\"/>", js_num(r2(c.0 - 4.0)), js_num(r2(c.1 - 4.0)), js_num(r2(c.0 + 4.0)), js_num(r2(c.1 + 4.0)), js_num(r2(c.0 - 4.0)), js_num(r2(c.1 + 4.0)), js_num(r2(c.0 + 4.0)), js_num(r2(c.1 - 4.0)), look.line);
                }
                _ => {}
            }
        }
    }
    for (_, e) in &edges {
        let Some((lines, w, h)) = &e.label else { continue };
        o.push_str("<rect x=\"");
        n2(&mut o, e.mid.0 - w / 2.0);
        o.push_str("\" y=\"");
        n2(&mut o, e.mid.1 - h / 2.0);
        o.push_str("\" width=\"");
        n2(&mut o, *w);
        o.push_str("\" height=\"");
        n2(&mut o, *h);
        let _ = write!(o, "\" rx=\"6\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1\"/>", look.label_bg, look.line);
        let n = lines.len();
        for (k, line) in lines.iter().enumerate() {
            o.push_str("<text x=\"");
            n2(&mut o, e.mid.0);
            o.push_str("\" y=\"");
            n2(&mut o, e.mid.1 - (n as f64 * LH) / 2.0 + (k as f64 + 0.5) * LH + BASE);
            let _ = write!(o, "\" text-anchor=\"middle\" fill=\"{}\" stroke=\"none\">", look.text);
            esc(line, &mut o);
            o.push_str("</text>");
        }
    }
    o.push_str("</svg>");
    let t2 = crate::clock::Instant::now();
    let ms = |a: crate::clock::Instant, b: crate::clock::Instant| b.duration_since(a).as_secs_f64() * 1000.0;
    let _: &Document = &doc;
    Ok(Rendered { svg: o, notes, phases: (ms(t0, t1), 0.0, ms(t1, t2)) })
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// a block's natural size, the label's shift down, and a composite's title band
fn natural(shape: Shape, tw: f64, th: f64, pad: f64, dirs: &[String]) -> (f64, f64, f64, f64) {
    match shape {
        Shape::Composite => {
            if th == 0.0 && tw == 0.0 {
                (0.0, 0.0, 0.0, 0.0)
            } else {
                let band = pad + th;
                (tw, band + pad, 0.0, band)
            }
        }
        Shape::Rect | Shape::Round => (tw + 24.0, th + 24.0, 0.0, 0.0),
        Shape::Stadium => {
            let h = th + 24.0;
            ((tw + 32.0 + h / 4.0).max(1.5 * h), h, 0.0, 0.0)
        }
        Shape::Subroutine => (tw + 36.0, th + 12.0, 0.0, 0.0),
        Shape::Cylinder => (tw + 16.0, th + 42.0, 3.0, 0.0),
        Shape::Circle => {
            let d = tw.hypot(th + 8.0) + 5.1;
            (d, d, 0.0, 0.0)
        }
        Shape::DoubleCircle => {
            let d = tw.hypot(th + 8.0) + 45.1;
            (d, d, 0.0, 0.0)
        }
        Shape::Diamond => {
            let s = tw + th + 8.0;
            (s, s, 0.0, 0.0)
        }
        Shape::Hexagon => {
            let h = th + 24.0;
            (tw + 2.0 * (h / 3.5) + 62.0, h, 0.0, 0.0)
        }
        Shape::Odd => {
            let h = th + 24.0;
            (tw + 34.0 + h / 4.0, h, 0.0, 0.0)
        }
        Shape::LeanRight | Shape::LeanLeft | Shape::Trapezoid => {
            let h = th + 8.0;
            (tw + 8.0 + h / 2.0, h, 0.0, 0.0)
        }
        Shape::InvTrapezoid => {
            let h = th + 16.0;
            (tw + 24.0 + h / 2.0, h, 0.0, 0.0)
        }
        Shape::Arrow => {
            let h = th + 4.0 * (pad / 2.0);
            let reach = if arrow_key(dirs) == [true; 4] && pad > 0.0 { pad } else { 0.0 };
            (tw + h + 2.0 * reach, h + 2.0 * reach, 0.0, 0.0)
        }
    }
}

/// the outline of a placed block, and where its label's centre is (relative to the block's centre)
fn outline_of(it: &Item, cw: f64, ch: f64, pad: f64) -> (Outline, (f64, f64)) {
    let (nw, nh) = (it.nat_w, it.nat_h);
    let wide = |keep: bool, v: f64, c: f64| if keep { v } else { v.max(c) };
    match it.shape {
        Shape::Composite => {
            let label = if it.lines.is_empty() { (0.0, 0.0) } else { (0.0, -ch / 2.0 + pad + it.th / 2.0) };
            (Outline::Rect { w: cw, h: ch, rx: 0.0 }, label)
        }
        Shape::Rect => (rect(wide(false, nw, cw), wide(false, nh, ch), 0.0), (0.0, 0.0)),
        Shape::Round => (rect(wide(false, nw, cw), wide(false, nh, ch), 5.0), (0.0, 0.0)),
        Shape::Stadium => {
            let (w, h) = (wide(false, nw, cw), wide(false, nh, ch));
            (rect(w, h, h / 2.0), (0.0, 0.0))
        }
        Shape::Subroutine => (rect(wide(false, nw, cw), wide(false, nh, ch), 0.0), (0.0, 0.0)),
        Shape::Cylinder => {
            let (w, h) = (wide(false, nw, cw), wide(false, nh, ch));
            (Outline::Cyl { w, h, ry: (w * 0.107).max(2.0) }, (0.0, it.dy))
        }
        Shape::Circle | Shape::DoubleCircle => (Outline::Ellipse { r: nw / 2.0 }, (0.0, 0.0)),
        Shape::Diamond => (Outline::Poly(vec![(0.0, -nh / 2.0), (nw / 2.0, 0.0), (0.0, nh / 2.0), (-nw / 2.0, 0.0)]), (0.0, 0.0)),
        Shape::Hexagon => {
            let (w, h) = (wide(false, nw, cw), wide(false, nh, ch));
            let m = h / 3.5;
            let (x, y) = (w / 2.0, h / 2.0);
            (Outline::Poly(vec![(-x + m, -y), (x - m, -y), (x, 0.0), (x - m, y), (-x + m, y), (-x, 0.0)]), (0.0, 0.0))
        }
        Shape::Odd => {
            let (w, h) = (wide(false, nw, cw), wide(false, nh, ch));
            let (x, y) = (w / 2.0, h / 2.0);
            (Outline::Poly(vec![(-x, -y), (x, -y), (x, y), (-x, y), (-x + h / 4.0, 0.0)]), (0.0, 0.0))
        }
        Shape::LeanRight | Shape::LeanLeft | Shape::Trapezoid | Shape::InvTrapezoid => {
            let (w, h) = (wide(false, nw, cw), wide(false, nh, ch));
            let (s, l, r) = (h / 4.0, -w / 2.0, w / 2.0);
            // which corners are cut: top left, top right, bottom right, bottom left
            let cuts = match it.shape {
                Shape::LeanRight => [true, false, true, false],
                Shape::LeanLeft => [false, true, false, true],
                Shape::Trapezoid => [true, true, false, false],
                _ => [false, false, true, true],
            };
            let [tl, tr, br, bl] = cuts;
            (Outline::Poly(vec![(if tl { l + s } else { l }, -h / 2.0), (if tr { r - s } else { r }, -h / 2.0), (if br { r - s } else { r }, h / 2.0), (if bl { l + s } else { l }, h / 2.0)]), (0.0, 0.0))
        }
        Shape::Arrow => {
            let dirs = it.block.directions.clone().unwrap_or_default();
            let sides = arrow_key(&dirs);
            let padding = pad / 2.0;
            let h = it.th + 4.0 * padding;
            let mid = h / 2.0;
            let reach = if sides == [true; 4] && pad > 0.0 { 2.0 * pad } else { 0.0 };
            let width = if it.block.span > 1.0 && cw > nw { cw - reach } else { nw - reach };
            let pts = arrow_points(sides, h, mid, padding, width);
            (Outline::Poly(pts.into_iter().map(|p| (p.0 - width / 2.0, p.1 + h / 2.0)).collect()), (0.0, 0.0))
        }
    }
}
