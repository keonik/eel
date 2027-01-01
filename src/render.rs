//! Box sizing, edge routing, and the SVG / JSON writers.
//! The SVG uses flat presentation attributes only (no CSS variables), so any
//! rasteriser can draw it.
use crate::layout::Size;
use crate::parse::{Card, Model};
use crate::text::Metrics;
use crate::theme::Theme;
use std::fmt::Write;

pub const FONT: f32 = 14.0;
pub const ROW_H: f32 = 26.0;
pub const HEAD_H: f32 = 32.0;
const PAD: f32 = 10.0;

pub struct BoxGeom {
    pub size: Size,
    pub col_type: f32,
    pub col_name: f32,
    pub col_mark: f32,
    pub col_comment: f32,
    pub stacked_loops: bool,
}

pub fn size_boxes(model: &Model, m: &Metrics) -> Vec<BoxGeom> {
    model
        .entities
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let max = |f: &dyn Fn(&crate::parse::Attr) -> f32| e.attrs.iter().map(f).fold(0.0, f32::max);
            let t = max(&|a| m.width(&a.ty, FONT));
            let n = max(&|a| m.width(&a.name, FONT));
            let k = max(&|a| m.width(&a.marks, FONT - 2.0));
            let c = max(&|a| m.width(&a.comment, FONT));
            let col_type = if t > 0.0 { t + 2.0 * PAD } else { 0.0 };
            let col_name = if n > 0.0 { n + 2.0 * PAD } else { 0.0 };
            let col_mark = if k > 0.0 { k + 2.0 * PAD } else { 0.0 };
            let col_comment = if c > 0.0 { c + 2.0 * PAD } else { 0.0 };
            let title = m.width(&e.name, FONT) * 1.07 + 4.0 * PAD;
            let body = col_type + col_name + col_mark + col_comment;
            let w = body.max(title).max(80.0);
            // spare width goes to the name column
            let col_name = w - col_type - col_mark - col_comment;
            let rows = HEAD_H + ROW_H * e.attrs.len() as f32;
            let loops = model.rels.iter().filter(|r| r.a == i && r.b == i).count();
            let stacked_loops = loops > 1 && rows < loops_below_header(loops);
            let h = if stacked_loops { rows.max(loops_stacked(loops)) } else { rows };
            BoxGeom {
                size: Size { w, h },
                col_type,
                col_name,
                col_mark,
                col_comment,
                stacked_loops,
            }
        })
        .collect()
}

pub struct Edge {
    pub pts: Vec<(f32, f32)>,
    pub a: usize,
    pub b: usize,
}

type P = (f32, f32);

/// where the segment from `inside` toward `toward` leaves the rectangle
fn exit_point(x: f32, y: f32, w: f32, h: f32, inside: P, toward: P) -> P {
    let (dx, dy) = (toward.0 - inside.0, toward.1 - inside.1);
    let mut t = f32::INFINITY;
    if dx > 1e-6 {
        t = t.min((x + w - inside.0) / dx);
    } else if dx < -1e-6 {
        t = t.min((x - inside.0) / dx);
    }
    if dy > 1e-6 {
        t = t.min((y + h - inside.1) / dy);
    } else if dy < -1e-6 {
        t = t.min((y - inside.1) / dy);
    }
    let t = if t.is_finite() { t.max(0.0) } else { 0.0 };
    (inside.0 + dx * t, inside.1 + dy * t)
}

#[derive(Clone, Copy)]
struct Rect {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

/// does the open segment p-q pass through the interior of r?
fn hits(p: P, q: P, r: Rect) -> bool {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    for (pp, qq) in [(-dx, p.0 - r.x0), (dx, r.x1 - p.0), (-dy, p.1 - r.y0), (dy, r.y1 - p.1)] {
        if pp.abs() < 1e-9 {
            if qq <= 0.0 {
                return false;
            }
        } else {
            let t = qq / pp;
            if pp < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 >= t1 {
                return false;
            }
        }
    }
    true
}

fn seg_clear(p: P, q: P, rects: &[Rect], skip: [usize; 2]) -> bool {
    let (lx, hx, ly, hy) = (p.0.min(q.0), p.0.max(q.0), p.1.min(q.1), p.1.max(q.1));
    for (i, r) in rects.iter().enumerate() {
        if i == skip[0] || i == skip[1] {
            continue;
        }
        if r.x1 < lx || r.x0 > hx || r.y1 < ly || r.y0 > hy {
            continue; // bounding boxes do not meet
        }
        if hits(p, q, *r) {
            return false;
        }
    }
    true
}

#[derive(PartialEq)]
struct Item(f32, usize);
impl Eq for Item {}
impl PartialOrd for Item {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Item {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.0.partial_cmp(&self.0).unwrap_or(std::cmp::Ordering::Equal)
    }
}

/// Shortest path between two box centres that stays out of every other box,
/// through the corners of boxes inflated by a clearance (a visibility graph,
/// searched with A*). The two end boxes are not obstacles for their own edge.
fn detour(rects: &[Rect], a: usize, b: usize, ca: P, cb: P) -> Option<Vec<P>> {
    // most detours are local: search the corners near the edge first, everything only if that fails
    detour_in(rects, a, b, ca, cb, Some(200.0)).or_else(|| detour_in(rects, a, b, ca, cb, None))
}

fn detour_in(rects: &[Rect], a: usize, b: usize, ca: P, cb: P, window: Option<f32>) -> Option<Vec<P>> {
    const CLEAR: f32 = 10.0;
    // obstacles are slightly smaller than the corner ring, so paths may run along it
    let obstacles: Vec<Rect> = rects.iter().map(|r| Rect { x0: r.x0 - CLEAR + 2.0, y0: r.y0 - CLEAR + 2.0, x1: r.x1 + CLEAR - 2.0, y1: r.y1 + CLEAR - 2.0 }).collect();
    let mut nodes: Vec<P> = vec![ca, cb];
    for (i, r) in rects.iter().enumerate() {
        if i == a || i == b {
            continue;
        }
        if let Some(w) = window {
            if r.x1 < ca.0.min(cb.0) - w || r.x0 > ca.0.max(cb.0) + w || r.y1 < ca.1.min(cb.1) - w || r.y0 > ca.1.max(cb.1) + w {
                continue;
            }
        }
        for c in [(r.x0 - CLEAR, r.y0 - CLEAR), (r.x1 + CLEAR, r.y0 - CLEAR), (r.x1 + CLEAR, r.y1 + CLEAR), (r.x0 - CLEAR, r.y1 + CLEAR)] {
            nodes.push(c);
        }
    }
    let dist = |i: usize, j: usize| ((nodes[i].0 - nodes[j].0).powi(2) + (nodes[i].1 - nodes[j].1).powi(2)).sqrt();
    let n = nodes.len();
    let mut g = vec![f32::INFINITY; n];
    let mut prev = vec![usize::MAX; n];
    let mut done = vec![false; n];
    let mut heap = std::collections::BinaryHeap::new();
    g[0] = 0.0;
    heap.push(Item(dist(0, 1), 0));
    while let Some(Item(_, u)) = heap.pop() {
        if done[u] {
            continue;
        }
        done[u] = true;
        if u == 1 {
            let mut path = vec![];
            let mut k = 1;
            while k != usize::MAX {
                path.push(nodes[k]);
                k = prev[k];
            }
            path.reverse();
            return Some(path);
        }
        for v in 0..n {
            if done[v] || v == u {
                continue;
            }
            let w = g[u] + dist(u, v);
            if w >= g[v] {
                continue;
            }
            if seg_clear(nodes[u], nodes[v], &obstacles, [a, b]) {
                g[v] = w;
                prev[v] = u;
                heap.push(Item(w + dist(v, 1), v));
            }
        }
    }
    None
}

/// Draw the relations in `vias` (key `A>B`, `A>B#1`, see `pins::edge_keys`) through their bend
/// points instead of the route they got, border to border; a relation whose points would put the
/// line through another table, or inside one of its own, keeps its route. Returns the keys used.
pub fn apply_vias(model: &Model, pos: &[P], boxes: &[BoxGeom], routed: &mut [Edge], vias: &std::collections::HashMap<String, Vec<P>>) -> Vec<Option<(String, Vec<P>)>> {
    let ends: Vec<(String, String)> = model.rels.iter().map(|r| (model.entities[r.a].name.clone(), model.entities[r.b].name.clone())).collect();
    let keys = crate::pins::edge_keys(&ends);
    let rect = |i: usize| (pos[i].0, pos[i].1, boxes[i].size.w, boxes[i].size.h);
    let inside = |i: usize, q: P| {
        let (x, y, w, h) = rect(i);
        q.0 >= x && q.0 <= x + w && q.1 >= y && q.1 <= y + h
    };
    let mut used = vec![None; routed.len()];
    for (k, key) in keys.iter().enumerate() {
        let Some(via) = vias.get(key).filter(|v| !v.is_empty()) else { continue };
        let (a, b) = (model.rels[k].a, model.rels[k].b);
        if k >= routed.len() || a == b || via.iter().any(|q| !q.0.is_finite() || !q.1.is_finite() || inside(a, *q) || inside(b, *q)) {
            continue;
        }
        let centre = |i: usize| {
            let (x, y, w, h) = rect(i);
            (x + w / 2.0, y + h / 2.0)
        };
        let (ra, rb) = (rect(a), rect(b));
        let first = exit_point(ra.0, ra.1, ra.2, ra.3, centre(a), via[0]);
        let last = exit_point(rb.0, rb.1, rb.2, rb.3, centre(b), via[via.len() - 1]);
        let mut pts = vec![first];
        pts.extend(via.iter().copied());
        pts.push(last);
        let clear = (0..boxes.len()).all(|v| {
            let (x, y, w, h) = rect(v);
            let r = crate::pinned::Rect { x0: x, y0: y, x1: x + w, y1: y + h };
            !pts.windows(2).any(|s| crate::pinned::seg_hits(s[0], s[1], r, 1.0))
        });
        if clear {
            routed[k].pts = pts;
            used[k] = Some((key.clone(), via.clone()));
        }
    }
    used
}

pub fn route(model: &Model, pos: &[P], boxes: &[BoxGeom]) -> Vec<Edge> {
    let rects: Vec<Rect> = (0..boxes.len()).map(|i| Rect { x0: pos[i].0, y0: pos[i].1, x1: pos[i].0 + boxes[i].size.w, y1: pos[i].1 + boxes[i].size.h }).collect();
    // parallel relations between one pair are fanned out
    let mut count = std::collections::HashMap::<(usize, usize), usize>::new();
    for r in &model.rels {
        *count.entry((r.a.min(r.b), r.a.max(r.b))).or_default() += 1;
    }
    let mut seen = std::collections::HashMap::<(usize, usize), usize>::new();
    let mut edges = vec![];
    for r in &model.rels {
        let (a, b) = (r.a, r.b);
        let (pa, sa, pb, sb) = (pos[a], boxes[a].size, pos[b], boxes[b].size);
        if a == b {
            let k = seen.entry((a, a)).or_default();
            let y0 = self_loop_top(pa.1, &boxes[a], *k, count[&(a, a)]);
            *k += 1;
            let x0 = pa.0 + sa.w;
            edges.push(Edge { pts: vec![(x0, y0), (x0 + 34.0, y0), (x0 + 34.0, y0 + 20.0), (x0, y0 + 20.0)], a, b });
            continue;
        }
        let key = (a.min(b), a.max(b));
        let total = count[&key];
        let idx = seen.entry(key).or_default();
        let off = (*idx as f32 - (total as f32 - 1.0) / 2.0) * 18.0;
        *idx += 1;
        let (ca, cb) = ((pa.0 + sa.w / 2.0, pa.1 + sa.h / 2.0), (pb.0 + sb.w / 2.0, pb.1 + sb.h / 2.0));
        let (dx, dy) = (cb.0 - ca.0, cb.1 - ca.1);
        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (nx, ny) = (-dy / len * off, dx / len * off);
        let (s, e) = ((ca.0 + nx, ca.1 + ny), (cb.0 + nx, cb.1 + ny));
        let p1 = exit_point(pa.0, pa.1, sa.w, sa.h, s, e);
        let p2 = exit_point(pb.0, pb.1, sb.w, sb.h, e, s);
        // straight unless that cuts through a third table
        if !seg_clear(p1, p2, &rects.iter().map(|r| Rect { x0: r.x0 + 2.0, y0: r.y0 + 2.0, x1: r.x1 - 2.0, y1: r.y1 - 2.0 }).collect::<Vec<_>>(), [a, b]) {
            if let Some(path) = detour(&rects, a, b, ca, cb) {
                if path.len() > 2 {
                    let first = exit_point(pa.0, pa.1, sa.w, sa.h, ca, path[1]);
                    let last = exit_point(pb.0, pb.1, sb.w, sb.h, cb, path[path.len() - 2]);
                    let mut pts = vec![first];
                    pts.extend_from_slice(&path[1..path.len() - 1]);
                    pts.push(last);
                    edges.push(Edge { pts, a, b });
                    continue;
                }
            }
        }
        edges.push(Edge { pts: vec![p1, p2], a, b });
    }
    edges
}

const LOOP_HEIGHT: f32 = 20.0;
const LOOP_STEP: f32 = 30.0;
const STACKED_MARGIN: f32 = 8.0;
const STACKED_STEP: f32 = 38.0;
const LOOP_BELOW_HEADER: f32 = HEAD_H + 6.0;

fn loops_below_header(loops: usize) -> f32 {
    LOOP_BELOW_HEADER + (loops - 1) as f32 * LOOP_STEP + LOOP_HEIGHT
}

fn loops_stacked(loops: usize) -> f32 {
    STACKED_MARGIN * 2.0 + (loops - 1) as f32 * STACKED_STEP + LOOP_HEIGHT
}

fn self_loop_top(top: f32, table: &BoxGeom, nth: usize, of: usize) -> f32 {
    if table.stacked_loops {
        top + STACKED_MARGIN + nth as f32 * STACKED_STEP
    } else if loops_below_header(of) <= table.size.h {
        top + LOOP_BELOW_HEADER + nth as f32 * LOOP_STEP
    } else {
        top + (table.size.h - LOOP_HEIGHT) / 2.0
    }
}

pub(crate) fn hue(name: &str) -> f32 {
    let mut h: u32 = 2166136261;
    for b in name.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    (h % 360) as f32
}

pub(crate) fn hsl(h: f32, s: f32, l: f32) -> String {
    let (s, l) = (s / 100.0, l / 100.0);
    let a = s * l.min(1.0 - l);
    let f = |n: f32| {
        let k = (n + h / 30.0) % 12.0;
        let v = l - a * (k - 3.0).min(9.0 - k).min(1.0).max(-1.0);
        (v * 255.0).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", f(0.0), f(8.0), f(4.0))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// crow's-foot / bar / circle symbol at `p`, `u` pointing away from the box
/// how far a cardinality marker reaches out from the table border along its line
pub(crate) fn marker_reach(c: Card) -> f32 {
    match c {
        Card::One => 15.0,
        Card::ZeroOne => 23.0,
        Card::OneMany => 19.0,
        Card::ZeroMany => 27.0,
        Card::None => 0.0,
        Card::Arrow => 12.0,
    }
}

/// Extra clearance (horizontal, vertical) beyond the layout margin that a relation needs between
/// its two tables: both markers, and the label pill, must fit on the line without touching each other.
pub(crate) fn pair_room(r: &crate::parse::Rel, m: &Metrics, full: bool) -> (f32, f32) {
    if !full {
        // a mid-size schema: only the label's width, as before; more room costs it crossings
        return (if r.label.is_empty() { 0.0 } else { m.width(&r.label, FONT - 2.0) + 18.0 }, 0.0);
    }
    let markers = marker_reach(r.ca) + marker_reach(r.cb);
    let (lw, lh) = if r.label.is_empty() { (0.0, 0.0) } else { (m.width(&r.label, FONT - 2.0) + 10.0, 17.0) };
    // a pill sits between the markers with a few px either side
    let pad = if r.label.is_empty() { 0.0 } else { 14.0 };
    let (need_x, need_y) = (markers + lw + pad, markers + lh + pad);
    ((need_x - 36.0).max(0.0), (need_y - 36.0).max(0.0))
}

fn marker(out: &mut String, c: Card, p: P, u: P, t: &Theme) {
    let v = (-u.1, u.0);
    let at = |d: f32, s: f32| (p.0 + u.0 * d + v.0 * s, p.1 + u.1 * d + v.1 * s);
    let line = |out: &mut String, a: P, b: P| {
        let _ = write!(out, "<path d=\"M{:.1},{:.1}L{:.1},{:.1}\"/>", a.0, a.1, b.0, b.1);
    };
    let circle = |out: &mut String, d: f32| {
        let c = at(d, 0.0);
        let _ = write!(out, "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"5\" fill=\"{}\"/>", c.0, c.1, t.bg);
    };
    match c {
        Card::One => {
            line(out, at(8.0, -7.0), at(8.0, 7.0));
            line(out, at(14.0, -7.0), at(14.0, 7.0));
        }
        Card::ZeroOne => {
            line(out, at(8.0, -7.0), at(8.0, 7.0));
            circle(out, 17.0);
        }
        Card::OneMany => {
            for s in [-8.0, 0.0, 8.0] {
                line(out, at(14.0, 0.0), at(0.0, s));
            }
            line(out, at(18.0, -7.0), at(18.0, 7.0));
        }
        Card::ZeroMany => {
            for s in [-8.0, 0.0, 8.0] {
                line(out, at(14.0, 0.0), at(0.0, s));
            }
            circle(out, 21.0);
        }
        Card::None => {}
        Card::Arrow => {
            let (tip, a, b) = (at(0.0, 0.0), at(12.0, -6.0), at(12.0, 6.0));
            let _ = write!(out, "<path d=\"M{:.1},{:.1}L{:.1},{:.1}L{:.1},{:.1}Z\" fill=\"{}\"/>", tip.0, tip.1, a.0, a.1, b.0, b.1, t.line);
        }
    }
}

/// the point halfway along a polyline
fn along(pts: &[P]) -> P {
    along_at(pts, 0.5)
}

/// the point `frac` (0..1) of the way along a polyline
fn along_at(pts: &[P], frac: f32) -> P {
    let total: f32 = pts.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).sum();
    let mut left = total * frac;
    for w in pts.windows(2) {
        let l = ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
        if left <= l && l > 0.0 {
            let t = left / l;
            return (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t);
        }
        left -= l;
    }
    pts[0]
}

pub struct Scene<'a> {
    pub model: &'a Model,
    pub boxes: &'a [BoxGeom],
    pub pos: &'a [P],
    pub edges: &'a [Edge],
    pub theme: &'a Theme,
}

pub fn bounds(s: &Scene) -> (f32, f32, f32, f32) {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for (i, b) in s.boxes.iter().enumerate() {
        x0 = x0.min(s.pos[i].0);
        y0 = y0.min(s.pos[i].1);
        x1 = x1.max(s.pos[i].0 + b.size.w);
        y1 = y1.max(s.pos[i].1 + b.size.h);
    }
    for e in s.edges {
        for p in &e.pts {
            x0 = x0.min(p.0 - 30.0);
            y0 = y0.min(p.1 - 30.0);
            x1 = x1.max(p.0 + 30.0);
            y1 = y1.max(p.1 + 30.0);
        }
    }
    (x0 - 24.0, y0 - 24.0, x1 + 24.0, y1 + 24.0)
}

pub fn svg(s: &Scene, m: &Metrics, meta: &str) -> String {
    let t = s.theme;
    let (x0, y0, x1, y1) = bounds(s);
    let x1 = x1.max(stacked_labels_right(s, m));
    let (w, h) = (x1 - x0, y1 - y0);
    let mut o = String::with_capacity(1 << 20);
    let _ = write!(o, "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{:.0} {:.0} {:.0} {:.0}\" width=\"{:.0}\" height=\"{:.0}\" font-family=\"{}\" font-size=\"{}\">", x0, y0, w, h, w, h, t.font, FONT);
    // the whole layout, machine-readable, so this SVG can be fed back to `eel --layout`
    let _ = write!(o, "<metadata id=\"erd-layout\"><![CDATA[{}]]></metadata>", meta);
    let _ = write!(o, "<rect x=\"{:.0}\" y=\"{:.0}\" width=\"{:.0}\" height=\"{:.0}\" fill=\"{}\"/>", x0, y0, w, h, t.bg);

    // one group per relation, with its endpoints and route as data attributes
    for (k, (e, r)) in s.edges.iter().zip(&s.model.rels).enumerate() {
        let mut d = String::new();
        let mut route = String::new();
        for (i, p) in e.pts.iter().enumerate() {
            let _ = write!(d, "{}{:.1},{:.1}", if i == 0 { "M" } else { "L" }, p.0, p.1);
            let _ = write!(route, "{}{:.1},{:.1}", if i == 0 { "" } else { " " }, p.0, p.1);
        }
        let _ = write!(o, "<g class=\"relation\" data-id=\"r{k}\" data-from=\"{}\" data-to=\"{}\" data-route=\"{route}\" fill=\"none\" stroke=\"{}\" stroke-width=\"1.5\">", esc(&s.model.entities[r.a].name), esc(&s.model.entities[r.b].name), t.line);
        let dash = if r.dashed { " stroke-dasharray=\"6 4\"" } else { "" };
        let _ = write!(o, "<path d=\"{}\"{}/>", d, dash);
        let n = e.pts.len();
        let dir = |from: P, to: P| {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let l = (dx * dx + dy * dy).sqrt().max(1e-3);
            (dx / l, dy / l)
        };
        marker(&mut o, r.ca, e.pts[0], dir(e.pts[0], e.pts[1]), t);
        marker(&mut o, r.cb, e.pts[n - 1], dir(e.pts[n - 1], e.pts[n - 2]), t);
        o.push_str("</g>");
    }

    // entity boxes
    for (i, e) in s.model.entities.iter().enumerate() {
        let (b, (x, y)) = (&s.boxes[i], s.pos[i]);
        let tone = t.tone_for(i, e);
        let (stroke, head, stripe, mark, ink, body, sw) = (&tone.stroke, &tone.head, &tone.stripe, &tone.mark, &tone.ink, &tone.body, &tone.width);
        let _ = write!(o, "<g class=\"entity\" data-id=\"{}\" data-x=\"{x:.1}\" data-y=\"{y:.1}\" data-w=\"{:.1}\" data-h=\"{:.1}\"><rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"{}\" stroke=\"{stroke}\" stroke-width=\"{sw}\"/>", esc(&e.name), b.size.w, b.size.h, b.size.w, b.size.h, body);
        let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{:.1}\" height=\"{HEAD_H}\" fill=\"{head}\" stroke=\"{stroke}\" stroke-width=\"{sw}\"/>", b.size.w);
        let _ = write!(o, "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-weight=\"700\" fill=\"{}\">{}</text>", x + b.size.w / 2.0, y + HEAD_H / 2.0 + 5.0, ink, esc(&e.name));
        for (k, a) in e.attrs.iter().enumerate() {
            let ry = y + HEAD_H + ROW_H * k as f32;
            if k % 2 == 1 {
                let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{ry:.1}\" width=\"{:.1}\" height=\"{ROW_H}\" fill=\"{stripe}\"/>", b.size.w);
            }
            let base = ry + ROW_H / 2.0 + 5.0;
            let _ = write!(o, "<text x=\"{:.1}\" y=\"{base:.1}\" fill=\"{}\">{}</text>", x + PAD, ink, esc(&a.ty));
            let _ = write!(o, "<text x=\"{:.1}\" y=\"{base:.1}\" fill=\"{}\">{}</text>", x + b.col_type + PAD, ink, esc(&a.name));
            if !a.marks.is_empty() {
                let _ = write!(o, "<text x=\"{:.1}\" y=\"{base:.1}\" font-size=\"{}\" fill=\"{mark}\" font-weight=\"700\">{}</text>", x + b.col_type + b.col_name + PAD, FONT - 2.0, esc(&a.marks));
            }
            if !a.comment.is_empty() {
                let _ = write!(o, "<text x=\"{:.1}\" y=\"{base:.1}\" fill=\"{}\" fill-opacity=\"0.7\">{}</text>", x + b.col_type + b.col_name + b.col_mark + PAD, ink, esc(&a.comment));
            }
        }
        // column dividers and outline on top of the stripes
        if b.col_type > 0.0 && !e.attrs.is_empty() {
            let _ = write!(o, "<path d=\"M{:.1},{:.1}V{:.1}", x + b.col_type, y + HEAD_H, y + b.size.h);
            if b.col_mark > 0.0 || b.col_comment > 0.0 {
                let _ = write!(o, "M{:.1},{:.1}V{:.1}", x + b.col_type + b.col_name, y + HEAD_H, y + b.size.h);
            }
            if b.col_mark > 0.0 && b.col_comment > 0.0 {
                let _ = write!(o, "M{:.1},{:.1}V{:.1}", x + b.col_type + b.col_name + b.col_mark, y + HEAD_H, y + b.size.h);
            }
            let _ = write!(o, "\" stroke=\"{stroke}\" stroke-width=\"0.75\" fill=\"none\"/>");
        }
        let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{sw}\"/></g>", b.size.w, b.size.h);
    }
    // labels last, so no table hides one
    let spots = label_spots(s, m);
    for (k, (_, r)) in s.edges.iter().zip(&s.model.rels).enumerate() {
        let Some(mid) = spots[k] else { continue };
        let _ = write!(o, "<g class=\"label\" data-for=\"r{k}\">");
        let tw = m.width(&r.label, FONT - 2.0) + 10.0;
        let _ = write!(o, "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"17\" rx=\"4\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1\"/>", mid.0 - tw / 2.0, mid.1 - 8.5, tw, t.label_bg, t.line);
        let _ = write!(o, "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"{}\" text-anchor=\"middle\" fill=\"{}\">{}</text>", mid.0, mid.1 + 4.0, FONT - 2.0, t.ink, esc(&r.label));
        o.push_str("</g>");
    }

    o.push_str("</svg>");
    o
}

fn overlap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> f32 {
    let w = (a.2.min(b.2) - a.0.max(b.0)).max(0.0);
    let h = (a.3.min(b.3) - a.1.max(b.1)).max(0.0);
    w * h
}

/// Where each relation's label pill is centred. A pill on the middle of a short edge
/// lands on the tables' text, so try other points along the edge and keep the one that
/// covers the least of any table or earlier label (ties keep the middle).
pub(crate) fn label_spots(s: &Scene, m: &Metrics) -> Vec<Option<P>> {
    let tables: Vec<_> = (0..s.boxes.len()).map(|i| (s.pos[i].0, s.pos[i].1, s.pos[i].0 + s.boxes[i].size.w, s.pos[i].1 + s.boxes[i].size.h)).collect();
    let mut placed: Vec<(f32, f32, f32, f32)> = vec![];
    let mut out = vec![None; s.edges.len()];
    for (k, (e, r)) in s.edges.iter().zip(&s.model.rels).enumerate() {
        if r.label.is_empty() {
            continue;
        }
        let (tw, th) = (m.width(&r.label, FONT - 2.0) + 10.0, 17.0);
        let pill = |c: P| (c.0 - tw / 2.0, c.1 - th / 2.0, c.0 + tw / 2.0, c.1 + th / 2.0);
        if e.pts.len() == 4 && e.pts[0].0 == e.pts[3].0 {
            let c = (e.pts[1].0 + 24.0, e.pts[1].1); // self-relation: beside the loop
            placed.push(pill(c));
            out[k] = Some(c);
            continue;
        }
        let mut best: Option<(f32, P)> = None;
        for (i, f) in [0.5f32, 0.4, 0.6, 0.3, 0.7, 0.22, 0.78].into_iter().enumerate() {
            let c = along_at(&e.pts, f);
            let rect = pill(c);
            let cost = tables.iter().map(|t| overlap(rect, *t)).sum::<f32>() + 2.0 * placed.iter().map(|p| overlap(rect, *p)).sum::<f32>() + i as f32;
            if best.map_or(true, |b| cost < b.0) {
                best = Some((cost, c));
            }
            if cost < 1.0 {
                break;
            }
        }
        let c = best.map(|b| b.1).unwrap_or_else(|| along(&e.pts));
        placed.push(pill(c));
        out[k] = Some(c);
    }
    for (k, (e, r)) in s.edges.iter().zip(&s.model.rels).enumerate() {
        if let (true, Some(c)) = (r.a == r.b && s.boxes[r.a].stacked_loops, &mut out[k]) {
            let loop_right = e.pts.iter().map(|p| p.0).fold(f32::MIN, f32::max);
            c.0 = c.0.max(loop_right + 4.0 + (m.width(&r.label, FONT - 2.0) + 10.0) / 2.0);
        }
    }
    out
}

fn stacked_labels_right(s: &Scene, m: &Metrics) -> f32 {
    if !s.boxes.iter().any(|b| b.stacked_loops) {
        return f32::MIN;
    }
    let right = |(r, spot): (&crate::parse::Rel, Option<P>)| spot.filter(|_| r.a == r.b && s.boxes[r.a].stacked_loops).map(|c| c.0 + (m.width(&r.label, FONT - 2.0) + 10.0) / 2.0 + 12.0);
    s.model.rels.iter().zip(label_spots(s, m)).filter_map(right).fold(f32::MIN, f32::max)
}
