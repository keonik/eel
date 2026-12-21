//! The C4 layout: Mermaid 13's grid (`diagram-c4/src/layout/grid.ts`: each boundary's elements in
//! rows of `c4ShapeInRow` in statement order, then its boundaries in rows of `c4BoundaryInRow`,
//! sized bottom-up and placed top-down, with `direction` changing the fill order), its shape
//! sizes (`shapes.ts`) and its straight-line router (`route.ts`: lines between the shapes' port
//! boxes, shifted apart where several relations join the same pair, loops on the right side).
//! The elbow, detour and channel routes Mermaid takes around shapes in the way are not ported:
//! a line that crosses another shape stays straight.

use std::collections::HashMap;

use super::model::Document;

pub(crate) const SECTION_GAP: f64 = 3.0;
pub(crate) const MIN_WRAP: f64 = 32.0;
pub(crate) const TYPE_SCALE: f64 = 0.75;
pub(crate) const DESCR_SCALE: f64 = 0.82;
pub(crate) const BOUNDARY_LABEL_TOP: f64 = 8.0;
pub(crate) const BOUNDARY_TYPE_GAP: f64 = 5.0;
pub(crate) const BOUNDARY_DESCR_GAP: f64 = 20.0;
pub(crate) const BOUNDARY_HEAD_PAD_X: f64 = 16.0;
pub(crate) const SHAPE_RADIUS: f64 = 12.0;
pub(crate) const BOUNDARY_RADIUS: f64 = 2.5;
pub(crate) const FRAME_INSET: f64 = 8.0;
pub(crate) const LOOP: f64 = 28.0;
pub(crate) const LOOP_SPREAD: f64 = 10.0;
pub(crate) const LOOP_SPREAD_INSET: f64 = 4.0;
pub(crate) const PORT_INSET: f64 = 8.0;
pub(crate) const PAIR_SHIFT: f64 = 7.0;
pub(crate) const BESIDE_GAP: f64 = 2.0;
pub(crate) const TAG_CLEAR: f64 = 6.0;
pub(crate) const ARROW: f64 = 10.0;
pub(crate) const TAG_END_CLEAR: f64 = ARROW + TAG_CLEAR + 1.0;
pub(crate) const MAX_OFFSET: f64 = 2000.0;
pub(crate) const TITLE_ROW: f64 = 60.0;
pub(crate) const NARROW: f64 = 88.0;
pub(crate) const WIDE: f64 = 160.0;
pub(crate) const LABEL_ROOM_X: f64 = 16.0;
pub(crate) const LABEL_ROOM_Y: f64 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Shape {
    Person,
    Rounded,
    Cyl,
    HCyl,
    FrRect,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Form {
    Shape(Shape),
    Frame,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Outline {
    pub id: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub form: Form,
}

impl Outline {
    pub fn cx(&self) -> f64 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f64 {
        self.y + self.h / 2.0
    }
    pub fn contains(&self, o: &Outline) -> bool {
        self.x <= o.x && self.y <= o.y && self.x + self.w >= o.x + o.w && self.y + self.h >= o.y + o.h
    }
}

pub(crate) fn cap_ry(w: f64) -> f64 {
    (w / 14.0).clamp(6.0, 12.0)
}
pub(crate) fn queue_rx(h: f64) -> f64 {
    (h / 4.0).min(12.0)
}
pub(crate) fn person_head(w: f64) -> f64 {
    (w * 0.23).clamp(16.0, 80.0)
}
const OVERLAP: f64 = 0.27;
const BODY: f64 = 0.6;
pub(crate) fn person_neck(r: f64) -> f64 {
    2.0 * r - r * OVERLAP
}

/// `[kind, store]` of an element kind: its family and whether it is a database or a queue
pub(crate) fn kind_parts(kind: &str) -> (&str, Option<&str>) {
    let base = kind.strip_prefix("external_").unwrap_or(kind);
    match base.split_once('_') {
        Some((f, s)) => (f, Some(s)),
        None => (base, None),
    }
}

fn keyword(v: Option<&str>) -> Option<Shape> {
    Some(match v?.to_ascii_lowercase().as_str() {
        "person" => Shape::Person,
        "box" | "rounded" => Shape::Rounded,
        "cylinder" | "database" | "db" => Shape::Cyl,
        "queue" | "pipe" => Shape::HCyl,
        "component" => Shape::FrRect,
        _ => return None,
    })
}

pub(crate) fn shape_of(kind: &str, shape: Option<&str>, sprite: Option<&str>, tags: Option<&str>) -> Shape {
    if let Some(s) = keyword(shape).or_else(|| keyword(sprite)) {
        return s;
    }
    for t in tags.unwrap_or("").split(',') {
        if let Some(s) = keyword(Some(t.trim())) {
            return s;
        }
    }
    match kind_parts(kind) {
        ("person", _) => Shape::Person,
        (_, Some("db")) => Shape::Cyl,
        (_, Some("queue")) => Shape::HCyl,
        _ => Shape::Rounded,
    }
}

pub(crate) struct PersonParts {
    pub head: (f64, f64, f64),
    pub body: (f64, f64, f64, f64),
}

pub(crate) fn person_parts(x: f64, y: f64, w: f64, h: f64) -> PersonParts {
    let r = person_head(w);
    let top = person_neck(r);
    PersonParts { head: (x + w / 2.0, y + r, r), body: (x, y + top, w, h - top) }
}

/// the part of a shape a relation joins at: a person's body
pub(crate) fn port_box(o: &Outline) -> Outline {
    if o.form != Form::Shape(Shape::Person) {
        return *o;
    }
    let p = person_parts(o.x, o.y, o.w, o.h);
    Outline { id: o.id, x: p.body.0, y: p.body.1, w: p.body.2, h: p.body.3, form: Form::Shape(Shape::Rounded) }
}

pub(crate) fn port_middle(shape: Shape, w: f64, h: f64) -> f64 {
    let p = port_box(&Outline { id: 0, x: 0.0, y: 0.0, w, h, form: Form::Shape(shape) });
    p.y + p.h / 2.0
}

pub(crate) struct Room {
    pub pad: f64,
    pub least: f64,
    pub cyl: (f64, f64),
    pub queue: (f64, f64),
    pub subroutine: (f64, f64),
}

/// `(w, h, dx, dy)` of a shape around a text `tw` wide and `th` high
pub(crate) fn shape_size(shape: Shape, tw: f64, th: f64, r: &Room) -> (f64, f64, f64, f64) {
    let w = r.least.max(tw + 2.0 * r.pad);
    let h = th + 2.0 * r.pad;
    match shape {
        Shape::Person => {
            let rr = person_head(w);
            let overlap = rr * OVERLAP;
            let body = (overlap + h).max(w * BODY);
            (w, body + 2.0 * rr - overlap, 0.0, rr)
        }
        Shape::Cyl => {
            let w = (tw + r.cyl.0).max(r.least);
            let ry = cap_ry(w);
            (w, th + r.cyl.1 + 3.0 * ry, 0.0, ry / 2.0)
        }
        Shape::HCyl => {
            let qh = th + r.queue.1;
            let rx = queue_rx(qh);
            ((tw + r.queue.0 + 2.0 * rx).max(r.least), qh, -rx / 2.0, 0.0)
        }
        Shape::FrRect => ((tw + r.subroutine.0 + 2.0 * FRAME_INSET).max(r.least), th + r.subroutine.1, 0.0, 0.0),
        Shape::Rounded => (w, h, 0.0, 0.0),
    }
}

#[derive(Clone, Copy)]
enum Piece {
    Rect(f64, f64, f64, f64),
    Ellipse(f64, f64, f64, f64),
}

fn rounded_pieces(x: f64, y: f64, w: f64, h: f64, radius: f64, out: &mut Vec<Piece>) {
    let r = radius.min(w / 2.0).min(h / 2.0);
    if !(r > 0.0) {
        out.push(Piece::Rect(x, y, x + w, y + h));
        return;
    }
    out.push(Piece::Rect(x + r, y, x + w - r, y + h));
    out.push(Piece::Rect(x, y + r, x + w, y + h - r));
    out.push(Piece::Ellipse(x + r, y + r, r, r));
    out.push(Piece::Ellipse(x + w - r, y + r, r, r));
    out.push(Piece::Ellipse(x + r, y + h - r, r, r));
    out.push(Piece::Ellipse(x + w - r, y + h - r, r, r));
}

fn pieces(o: &Outline, out: &mut Vec<Piece>) {
    out.clear();
    let (x, y, w, h) = (o.x, o.y, o.w, o.h);
    match o.form {
        Form::Shape(Shape::Person) => {
            let p = person_parts(x, y, w, h);
            rounded_pieces(p.body.0, p.body.1, p.body.2, p.body.3, SHAPE_RADIUS, out);
            out.push(Piece::Ellipse(p.head.0, p.head.1, p.head.2, p.head.2));
        }
        Form::Shape(Shape::Cyl) => {
            let ry = cap_ry(w);
            out.push(Piece::Rect(x, y + ry, x + w, y + h - ry));
            out.push(Piece::Ellipse(x + w / 2.0, y + ry, w / 2.0, ry));
            out.push(Piece::Ellipse(x + w / 2.0, y + h - ry, w / 2.0, ry));
        }
        Form::Shape(Shape::HCyl) => {
            let rx = queue_rx(h);
            out.push(Piece::Rect(x + rx, y, x + w - rx, y + h));
            out.push(Piece::Ellipse(x + rx, y + h / 2.0, rx, h / 2.0));
            out.push(Piece::Ellipse(x + w - rx, y + h / 2.0, rx, h / 2.0));
        }
        Form::Frame => rounded_pieces(x, y, w, h, BOUNDARY_RADIUS, out),
        Form::Shape(Shape::FrRect) => out.push(Piece::Rect(x, y, x + w, y + h)),
        Form::Shape(Shape::Rounded) => rounded_pieces(x, y, w, h, SHAPE_RADIUS, out),
    }
}

/// where the segment `p` to `p + d` first enters the box, as a fraction of it
fn hit_rect(b: (f64, f64, f64, f64), p: (f64, f64), d: (f64, f64)) -> f64 {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (lo, hi, at, dd) in [(b.0, b.2, p.0, d.0), (b.1, b.3, p.1, d.1)] {
        if dd == 0.0 {
            if at < lo || at > hi {
                return f64::INFINITY;
            }
        } else {
            let (u, v) = ((lo - at) / dd, (hi - at) / dd);
            let (a, c) = if u < v { (u, v) } else { (v, u) };
            t0 = t0.max(a);
            t1 = t1.min(c);
            if t0 > t1 {
                return f64::INFINITY;
            }
        }
    }
    t0
}

fn hit_ellipse(e: (f64, f64, f64, f64), p: (f64, f64), d: (f64, f64)) -> f64 {
    let (ux, uy) = (d.0 / e.2, d.1 / e.3);
    let (vx, vy) = ((p.0 - e.0) / e.2, (p.1 - e.1) / e.3);
    let a = ux * ux + uy * uy;
    let b = 2.0 * (ux * vx + uy * vy);
    let c = vx * vx + vy * vy - 1.0;
    let disc = b * b - 4.0 * a * c;
    if a == 0.0 || disc < 0.0 {
        return f64::INFINITY;
    }
    let t = (-b - disc.sqrt()) / (2.0 * a);
    if (0.0..=1.0).contains(&t) {
        return t;
    }
    if c <= 0.0 { 0.0 } else { f64::INFINITY }
}

/// where the segment from `p` to `q` first meets the outline, as a fraction of it
pub(crate) fn hit(o: &Outline, p: (f64, f64), q: (f64, f64)) -> f64 {
    let d = (q.0 - p.0, q.1 - p.1);
    let mut ps = Vec::with_capacity(6);
    pieces(o, &mut ps);
    let mut t = f64::INFINITY;
    for piece in ps {
        let at = match piece {
            Piece::Rect(a, b, c, e) => hit_rect((a, b, c, e), p, d),
            Piece::Ellipse(a, b, c, e) => hit_ellipse((a, b, c, e), p, d),
        };
        if at < t {
            t = at;
        }
    }
    t
}

/// how far an ellipse-or-rect outline reaches from `p` along `n` both ways (for loops)
fn inside_along(o: &Outline, p: (f64, f64), n: (f64, f64)) -> (f64, f64) {
    let mut ps = Vec::with_capacity(6);
    pieces(o, &mut ps);
    let mut spans: Vec<(f64, f64)> = vec![];
    for piece in &ps {
        match *piece {
            Piece::Rect(x0, y0, x1, y1) => {
                let axis = |lo: f64, hi: f64, at: f64, d: f64| -> Option<(f64, f64)> {
                    if d == 0.0 {
                        return if at >= lo && at <= hi { Some((f64::NEG_INFINITY, f64::INFINITY)) } else { None };
                    }
                    let (u, v) = ((lo - at) / d, (hi - at) / d);
                    Some((u.min(v), u.max(v)))
                };
                if let (Some(a), Some(b)) = (axis(x0, x1, p.0, n.0), axis(y0, y1, p.1, n.1)) {
                    let (lo, hi) = (a.0.max(b.0), a.1.min(b.1));
                    if lo <= hi {
                        spans.push((lo, hi));
                    }
                }
            }
            Piece::Ellipse(cx, cy, rx, ry) => {
                let (ux, uy) = (n.0 / rx, n.1 / ry);
                let (vx, vy) = ((p.0 - cx) / rx, (p.1 - cy) / ry);
                let a = ux * ux + uy * uy;
                let b = 2.0 * (ux * vx + uy * vy);
                let disc = b * b - 4.0 * a * (vx * vx + vy * vy - 1.0);
                if a != 0.0 && disc >= 0.0 {
                    spans.push(((-b - disc.sqrt()) / (2.0 * a), (-b + disc.sqrt()) / (2.0 * a)));
                }
            }
        }
    }
    let reach = |s: &[(f64, f64)]| -> f64 {
        let mut far = 0.0;
        let mut grown = true;
        while grown {
            grown = false;
            for &(lo, hi) in s {
                if lo <= far && hi > far {
                    far = hi;
                    grown = true;
                }
            }
        }
        far
    };
    let neg: Vec<(f64, f64)> = spans.iter().map(|&(lo, hi)| (-hi, -lo)).collect();
    (reach(&neg), reach(&spans))
}

pub(crate) struct Route {
    /// a loop (cubic) or a polyline
    pub looped: bool,
    /// x, y pairs, from the outline of the first end to the outline of the second
    pub points: Vec<f64>,
    pub controls: [(f64, f64); 2],
    /// the ways the arrowheads at the start and the end point
    pub sd: (f64, f64),
    pub ed: (f64, f64),
    /// the stretch the label sits on: x0, y0, x1, y1
    pub stretch: [f64; 4],
    /// the side of that stretch the label is pushed to
    pub n: (f64, f64),
    /// when set, the label stays over the line and moves that way by at most this much
    pub lean: f64,
    pub room: f64,
}

type Line = [f64; 4];

fn unit_normal(l: Line) -> (f64, f64) {
    let len = (l[2] - l[0]).hypot(l[3] - l[1]);
    let len = if len == 0.0 { 1.0 } else { len };
    (-(l[3] - l[1]) / len, (l[2] - l[0]) / len)
}

fn nearest_side(outer: &Outline, inner: &Outline) -> (f64, f64) {
    let left = inner.x - outer.x;
    let right = outer.x + outer.w - inner.x - inner.w;
    let top = inner.y - outer.y;
    let bottom = outer.y + outer.h - inner.y - inner.h;
    let least = left.min(right).min(top).min(bottom);
    if least == left || least == right {
        (if least == left { outer.x } else { outer.x + outer.w }, inner.cy())
    } else {
        (inner.cx(), if least == bottom { outer.y + outer.h } else { outer.y })
    }
}

fn nested_line(outer: &Outline, inner: &Outline, down: bool, shift: f64) -> Line {
    let (ox, oy) = nearest_side(outer, inner);
    let n = unit_normal([ox, oy, inner.cx(), inner.cy()]);
    let s = if down { shift } else { -shift };
    let (sx, sy) = (ox + n.0 * s, oy + n.1 * s);
    let (ix, iy) = (inner.cx() + n.0 * s, inner.cy() + n.1 * s);
    let t = hit(inner, (sx, sy), (ix, iy)).min(1.0);
    let (mx, my) = (sx + (ix - sx) * t, sy + (iy - sy) * t);
    if down { [sx, sy, mx, my] } else { [mx, my, sx, sy] }
}

fn base_line(oa: &Outline, ob: &Outline) -> Line {
    let (a, b) = (port_box(oa), port_box(ob));
    let x0 = a.x.max(b.x);
    let x1 = (a.x + a.w).min(b.x + b.w);
    let y0 = a.y.max(b.y);
    let y1 = (a.y + a.h).min(b.y + b.h);
    if x0 < x1 {
        return [(x0 + x1) / 2.0, a.cy(), (x0 + x1) / 2.0, b.cy()];
    }
    if y0 < y1 {
        return [a.cx(), (y0 + y1) / 2.0, b.cx(), (y0 + y1) / 2.0];
    }
    [a.cx(), a.cy(), b.cx(), b.cy()]
}

fn apart_line(a: &Outline, b: &Outline, shift: f64) -> Line {
    let [mut px, mut py, mut qx, mut qy] = base_line(a, b);
    let len = (qx - px).hypot(qy - py);
    let len = if len == 0.0 { 1.0 } else { len };
    let nx = -(qy - py) / len * shift;
    let ny = (qx - px) / len * shift;
    let mut ta = hit(a, (qx + nx, qy + ny), (px + nx, py + ny));
    let mut tb = hit(b, (px + nx, py + ny), (qx + nx, qy + ny));
    if ta <= 1.0 && tb <= 1.0 {
        px += nx;
        py += ny;
        qx += nx;
        qy += ny;
    } else {
        (px, py, qx, qy) = (a.cx(), a.cy(), b.cx(), b.cy());
        ta = hit(a, (qx, qy), (px, py)).min(1.0);
        tb = hit(b, (px, py), (qx, qy)).min(1.0);
    }
    [qx + (px - qx) * ta, qy + (py - qy) * ta, px + (qx - px) * tb, py + (qy - py) * tb]
}

fn connect(a: &Outline, b: &Outline, shift: f64) -> Line {
    let down = a.contains(b);
    if down || b.contains(a) {
        return if down { nested_line(a, b, true, shift) } else { nested_line(b, a, false, shift) };
    }
    apart_line(a, b, shift)
}

/// the room two joined shapes leave for relations side by side
pub(crate) fn pair_room(a: &Outline, b: &Outline) -> f64 {
    let down = a.contains(b);
    if down || b.contains(a) {
        let (outer, inner) = if down { (a, b) } else { (b, a) };
        let middle = (inner.cx(), inner.cy());
        let (ox, oy) = nearest_side(outer, inner);
        let n = unit_normal([ox, oy, middle.0, middle.1]);
        let (u, v) = inside_along(inner, middle, n);
        return (u.min(v) - PORT_INSET).max(0.0);
    }
    let line = base_line(a, b);
    let n = unit_normal(line);
    let (pa, pb) = (port_box(a), port_box(b));
    let r = inside_along(&pa, (line[0], line[1]), n);
    let s = inside_along(&pb, (line[2], line[3]), n);
    (r.0.min(r.1).min(s.0).min(s.1) - PORT_INSET).max(0.0)
}

const NEAR: f64 = 6.0;
const FRAME_NEAR: f64 = 3.0;
const PORT_STEP: f64 = 12.0;
const PORT_CANDIDATES: usize = 4;
const PORT_TRIES: usize = 9;
const LANE: f64 = 20.0;
const LANE_STEP: f64 = 7.0;
const LANE_TRIES: usize = 4;
const ACROSS_TRIES: usize = 9;
const LANE_SPLIT: f64 = 4.0;
const ELBOW_CROSSING_COST: f64 = 1e6;
const DETOUR_CROSSING_COST: f64 = 8.0;
pub(crate) const LEAN: f64 = 30.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// the stretches lines already run along, so that new lines keep clear of them
#[derive(Default)]
pub(crate) struct Lanes {
    /// (at, lo, hi) triples of upright and level stretches
    upright: Vec<f64>,
    level: Vec<f64>,
    frames: [Vec<f64>; 2],
    taken: HashMap<usize, Vec<(Side, f64)>>,
}

impl Lanes {
    pub fn frame(&mut self, b: &Outline) {
        let (x, y, w, h) = (b.x, b.y, b.w, b.h);
        self.frames[0].extend([x, y, y + h, x + w, y, y + h]);
        self.frames[1].extend([y, x, x + w, y + h, x, x + w]);
    }

    fn free(&self, upright: bool, at: f64, a0: f64, a1: f64) -> bool {
        let (lo, hi) = (a0.min(a1), a0.max(a1));
        let near = |list: &[f64], gap: f64| list.chunks_exact(3).any(|t| (t[0] - at).abs() < gap && t[1] < hi && t[2] > lo);
        !near(if upright { &self.upright } else { &self.level }, NEAR) && !near(&self.frames[if upright { 0 } else { 1 }], FRAME_NEAR)
    }

    fn crossings(&self, p: &[f64]) -> usize {
        let mut count = 0;
        for i in (2..p.len()).step_by(2) {
            let upright = p[i] == p[i - 2];
            let at = if upright { p[i] } else { p[i + 1] };
            let (a, b) = if upright { (p[i - 1], p[i + 1]) } else { (p[i - 2], p[i]) };
            let (lo, hi) = (a.min(b), a.max(b));
            let list = if upright { &self.level } else { &self.upright };
            count += list.chunks_exact(3).filter(|t| t[0] > lo && t[0] < hi && t[1] < at && t[2] > at).count();
        }
        count
    }

    fn take(&mut self, p: &[f64]) {
        for i in (2..p.len()).step_by(2) {
            if p[i] == p[i - 2] {
                self.upright.extend([p[i], p[i - 1].min(p[i + 1]), p[i - 1].max(p[i + 1])]);
            } else if p[i + 1] == p[i - 1] {
                self.level.extend([p[i + 1], p[i - 2].min(p[i]), p[i - 2].max(p[i])]);
            }
        }
    }

    fn ports(&self, id: usize, side: Side, want: f64, lo: f64, hi: f64) -> Vec<f64> {
        let used = self.taken.get(&id).map(|v| v.as_slice()).unwrap_or(&[]);
        let mut out = vec![];
        for k in 0..PORT_TRIES {
            if out.len() >= PORT_CANDIDATES {
                break;
            }
            let at = want + if k & 1 == 1 { 1.0 } else { -1.0 } * ((k as f64) / 2.0).ceil() * PORT_STEP;
            if at < lo || at > hi {
                continue;
            }
            if used.iter().all(|&(s, u)| !(s == side && (u - at).abs() < PORT_STEP)) {
                out.push(at);
            }
        }
        if out.is_empty() { vec![want] } else { out }
    }

    fn claim(&mut self, id: usize, side: Side, at: f64) {
        self.taken.entry(id).or_default().push((side, at));
    }
}

fn sides_of(o: &Outline) -> (f64, f64, f64, f64) {
    (o.x, o.y, o.x + o.w, o.y + o.h)
}

fn crosses(points: &[f64], b: (f64, f64, f64, f64)) -> bool {
    (2..points.len()).step_by(2).any(|i| {
        let (px, py) = (points[i - 2], points[i - 1]);
        hit_rect(b, (px, py), (points[i] - px, points[i + 1] - py)) <= 1.0
    })
}

fn clear_of(points: &[f64], others: &[Outline], a: usize, b: usize) -> bool {
    others.iter().all(|o| o.id == a || o.id == b || !crosses(points, sides_of(o)))
}

fn bent(points: Vec<f64>, along: usize, n: (f64, f64), lean: f64, room: f64) -> Route {
    let len = points.len();
    let sg = |v: f64| if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 };
    Route {
        looped: false,
        sd: (-sg(points[2] - points[0]), -sg(points[3] - points[1])),
        ed: (sg(points[len - 2] - points[len - 4]), sg(points[len - 1] - points[len - 3])),
        stretch: [points[along], points[along + 1], points[along + 2], points[along + 3]],
        n,
        lean,
        room,
        controls: [(0.0, 0.0); 2],
        points,
    }
}

fn across(lo: f64, hi: f64) -> Vec<f64> {
    let mid = (lo + hi) / 2.0;
    let step = LANE_STEP.max((hi - lo) / LANE_SPLIT);
    (0..ACROSS_TRIES).map(|k| mid + if k & 1 == 1 { 1.0 } else { -1.0 } * ((k as f64) / 2.0).ceil() * step).filter(|&at| at >= lo + NEAR && at <= hi - NEAR).collect()
}

fn ports_on(lanes: &Lanes, b: &Outline, side: Side, want: f64) -> Vec<f64> {
    let upright = matches!(side, Side::Left | Side::Right);
    let port = if upright { port_box(b) } else { *b };
    let (lo, hi) = if upright { (port.y + PORT_INSET, port.y + port.h - PORT_INSET) } else { (port.x + PORT_INSET, port.x + port.w - PORT_INSET) };
    lanes.ports(b.id, side, want.max(lo).min(hi), lo, hi)
}

fn elbow(a: &Outline, b: &Outline, others: &[Outline], lanes: &mut Lanes) -> Option<Route> {
    let (ax, ay, bx, by) = (a.cx(), a.cy(), b.cx(), b.cy());
    let mut best: Option<(Vec<f64>, f64, bool, [Side; 2])> = None;
    let consider = |lanes: &Lanes, best: &mut Option<(Vec<f64>, f64, bool, [Side; 2])>, points: Vec<f64>, upright: bool, sides: [Side; 2]| {
        if !clear_of(&points, others, a.id, b.id) {
            return;
        }
        for i in (2..points.len()).step_by(2) {
            let up = points[i] == points[i - 2];
            if !lanes.free(up, if up { points[i] } else { points[i + 1] }, if up { points[i - 1] } else { points[i - 2] }, if up { points[i + 1] } else { points[i] }) {
                return;
            }
        }
        let mut cost = lanes.crossings(&points) as f64 * ELBOW_CROSSING_COST;
        for i in (2..points.len()).step_by(2) {
            cost += (points[i] - points[i - 2]).abs() + (points[i + 1] - points[i - 1]).abs();
        }
        if best.as_ref().is_none_or(|b| cost < b.1) {
            *best = Some((points, cost, upright, sides));
        }
    };
    let sgn = |v: f64| if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 };
    if a.x + a.w <= b.x || b.x + b.w <= a.x {
        let right = bx > ax;
        let down = sgn(by - ay);
        let sides = if right { [Side::Right, Side::Left] } else { [Side::Left, Side::Right] };
        let p0s = ports_on(lanes, a, sides[0], ay + down * a.h / 4.0);
        let p1s = ports_on(lanes, b, sides[1], by - down * b.h / 4.0);
        let lns = across(if right { a.x + a.w } else { b.x + b.w }, if right { b.x } else { a.x });
        'outer: for &y0 in &p0s {
            for &y1 in &p1s {
                for &lane in &lns {
                    let x0 = lane + (ax - lane) * hit(a, (lane, y0), (ax, y0)).min(1.0);
                    let x1 = lane + (bx - lane) * hit(b, (lane, y1), (bx, y1)).min(1.0);
                    let before = best.as_ref().map(|b| b.1);
                    consider(lanes, &mut best, vec![x0, y0, lane, y0, lane, y1, x1, y1], true, sides);
                    if best.as_ref().map(|b| b.1) != before {
                        break 'outer;
                    }
                }
            }
        }
    }
    if a.y + a.h <= b.y || b.y + b.h <= a.y {
        let below = by > ay;
        let sideways = sgn(bx - ax);
        let sides = if below { [Side::Bottom, Side::Top] } else { [Side::Top, Side::Bottom] };
        let p0s = ports_on(lanes, a, sides[0], ax + sideways * a.w / 4.0);
        let p1s = ports_on(lanes, b, sides[1], bx - sideways * b.w / 4.0);
        let lns = across(if below { a.y + a.h } else { b.y + b.h }, if below { b.y } else { a.y });
        'outer2: for &x0 in &p0s {
            for &x1 in &p1s {
                for &lane in &lns {
                    let y0 = lane + (ay - lane) * hit(a, (x0, lane), (x0, ay)).min(1.0);
                    let y1 = lane + (by - lane) * hit(b, (x1, lane), (x1, by)).min(1.0);
                    let before = best.as_ref().map(|b| b.1);
                    consider(lanes, &mut best, vec![x0, y0, x0, lane, x1, lane, x1, y1], false, sides);
                    if best.as_ref().map(|b| b.1) != before {
                        break 'outer2;
                    }
                }
            }
        }
    }
    let (points, _, upright, sides) = best?;
    lanes.take(&points);
    lanes.claim(a.id, sides[0], if upright { points[1] } else { points[0] });
    lanes.claim(b.id, sides[1], if upright { points[7] } else { points[6] });
    Some(bent(points, 2, (0.0, 0.0), 0.0, if upright { NARROW } else { WIDE }))
}

fn detour_side(upright: bool, forward: bool) -> Side {
    if upright {
        if forward { Side::Right } else { Side::Left }
    } else if forward {
        Side::Bottom
    } else {
        Side::Top
    }
}

fn detour(a: &Outline, b: &Outline, others: &[Outline], lanes: &mut Lanes, upright: bool, line: Line) -> Route {
    let [sx, sy, ex, ey] = line;
    let in_the_way = |o: &Outline| o.id != a.id && o.id != b.id && hit_rect(sides_of(o), (sx, sy), (ex - sx, ey - sy)) <= 1.0;
    let lane_on = |forward: bool| -> f64 {
        let mut lane = if forward { f64::NEG_INFINITY } else { f64::INFINITY };
        let widen = |o: &Outline, lane: &mut f64| {
            let edge = if upright { o.x } else { o.y };
            *lane = if forward { lane.max(edge + if upright { o.w } else { o.h }) } else { lane.min(edge) };
        };
        widen(a, &mut lane);
        widen(b, &mut lane);
        for o in others {
            if in_the_way(o) {
                widen(o, &mut lane);
            }
        }
        lane
    };
    let lo = if upright { a.y.min(b.y) } else { a.x.min(b.x) };
    let hi = if upright { (a.y + a.h).max(b.y + b.h) } else { (a.x + a.w).max(b.x + b.w) };
    let outside = |forward: bool, lane: f64| -> bool {
        others.iter().all(|o| {
            if o.id == a.id || o.id == b.id {
                return true;
            }
            let near = if upright { o.y < hi && o.y + o.h > lo } else { o.x < hi && o.x + o.w > lo };
            let start = if upright { o.x } else { o.y };
            let end = start + if upright { o.w } else { o.h };
            !(near && if forward { end > lane } else { start < lane })
        })
    };
    let (ax, ay, bx, by) = (a.cx(), a.cy(), b.cx(), b.cy());
    let sgn = |v: f64| if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 };
    let towards = if upright { sgn(by - ay) } else { sgn(bx - ax) };
    struct Way {
        points: Vec<f64>,
        side: Side,
        p0: f64,
        p1: f64,
        step: usize,
    }
    let along = |forward: bool, lanes: &Lanes| -> Way {
        let lane = lane_on(forward);
        let sign = if forward { 1.0 } else { -1.0 };
        let side = detour_side(upright, forward);
        let (p0, p1) = if upright {
            (ports_on(lanes, a, side, ay + towards * a.h / 4.0)[0], ports_on(lanes, b, side, by - towards * b.h / 4.0)[0])
        } else {
            (ports_on(lanes, a, side, ax + towards * a.w / 4.0)[0], ports_on(lanes, b, side, bx - towards * b.w / 4.0)[0])
        };
        let points_at = |at: f64| -> Vec<f64> {
            if upright {
                let x0 = at + (ax - at) * hit(a, (at, p0), (ax, p0)).min(1.0);
                let x1 = at + (bx - at) * hit(b, (at, p1), (bx, p1)).min(1.0);
                vec![x0, p0, at, p0, at, p1, x1, p1]
            } else {
                let y0 = at + (ay - at) * hit(a, (p0, at), (p0, ay)).min(1.0);
                let y1 = at + (by - at) * hit(b, (p1, at), (p1, by)).min(1.0);
                vec![p0, y0, p0, at, p1, at, p1, y1]
            }
        };
        let mut points = points_at(lane + sign * LANE);
        for k in 0..=LANE_TRIES {
            let at = lane + sign * (LANE + k as f64 * LANE_STEP);
            let tried = points_at(at);
            if !clear_of(&tried, others, a.id, b.id) {
                continue;
            }
            points = tried;
            if lanes.free(upright, at, p0, p1) {
                return Way { points, side, p0, p1, step: k };
            }
        }
        Way { points, side, p0, p1, step: LANE_TRIES + 1 }
    };
    let natural = if upright { ey > sy } else { ex < sx };
    let out = outside(natural, lane_on(natural));
    let back = outside(!natural, lane_on(!natural));
    let first = along(natural, lanes);
    let other = if out == back { Some(along(!natural, lanes)) } else { None };
    let cost = |w: &Way, lanes: &Lanes| lanes.crossings(&w.points) as f64 * DETOUR_CROSSING_COST + w.step as f64;
    let mut forward = natural;
    if back && !out {
        forward = !natural;
    } else if other.as_ref().is_some_and(|o| cost(o, lanes) < cost(&first, lanes)) {
        forward = !natural;
    }
    let way = if forward == natural { first } else { other.unwrap_or_else(|| along(!natural, lanes)) };
    let sign = if forward { 1.0 } else { -1.0 };
    lanes.take(&way.points);
    lanes.claim(a.id, way.side, way.p0);
    lanes.claim(b.id, way.side, way.p1);
    if upright { bent(way.points, 2, (sign, 0.0), LEAN, NARROW) } else { bent(way.points, 2, (0.0, 0.0), 0.0, WIDE) }
}

/// a line that crosses a shape in the way goes round it: a detour round the shapes for a level or
/// upright line, an elbow through the gaps for a diagonal one; a diagonal no elbow clears (which
/// Mermaid routes through the channels between shapes) stays straight
fn around(a: &Outline, b: &Outline, others: &[Outline], lanes: &mut Lanes, line: Line) -> Option<Route> {
    let [sx, sy, ex, ey] = line;
    let in_the_way = |o: &Outline| o.id != a.id && o.id != b.id && hit_rect(sides_of(o), (sx, sy), (ex - sx, ey - sy)) <= 1.0;
    if a.contains(b) || b.contains(a) || !others.iter().any(in_the_way) {
        return None;
    }
    let upright = sx == ex;
    if upright || sy == ey {
        return Some(detour(a, b, others, lanes, upright, line));
    }
    elbow(a, b, others, lanes)
}

pub(crate) fn route(a: &Outline, b: &Outline, shift: f64, same: bool, nth: usize, count: usize, others: &[Outline], lanes: &mut Lanes) -> Route {
    if same {
        return loop_route(a, nth, count);
    }
    let l = connect(a, b, shift);
    if let Some(r) = around(a, b, others, lanes, l) {
        return r;
    }
    let len = (l[2] - l[0]).hypot(l[3] - l[1]);
    let len = if len == 0.0 { 1.0 } else { len };
    let (dx, dy) = ((l[2] - l[0]) / len, (l[3] - l[1]) / len);
    let sign = if shift > 0.0 { 1.0 } else if shift < 0.0 { -1.0 } else { 0.0 };
    if l[0] == l[2] || l[1] == l[3] {
        lanes.take(&l);
    }
    Route {
        looped: false,
        points: l.to_vec(),
        controls: [(0.0, 0.0); 2],
        sd: (-dx, -dy),
        ed: (dx, dy),
        stretch: l,
        n: (sign * -dy, sign * dx),
        lean: 0.0,
        room: if dx.abs() > dy.abs() { NARROW } else { WIDE },
    }
}

fn loop_route(a: &Outline, nth: usize, count: usize) -> Route {
    let (middle, half) = if count == 1 {
        (a.cy(), (a.h / 2.0 - LOOP_SPREAD_INSET).max(0.0))
    } else {
        let at = (a.x + a.w - SHAPE_RADIUS, a.cy());
        let (up, down) = inside_along(a, at, (0.0, 1.0));
        (a.cy() + (down - up) / 2.0, ((up + down) / 2.0 - LOOP_SPREAD_INSET).max(0.0))
    };
    let spread = (half / (2.0 * count as f64 - 1.0)).min(LOOP_SPREAD);
    let x = a.x + a.w;
    let y = middle + (4.0 * nth as f64 - 2.0 * (count as f64 - 1.0)) * spread;
    let far = x + LOOP;
    let end_at = |yy: f64| far + (a.cx() - far) * hit(a, (far, yy), (a.cx(), yy)).min(1.0);
    let (sx, ex) = (end_at(y - spread), end_at(y + spread));
    let len = LOOP.hypot(spread);
    let (ux, uy) = (LOOP / len, spread / len);
    Route {
        looped: true,
        points: vec![sx, y - spread, ex, y + spread],
        controls: [(far, y - spread * 2.0), (far, y + spread * 2.0)],
        sd: (-ux, uy),
        ed: (-ux, -uy),
        stretch: [far + 4.0, y, far + 4.0, y],
        n: (1.0, 0.0),
        lean: 0.0,
        room: 64.0,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub port_middle: Option<f64>,
    pub gap_after: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dir {
    Tb,
    Bt,
    Lr,
    Rl,
}

pub(crate) fn dir_of(s: Option<&str>) -> Option<Dir> {
    Some(match s? {
        "TB" => Dir::Tb,
        "BT" => Dir::Bt,
        "LR" => Dir::Lr,
        "RL" => Dir::Rl,
        _ => return None,
    })
}

pub(crate) struct Group {
    /// `-1` for the top level
    pub index: i64,
    pub parent: i64,
    pub depth: usize,
    pub kids: Vec<usize>,
    pub nodes: Vec<usize>,
    pub head: f64,
    pub head_w: f64,
    pub dir: Option<Dir>,
    pub b: GBox,
}

pub(crate) struct Spacing {
    pub shape_gap_x: f64,
    pub shape_gap_y: f64,
    pub group_gap_x: f64,
    pub group_gap_y: f64,
    pub pad: f64,
    pub next_line_padding_x: f64,
    pub head_pad_x: f64,
    pub shape_in_row: usize,
    pub boundary_in_row: usize,
}

/// the boundaries' parents with every parent cycle broken: on each cycle the boundary first in the
/// model goes to the top level
pub(crate) fn broken_cycles(doc: &Document) -> (Vec<i64>, Vec<usize>) {
    let n = doc.boundaries.len();
    let mut parents: Vec<i64> = doc.boundaries.iter().map(|b| if b.parent >= 0 && (b.parent as usize) < n { b.parent } else { -1 }).collect();
    let mut state = vec![0u8; n];
    let mut moved = vec![];
    for start in 0..n {
        if state[start] != 0 {
            continue;
        }
        let mut walk = vec![];
        let mut at = start as i64;
        while at >= 0 && state[at as usize] == 0 {
            state[at as usize] = 1;
            walk.push(at as usize);
            at = parents[at as usize];
        }
        if at >= 0 && state[at as usize] == 1 {
            let pos = walk.iter().position(|&w| w == at as usize).unwrap_or(0);
            let first = *walk[pos..].iter().min().unwrap_or(&0);
            parents[first] = -1;
            moved.push(first);
        }
        for i in walk {
            state[i] = 2;
        }
    }
    (parents, moved)
}

struct Rows {
    per_row: usize,
    gap_x: f64,
    gap_y: f64,
    indent: f64,
}

fn middle_of(b: &GBox) -> f64 {
    b.port_middle.unwrap_or(b.h / 2.0)
}

fn horizontal(boxes: &mut [GBox], r: &Rows, reversed: bool) -> (f64, f64) {
    let per = r.per_row.max(1);
    let least = if boxes.len() > per { r.indent.min(0.0) } else { 0.0 };
    struct Line {
        from: usize,
        to: usize,
        middle: Option<f64>,
        h: f64,
    }
    let mut lines: Vec<Line> = vec![];
    let mut width = 0.0f64;
    let mut from = 0;
    while from < boxes.len() {
        let to = boxes.len().min(from + per);
        // place across
        let mut at = (if from == 0 { 0.0 } else { r.indent }) - least;
        for i in from..to {
            boxes[i].x = at;
            at += boxes[i].w + if i + 1 < to { r.gap_x.max(boxes[i].gap_after) } else { 0.0 };
        }
        width = width.max(at);
        let members = &boxes[from..to];
        let aligned = members.iter().any(|b| b.port_middle.is_some());
        let middle = if aligned { Some(members.iter().map(middle_of).fold(f64::NEG_INFINITY, f64::max)) } else { None };
        let h = members.iter().map(|b| middle.map_or(0.0, |m| m - middle_of(b)) + b.h).fold(0.0, f64::max);
        lines.push(Line { from, to, middle, h });
        from += per;
    }
    let mut y = 0.0;
    let order: Vec<usize> = if reversed { (0..lines.len()).rev().collect() } else { (0..lines.len()).collect() };
    for li in order {
        let line = &lines[li];
        for i in line.from..line.to {
            let off = match line.middle {
                Some(m) => m - middle_of(&boxes[i]),
                None => {
                    if reversed {
                        line.h - boxes[i].h
                    } else {
                        0.0
                    }
                }
            };
            boxes[i].y = y + off;
        }
        y += line.h + r.gap_y;
    }
    (width, if boxes.is_empty() { 0.0 } else { y - r.gap_y })
}

fn rows(boxes: &mut [GBox], r: &Rows, dir: Dir) -> (f64, f64) {
    let (columns, reversed) = match dir {
        Dir::Tb => (false, false),
        Dir::Bt => (false, true),
        Dir::Lr => (true, false),
        Dir::Rl => (true, true),
    };
    if !columns {
        return horizontal(boxes, r, reversed);
    }
    let mut swapped: Vec<GBox> = boxes.iter().map(|b| GBox { x: b.y, y: b.x, w: b.h, h: b.w, port_middle: None, gap_after: 0.0 }).collect();
    let sr = Rows { per_row: r.per_row, gap_x: r.gap_y, gap_y: r.gap_x, indent: r.indent };
    let (height, width) = horizontal(&mut swapped, &sr, false);
    for (b, s) in boxes.iter_mut().zip(&swapped) {
        b.x = s.y;
        b.y = s.x;
    }
    if reversed {
        for b in boxes.iter_mut() {
            b.x = width - b.x - b.w;
        }
    }
    (width, height)
}

/// lays out the groups: `order` has parents before children and `order[0]` is the top level;
/// `nodes` are the elements' boxes; `header` measures a boundary's header for the width its
/// contents take and gives `(head, head_w)`
pub(crate) fn place_grid(order: &mut [Group], nodes: &mut [GBox], s: &Spacing, mut header: impl FnMut(usize, f64) -> (f64, f64)) {
    // order index of each group by model index
    let mut offsets: Vec<(f64, f64, f64, f64)> = vec![(0.0, 0.0, 0.0, 0.0); order.len()];
    for gi in (0..order.len()).rev() {
        let dir = order[gi].dir.unwrap_or(Dir::Tb);
        let columns = matches!(dir, Dir::Lr | Dir::Rl);
        let reversed = matches!(dir, Dir::Bt | Dir::Rl);
        let ids = order[gi].nodes.clone();
        let mut nb: Vec<GBox> = ids.iter().map(|&i| nodes[i]).collect();
        let (grid_w, grid_h) = rows(&mut nb, &Rows { per_row: s.shape_in_row, gap_x: s.shape_gap_x, gap_y: s.shape_gap_y, indent: s.next_line_padding_x }, dir);
        for (&i, b) in ids.iter().zip(&nb) {
            nodes[i].x = b.x;
            nodes[i].y = b.y;
        }
        let kid_ids = order[gi].kids.clone();
        let mut kb: Vec<GBox> = kid_ids.iter().map(|&k| order[k].b).collect();
        let (kids_w, kids_h) = rows(&mut kb, &Rows { per_row: s.boundary_in_row, gap_x: s.group_gap_x, gap_y: s.group_gap_y, indent: 0.0 }, dir);
        for (&k, b) in kid_ids.iter().zip(&kb) {
            order[k].b.x = b.x;
            order[k].b.y = b.y;
        }
        let gap = if columns { s.group_gap_x } else { s.group_gap_y };
        let nodes_size = if columns { grid_w } else { grid_h };
        let kids_size = if columns { kids_w } else { kids_h };
        let between = if nodes_size > 0.0 && kids_size > 0.0 { gap } else { 0.0 };
        let (after_nodes, after_kids) = (nodes_size + between, kids_size + between);
        let (n_off, k_off) = if reversed { (after_kids, 0.0) } else { (0.0, after_nodes) };
        offsets[gi] = if columns { (n_off, 0.0, k_off, 0.0) } else { (0.0, n_off, 0.0, k_off) };
        let content_w = if columns { grid_w + between + kids_w } else { grid_w.max(kids_w) };
        if order[gi].index < 0 {
            order[gi].b.w = content_w;
            order[gi].b.h = if columns { grid_h.max(kids_h) } else { grid_h + between + kids_h };
            continue;
        }
        let (head, head_w) = header(gi, content_w);
        order[gi].head = head;
        order[gi].head_w = head_w;
        order[gi].b.w = (content_w + 2.0 * s.pad).max(head_w + 2.0 * s.head_pad_x);
        order[gi].b.h = if columns { head + s.pad + grid_h.max(kids_h) + s.pad } else { head + s.pad + grid_h + between + kids_h + s.pad };
    }
    for gi in 0..order.len() {
        let top = order[gi].index < 0;
        let left = order[gi].b.x + if top { 0.0 } else { s.pad };
        let first = order[gi].b.y + if top { 0.0 } else { order[gi].head + s.pad };
        let at = offsets[gi];
        for &n in &order[gi].nodes.clone() {
            nodes[n].x += left + at.0;
            nodes[n].y += first + at.1;
        }
        let depth = order[gi].depth;
        for &k in &order[gi].kids.clone() {
            order[k].b.x += left + at.2;
            order[k].b.y += first + at.3;
            order[k].depth = depth + 1;
        }
    }
}

/// how a stack of tags between two shapes is arranged
#[derive(PartialEq, Eq)]
pub(crate) enum Stack {
    Column,
    Stagger,
    Squeezed,
}

pub(crate) fn stack_of(count: usize, room: f64, tag_step: f64) -> Stack {
    let span = count.saturating_sub(1) as f64 * tag_step;
    if span <= 2.0 * room {
        Stack::Column
    } else if span / 2.0 <= 2.0 * room {
        Stack::Stagger
    } else {
        Stack::Squeezed
    }
}

/// by-alias index helper
pub(crate) fn first_by_alias<'a>(aliases: impl Iterator<Item = &'a str>) -> HashMap<&'a str, usize> {
    let mut m = HashMap::new();
    for (i, a) in aliases.enumerate() {
        m.entry(a).or_insert(i);
    }
    m
}
