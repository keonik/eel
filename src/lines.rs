use crate::flowdraw::{Flow, Placed, Shape, Sized, Stroke};
use crate::pinned::{self, Rect};
use std::fmt::Write;

type Pt = (f32, f32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lines {
    #[default]
    Straight,
    Curved,
    Orthogonal,
}

impl Lines {
    pub const NAMES: [&str; 3] = ["straight", "curved", "orthogonal"];

    pub fn parse(name: &str) -> Result<Lines, String> {
        match name {
            "straight" => Ok(Lines::Straight),
            "curved" => Ok(Lines::Curved),
            "orthogonal" => Ok(Lines::Orthogonal),
            _ => Err(format!("unknown line shape `{name}`; use one of: {}", Lines::NAMES.join(", "))),
        }
    }

    pub fn from_mermaid(curve: &str) -> Option<Lines> {
        match curve {
            "linear" => Some(Lines::Straight),
            "basis" | "bumpX" | "bumpY" | "cardinal" | "catmullRom" | "monotoneX" | "monotoneY" | "natural" => Some(Lines::Curved),
            "rounded" | "step" | "stepBefore" | "stepAfter" => Some(Lines::Orthogonal),
            _ => None,
        }
    }
}

pub(crate) fn config_curve(configs: &[serde_json::Value], swimlane: bool) -> Option<String> {
    let last = |section: Option<&str>| {
        configs.iter().rev().find_map(|c| match section {
            Some(s) => c.get(s)?.get("curve")?.as_str(),
            None => c.get("curve")?.as_str(),
        })
    };
    swimlane.then(|| last(Some("swimlane"))).flatten().or_else(|| last(Some("flowchart"))).or_else(|| last(None)).map(str::to_string)
}

#[derive(Clone, Debug, Default)]
pub struct Route {
    pub points: Vec<Pt>,
    pub lines: Lines,
    pub sweeps: Vec<bool>,
    pub clear: [f32; 2],
    pub radii: Vec<f32>,
}

impl Route {
    pub fn straight(points: Vec<Pt>) -> Route {
        Route { points, lines: Lines::Straight, sweeps: Vec::new(), clear: [0.0; 2], radii: Vec::new() }
    }

    fn sweep_at(&self, i: usize) -> bool {
        self.sweeps.get(i).copied().unwrap_or(false) && i + 3 < self.points.len() && sweep_curve(&self.points, i, self.clear).is_some()
    }

    pub fn write_curve(&self, o: &mut String) {
        let p = &self.points;
        let _ = write!(o, "M{:.1},{:.1}", p[0].0, p[0].1);
        let line = |o: &mut String, to: Pt| {
            let _ = write!(o, "L{:.1},{:.1}", to.0, to.1);
        };
        let mut i = 1;
        while i < p.len() {
            if self.sweep_at(i - 1) {
                let [from, c1, c2, to] = sweep_curve(p, i - 1, self.clear).expect("a sweep that fits");
                if dist(p[i - 1], from) > 0.05 {
                    line(o, from);
                }
                let _ = write!(o, "C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}", c1.0, c1.1, c2.0, c2.1, to.0, to.1);
                if dist(to, p[i + 2]) > 0.05 {
                    line(o, p[i + 2]);
                }
                i += 3;
                continue;
            }
            match self.corner(i) {
                Some((from, to)) => {
                    line(o, from);
                    let _ = write!(o, "Q{:.1},{:.1} {:.1},{:.1}", p[i].0, p[i].1, to.0, to.1);
                }
                None => line(o, p[i]),
            }
            i += 1;
        }
    }

    fn corner(&self, i: usize) -> Option<(Pt, Pt)> {
        let p = &self.points;
        if i + 1 >= p.len() {
            return None;
        }
        let (a, b, c) = (p[i - 1], p[i], p[i + 1]);
        let (l1, l2) = (dist(a, b), dist(b, c));
        let k = clear_of_ends(p, i, self.radii.get(i).copied().unwrap_or(CORNER_RADIUS).min(l1 / 2.0).min(l2 / 2.0), self.clear);
        (l1 > 0.01 && l2 > 0.01 && k >= 0.5).then(|| (toward(b, a, k), toward(b, c, k)))
    }

    pub fn flatten(&self) -> Vec<Pt> {
        if self.lines != Lines::Curved {
            return self.points.clone();
        }
        const STEPS: usize = 8;
        let p = &self.points;
        let mut out = vec![p[0]];
        let mut i = 1;
        while i < p.len() {
            if self.sweep_at(i - 1) {
                let [from, c1, c2, to] = sweep_curve(p, i - 1, self.clear).expect("a sweep that fits");
                out.push(from);
                out.extend((1..=STEPS).map(|s| cubic(from, c1, c2, to, s as f32 / STEPS as f32)));
                out.push(p[i + 2]);
                i += 3;
                continue;
            }
            match self.corner(i) {
                Some((from, to)) => {
                    out.push(from);
                    out.extend((1..=4).map(|s| {
                        let t = s as f32 / 4.0;
                        cubic(from, lerp(from, p[i], 2.0 / 3.0), lerp(to, p[i], 2.0 / 3.0), to, t)
                    }));
                }
                None => out.push(p[i]),
            }
            i += 1;
        }
        out.dedup_by(|a, b| dist(*a, *b) < 0.05);
        out
    }
}

pub(crate) fn clear_of_ends(p: &[Pt], i: usize, radius: f32, clear: [f32; 2]) -> f32 {
    let length = |run: &[Pt]| run.windows(2).map(|w| dist(w[0], w[1])).sum::<f32>();
    let mut radius = radius;
    if clear[0] > 0.0 {
        radius = radius.min(length(&p[..=i]) - clear[0]);
    }
    if clear[1] > 0.0 {
        radius = radius.min(length(&p[i..]) - clear[1]);
    }
    radius
}

fn sweep_curve(p: &[Pt], i: usize, clear: [f32; 2]) -> Option<[Pt; 4]> {
    const SHORTEST_S: f32 = 12.0;
    const SHORTEST_BULGE: f32 = 4.0;
    let [a, b, c, d] = [p[i], p[i + 1], p[i + 2], p[i + 3]];
    let length = |run: &[Pt]| run.windows(2).map(|w| dist(w[0], w[1])).sum::<f32>();
    let lead_in = (clear[0] - length(&p[..=i])).max(0.0);
    let lead_out = (clear[1] - length(&p[i + 3..])).max(0.0);
    if lead_in == 0.0 && lead_out == 0.0 {
        return Some([a, b, c, d]);
    }
    let unit = |from: Pt, to: Pt| {
        let l = dist(from, to).max(1e-3);
        ((to.0 - from.0) / l, (to.1 - from.1) / l)
    };
    let (u, v) = (unit(a, b), unit(d, c));
    let from = (a.0 + u.0 * lead_in, a.1 + u.1 * lead_in);
    let to = (d.0 + v.0 * lead_out, d.1 + v.1 * lead_out);
    let along = |origin: Pt, axis: Pt, q: Pt| (q.0 - origin.0) * axis.0 + (q.1 - origin.1) * axis.1;
    let s_shaped = u.0 * v.0 + u.1 * v.1 < 0.0;
    let least = if s_shaped {
        let run = along(from, u, to);
        if run < SHORTEST_S {
            return None;
        }
        run / 2.0
    } else {
        SHORTEST_BULGE
    };
    let (reach_in, reach_out) = (along(from, u, b).max(least), along(to, v, c).max(least));
    Some([from, (from.0 + u.0 * reach_in, from.1 + u.1 * reach_in), (to.0 + v.0 * reach_out, to.1 + v.1 * reach_out), to])
}

fn dist(a: Pt, b: Pt) -> f32 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

fn lerp(a: Pt, b: Pt, t: f32) -> Pt {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn toward(from: Pt, to: Pt, by: f32) -> Pt {
    lerp(from, to, by / dist(from, to).max(1e-3))
}

fn cubic(a: Pt, b: Pt, c: Pt, d: Pt, t: f32) -> Pt {
    let (ab, bc, cd) = (lerp(a, b, t), lerp(b, c, t), lerp(c, d, t));
    lerp(lerp(ab, bc, t), lerp(bc, cd, t), t)
}

pub(crate) fn without_straight_points(points: &[Pt]) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::with_capacity(points.len());
    for &q in points {
        if out.last().is_some_and(|&l| dist(l, q) < 0.05) {
            continue;
        }
        while out.len() >= 2 {
            let (a, b) = (out[out.len() - 2], out[out.len() - 1]);
            let cross = (b.0 - a.0) * (q.1 - b.1) - (b.1 - a.1) * (q.0 - b.0);
            let along = (b.0 - a.0) * (q.0 - b.0) + (b.1 - a.1) * (q.1 - b.1);
            let scale = (b.0 - a.0).abs() + (b.1 - a.1).abs() + (q.0 - b.0).abs() + (q.1 - b.1).abs();
            if cross.abs() <= 1e-3 * scale && along > 0.0 {
                out.pop();
            } else {
                break;
            }
        }
        out.push(q);
    }
    out
}

struct Boxes {
    list: Vec<(Rect, usize)>,
    tallest: f32,
}

impl Boxes {
    fn new(mut list: Vec<(Rect, usize)>) -> Boxes {
        list.sort_by(|a, b| a.0.y0.total_cmp(&b.0.y0));
        let tallest = list.iter().map(|(r, _)| r.y1 - r.y0).fold(0.0, f32::max);
        Boxes { list, tallest }
    }

    fn within(&self, lo: f32, hi: f32) -> impl Iterator<Item = &(Rect, usize)> {
        let from = self.list.partition_point(|(r, _)| r.y0 < lo - self.tallest);
        self.list[from..].iter().take_while(move |(r, _)| r.y0 <= hi).filter(move |(r, _)| r.y1 >= lo)
    }

    fn near(&self, p: Pt, q: Pt, skip: [usize; 2], shrink: f32) -> Vec<Rect> {
        let touches = |&&(r, owner): &&(Rect, usize)| !skip.contains(&owner) && pinned::seg_hits(p, q, r, shrink);
        self.within(p.1.min(q.1) + shrink, p.1.max(q.1) - shrink).filter(touches).map(|&(r, _)| r).collect()
    }

    fn count(&self, p: Pt, q: Pt, skip: [usize; 2], shrink: f32) -> usize {
        self.near(p, q, skip, shrink).len()
    }

    fn hit(&self, p: Pt, q: Pt, skip: [usize; 2], shrink: f32) -> bool {
        self.within(p.1.min(q.1) + shrink.min(0.0), p.1.max(q.1) - shrink.min(0.0)).any(|&(r, owner)| !skip.contains(&owner) && pinned::seg_hits(p, q, r, shrink))
    }
}

const NOBODY: usize = usize::MAX;
const PORT_GAP: f32 = 16.0;
const SHORTEST_KEPT_LEG: f32 = 10.0;
const TRACK: f32 = 10.0;
const CLOSEST_TRACK: f32 = 6.0;
const JOG: f32 = 8.0;
pub const BOX_GAP: f32 = 8.0;
const CORNER_RADIUS: f32 = 24.0;
const TIGHTER_RADII: [f32; 4] = [16.0, 10.0, 6.0, 0.0];

fn outline_y(shape: Shape, r: Rect, x: f32, lower: bool, sideways: bool) -> f32 {
    let flat = if lower { r.y1 } else { r.y0 };
    let (cx, cy) = ((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0);
    let sign = if lower { 1.0 } else { -1.0 };
    let (w, h) = (r.x1 - r.x0, r.y1 - r.y0);
    if matches!(shape, Shape::Circle | Shape::DoubleCircle | Shape::Ellipse | Shape::SmallCircle | Shape::FramedCircle | Shape::FilledCircle | Shape::CrossCirc) {
        let (rx, ry) = if shape == Shape::Ellipse { (w / 2.0, h / 2.0) } else { (w.min(h) / 2.0, w.min(h) / 2.0) };
        let k = 1.0 - ((x - cx) / rx).powi(2);
        return cy + sign * ry * k.max(0.0).sqrt();
    }
    let corners = if sideways {
        crate::flowdraw::polygon(shape, r.y0, r.x0, h, w).map(|c| c.into_iter().map(|(x, y)| (y, x)).collect())
    } else {
        crate::flowdraw::polygon(shape, r.x0, r.y0, w, h)
    };
    let Some(corners): Option<Vec<Pt>> = corners else { return flat };
    let ys = (0..corners.len()).filter_map(|i| {
        let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
        (x >= a.0.min(b.0) && x <= a.0.max(b.0) && (b.0 - a.0).abs() > 1e-3).then(|| a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0))
    });
    let y = if lower { ys.fold(f32::NEG_INFINITY, f32::max) } else { ys.fold(f32::INFINITY, f32::min) };
    if y.is_finite() { y } else { flat }
}

struct End {
    edge: usize,
    last: bool,
    node: usize,
    lower: bool,
    next: f32,
    partner: Option<usize>,
}

struct Jog {
    edge: usize,
    at: usize,
    y: f32,
    band: (f32, f32),
    top: f32,
    bottom: f32,
}

pub(crate) struct Routed {
    pub routes: Vec<Option<Route>>,
    pub moved_labels: Vec<(usize, Pt)>,
    pub crowding: f32,
}

pub(crate) fn flow_routes(flow: &Flow, sized: &[Sized], placed: &Placed, lines: &[Lines], sideways: bool) -> Routed {
    let turn = |p: Pt| if sideways { (p.1, p.0) } else { p };
    let nodes: Vec<Rect> = placed.pos.iter().zip(sized).map(|(&p, s)| {
        let (a, b) = (turn(p), turn((p.0 + s.w, p.1 + s.h)));
        Rect { x0: a.0, y0: a.1, x1: b.0, y1: b.1 }
    }).collect();
    let shape_of = |i: usize| flow.nodes[i].shape;

    let mut out: Vec<Option<Route>> = vec![None; flow.edges.len()];
    let mut paths: Vec<Vec<Pt>> = vec![Vec::new(); flow.edges.len()];
    let mut ends: Vec<End> = Vec::new();
    let mut flat: Vec<usize> = Vec::new();
    for (k, e) in flow.edges.iter().enumerate() {
        let Some(route) = placed.routes.get(k).filter(|r| r.len() >= 2 && e.stroke != Stroke::Invisible) else { continue };
        if lines[k] == Lines::Straight || e.from == e.to {
            continue;
        }
        paths[k] = route.iter().map(|&p| turn(p)).collect();
        let (a, b) = (nodes[e.from], nodes[e.to]);
        leave_bands(&mut paths[k], a, b);
        let path = &paths[k];
        let inner = &path[1..path.len() - 1];
        let side = |r: Rect, next: f32| if next > r.y1 { Some(true) } else if next < r.y0 { Some(false) } else { None };
        let first_next = inner.first().copied().unwrap_or((b.cx(), b.cy()));
        let last_next = inner.last().copied().unwrap_or((a.cx(), a.cy()));
        match (side(a, first_next.1), side(b, last_next.1)) {
            (Some(s0), Some(s1)) => {
                let alone = inner.is_empty();
                ends.push(End { edge: k, last: false, node: e.from, lower: s0, next: first_next.0, partner: alone.then_some(e.to) });
                ends.push(End { edge: k, last: true, node: e.to, lower: s1, next: last_next.0, partner: alone.then_some(e.from) });
            }
            _ => flat.push(k),
        }
    }

    spread_ends(&mut ends, &nodes, &shape_of);
    face_partners(&mut ends, &nodes);
    let mut ports: Vec<[Option<(f32, bool)>; 2]> = vec![[None, None]; flow.edges.len()];
    for end in &ends {
        ports[end.edge][end.last as usize] = Some((end.next, end.lower));
    }

    let solid = Boxes::new(nodes.iter().enumerate().map(|(i, &r)| (r, i)).collect());
    let mut avoid: Vec<(Rect, usize)> = solid.list.clone();
    for (c, &(x, y, w, h)) in placed.clusters.iter().enumerate() {
        let (a, b) = (turn((x, y)), turn((x + w, y + h)));
        let title = if flow.clusters.get(c).is_some_and(|c| !c.title.is_empty()) && !sideways { 24.0 } else { 3.0 };
        avoid.push((Rect { x0: a.0, y0: a.1 - 3.0, x1: b.0, y1: a.1 + title }, NOBODY));
        avoid.push((Rect { x0: a.0, y0: b.1 - 3.0, x1: b.0, y1: b.1 + 3.0 }, NOBODY));
    }
    let mut label_of: Vec<Option<Rect>> = vec![None; flow.edges.len()];
    for (k, e) in flow.edges.iter().enumerate() {
        if let (false, Some(Some((lx, ly))), Some((lw, lh))) = (e.label.is_empty(), placed.labels.get(k), placed.label_sizes.get(k).copied()) {
            let (a, b) = (turn((*lx, *ly)), turn((lx + lw, ly + lh)));
            let r = Rect { x0: a.0, y0: a.1, x1: b.0, y1: b.1 };
            label_of[k] = Some(r);
            avoid.push((r, NOBODY));
        }
    }
    let avoid = Boxes::new(avoid);

    let mut jogs: Vec<Jog> = Vec::new();
    for (k, e) in flow.edges.iter().enumerate() {
        let (Some((x0, lower0)), Some((x1, lower1))) = (ports[k][0], ports[k][1]) else { continue };
        let own = [e.from, e.to];
        let mut way = paths[k].clone();
        let n = way.len();
        way[0] = (x0, outline_y(shape_of(e.from), nodes[e.from], x0, lower0, sideways));
        way[n - 1] = (x1, outline_y(shape_of(e.to), nodes[e.to], x1, lower1, sideways));
        let (first, last) = (way[0].1, way[n - 1].1);
        let mut i = 0;
        way.retain(|p| {
            i += 1;
            i == 1 || i == n || ((p.1 - first).abs() >= SHORTEST_KEPT_LEG && (p.1 - last).abs() >= SHORTEST_KEPT_LEG)
        });
        straighten(&mut way, &solid, own);
        let down = way[0].1 < way[way.len() - 1].1;
        let mut border = (f32::MIN, f32::MAX);
        for (cluster, downstream) in [(e.from_cluster, !down), (e.to_cluster, down)] {
            let Some(&(x, y, w, h)) = cluster.and_then(|c| placed.clusters.get(c)) else { continue };
            let (a, b) = (turn((x, y)), turn((x + w, y + h)));
            if downstream {
                border.1 = border.1.min(a.1);
            } else {
                border.0 = border.0.max(b.1);
            }
        }
        let clear = head_room(e);
        let mut points = vec![way[0]];
        let mut ok = true;
        for w in 1..way.len() {
            let (p, q) = (*points.last().unwrap_or(&way[0]), way[w]);
            if (p.0 - q.0).abs() < 0.5 {
                ok &= !solid.hit(p, q, own, 1.0);
                points.push((p.0, q.1));
                continue;
            }
            let (top, bottom) = if p.1 < q.1 { (p, q) } else { (q, p) };
            let (from, to) = (if w == 1 { clear[0] } else { 0.0 }, if w == way.len() - 1 { clear[1] } else { 0.0 });
            let window = window(top.1, bottom.1, border, if p.1 < q.1 { [from, to] } else { [to, from] });
            let Some((y, band)) = place_jog(top, bottom, window, &solid, &avoid, own, label_of[k]) else {
                ok = false;
                break;
            };
            jogs.push(Jog { edge: k, at: points.len(), y, band, top: window.0 - 2.0, bottom: window.1 + 2.0 });
            points.extend([(p.0, y), (q.0, y), q]);
        }
        if ok {
            out[k] = Some(Route { points, lines: lines[k], sweeps: Vec::new(), clear: head_room(e), radii: Vec::new() });
        } else {
            jogs.retain(|j| j.edge != k);
            flat.push(k);
        }
    }

    let crowding = separate(&mut jogs, &mut out, &solid, flow);

    let mut taken: Vec<(Pt, Pt)> = out.iter().flatten().flat_map(|r| r.points.windows(2).map(|w| (w[0], w[1]))).collect();
    for k in flat {
        let e = &flow.edges[k];
        let (a, b) = (nodes[e.from], nodes[e.to]);
        let obstacles: Vec<Rect> = nodes.iter().enumerate().filter(|&(i, r)| i != e.from && i != e.to && near(*r, a, b)).map(|(_, r)| *r).collect();
        let labelled = !e.label.is_empty();
        let points = labelled.then(|| follow(&paths[k], &solid, [e.from, e.to], a, b)).flatten().unwrap_or_else(|| pinned::route_grid(a, b, &obstacles, &taken, 0, None, pinned::MARGIN));
        taken.extend(points.windows(2).map(|w| (w[0], w[1])));
        out[k] = Some(Route { points, lines: lines[k], sweeps: Vec::new(), clear: head_room(e), radii: Vec::new() });
    }

    let ends_of = |e: &crate::flowdraw::Edge| Ends { need: head_room(e), group: [e.from_cluster, e.to_cluster].map(|c| c.and_then(|c| placed.clusters.get(c)).map(|&(x, y, w, h)| {
        let (a, b) = (turn((x, y)), turn((x + w, y + h)));
        Rect { x0: a.0, y0: a.1, x1: b.0, y1: b.1 }
    })) };
    for (k, e) in flow.edges.iter().enumerate() {
        let Some(route) = &mut out[k] else { continue };
        let own = [e.from, e.to];
        let slide = |end: Pt, next: Pt, x: f32| {
            let node = if dist(end, paths[k][0]) < dist(end, paths[k][paths[k].len() - 1]) { e.from } else { e.to };
            let r = nodes[node];
            (x >= r.x0 + PORT_INSET && x <= r.x1 - PORT_INSET).then(|| (x, outline_y(shape_of(node), r, x, next.1 > end.1, sideways)))
        };
        keep_gap(&mut route.points, &solid, own, &ends_of(e), slide);
    }
    for (k, e) in flow.edges.iter().enumerate() {
        let others: Vec<(Pt, Pt)> = out.iter().enumerate().filter(|&(i, _)| i != k).filter_map(|(_, r)| r.as_ref()).flat_map(|r| r.points.windows(2).map(|w| (w[0], w[1]))).collect();
        if let Some(route) = &mut out[k] {
            lead_into_heads(&mut route.points, &solid, [e.from, e.to], &ends_of(e), &others);
        }
    }
    for (k, e) in flow.edges.iter().enumerate() {
        let Some(route) = &mut out[k] else { continue };
        let own = [e.from, e.to];
        let jog_starts: Vec<Pt> = jogs.iter().filter(|j| j.edge == k).map(|j| route.points[j.at]).collect();
        if route.lines == Lines::Curved {
            drop_crowding_waypoints(&mut route.points);
            route.sweeps = sweeps(route, &jog_starts, &solid, own);
            route.radii = radii(route, &solid, own);
        } else {
            route.points = without_straight_points(&route.points);
        }
        for p in &mut route.points {
            *p = turn(*p);
        }
    }
    let mut moved_labels = Vec::new();
    for (k, e) in flow.edges.iter().enumerate() {
        if e.from != e.to || lines[k] == Lines::Straight || e.stroke == Stroke::Invisible {
            continue;
        }
        let Some(r) = placed.routes.get(k).filter(|r| r.len() == 4) else { continue };
        let (points, by) = widened_loop(r, head_room(e));
        if let (false, Some(Some((x, y)))) = (e.label.is_empty(), placed.labels.get(k)) {
            moved_labels.push((k, (x + by.0, y + by.1)));
        }
        out[k] = Some(Route { points, lines: lines[k], sweeps: vec![lines[k] == Lines::Curved], clear: head_room(e), radii: Vec::new() });
    }
    moved_labels.extend(stray_labels(flow, placed, &out));
    Routed { routes: out, moved_labels, crowding }
}

const LINE_AROUND_A_HEAD: f32 = 6.0;
const SHORTEST_STUB: f32 = 6.0;

fn head_room(e: &crate::flowdraw::Edge) -> [f32; 2] {
    use crate::flowdraw::Head;
    [e.start, e.end].map(|h| match h {
        Head::None => 0.0,
        Head::Arrow => 8.1 + LINE_AROUND_A_HEAD + 0.2,
        Head::Circle => 9.0 + LINE_AROUND_A_HEAD + 0.2,
        Head::Cross => 9.2 + LINE_AROUND_A_HEAD + 0.2,
    })
}

const LOOP_CORNER: f32 = 8.0;

fn widened_loop(route: &[Pt], need: [f32; 2]) -> (Vec<Pt>, Pt) {
    let mut points = route.to_vec();
    let leg = dist(points[0], points[1]);
    let extra = (need[0].max(need[1]) + LOOP_CORNER - leg).max(0.0);
    let by = ((points[1].0 - points[0].0) / leg.max(1e-3) * extra, (points[1].1 - points[0].1) / leg.max(1e-3) * extra);
    for p in &mut points[1..3] {
        *p = (p.0 + by.0, p.1 + by.1);
    }
    (points, by)
}

fn follow(path: &[Pt], solid: &Boxes, own: [usize; 2], a: Rect, b: Rect) -> Option<Vec<Pt>> {
    let mut points = vec![path[0]];
    for &q in &path[1..] {
        let p = points[points.len() - 1];
        if (p.0 - q.0).abs() >= 0.5 && (p.1 - q.1).abs() >= 0.5 {
            let corner = [(p.0, q.1), (q.0, p.1)].into_iter().find(|&c| !solid.hit(p, c, own, 1.0) && !solid.hit(c, q, own, 1.0))?;
            points.push(corner);
        } else if solid.hit(p, q, own, 1.0) {
            return None;
        }
        points.push(q);
    }
    let mut points = without_straight_points(&points);
    let outside = |points: &mut Vec<Pt>, r: Rect| {
        let inside = |p: Pt| p.0 >= r.x0 - 0.5 && p.0 <= r.x1 + 0.5 && p.1 >= r.y0 - 0.5 && p.1 <= r.y1 + 0.5;
        while points.len() > 2 && inside(points[1]) {
            points.remove(0);
        }
        let (p, q) = (points[0], points[1]);
        points[0] = if (p.0 - q.0).abs() < 0.5 { (p.0, q.1.clamp(r.y0, r.y1)) } else { (q.0.clamp(r.x0, r.x1), p.1) };
    };
    outside(&mut points, a);
    points.reverse();
    outside(&mut points, b);
    points.reverse();
    (points.len() >= 2 && points.windows(2).all(|w| dist(w[0], w[1]) > 0.5)).then_some(points)
}

fn stray_labels(flow: &Flow, placed: &Placed, out: &[Option<Route>]) -> Vec<(usize, Pt)> {
    let mut moved = Vec::new();
    for (k, e) in flow.edges.iter().enumerate() {
        let (false, Some(Some((lx, ly))), Some(&(w, h)), Some(route)) = (e.label.is_empty(), placed.labels.get(k), placed.label_sizes.get(k), &out[k]) else { continue };
        let r = Rect { x0: *lx, y0: *ly, x1: lx + w, y1: ly + h };
        if e.from == e.to || route.points.windows(2).any(|s| pinned::seg_hits(s[0], s[1], r, 0.0)) {
            continue;
        }
        let Some(s) = route.points.windows(2).max_by(|a, b| dist(a[0], a[1]).total_cmp(&dist(b[0], b[1]))) else { continue };
        let mid = lerp(s[0], s[1], 0.5);
        moved.push((k, (mid.0 - w / 2.0, mid.1 - h / 2.0)));
    }
    moved
}

fn leave_bands(path: &mut Vec<Pt>, a: Rect, b: Rect) {
    let level = |p: Pt, r: Rect| p.1 >= r.y0 && p.1 <= r.y1;
    while path.len() > 2 && level(path[1], a) {
        path.remove(1);
    }
    while path.len() > 2 && level(path[path.len() - 2], b) {
        path.remove(path.len() - 2);
    }
}

fn near(r: Rect, a: Rect, b: Rect) -> bool {
    const WINDOW: f32 = 200.0;
    r.x1 > a.x0.min(b.x0) - WINDOW && r.x0 < a.x1.max(b.x1) + WINDOW && r.y1 > a.y0.min(b.y0) - WINDOW && r.y0 < a.y1.max(b.y1) + WINDOW
}

fn spread_ends(ends: &mut [End], nodes: &[Rect], shape_of: &dyn Fn(usize) -> Shape) {
    let mut order: Vec<usize> = (0..ends.len()).collect();
    order.sort_by(|&i, &j| {
        let (a, b) = (&ends[i], &ends[j]);
        (a.node, a.lower).cmp(&(b.node, b.lower)).then(a.next.total_cmp(&b.next)).then(a.edge.cmp(&b.edge))
    });
    let mut spots = vec![0.0f32; ends.len()];
    let mut from = 0;
    while from < order.len() {
        let head = &ends[order[from]];
        let group = order[from..].iter().take_while(|&&i| ends[i].node == head.node && ends[i].lower == head.lower).count();
        let r = nodes[head.node];
        let w = r.x1 - r.x0;
        let inset = if matches!(shape_of(head.node), Shape::Rect | Shape::Round | Shape::Subroutine | Shape::Cylinder | Shape::Text) { (w / 8.0).min(8.0) } else { w * 0.2 };
        let (lo, hi) = (r.x0 + inset, r.x1 - inset);
        let gap = if group > 1 { PORT_GAP.min((hi - lo) / (group - 1) as f32) } else { 0.0 };
        let ideal = |i: usize| {
            let end = &ends[i];
            let want = match end.partner {
                Some(other) => {
                    let o = nodes[other];
                    let (l, h) = (r.x0.max(o.x0), r.x1.min(o.x1));
                    if l <= h { (l + h) / 2.0 } else { end.next }
                }
                None => end.next,
            };
            if group == 1 && (want < lo || want > hi) { r.cx() } else { want.clamp(lo, hi) }
        };
        let mut x: Vec<f32> = order[from..from + group].iter().map(|&i| ideal(i)).collect();
        for i in 1..group {
            x[i] = x[i].max(x[i - 1] + gap);
        }
        for i in (0..group).rev() {
            x[i] = x[i].min(hi - gap * (group - 1 - i) as f32);
        }
        for (i, x) in order[from..from + group].iter().zip(x) {
            spots[*i] = x.max(lo);
        }
        from += group;
    }
    for (end, x) in ends.iter_mut().zip(spots) {
        end.next = x;
    }
}

fn face_partners(ends: &mut [End], nodes: &[Rect]) {
    let mut on_side = std::collections::HashMap::<(usize, bool), usize>::new();
    for e in ends.iter() {
        *on_side.entry((e.node, e.lower)).or_default() += 1;
    }
    for i in (0..ends.len()).step_by(2) {
        let (a, b) = (i, i + 1);
        if ends[a].partner.is_none() {
            continue;
        }
        for (free, fixed) in [(a, b), (b, a)] {
            let (node, want) = (ends[free].node, ends[fixed].next);
            let r = nodes[node];
            let inset = (r.x1 - r.x0) / 5.0;
            if on_side[&(node, ends[free].lower)] == 1 && want >= r.x0 + inset && want <= r.x1 - inset {
                ends[free].next = want;
                break;
            }
        }
    }
}

fn straighten(way: &mut [Pt], solid: &Boxes, own: [usize; 2]) {
    let n = way.len();
    let settle = |way: &mut [Pt], fixed: usize, i: usize, after: usize| {
        let x = way[fixed].0;
        let moved = (x, way[i].1);
        if (x - way[i].0).abs() < JOG && !solid.hit(way[fixed], moved, own, 1.0) && !solid.hit(moved, way[after], own, 1.0) {
            way[i] = moved;
        }
    };
    for i in 1..n - 1 {
        settle(way, i - 1, i, i + 1);
    }
    if n > 2 {
        settle(way, n - 1, n - 2, n - 3);
    }
}

fn window(top: f32, bottom: f32, border: (f32, f32), lead: [f32; 2]) -> (f32, f32) {
    let (lo, hi) = (top.max(border.0), bottom.min(border.1));
    if hi - lo >= lead[0] + lead[1] + 4.0 {
        (lo + lead[0], hi - lead[1])
    } else {
        (top, bottom)
    }
}

fn place_jog(top: Pt, bottom: Pt, (lo, hi): (f32, f32), solid: &Boxes, avoid: &Boxes, own: [usize; 2], own_label: Option<Rect>) -> Option<(f32, (f32, f32))> {
    let (left, right) = (top.0.min(bottom.0), top.0.max(bottom.0));
    let mut blocked: Vec<(f32, f32)> = avoid
        .within(lo, hi)
        .filter(|(r, owner)| !own.contains(owner) && r.x1 > left - 2.0 && r.x0 < right + 2.0)
        .map(|(r, _)| (r.y0, r.y1))
        .collect();
    blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut bands = Vec::new();
    let mut from = lo;
    for (a, b) in blocked {
        if a > from {
            bands.push((from, a.min(hi)));
        }
        from = from.max(b);
    }
    if from < hi {
        bands.push((from, hi));
    }
    let mid = (lo + hi) / 2.0;
    let clear_by = |y: f32, level: f32, upright: f32| {
        !solid.hit((top.0, y), (bottom.0, y), own, -level) && !solid.hit(top, (top.0, y), own, -upright) && !solid.hit((bottom.0, y), bottom, own, -upright)
    };
    let clear = |y: f32| clear_by(y, 2.0, -1.0);
    let mut choices: Vec<(f32, f32, (f32, f32))> = bands
        .iter()
        .filter(|(a, b)| b - a >= 4.0)
        .flat_map(|&(a, b)| {
            let margin = ((b - a) / 2.0).min(10.0);
            let m = mid.clamp(a + margin, b - margin);
            [m, (a + b) / 2.0, a + margin, b - margin].map(|y| ((y - mid).abs(), y, (a, b)))
        })
        .collect();
    choices.sort_by(|a, b| a.0.total_cmp(&b.0));
    let roomy = choices.iter().find(|c| clear_by(c.1, BOX_GAP, BOX_GAP));
    if let Some(&(_, y, band)) = roomy.or_else(|| choices.iter().find(|c| clear(c.1))) {
        return Some((y, band));
    }
    let through_own_label = |y: f32| own_label.is_some_and(|r| y > r.y0 && y < r.y1);
    let steps = 16;
    (1..steps)
        .map(|i| lo + (hi - lo) * i as f32 / steps as f32)
        .filter(|&y| clear(y) && !through_own_label(y))
        .min_by(|a, b| (a - mid).abs().total_cmp(&(b - mid).abs()))
        .map(|y| (y, (y, y)))
}

fn separate(jogs: &mut [Jog], out: &mut [Option<Route>], solid: &Boxes, flow: &Flow) -> f32 {
    let span = |j: &Jog, out: &[Option<Route>]| -> (f32, f32) {
        let p = &out[j.edge].as_ref().expect("a jog belongs to a route").points;
        let (a, b) = (p[j.at], p[j.at + 1]);
        (a.0.min(b.0), a.0.max(b.0))
    };
    let ends = |j: &Jog, out: &[Option<Route>]| -> (f32, f32) {
        let p = &out[j.edge].as_ref().expect("a jog belongs to a route").points;
        let (a, b) = (p[j.at - 1], p[j.at + 2]);
        if a.1 <= b.1 { (a.0, b.0) } else { (b.0, a.0) }
    };
    let mut order: Vec<usize> = (0..jogs.len()).collect();
    order.sort_by(|&i, &j| jogs[i].band.0.total_cmp(&jogs[j].band.0).then(jogs[i].y.total_cmp(&jogs[j].y)));
    let mut crowding = 0.0f32;
    let mut from = 0;
    while from < order.len() {
        let mut band = jogs[order[from]].band;
        let mut to = from + 1;
        while to < order.len() {
            let next = jogs[order[to]].band;
            let shared = (band.0.max(next.0), band.1.min(next.1));
            if shared.1 - shared.0 < 4.0 {
                break;
            }
            band = shared;
            to += 1;
        }
        if to - from > 1 {
            let mut group: Vec<usize> = order[from..to].to_vec();
            let key = |i: usize| {
                let (a, b) = ends(&jogs[i], out);
                if b >= a { (0, -a) } else { (1, a) }
            };
            group.sort_by(|&i, &j| {
                let (a, b) = (key(i), key(j));
                a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
            });
            let mut tracks: Vec<Vec<(f32, f32)>> = Vec::new();
            let track_of: Vec<usize> = group
                .iter()
                .map(|&i| {
                    let s = span(&jogs[i], out);
                    let free = tracks.iter().position(|t| t.iter().all(|&(a, b)| s.1 < a - 4.0 || s.0 > b + 4.0));
                    let t = free.unwrap_or_else(|| {
                        tracks.push(Vec::new());
                        tracks.len() - 1
                    });
                    tracks[t].push(s);
                    t
                })
                .collect();
            let count = tracks.len();
            crowding = crowding.max((count - 1) as f32 * CLOSEST_TRACK + 8.0 - (band.1 - band.0));
            if count > 1 {
                let room = (band.1 - band.0 - 8.0).max(0.0);
                let step = TRACK.min(room / (count - 1) as f32);
                let middle = (band.0 + band.1) / 2.0;
                for (&i, &t) in group.iter().zip(&track_of) {
                    let j = &jogs[i];
                    let y = middle + (t as f32 - (count - 1) as f32 / 2.0) * step;
                    let y = y.clamp(j.top + 2.0, (j.bottom - 2.0).max(j.top + 2.0));
                    let e = &flow.edges[j.edge];
                    let own = [e.from, e.to];
                    let points = &mut out[j.edge].as_mut().expect("a jog belongs to a route").points;
                    let (a, b) = (points[j.at - 1], points[j.at + 2]);
                    let (c, d) = ((points[j.at].0, y), (points[j.at + 1].0, y));
                    if !solid.hit(a, c, own, 1.0) && !solid.hit(c, d, own, -2.0) && !solid.hit(d, b, own, 1.0) {
                        (points[j.at], points[j.at + 1]) = (c, d);
                        jogs[i].y = y;
                    }
                }
            }
        }
        from = to;
    }
    crowding
}

const PORT_INSET: f32 = 6.0;

fn boxes_near(points: &[Pt], solid: &Boxes, own: [usize; 2]) -> usize {
    points.windows(2).map(|w| solid.count(w[0], w[1], own, -BOX_GAP)).sum()
}

struct Ends {
    need: [f32; 2],
    group: [Option<Rect>; 2],
}

impl Ends {
    fn runs(&self, points: &[Pt]) -> [f32; 2] {
        let mut back = points.to_vec();
        back.reverse();
        [run_to_turn(points, self.group[0]).0, run_to_turn(&back, self.group[1]).0]
    }

    fn kept(&self, before: &[Pt], after: &[Pt]) -> bool {
        let (old, new) = (self.runs(before), self.runs(after));
        (0..2).all(|i| new[i] >= old[i].min(self.need[i]) - 0.05)
    }
}

fn run_to_turn(points: &[Pt], group: Option<Rect>) -> (f32, usize) {
    let heading = |a: Pt, b: Pt| {
        let l = dist(a, b).max(1e-3);
        ((b.0 - a.0) / l, (b.1 - a.1) / l)
    };
    let inside = |p: Pt, r: Rect| p.0 >= r.x0 && p.0 <= r.x1 && p.1 >= r.y0 && p.1 <= r.y1;
    let (mut from, mut first) = (points[0], 0);
    if let Some(r) = group {
        while first + 2 < points.len() && inside(points[first + 1], r) {
            first += 1;
        }
        let (a, b) = (points[first], points[first + 1]);
        from = a;
        if inside(a, r) && !inside(b, r) {
            let way = heading(a, b);
            let border = if way.0.abs() > way.1.abs() { (if way.0 > 0.0 { r.x1 } else { r.x0 } - a.0) / way.0 } else { (if way.1 > 0.0 { r.y1 } else { r.y0 } - a.1) / way.1 };
            from = (a.0 + way.0 * border, a.1 + way.1 * border);
        }
    }
    let way = heading(points[first], points[first + 1]);
    let mut last = first + 1;
    while last + 1 < points.len() && {
        let next = heading(points[last], points[last + 1]);
        dist(points[last], points[last + 1]) < 0.05 || way.0 * next.0 + way.1 * next.1 > 0.999
    } {
        last += 1;
    }
    (dist(from, points[last]), last)
}

fn alongside(run: &[Pt], others: &[(Pt, Pt)]) -> usize {
    let beside = |a: Pt, b: Pt, c: Pt, d: Pt| {
        [0, 1].iter().any(|&axis| {
            let flat = |p: Pt| if axis == 0 { (p.0, p.1) } else { (p.1, p.0) };
            let (a, b, c, d) = (flat(a), flat(b), flat(c), flat(d));
            let shared = a.0.max(b.0).min(c.0.max(d.0)) - a.0.min(b.0).max(c.0.min(d.0));
            (a.1 - b.1).abs() < 0.5 && (c.1 - d.1).abs() < 0.5 && (a.1 - c.1).abs() < CLOSEST_TRACK && shared > JOG
        })
    };
    run.windows(2).map(|w| others.iter().filter(|o| beside(w[0], w[1], o.0, o.1)).count()).sum()
}

fn lead_into_heads(points: &mut [Pt], solid: &Boxes, own: [usize; 2], ends: &Ends, others: &[(Pt, Pt)]) {
    for end in [0, 1] {
        let mut way = points.to_vec();
        if end == 1 {
            way.reverse();
        }
        let (length, turn) = run_to_turn(&way, ends.group[end]);
        let spare = ends.runs(points)[1 - end] - ends.need[1 - end];
        let headed = ends.need[end] > 0.0;
        let short = if headed { ends.need[end] - length } else { (SHORTEST_STUB - length).min(spare) };
        if short <= 0.0 || turn + 1 >= way.len() {
            continue;
        }
        let away = lerp((0.0, 0.0), (way[turn].0 - way[turn - 1].0, way[turn].1 - way[turn - 1].1), 1.0 / dist(way[turn - 1], way[turn]).max(1e-3));
        let mut far = turn;
        while far + 1 < way.len() && ((way[far + 1].0 - way[turn].0) * away.0 + (way[far + 1].1 - way[turn].1) * away.1).abs() < 0.5 {
            far += 1;
        }
        if far == way.len() - 1 {
            continue;
        }
        let shifted = |by: f32| {
            let mut moved = way.clone();
            for p in &mut moved[turn..=far] {
                *p = (p.0 + away.0 * by, p.1 + away.1 * by);
            }
            let turned = moved[far];
            let past = |p: Pt| (p.0 - turned.0) * away.0 + (p.1 - turned.1) * away.1;
            let onward = (way[far + 1].0 - way[far].0) * away.0 + (way[far + 1].1 - way[far].1) * away.1 > 0.0;
            let mut next = far + 1;
            while onward && next + 1 < way.len() && past(way[next]) < 0.0 {
                moved[next] = (moved[next].0 - away.0 * past(way[next]), moved[next].1 - away.1 * past(way[next]));
                next += 1;
            }
            let reverses = onward && past(moved[next]) < 0.0;
            if reverses || boxes_near(&moved, solid, own) > boxes_near(&way, solid, own) {
                return None;
            }
            let crowd = alongside(&moved[turn..=far], others);
            if end == 1 {
                moved.reverse();
            }
            ends.kept(points, &moved).then_some((crowd, moved))
        };
        let tracks: &[f32] = if headed { &[0.0, TRACK, 2.0 * TRACK] } else { &[0.0] };
        if let Some((_, moved)) = tracks.iter().filter_map(|extra| shifted(short + extra)).min_by_key(|(crowd, _)| *crowd) {
            points.copy_from_slice(&moved);
        }
    }
}

fn keep_gap(points: &mut [Pt], solid: &Boxes, own: [usize; 2], ends: &Ends, slide: impl Fn(Pt, Pt, f32) -> Option<Pt>) {
    let n = points.len();
    for _ in 0..2 {
        for i in 0..n.saturating_sub(1) {
            let (p, q) = (points[i], points[i + 1]);
            let upright = (p.0 - q.0).abs() < 0.5;
            let level = (p.1 - q.1).abs() < 0.5;
            let in_line = |r: Pt| if upright { (r.0 - p.0).abs() < 0.5 } else { (r.1 - p.1).abs() < 0.5 };
            if upright == level || (i > 0 && in_line(points[i - 1])) {
                continue;
            }
            let mut last = i + 1;
            while last + 1 < n && in_line(points[last + 1]) {
                last += 1;
            }
            let at_end = i == 0 || last + 1 == n;
            if at_end && (level || (i == 0 && last + 1 == n)) {
                continue;
            }
            let touched: Vec<Rect> = points[i..=last].windows(2).flat_map(|w| solid.near(w[0], w[1], own, -BOX_GAP)).collect();
            let now = if upright { p.0 } else { p.1 };
            let mut places: Vec<f32> = touched.iter().flat_map(|r| if upright { [r.x0, r.x1] } else { [r.y0, r.y1] }.into_iter().zip([-BOX_GAP - 0.5, BOX_GAP + 0.5]).map(|(side, by)| side + by)).collect();
            places.sort_by(|a, b| (a - now).abs().total_cmp(&(b - now).abs()));
            let (from, to) = (i.saturating_sub(1), (last + 2).min(n));
            let before = boxes_near(&points[from..to], solid, own);
            for place in places {
                let mut moved = points[from..to].to_vec();
                for j in i..=last {
                    if upright {
                        moved[j - from].0 = place;
                    } else {
                        moved[j - from].1 = place;
                    }
                }
                if at_end {
                    let (end, next) = if i == 0 { (0, last) } else { (n - 1, i) };
                    let Some(port) = slide(points[end], points[next], place) else { continue };
                    moved[end - from] = port;
                }
                let same_way = moved.windows(2).zip(points[from..to].windows(2)).all(|(a, b)| (a[1].0 - a[0].0) * (b[1].0 - b[0].0) >= 0.0 && (a[1].1 - a[0].1) * (b[1].1 - b[0].1) >= 0.0);
                let mut whole = points.to_vec();
                whole[from..to].copy_from_slice(&moved);
                if same_way && boxes_near(&moved, solid, own) < before && ends.kept(points, &whole) {
                    points[from..to].copy_from_slice(&moved);
                    break;
                }
            }
        }
    }
}

fn radii(route: &Route, solid: &Boxes, own: [usize; 2]) -> Vec<f32> {
    let p = &route.points;
    let mut out = Route { radii: vec![CORNER_RADIUS; p.len()], ..route.clone() };
    for i in 1..p.len().saturating_sub(1) {
        for radius in TIGHTER_RADII {
            let Some((from, to)) = out.corner(i) else { break };
            let bend = |t: f32| cubic(from, lerp(from, p[i], 2.0 / 3.0), lerp(to, p[i], 2.0 / 3.0), to, t);
            let curve: Vec<Pt> = (0..=8).map(|s| bend(s as f32 / 8.0)).collect();
            if boxes_near(&curve, solid, own) <= boxes_near(&[from, p[i], to], solid, own) {
                break;
            }
            out.radii[i] = radius;
        }
    }
    out.radii
}

fn drop_crowding_waypoints(points: &mut Vec<Pt>) {
    let mut i = 1;
    while i + 1 < points.len() {
        let (a, b, c) = (points[i - 1], points[i], points[i + 1]);
        let near = dist(a, b).min(dist(b, c)) < SHORTEST_STUB;
        if near && without_straight_points(&[a, b, c]).len() < 3 {
            points.remove(i);
        } else {
            i += 1;
        }
    }
}

fn sweeps(route: &Route, jog_starts: &[Pt], solid: &Boxes, own: [usize; 2]) -> Vec<bool> {
    let mut out = vec![false; route.points.len()];
    let before = |start: &Pt| route.points.iter().position(|&p| dist(p, *start) < 0.05)?.checked_sub(1);
    for i in jog_starts.iter().filter_map(before) {
        let Some([a, b, c, d]) = sweep_curve(&route.points, i, route.clear) else { continue };
        let curve: Vec<Pt> = (0..=8).map(|s| cubic(a, b, c, d, s as f32 / 8.0)).collect();
        out[i] = !curve.windows(2).any(|w| solid.hit(w[0], w[1], own, -BOX_GAP));
    }
    out
}

const ER_LEG: f32 = 28.0;

const CROWDED_TABLES: usize = 150;

fn stretch_ends(points: &mut Vec<Pt>, reach: [f32; 2], clear: impl Fn(&[Pt]) -> bool) {
    for reach in [reach[0], reach[1]] {
        points.reverse();
        let n = points.len();
        if n < 4 {
            continue;
        }
        let (end, turn) = (points[n - 1], points[n - 2]);
        let short = reach + 2.0 - dist(end, turn);
        if short <= 0.0 || dist(end, turn) < 0.5 {
            continue;
        }
        let out = ((turn.0 - end.0) / dist(end, turn) * short, (turn.1 - end.1) / dist(end, turn) * short);
        let mut moved = points.clone();
        for p in &mut moved[n - 3..n - 1] {
            *p = (p.0 + out.0, p.1 + out.1);
        }
        if clear(&moved) {
            *points = moved;
        }
    }
}

pub(crate) fn er_routes(rects: &[Rect], rels: &[(usize, usize)], marks: &[[f32; 2]], lines: Lines) -> Vec<Option<Route>> {
    let mut count = std::collections::HashMap::<(usize, usize), usize>::new();
    for &(a, b) in rels {
        *count.entry((a.min(b), a.max(b))).or_default() += 1;
    }
    let mut seen = std::collections::HashMap::<(usize, usize), usize>::new();
    let mut used: Vec<Vec<Pt>> = vec![Vec::new(); rects.len()];
    for &(a, b) in rels.iter().filter(|r| r.0 == r.1) {
        let r = rects[a];
        used[a].extend([(r.x1, r.y0 + 40.0), (r.x1, r.y0 + 60.0)]);
        used[b].push((r.x1, r.y0 + 50.0));
    }
    let mut order: Vec<usize> = (0..rels.len()).filter(|&k| rels[k].0 != rels[k].1).collect();
    let length = |k: usize| {
        let (a, b) = (rects[rels[k].0], rects[rels[k].1]);
        (a.cx() - b.cx()).abs() + (a.cy() - b.cy()).abs()
    };
    order.sort_by(|&i, &j| length(i).total_cmp(&length(j)).then(i.cmp(&j)));
    let mut taken: Vec<(Pt, Pt)> = Vec::new();
    let mut out: Vec<Option<Route>> = vec![None; rels.len()];
    let tries = if rects.len() > CROWDED_TABLES { 1 } else { pinned::PORT_TRIES };
    for k in order {
        let (a, b) = rels[k];
        let key = (a.min(b), a.max(b));
        let lane = seen.entry(key).or_default();
        let obstacles: Vec<Rect> = rects.iter().enumerate().filter(|&(i, r)| i != a && i != b && near(*r, rects[a], rects[b])).map(|(_, r)| *r).collect();
        let mut points = pinned::route_ortho(rects[a], rects[b], &obstacles, &taken, &used[a], &used[b], false, *lane, count[&key], PORT_GAP * 2.0, ER_LEG, tries);
        let blocked = |points: &[Pt]| rects.iter().enumerate().any(|(i, r)| i != a && i != b && points.windows(2).any(|w| pinned::seg_hits(w[0], w[1], *r, 1.0)));
        if blocked(&points) {
            let all: Vec<Rect> = rects.iter().enumerate().filter(|&(i, _)| i != a && i != b).map(|(_, r)| *r).collect();
            points = pinned::route_grid(rects[a], rects[b], &all, &taken, *lane, None, ER_LEG);
        }
        stretch_ends(&mut points, marks[k], |moved| !blocked(moved));
        *lane += 1;
        used[a].push(points[0]);
        used[b].push(points[points.len() - 1]);
        taken.extend(points.windows(2).map(|w| (w[0], w[1])));
        let mut sweeps = vec![false; points.len()];
        if points.len() == 4 {
            let along_x = |i: usize| (points[i].1 - points[i + 1].1).abs() < 0.5;
            let clear = sweep_curve(&points, 0, marks[k]).is_some_and(|[a, b, c, d]| !blocked(&(0..=8).map(|s| cubic(a, b, c, d, s as f32 / 8.0)).collect::<Vec<_>>()));
            sweeps[0] = along_x(0) == along_x(2) && along_x(0) != along_x(1) && clear;
        }
        out[k] = Some(Route { points, lines, sweeps, clear: marks[k], radii: Vec::new() });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mermaid_names_map_to_a_shape() {
        for (names, lines) in [
            (&["linear"][..], Lines::Straight),
            (&["basis", "bumpX", "bumpY", "cardinal", "catmullRom", "monotoneX", "monotoneY", "natural"], Lines::Curved),
            (&["rounded", "step", "stepBefore", "stepAfter"], Lines::Orthogonal),
        ] {
            for n in names {
                assert_eq!(Lines::from_mermaid(n), Some(lines), "{n}");
            }
        }
        for n in ["", "Linear", "bumpx", "wavy", "straight", "curved"] {
            assert_eq!(Lines::from_mermaid(n), None, "{n}");
        }
    }

    #[test]
    fn the_setting_takes_three_names() {
        for n in Lines::NAMES {
            assert!(Lines::parse(n).is_ok());
        }
        for n in ["", "Straight", "linear", "step"] {
            assert!(Lines::parse(n).unwrap_err().contains("straight, curved, orthogonal"), "{n}");
        }
    }

    #[test]
    fn config_keys_rank_as_mermaid_ranks_them() {
        let c = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        let all = [c(r#"{"curve":"natural","flowchart":{"curve":"linear"},"swimlane":{"curve":"step"}}"#)];
        assert_eq!(config_curve(&all, false).as_deref(), Some("linear"));
        assert_eq!(config_curve(&all, true).as_deref(), Some("step"));
        let two = [c(r#"{"flowchart":{"curve":"linear"}}"#), c(r#"{"curve":"basis","flowchart":{"curve":"step"}}"#)];
        assert_eq!(config_curve(&two, false).as_deref(), Some("step"));
        assert_eq!(config_curve(&[c(r#"{"curve":"basis"}"#)], false).as_deref(), Some("basis"));
        assert_eq!(config_curve(&[c(r#"{"curve":3,"flowchart":{"curve":null}}"#)], false), None);
    }
}
