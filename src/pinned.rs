//! Pinned nodes for the layered layout (flowchart, class and state diagrams).
//!
//! `Params::pins` fixes some nodes at given top-left positions. The normal layout runs first, so
//! every node that is not pinned stays where it would have been; the pins are laid over it, then:
//!
//! 1. an unpinned node that now overlaps a moved node is nudged clear;
//! 2. every edge that ends at a moved node, or whose route now runs through another box, is routed
//!    again (orthogonal, shortest with few bends, around every other box); all other routes are
//!    kept as they were, so a pin equal to the automatic position changes nothing;
//! 3. a subgraph is refitted around its members and the canvas around everything.
//!
//! Sizes never come from the pins, only positions. The pins and the routes share one coordinate
//! space (the layout's); if a pin puts something left of or above the origin the whole drawing is
//! shifted back by the same amount.

use crate::layered::{Cluster, Edge, Layout, Node, Params};


use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

type Pt = (f32, f32);

/// clearance kept between a routed edge and the boxes it passes
pub(crate) const MARGIN: f32 = 8.0;
/// clearance an unpinned node is given from a moved one
const GAP: f32 = 20.0;
/// two ends on one box are kept at least this far apart
const PORT_GAP: f32 = 14.0;
/// ends of two lines on one box closer than this (straight) count as one port
pub const SHARED_PORT: f32 = 10.0;
/// lines closer than this and nearly parallel count as running alongside
pub const PARALLEL: f32 = 6.0;
/// charge for a bend, and for crossing a line already drawn (in px of path)
const BEND: f32 = 12.0;
const CROSS_COST: f32 = 15.0;
/// the same in the right-angled drawings, where a crossing is worth a bend and a detour
const ORTHO_CROSS: f32 = 60.0;
/// boxes this far from the two ends' bounding box are not in the way
const NEAR: f32 = 200.0;
const MAX_OBSTACLES: usize = 60;
/// the grid router is not run beyond this many vertices (the edge is then drawn straight)
pub(crate) const PORT_TRIES: usize = 6;
const MAX_GRID: usize = 1_500_000;
/// distance between the lines of edges that join the same two boxes
const LANE: f32 = 14.0;
/// length of the first leg of a moved end in the flowchart drawing
const STUB: f32 = 10.0;
/// a position closer than this to where the layout put the node is "not moved"
const MOVED: f32 = 0.5;

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Rect {
    fn of(p: Pt, n: &Node) -> Rect {
        Rect { x0: p.0, y0: p.1, x1: p.0 + n.w.max(0.0), y1: p.1 + n.h.max(0.0) }
    }
    pub(crate) fn cx(&self) -> f32 {
        (self.x0 + self.x1) * 0.5
    }
    pub(crate) fn cy(&self) -> f32 {
        (self.y0 + self.y1) * 0.5
    }
    pub(crate) fn contains(&self, p: Pt) -> bool {
        p.0 >= self.x0 - 1e-3 && p.0 <= self.x1 + 1e-3 && p.1 >= self.y0 - 1e-3 && p.1 <= self.y1 + 1e-3
    }
}

/// does the segment `p`-`q` pass through the inside of `r` (shrunk by `shrink`)?
pub fn seg_hits(p: Pt, q: Pt, r: Rect, shrink: f32) -> bool {
    let (x, y, x1, y1) = (r.x0 + shrink, r.y0 + shrink, r.x1 - shrink, r.y1 - shrink);
    if x1 <= x || y1 <= y {
        return false;
    }
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    for (pp, qq) in [(-dx, p.0 - x), (dx, x1 - p.0), (-dy, p.1 - y), (dy, y1 - p.1)] {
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

fn route_hits(route: &[Pt], r: Rect, shrink: f32) -> bool {
    route.windows(2).any(|w| seg_hits(w[0], w[1], r, shrink))
}

pub fn apply(nodes: &[Node], edges: &[Edge], clusters: &[Cluster], p: &Params, lay: &mut Layout) {
    let n = lay.pos.len();
    let auto = lay.pos.clone();
    let mut pinned = vec![false; n];
    for &(i, (x, y)) in &p.pins {
        if i < n && x.is_finite() && y.is_finite() {
            lay.pos[i] = (x, y);
            pinned[i] = true;
        }
    }
    let mut moved: Vec<bool> = (0..n).map(|i| pinned[i] && (lay.pos[i].0 - auto[i].0).abs() + (lay.pos[i].1 - auto[i].1).abs() > MOVED).collect();
    if !moved.iter().any(|&m| m) {
        lay.pos = auto;
        return;
    }
    // 1. clear unpinned nodes out of the way of moved ones
    for _ in 0..30 {
        let mut changed = false;
        for i in 0..n {
            if pinned[i] {
                continue;
            }
            for j in 0..n {
                if j == i || !moved[j] {
                    continue;
                }
                let (a, b) = (Rect::of(lay.pos[i], &nodes[i]), Rect::of(lay.pos[j], &nodes[j]));
                let dx = a.x1.min(b.x1) - a.x0.max(b.x0) + GAP;
                let dy = a.y1.min(b.y1) - a.y0.max(b.y0) + GAP;
                if dx > 0.0 && dy > 0.0 {
                    if dx < dy {
                        lay.pos[i].0 += if a.cx() >= b.cx() { dx } else { -dx };
                    } else {
                        lay.pos[i].1 += if a.cy() >= b.cy() { dy } else { -dy };
                    }
                    changed = true;
                }
            }
            if (lay.pos[i].0 - auto[i].0).abs() + (lay.pos[i].1 - auto[i].1).abs() > MOVED {
                moved[i] = true;
            }
        }
        if !changed {
            break;
        }
    }

    // 2. routes
    let boxes: Vec<Rect> = (0..n).map(|i| Rect::of(lay.pos[i], &nodes[i])).collect();
    // which edges keep their route: those between unmoved nodes that run through no other box
    let n_e = edges.len();
    let ok: Vec<bool> = (0..n_e).map(|k| edges[k].from < n && edges[k].to < n && lay.routes[k].len() >= 2).collect();
    let ok_edge = |k: usize| ok[k];
    let stays: Vec<bool> = (0..n_e)
        .map(|k| {
            let e = &edges[k];
            ok_edge(k) && (e.from == e.to || (!moved[e.from] && !moved[e.to] && !(0..n).any(|v| v != e.from && v != e.to && route_hits(&lay.routes[k], boxes[v], 1.0))))
        })
        .collect();
    let own = |k: usize| p.own_edges.get(k).copied().unwrap_or(false);
    if !p.port_stubs {
        // class and state: the lines that stay are drawn as the drawing has them (its own port
        // spreading and shapes), which the re-routed ones have to keep clear of
        lay.fixed = vec![false; n_e];
        if let Some(d) = &p.drawn {
            for k in 0..n_e {
                if ok_edge(k) && stays[k] && edges[k].from != edges[k].to && d.routes.get(k).is_some_and(|r| r.len() >= 2) {
                    lay.routes[k] = d.routes[k].clone();
                    if let (Some(l), Some(Some(dl))) = (lay.labels.get_mut(k), d.labels.get(k)) {
                        *l = Some(*dl);
                    }
                    lay.fixed[k] = true;
                }
            }
        }
    }
    // a loop moves with its node
    for k in 0..n_e {
        let e = &edges[k];
        if ok_edge(k) && e.from == e.to && moved[e.from] {
            let (dx, dy) = (lay.pos[e.from].0 - auto[e.from].0, lay.pos[e.from].1 - auto[e.from].1);
            for q in lay.routes[k].iter_mut() {
                *q = (q.0 + dx, q.1 + dy);
            }
            if let Some(l) = lay.labels[k].as_mut() {
                *l = (l.0 + dx, l.1 + dy);
            }
        }
    }
    // the lines, line ends and labels that stay, so the new ones keep clear of them
    let mut taken: Vec<(Pt, Pt)> = vec![];
    let mut ports: Vec<Vec<Pt>> = vec![vec![]; n];
    let mut placed: Vec<Rect> = vec![];
    for k in 0..n_e {
        if ok_edge(k) && stays[k] {
            let r = &lay.routes[k];
            taken.extend(r.windows(2).map(|w| (w[0], w[1])));
            ports[edges[k].from].push(r[0]);
            ports[edges[k].to].push(r[r.len() - 1]);
            if let (Some((x, y)), Some((w, h))) = (lay.labels[k], edges[k].label) {
                placed.push(Rect { x0: x, y0: y, x1: x + w, y1: y + h });
            }
        }
    }
    // longer edges first: they have the fewest ways round
    let mut todo: Vec<usize> = (0..n_e).filter(|&k| ok_edge(k) && !stays[k]).collect();

    let span = |k: usize| (boxes[edges[k].from].cx() - boxes[edges[k].to].cx()).hypot(boxes[edges[k].from].cy() - boxes[edges[k].to].cy());
    todo.sort_by(|&i, &j| span(j).total_cmp(&span(i)).then(i.cmp(&j)));
    if !p.port_stubs {
        // class and state: right-angled routes, each end on the side facing the other box
        let vertical = matches!(p.direction, crate::layered::Direction::TB | crate::layered::Direction::BT);
        let mut lanes: HashMap<(usize, usize), usize> = HashMap::new();
        let mut pair_count: HashMap<(usize, usize), usize> = HashMap::new();
        for &k in &todo {
            *pair_count.entry((edges[k].from.min(edges[k].to), edges[k].from.max(edges[k].to))).or_insert(0) += 1;
        }
        let key = |k: usize| (edges[k].from.min(edges[k].to), edges[k].from.max(edges[k].to));
        let (base_taken, base_ports) = (taken.clone(), ports.clone());
        let mut lane_of: HashMap<usize, usize> = HashMap::new();
        let mut routed: Vec<usize> = vec![];
        for &k in &todo {
            let e = &edges[k];
            let obstacles: Vec<Rect> = (0..n).filter(|&v| v != e.from && v != e.to).map(|v| boxes[v]).collect();
            let lane = {
                let c = lanes.entry(key(k)).or_insert(0);
                *c += 1;
                *c - 1
            };
            lane_of.insert(k, lane);
            if own(k) {
                let r = route_grid(boxes[e.from], boxes[e.to], &obstacles, &taken, lane, Some(vertical), MARGIN);
                taken.extend(r.windows(2).map(|w| (w[0], w[1])));
                lay.routes[k] = r;
            } else {
                lay.fixed[k] = true;
                let step = e.label.map_or(HEAD_GAP, |(w, _)| (w + 8.0).max(HEAD_GAP));
                let r = route_ortho(boxes[e.from], boxes[e.to], &obstacles, &taken, &ports[e.from], &ports[e.to], vertical, lane, pair_count[&key(k)], step, LEG, PORT_TRIES);
                ports[e.from].push(r[0]);
                ports[e.to].push(r[r.len() - 1]);
                taken.extend(r.windows(2).map(|w| (w[0], w[1])));
                lay.routes[k] = r;
                routed.push(k);
            }
        }
        // a second look at each, with all the others in place: the first ones were laid without
        // knowing where the later ones would go
        if routed.len() > 1 && routed.len() <= 150 {
            for &k in &routed {
                let e = &edges[k];
                let mut t = base_taken.clone();
                let mut pp = base_ports.clone();
                for &j in &todo {
                    if j == k || lay.routes[j].len() < 2 {
                        continue;
                    }
                    t.extend(lay.routes[j].windows(2).map(|w| (w[0], w[1])));
                    if lay.fixed[j] {
                        let r = &lay.routes[j];
                        pp[edges[j].from].push(r[0]);
                        pp[edges[j].to].push(r[r.len() - 1]);
                    }
                }
                let obstacles: Vec<Rect> = (0..n).filter(|&v| v != e.from && v != e.to).map(|v| boxes[v]).collect();
                let step = e.label.map_or(HEAD_GAP, |(w, _)| (w + 8.0).max(HEAD_GAP));
                lay.routes[k] = route_ortho(boxes[e.from], boxes[e.to], &obstacles, &t, &pp[e.from], &pp[e.to], vertical, lane_of[&k], pair_count[&key(k)], step, LEG, PORT_TRIES);
            }
        }
        // labels, near the source of each line, clear of the lines and of each other
        let all: Vec<(usize, (Pt, Pt))> = (0..n_e).filter(|&k| ok[k]).flat_map(|k| lay.routes[k].windows(2).map(move |w| (k, (w[0], w[1]))).collect::<Vec<_>>()).collect();
        for &k in &todo {
            if let (Some((w, h)), Some(l)) = (edges[k].label, lay.labels.get_mut(k)) {
                let others: Vec<(Pt, Pt)> = all.iter().filter(|(j, _)| *j != k).map(|(_, s)| *s).collect();
                let m = label_spot(&lay.routes[k], (w, h), &others, &boxes, &placed);
                *l = Some((m.0 - w * 0.5, m.1 - h * 0.5));
                placed.push(Rect { x0: m.0 - w * 0.5, y0: m.1 - h * 0.5, x1: m.0 + w * 0.5, y1: m.1 + h * 0.5 });
            }
        }
        todo.clear();
    }
    let mut centres: Vec<(usize, Vec<Pt>)> = vec![];
    for k in todo {
        let e = &edges[k];
        let obstacles: Vec<Rect> = (0..n).filter(|&v| v != e.from && v != e.to).map(|v| boxes[v]).collect();
        let centre = route_between(boxes[e.from], boxes[e.to], &obstacles, &taken);
        // what is drawn of it: outside the two boxes
        let m = centre.len();
        let mut drawn = centre.clone();
        drawn[0] = border(boxes[e.from], centre[1]);
        drawn[m - 1] = border(boxes[e.to], centre[m - 2]);
        taken.extend(drawn.windows(2).map(|w| (w[0], w[1])));
        centres.push((k, centre));
    }
    // where the lines meet the boxes, spread along the border
    let finals = spread_ports(&centres, edges, &boxes, &ports, p.port_stubs);
    for ((k, _), r) in centres.iter().zip(finals) {
        lay.routes[*k] = r;
    }
    // labels, near the source of each edge
    let all: Vec<(usize, (Pt, Pt))> = (0..n_e).filter(|&k| ok[k]).flat_map(|k| lay.routes[k].windows(2).map(move |w| (k, (w[0], w[1]))).collect::<Vec<_>>()).collect();
    for (k, _) in &centres {
        let e = &edges[*k];
        if let (Some((w, h)), true) = (e.label, lay.labels.get(*k).is_some()) {
            let others: Vec<(Pt, Pt)> = all.iter().filter(|(j, _)| j != k).map(|(_, s)| *s).collect();
            let m = label_spot(&lay.routes[*k], (w, h), &others, &boxes, &placed);
            lay.labels[*k] = Some((m.0 - w * 0.5, m.1 - h * 0.5));
            placed.push(Rect { x0: m.0 - w * 0.5, y0: m.1 - h * 0.5, x1: m.0 + w * 0.5, y1: m.1 + h * 0.5 });
        }
    }

    // 3. subgraphs around their members
    let nc = clusters.len();
    if nc > 0 {
        let mut state = vec![0u8; nc];
        let mut rects: Vec<Option<(Rect, bool)>> = vec![None; nc];
        for c in 0..nc {
            fit_cluster(c, clusters, &boxes, &moved, &mut state, &mut rects);
        }
        for c in 0..nc {
            if let Some((r, true)) = rects[c] {
                lay.clusters[c] = (r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0);
            }
        }
    }

    // 4. canvas
    let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    let mut grow = |x: f32, y: f32| {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    };
    for r in &boxes {
        grow(r.x0, r.y0);
        grow(r.x1, r.y1);
    }
    for r in &lay.routes {
        for q in r {
            grow(q.0, q.1);
        }
    }
    for (k, l) in lay.labels.iter().enumerate() {
        if let (Some((x, y)), Some((w, h))) = (l, edges[k].label) {
            grow(*x, *y);
            grow(x + w, y + h);
        }
    }
    for &(x, y, w, h) in &lay.clusters {
        grow(x, y);
        grow(x + w, y + h);
    }
    if !x0.is_finite() {
        return;
    }
    let (sx, sy) = (if x0 < 0.0 { -x0 } else { 0.0 }, if y0 < 0.0 { -y0 } else { 0.0 });
    if sx != 0.0 || sy != 0.0 {
        for q in lay.pos.iter_mut() {
            *q = (q.0 + sx, q.1 + sy);
        }
        for r in lay.routes.iter_mut() {
            for q in r.iter_mut() {
                *q = (q.0 + sx, q.1 + sy);
            }
        }
        for l in lay.labels.iter_mut().flatten() {
            *l = (l.0 + sx, l.1 + sy);
        }
        for c in lay.clusters.iter_mut() {
            c.0 += sx;
            c.1 += sy;
        }
    }
    lay.size = (x1 + sx, y1 + sy);
}

/// the rectangle of cluster `c` around its members; the flag says whether it has to be redrawn
fn fit_cluster(c: usize, cl: &[Cluster], boxes: &[Rect], moved: &[bool], state: &mut [u8], out: &mut [Option<(Rect, bool)>]) -> Option<(Rect, bool)> {
    if state[c] == 2 {
        return out[c];
    }
    if state[c] == 1 {
        return None; // a cycle of subgraphs: cut it here
    }
    state[c] = 1;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    let mut dirty = false;
    for &v in &cl[c].nodes {
        if let Some(r) = boxes.get(v) {
            x0 = x0.min(r.x0);
            y0 = y0.min(r.y0);
            x1 = x1.max(r.x1);
            y1 = y1.max(r.y1);
            dirty |= moved[v];
        }
    }
    for &d in &cl[c].children {
        if d < cl.len() && d != c {
            if let Some((r, dd)) = fit_cluster(d, cl, boxes, moved, state, out) {
                x0 = x0.min(r.x0);
                y0 = y0.min(r.y0);
                x1 = x1.max(r.x1);
                y1 = y1.max(r.y1);
                dirty |= dd;
            }
        }
    }
    state[c] = 2;
    if !x0.is_finite() {
        return None;
    }
    let (pad, (tw, th)) = (cl[c].pad, cl[c].title);
    let mut r = Rect { x0: x0 - pad, y0: y0 - pad - th, x1: x1 + pad, y1: y1 + pad };
    let short = tw + 2.0 * pad - (r.x1 - r.x0);
    if short > 0.0 {
        r.x0 -= short * 0.5;
        r.x1 += short * 0.5;
    }
    out[c] = Some((r, dirty));
    out[c]
}

/// Lines the user shaped: each edge in `p.vias` is drawn through its bend points, in place of the
/// route it had. In the right-angled drawings (`port_stubs` off) the points are corners and the
/// line leaves each box straight out of the side that faces its first (last) corner; elsewhere
/// the line is the polyline through them, from border to border. A line that would run through
/// another box, or that the points cannot make a clean route of, keeps its own route and is not
/// marked in `via_used`, so the caller can tell the page to forget the points.
pub fn apply_vias(nodes: &[Node], edges: &[Edge], p: &Params, lay: &mut Layout) {
    let n_e = edges.len();
    lay.via_used = vec![false; n_e];
    lay.fixed.resize(n_e, false);
    let boxes: Vec<Rect> = (0..lay.pos.len()).map(|i| Rect::of(lay.pos[i], &nodes[i])).collect();
    let ortho = !p.port_stubs;
    for (k, via) in &p.vias {
        let k = *k;
        if k >= n_e || edges[k].from == edges[k].to || edges[k].from >= boxes.len() || edges[k].to >= boxes.len() || lay.routes[k].len() < 2 {
            continue;
        }
        let (a, b) = (edges[k].from, edges[k].to);
        let Some(route) = via_route(boxes[a], boxes[b], via, ortho) else { continue };
        if route.iter().any(|q| !q.0.is_finite() || !q.1.is_finite() || q.0 < 0.0 || q.1 < 0.0) {
            continue;
        }
        if (0..boxes.len()).any(|v| route_hits(&route, boxes[v], 1.0)) {
            continue;
        }
        lay.routes[k] = route;
        lay.fixed[k] = true;
        lay.via_used[k] = true;
        if let (Some((w, h)), Some(l)) = (edges[k].label, lay.labels.get_mut(k)) {
            let m = long_mid(&lay.routes[k]);
            *l = Some((m.0 - w * 0.5, m.1 - h * 0.5));
        }
        for q in &lay.routes[k] {
            lay.size.0 = lay.size.0.max(q.0);
            lay.size.1 = lay.size.1.max(q.1);
        }
    }
}

/// the middle of the longest leg
fn long_mid(route: &[Pt]) -> Pt {
    let mut best = (route[0], route[0], -1.0f32);
    for w in route.windows(2) {
        let l = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        if l > best.2 {
            best = (w[0], w[1], l);
        }
    }
    ((best.0 .0 + best.1 .0) * 0.5, (best.0 .1 + best.1 .1) * 0.5)
}

/// the end of a right-angled line on `r` that meets corner `c` straight on, if there is one
fn ortho_port(r: Rect, c: Pt) -> Option<Pt> {
    const INSET: f32 = 4.0;
    if r.contains(c) {
        return None;
    }
    if c.0 > r.x0 + INSET && c.0 < r.x1 - INSET {
        return Some((c.0, if c.1 < r.y0 { r.y0 } else { r.y1 }));
    }
    if c.1 > r.y0 + INSET && c.1 < r.y1 - INSET {
        return Some((if c.0 < r.x0 { r.x0 } else { r.x1 }, c.1));
    }
    None
}

fn via_route(a: Rect, b: Rect, via: &[Pt], ortho: bool) -> Option<Vec<Pt>> {
    if via.is_empty() || via.iter().any(|q| !q.0.is_finite() || !q.1.is_finite() || a.contains(*q) || b.contains(*q)) {
        return None;
    }
    let mut pts: Vec<Pt> = via.to_vec();
    let (first, last) = if ortho {
        // corners line up with their neighbours exactly, or the points are not a right-angled line
        for i in 1..pts.len() {
            let (dx, dy) = ((pts[i].0 - pts[i - 1].0).abs(), (pts[i].1 - pts[i - 1].1).abs());
            if dx <= 0.6 {
                pts[i].0 = pts[i - 1].0;
            } else if dy <= 0.6 {
                pts[i].1 = pts[i - 1].1;
            } else {
                return None;
            }
        }
        (ortho_port(a, pts[0])?, ortho_port(b, pts[pts.len() - 1])?)
    } else {
        (border(a, pts[0]), border(b, pts[pts.len() - 1]))
    };
    let mut route = vec![first];
    route.extend(pts);
    route.push(last);
    route.dedup_by(|q, p| (q.0 - p.0).abs() < 0.05 && (q.1 - p.1).abs() < 0.05);
    // a corner in the middle of a straight run is no corner
    let mut out: Vec<Pt> = vec![];
    for q in route {
        while out.len() >= 2 {
            let (p0, p1) = (out[out.len() - 2], out[out.len() - 1]);
            let cross = (p1.0 - p0.0) * (q.1 - p1.1) - (p1.1 - p0.1) * (q.0 - p1.0);
            if cross.abs() < 0.01 && (p1.0 - p0.0) * (q.0 - p1.0) + (p1.1 - p0.1) * (q.1 - p1.1) > 0.0 {
                out.pop();
            } else {
                break;
            }
        }
        out.push(q);
    }
    (out.len() >= 2).then_some(out)
}

/// the point half way along the polyline
pub fn midpoint(route: &[Pt]) -> Pt {
    let total: f32 = route.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
    let mut left = total * 0.5;
    for w in route.windows(2) {
        let l = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        if left <= l && l > 0.0 {
            let t = left / l;
            return (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t);
        }
        left -= l;
    }
    route.last().copied().unwrap_or((0.0, 0.0))
}

/// the point where the straight way from `inside` (in `r`) to `outside` leaves `r`
fn leave(r: Rect, inside: Pt, outside: Pt) -> Pt {
    let (dx, dy) = (outside.0 - inside.0, outside.1 - inside.1);
    let tx = if dx > 1e-9 { (r.x1 - inside.0) / dx } else if dx < -1e-9 { (r.x0 - inside.0) / dx } else { f32::INFINITY };
    let ty = if dy > 1e-9 { (r.y1 - inside.1) / dy } else if dy < -1e-9 { (r.y0 - inside.1) / dy } else { f32::INFINITY };
    let t = tx.min(ty).clamp(0.0, 1.0);
    (inside.0 + dx * t, inside.1 + dy * t)
}

/// how much of `p`-`q` runs alongside `s`-`t` (within `PARALLEL` px, at under about 10 degrees)
pub fn alongside(p: Pt, q: Pt, s: Pt, t: Pt) -> f32 {
    let (d1, d2) = ((q.0 - p.0, q.1 - p.1), (t.0 - s.0, t.1 - s.1));
    let (l1, l2) = (d1.0.hypot(d1.1), d2.0.hypot(d2.1));
    if l1 < 1.0 || l2 < 1.0 || ((d1.0 * d2.1 - d1.1 * d2.0) / (l1 * l2)).abs() > 0.17 {
        return 0.0;
    }
    // project the other segment on this one; the part of it that is within PARALLEL of the line
    let u = (d1.0 / l1, d1.1 / l1);
    let along = |r: Pt| (r.0 - p.0) * u.0 + (r.1 - p.1) * u.1;
    let off = |r: Pt| ((r.0 - p.0) * u.1 - (r.1 - p.1) * u.0).abs();
    if off(s).max(off(t)) > PARALLEL {
        return 0.0;
    }
    let (a0, a1) = (along(s).min(along(t)), along(s).max(along(t)));
    (a1.min(l1) - a0.max(0.0)).max(0.0)
}

/// do the segments cross, away from their ends?
pub fn crossing(p: Pt, q: Pt, r: Pt, s: Pt) -> bool {
    let d = (q.0 - p.0) * (s.1 - r.1) - (q.1 - p.1) * (s.0 - r.0);
    if d.abs() < 1e-9 {
        return false;
    }
    let t = ((r.0 - p.0) * (s.1 - r.1) - (r.1 - p.1) * (s.0 - r.0)) / d;
    let u = ((r.0 - p.0) * (q.1 - p.1) - (r.1 - p.1) * (q.0 - p.0)) / d;
    t > 0.01 && t < 0.99 && u > 0.01 && u < 0.99
}

/// does an end of one segment lie on the other, away from its ends (one line running into another)?
pub fn touching(p: Pt, q: Pt, r: Pt, s: Pt) -> bool {
    let on = |a: Pt, b: Pt, c: Pt| {
        let (dx, dy) = (c.0 - b.0, c.1 - b.1);
        let l2 = dx * dx + dy * dy;
        if l2 < 1e-6 {
            return false;
        }
        let t = ((a.0 - b.0) * dx + (a.1 - b.1) * dy) / l2;
        let (px, py) = (b.0 + t * dx, b.1 + t * dy);
        t > 0.02 && t < 0.98 && (a.0 - px).hypot(a.1 - py) < 1.0
    };
    on(p, r, s) || on(q, r, s) || on(r, p, q) || on(s, p, q)
}

/// the cost of drawing `p`-`q` over the lines already drawn: running alongside one, or crossing one
fn clash(p: Pt, q: Pt, taken: &[(Pt, Pt)], cross: f32) -> f32 {
    let mut c = 0.0;
    for &(s, t) in taken {
        c += 2.0 * alongside(p, q, s, t);
        if crossing(p, q, s, t) || (cross > CROSS_COST && touching(p, q, s, t)) {
            c += cross;
        }
    }
    c
}

/// Where edge `a` -> `b` runs, from the centre of `a` to the centre of `b` (the ends are brought
/// to the box borders afterwards). The straight line when nothing is in the way, as in the layout
/// itself; otherwise the shortest way round the other boxes (their padded corners are the only
/// places a shortest path can bend), with a charge for each bend and for running alongside or
/// crossing a line already drawn.
pub fn route_between(a: Rect, b: Rect, obstacles: &[Rect], taken: &[(Pt, Pt)]) -> Vec<Pt> {
    let (ca, cb) = ((a.cx(), a.cy()), (b.cx(), b.cy()));
    let pad: Vec<Rect> = {
        // only boxes near the two ends can be in the way of a short route
        let (lx, hx, ly, hy) = (a.x0.min(b.x0) - NEAR, a.x1.max(b.x1) + NEAR, a.y0.min(b.y0) - NEAR, a.y1.max(b.y1) + NEAR);
        let mut near: Vec<Rect> = obstacles.iter().copied().filter(|o| o.x1 > lx && o.x0 < hx && o.y1 > ly && o.y0 < hy).collect();
        near.sort_by(|p, q| ((p.cx() - ca.0).hypot(p.cy() - ca.1)).total_cmp(&((q.cx() - ca.0).hypot(q.cy() - ca.1))));
        near.truncate(MAX_OBSTACLES);
        near.iter().map(|o| Rect { x0: o.x0 - MARGIN, y0: o.y0 - MARGIN, x1: o.x1 + MARGIN, y1: o.y1 + MARGIN }).collect()
    };
    let free = |p: Pt, q: Pt| !pad.iter().any(|o| seg_hits(p, q, *o, 0.5));
    // the ends sit inside their own boxes, which are not obstacles; start and end may still lie
    // in a padded obstacle if boxes were put close together: then only the straight line is left
    // what counts for clashes is what is drawn: outside the two boxes
    let drawn = |p: Pt, q: Pt, from_a: bool, to_b: bool| (if from_a { leave(a, ca, q) } else { p }, if to_b { leave(b, cb, p) } else { q });
    let clash_of = |p: Pt, q: Pt, from_a: bool, to_b: bool| {
        let (p, q) = drawn(p, q, from_a, to_b);
        clash(p, q, taken, CROSS_COST)
    };
    if free(ca, cb) && clash_of(ca, cb, true, true) == 0.0 {
        return vec![ca, cb];
    }
    let mut v: Vec<Pt> = vec![ca, cb];
    for o in &pad {
        for c in [(o.x0, o.y0), (o.x1, o.y0), (o.x1, o.y1), (o.x0, o.y1)] {
            // a corner inside another padded box is no use
            if !pad.iter().any(|q| c.0 > q.x0 + 0.5 && c.0 < q.x1 - 0.5 && c.1 > q.y0 + 0.5 && c.1 < q.y1 - 0.5) {
                v.push(c);
            }
        }
    }
    let n = v.len();
    let mut best = vec![f32::INFINITY; n];
    let mut prev = vec![usize::MAX; n];
    let mut done = vec![false; n];
    best[0] = 0.0;
    loop {
        let Some(u) = (0..n).filter(|&i| !done[i] && best[i].is_finite()).min_by(|&i, &j| best[i].total_cmp(&best[j])) else { break };
        if u == 1 {
            break;
        }
        done[u] = true;
        for w in 1..n {
            if done[w] || w == u || !free(v[u], v[w]) {
                continue;
            }
            let len = (v[u].0 - v[w].0).hypot(v[u].1 - v[w].1);
            let c = best[u] + len + clash_of(v[u], v[w], u == 0, w == 1) + if w != 1 { BEND } else { 0.0 };
            if c < best[w] {
                best[w] = c;
                prev[w] = u;
            }
        }
    }
    if prev[1] == usize::MAX {
        return vec![ca, cb];
    }
    let mut path = vec![v[1]];
    let mut i = 1;
    while prev[i] != usize::MAX {
        i = prev[i];
        path.push(v[i]);
    }
    path.reverse();
    path
}

/// the point on the border of `r` where the ray from its centre towards `toward` leaves it
fn border(r: Rect, toward: Pt) -> Pt {
    leave(r, (r.cx(), r.cy()), toward)
}

/// the position round the border of `r` (clockwise from the top left corner) of a point on it
fn perimeter_of(r: Rect, p: Pt) -> f32 {
    let (w, h) = (r.x1 - r.x0, r.y1 - r.y0);
    let (dt, dr, db, dl) = ((p.1 - r.y0).abs(), (p.0 - r.x1).abs(), (p.1 - r.y1).abs(), (p.0 - r.x0).abs());
    let m = dt.min(dr).min(db).min(dl);
    if m == dt {
        p.0 - r.x0
    } else if m == dr {
        w + p.1 - r.y0
    } else if m == db {
        w + h + r.x1 - p.0
    } else {
        2.0 * w + h + r.y1 - p.1
    }
}

/// the point at position `s` round the border of `r`
fn at_perimeter(r: Rect, s: f32) -> Pt {
    let (w, h) = (r.x1 - r.x0, r.y1 - r.y0);
    let s = s.rem_euclid(2.0 * (w + h));
    if s < w {
        (r.x0 + s, r.y0)
    } else if s < w + h {
        (r.x1, r.y0 + s - w)
    } else if s < 2.0 * w + h {
        (r.x1 - (s - w - h), r.y1)
    } else {
        (r.x0, r.y1 - (s - 2.0 * w - h))
    }
}

/// Brings the centre-to-centre routes to the borders of their boxes. Each end goes where the
/// line towards its next point leaves the box; where that leaves ends closer than `PORT_GAP`
/// on one box (counting the ends of lines that stay, which do not move) they are pushed apart
/// along the border, keeping their order, so no two lines share a port. With `stubs`, a moved
/// end gets a short first leg on the ray from the box centre through it, because the drawing
/// puts the end where that ray meets the shape.
fn spread_ports(centres: &[(usize, Vec<Pt>)], edges: &[Edge], boxes: &[Rect], fixed: &[Vec<Pt>], stubs: bool) -> Vec<Vec<Pt>> {
    // per box: (position round the border, movable?, (route, is the last point))
    let mut per: Vec<Vec<(f32, bool, Option<(usize, bool)>)>> = vec![vec![]; boxes.len()];
    for (v, list) in fixed.iter().enumerate() {
        for p in list {
            per[v].push((perimeter_of(boxes[v], *p), false, None));
        }
    }
    for (i, (k, c)) in centres.iter().enumerate() {
        let (e, m) = (&edges[*k], c.len());
        per[e.from].push((perimeter_of(boxes[e.from], border(boxes[e.from], c[1])), true, Some((i, false))));
        per[e.to].push((perimeter_of(boxes[e.to], border(boxes[e.to], c[m - 2])), true, Some((i, true))));
    }
    let mut spot: Vec<[Option<(Pt, bool)>; 2]> = vec![[None, None]; centres.len()];
    for (v, list) in per.iter_mut().enumerate() {
        let r = boxes[v];
        let len = 2.0 * ((r.x1 - r.x0) + (r.y1 - r.y0));
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        let natural: Vec<f32> = list.iter().map(|l| l.0).collect();
        let n = list.len();
        // push neighbours apart (round the border) until they keep their distance
        for _ in 0..60 {
            let mut moved = false;
            for i in 0..n {
                let j = (i + 1) % n;
                if i == j {
                    continue;
                }
                let gap = (list[j].0 - list[i].0).rem_euclid(len);
                if gap >= PORT_GAP || (n as f32) * PORT_GAP > len {
                    continue;
                }
                let need = PORT_GAP - gap;
                match (list[i].1, list[j].1) {
                    (true, true) => {
                        list[i].0 -= need * 0.5;
                        list[j].0 += need * 0.5;
                    }
                    (true, false) => list[i].0 -= need,
                    (false, true) => list[j].0 += need,
                    _ => continue,
                }
                moved = true;
            }
            if !moved {
                break;
            }
        }
        for (l, nat) in list.iter().zip(natural) {
            if let (true, Some((i, last))) = (l.1, l.2) {
                spot[i][last as usize] = Some((at_perimeter(r, l.0), (l.0 - nat).abs() > 0.5));
            }
        }
    }
    let stub = |r: Rect, p: Pt, next: Pt| -> Option<Pt> {
        let d = (p.0 - r.cx(), p.1 - r.cy());
        let l = d.0.hypot(d.1);
        let room = (next.0 - p.0).hypot(next.1 - p.1) * 0.4;
        (l > 1e-3 && room > 4.0).then(|| (p.0 + d.0 / l * room.min(STUB), p.1 + d.1 / l * room.min(STUB)))
    };
    centres
        .iter()
        .enumerate()
        .map(|(i, (k, c))| {
            let (e, m) = (&edges[*k], c.len());
            let ((p0, m0), (p1, m1)) = (spot[i][0].expect("start port"), spot[i][1].expect("end port"));
            let mut out = vec![p0];
            if stubs && m0 {
                out.extend(stub(boxes[e.from], p0, c[1]));
            }
            out.extend_from_slice(&c[1..m - 1]);
            if stubs && m1 {
                out.extend(stub(boxes[e.to], p1, c[m - 2]));
            }
            out.push(p1);
            out
        })
        .collect()
}

/// where a label goes: near the source, on the first run that has room for it (clear of every
/// box, every line drawn and every label placed), so it reads as belonging to the edge's start
fn label_spot(route: &[Pt], (w, h): (f32, f32), taken: &[(Pt, Pt)], boxes: &[Rect], placed: &[Rect]) -> Pt {
    let total: f32 = route.windows(2).map(|s| (s[1].0 - s[0].0).hypot(s[1].1 - s[0].1)).sum();
    let at = |mut d: f32| {
        for s in route.windows(2) {
            let l = (s[1].0 - s[0].0).hypot(s[1].1 - s[0].1);
            if d <= l && l > 0.0 {
                return (s[0].0 + (s[1].0 - s[0].0) * d / l, s[0].1 + (s[1].1 - s[0].1) * d / l);
            }
            d -= l;
        }
        *route.last().unwrap_or(&(0.0, 0.0))
    };
    let first = (w.hypot(h) * 0.5 + 8.0).min(total * 0.5);
    let clear = |c: Pt| {
        let r = Rect { x0: c.0 - w * 0.5 - 2.0, y0: c.1 - h * 0.5 - 2.0, x1: c.0 + w * 0.5 + 2.0, y1: c.1 + h * 0.5 + 2.0 };
        let hit = |b: &Rect| r.x0 < b.x1 && r.x1 > b.x0 && r.y0 < b.y1 && r.y1 > b.y0;
        !boxes.iter().any(hit) && !placed.iter().any(hit) && !taken.iter().any(|&(p, q)| seg_hits(p, q, r, 0.0))
    };
    let mut d = first;
    while d <= total * 0.6 {
        if clear(at(d)) {
            return at(d);
        }
        d += 10.0;
    }
    at(first)
}

fn lane_offset(lane: usize) -> f32 {
    let k = lane.div_ceil(2) as f32 * LANE;
    if lane % 2 == 1 { k } else { -k }
}

/// For class and state diagrams, whose drawings expect routes that run along the flow axis: an orthogonal route from box `a` to box `b` that keeps `MARGIN` from every obstacle: the
/// cheapest path (length plus a charge per bend) over the grid made by the obstacles' padded
/// sides and the two boxes' centre lines. It leaves and enters the boxes along the flow axis
/// (`vertical`: up and down), as the layout's own routes do. Falls back to the straight line between the boxes.
pub(crate) fn route_grid(a: Rect, b: Rect, obstacles: &[Rect], taken: &[(Pt, Pt)], lane: usize, axis: Option<bool>, leg: f32) -> Vec<Pt> {
    let off = lane_offset(lane);
    let clampc = |r: Rect| (r.cx() + off.clamp(-(r.x1 - r.x0) * 0.5 + 3.0, (r.x1 - r.x0) * 0.5 - 3.0), r.cy() + off.clamp(-(r.y1 - r.y0) * 0.5 + 3.0, (r.y1 - r.y0) * 0.5 - 3.0));
    let (sa, sb) = (clampc(a), clampc(b));
    let straight = || {
        let (p, q) = (leave(a, sa, sb), leave(b, sb, sa));
        vec![p, q]
    };
    let pad: Vec<Rect> = obstacles.iter().map(|o| Rect { x0: o.x0 - MARGIN, y0: o.y0 - MARGIN, x1: o.x1 + MARGIN, y1: o.y1 + MARGIN }).collect();
    let mut xs = vec![sa.0, sb.0];
    let mut ys = vec![sa.1, sb.1];
    for o in &pad {
        xs.extend([o.x0, o.x1]);
        ys.extend([o.y0, o.y1]);
    }
    // room to turn beside and beyond the two boxes
    for r in [a, b] {
        xs.extend([r.x0 - leg, r.x1 + leg]);
        ys.extend([r.y0 - leg, r.y1 + leg]);
        // side lanes, so edges that share a box need not share a line
        for k in [-1.0, 1.0] {
            let (lx, ly) = (r.cx() + k * LANE, r.cy() + k * LANE);
            if lx > r.x0 + 2.0 && lx < r.x1 - 2.0 {
                xs.push(lx);
            }
            if ly > r.y0 + 2.0 && ly < r.y1 - 2.0 {
                ys.push(ly);
            }
        }
    }
    let dedup = |v: &mut Vec<f32>| {
        v.retain(|x| x.is_finite());
        v.sort_by(|p, q| p.total_cmp(q));
        v.dedup_by(|p, q| (*p - *q).abs() < 0.01);
    };
    dedup(&mut xs);
    dedup(&mut ys);
    let (nx, ny) = (xs.len(), ys.len());
    if nx * ny > MAX_GRID || nx < 2 && ny < 2 {
        return straight();
    }
    let ix = |x: f32| xs.iter().position(|&v| (v - x).abs() < 0.01).unwrap_or(0);
    let iy = |y: f32| ys.iter().position(|&v| (v - y).abs() < 0.01).unwrap_or(0);
    // blocked[v]: vertex inside an obstacle; hb[v]: the segment from v to its right neighbour is;
    // vb[v]: the one to its lower neighbour is
    let id = |i: usize, j: usize| j * nx + i;
    let mut blocked = vec![false; nx * ny];
    let mut hb = vec![false; nx * ny];
    let mut vb = vec![false; nx * ny];
    for o in &pad {
        let (i0, i1, j0, j1) = (ix(o.x0), ix(o.x1), iy(o.y0), iy(o.y1));
        for j in j0..=j1 {
            let inside_y = j > j0 && j < j1;
            for i in i0..=i1 {
                let inside_x = i > i0 && i < i1;
                if inside_x && inside_y {
                    blocked[id(i, j)] = true;
                }
                if inside_y && i < i1 {
                    hb[id(i, j)] = true;
                }
                if inside_x && j < j1 {
                    vb[id(i, j)] = true;
                }
            }
        }
    }
    // grid segments that run along a line already drawn cost extra (to keep apart)
    let (mut ht, mut vt) = (vec![false; nx * ny], vec![false; nx * ny]);
    for &(p, q) in taken {
        let find = |v: &[f32], x: f32| v.binary_search_by(|c| c.total_cmp(&x)).ok().or_else(|| {
            let i = v.partition_point(|&c| c < x - 0.01);
            (i < v.len() && (v[i] - x).abs() < 0.01).then_some(i)
        });
        if (p.1 - q.1).abs() < 0.01 {
            if let Some(j) = find(&ys, p.1) {
                let (lo, hi) = (p.0.min(q.0), p.0.max(q.0));
                for i in xs.partition_point(|&c| c < lo - 0.01)..xs.partition_point(|&c| c < hi - 0.01) {
                    ht[id(i, j)] = true;
                }
            }
        } else if (p.0 - q.0).abs() < 0.01 {
            if let Some(i) = find(&xs, p.0) {
                let (lo, hi) = (p.1.min(q.1), p.1.max(q.1));
                for j in ys.partition_point(|&c| c < lo - 0.01)..ys.partition_point(|&c| c < hi - 0.01) {
                    vt[id(i, j)] = true;
                }
            }
        }
    }
    let (start, goal) = (id(ix(sa.0), iy(sa.1)), id(ix(sb.0), iy(sb.1)));
    blocked[start] = false;
    blocked[goal] = false;
    let (gx, gy) = (xs[goal % nx], ys[goal / nx]);
    // states: vertex * 5 + direction (0 right, 1 left, 2 down, 3 up, 4 none)
    let mut best = vec![f32::INFINITY; nx * ny * 5];
    let mut prev = vec![u32::MAX; nx * ny * 5];
    let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
    let h = |v: usize| (xs[v % nx] - gx).abs() + (ys[v / nx] - gy).abs();
    best[start * 5 + 4] = 0.0;
    heap.push(Reverse((h(start).to_bits(), (start * 5 + 4) as u32)));
    let mut found = None;
    while let Some(Reverse((_, s))) = heap.pop() {
        let (v, d) = (s as usize / 5, s as usize % 5);
        let g = best[s as usize];
        let along = |d: usize| match axis {
            Some(true) => d >= 2,
            Some(false) => d < 2,
            None => true,
        };
        if v == goal && along(d) {
            found = Some(s as usize);
            break;
        }
        let (i, j) = (v % nx, v / nx);
        // (direction, neighbour, segment blocked, segment already drawn)
        let nbrs: [(usize, Option<usize>, bool, bool); 4] = [
            (0, (i + 1 < nx).then(|| id(i + 1, j)), i + 1 < nx && hb[v], ht[v]),
            (1, (i > 0).then(|| id(i - 1, j)), i > 0 && hb[id(i - 1, j)], i > 0 && ht[id(i - 1, j)]),
            (2, (j + 1 < ny).then(|| id(i, j + 1)), j + 1 < ny && vb[v], vt[v]),
            (3, (j > 0).then(|| id(i, j - 1)), j > 0 && vb[id(i, j - 1)], j > 0 && vt[id(i, j - 1)]),
        ];
        for (nd, w, seg_blocked, drawn) in nbrs {
            let Some(w) = w else { continue };
            if seg_blocked || blocked[w] {
                continue;
            }
            // out of the first box and into the second along the flow axis, with no turn inside
            if d == 4 && !along(nd) && axis.is_some() {
                continue;
            }
            if d != 4 && d != nd && (grow(a, leg - MARGIN).contains((xs[i], ys[j])) || grow(b, leg - MARGIN).contains((xs[i], ys[j]))) {
                continue;
            }
            let len = ((xs[w % nx] - xs[i]).abs() + (ys[w / nx] - ys[j]).abs()) * if drawn { 4.0 } else { 1.0 };
            let bend = if d != 4 && d != nd { 40.0 } else { 0.0 };
            let ng = g + len + bend;
            let ns = w * 5 + nd;
            if ng < best[ns] {
                best[ns] = ng;
                prev[ns] = s;
                heap.push(Reverse(((ng + h(w)).to_bits(), ns as u32)));
            }
        }
    }
    let Some(mut s) = found else { return straight() };
    let mut path: Vec<Pt> = vec![];
    loop {
        let v = s / 5;
        path.push((xs[v % nx], ys[v / nx]));
        if prev[s] == u32::MAX {
            break;
        }
        s = prev[s] as usize;
    }
    path.reverse();
    // out of the first box and into the second at their borders
    let last_in_a = path.iter().rposition(|&q| a.contains(q)).unwrap_or(0);
    let first_in_b = path.iter().position(|&q| b.contains(q)).unwrap_or(path.len() - 1);
    if last_in_a + 1 >= path.len() || first_in_b == 0 || last_in_a >= first_in_b {
        return straight();
    }
    let mut out = vec![leave(a, path[last_in_a], path[last_in_a + 1])];
    out.extend_from_slice(&path[last_in_a + 1..first_in_b]);
    out.push(leave(b, path[first_in_b], path[first_in_b - 1]));
    // drop collinear and repeated points
    let mut clean: Vec<Pt> = vec![];
    for q in out {
        if clean.last().is_some_and(|l| (l.0 - q.0).abs() < 0.01 && (l.1 - q.1).abs() < 0.01) {
            continue;
        }
        while clean.len() >= 2 {
            let (p0, p1) = (clean[clean.len() - 2], clean[clean.len() - 1]);
            if ((p1.0 - p0.0) * (q.1 - p1.1) - (p1.1 - p0.1) * (q.0 - p1.0)).abs() < 1e-3 {
                clean.pop();
            } else {
                break;
            }
        }
        clean.push(q);
    }
    if clean.len() < 2 { straight() } else { clean }
}

// right-angled routes for class and state diagrams

/// two ends on a box of a right-angled drawing are kept this far apart (wide arrowheads side by side)
const HEAD_GAP: f32 = 18.0;
/// shortest first and last leg of a right-angled route (room for an arrowhead)
const LEG: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    /// the way out of the box through this side
    fn out(self) -> Pt {
        match self {
            Side::Top => (0.0, -1.0),
            Side::Right => (1.0, 0.0),
            Side::Bottom => (0.0, 1.0),
            Side::Left => (-1.0, 0.0),
        }
    }
    /// the line leaves along x
    fn along_x(self) -> bool {
        matches!(self, Side::Right | Side::Left)
    }
    /// the range along the side (x for top and bottom, y for left and right) where a line may meet it
    fn span(self, r: Rect, inset: f32) -> (f32, f32) {
        let (lo, hi) = if self.along_x() { (r.y0, r.y1) } else { (r.x0, r.x1) };
        if hi - lo > 24.0 { (lo + inset, hi - inset) } else { ((lo + hi) * 0.5, (lo + hi) * 0.5) }
    }
    fn point(self, r: Rect, t: f32) -> Pt {
        match self {
            Side::Top => (t, r.y0),
            Side::Bottom => (t, r.y1),
            Side::Left => (r.x0, t),
            Side::Right => (r.x1, t),
        }
    }
    /// the middle of the side
    fn centre(self, r: Rect) -> f32 {
        if self.along_x() { r.cy() } else { r.cx() }
    }
}

/// the sides of a box that face a point at offset `d`, the one along the flow first
fn facing(d: Pt, vertical: bool) -> Vec<Side> {
    let x = if d.0 > 0.0 { Side::Right } else { Side::Left };
    let y = if d.1 > 0.0 { Side::Bottom } else { Side::Top };
    let mut v = match (d.0.abs() > 1.0, d.1.abs() > 1.0) {
        (true, true) => vec![x, y],
        (true, false) => vec![x],
        (false, true) => vec![y],
        _ => vec![if vertical { y } else { x }],
    };
    if vertical && v.len() == 2 {
        v.swap(0, 1);
    }
    v
}

/// where on side `s` of `r` an end wants to be, and the other choices `PORT_GAP` apart: those
/// that keep clear of the line ends `used` on the box, each with its cost (a port that is not
/// free is a last resort)
fn port_slots(r: Rect, s: Side, pref: f32, used: &[Pt], (lo, hi): (f32, f32)) -> Vec<(f32, f32)> {
    let at = |t: f32| t.max(lo).min(hi);
    // a box too small to hold ends that far apart keeps them on different sides
    let gap = HEAD_GAP.min(0.7 * (r.x1 - r.x0).min(r.y1 - r.y0));
    let free = |t: f32| {
        let p = s.point(r, t);
        !used.iter().any(|q| (q.0 - p.0).hypot(q.1 - p.1) < gap - 0.01)
    };
    let pref = at(pref);
    let mut out: Vec<(f32, f32)> = vec![];
    for j in [0i32, 1, -1, 2, -2, 3, -3] {
        let t = at(pref + j as f32 * HEAD_GAP);
        if out.iter().any(|&(u, _)| (u - t).abs() < 0.5) {
            continue;
        }
        if free(t) {
            out.push((t, 1.1 * (t - pref).abs()));
        }
    }
    if out.is_empty() {
        out.push((pref, 500.0));
    }
    out
}

/// the right-angled routes from port `pa` (leaving through `sa`) to port `pb` (entering through `sb`)
fn shapes(pa: Pt, sa: Side, pb: Pt, sb: Side, leg: f32) -> Option<Vec<Pt>> {
    let (oa, ob) = (sa.out(), sb.out());
    let opposite = oa.0 == -ob.0 && oa.1 == -ob.1;
    if opposite {
        if sa.along_x() {
            let run = (pb.0 - pa.0) * oa.0;
            if (pa.1 - pb.1).abs() < 0.5 && run >= leg {
                return Some(vec![pa, pb]);
            }
            if run >= 2.0 * leg {
                let xm = (pa.0 + pb.0) * 0.5;
                return Some(vec![pa, (xm, pa.1), (xm, pb.1), pb]);
            }
        } else {
            let run = (pb.1 - pa.1) * oa.1;
            if (pa.0 - pb.0).abs() < 0.5 && run >= leg {
                return Some(vec![pa, pb]);
            }
            if run >= 2.0 * leg {
                let ym = (pa.1 + pb.1) * 0.5;
                return Some(vec![pa, (pa.0, ym), (pb.0, ym), pb]);
            }
        }
        return None;
    }
    if sa.along_x() != sb.along_x() {
        let corner = if sa.along_x() { (pb.0, pa.1) } else { (pa.0, pb.1) };
        let first = (corner.0 - pa.0) * oa.0 + (corner.1 - pa.1) * oa.1;
        let last = -((pb.0 - corner.0) * ob.0 + (pb.1 - corner.1) * ob.1);
        if first >= leg && last >= leg {
            return Some(vec![pa, corner, pb]);
        }
    }
    None
}

fn grow(r: Rect, by: f32) -> Rect {
    Rect { x0: r.x0 - by, y0: r.y0 - by, x1: r.x1 + by, y1: r.y1 + by }
}

/// Where edge `a` -> `b` runs in a right-angled drawing: each end on a side of its box that faces
/// the other box, at a spot `PORT_GAP` clear of the line ends `used_a` and `used_b` already on the
/// boxes, with the fewest bends and the shortest way round the other boxes (`MARGIN` clear of
/// them), charged for running alongside or crossing the lines in `taken`. A straight line when
/// the two boxes face each other; else one or two bends; round other boxes by the grid router.
#[allow(clippy::too_many_arguments)]
pub(crate) fn route_ortho(a: Rect, b: Rect, obstacles: &[Rect], taken: &[(Pt, Pt)], used_a: &[Pt], used_b: &[Pt], vertical: bool, lane: usize, lanes: usize, step: f32, leg: f32, tries: usize) -> Vec<Pt> {
    let (ca, cb) = ((a.cx(), a.cy()), (b.cx(), b.cy()));
    let pad: Vec<Rect> = {
        let (lx, hx, ly, hy) = (a.x0.min(b.x0) - NEAR, a.x1.max(b.x1) + NEAR, a.y0.min(b.y0) - NEAR, a.y1.max(b.y1) + NEAR);
        let mut near: Vec<Rect> = obstacles.iter().copied().filter(|o| o.x1 > lx && o.x0 < hx && o.y1 > ly && o.y0 < hy).collect();
        near.sort_by(|p, q| ((p.cx() - ca.0).hypot(p.cy() - ca.1)).total_cmp(&((q.cx() - ca.0).hypot(q.cy() - ca.1))));
        near.truncate(MAX_OBSTACLES);
        near.iter().map(|o| grow(*o, MARGIN)).collect()
    };
    let (pa_box, pb_box) = (grow(a, MARGIN), grow(b, MARGIN));
    let d = (cb.0 - ca.0, cb.1 - ca.1);
    let mut best: Option<(f32, Vec<Pt>)> = None;
    for sa in facing(d, vertical) {
        for sb in facing((-d.0, -d.1), vertical) {
            // preferred spots: the same line when the boxes face each other, else the middle of the side
            let (mut ta, mut tb) = (sa.centre(a), sb.centre(b));
            let (mut ra, mut rb) = (sa.span(a, 6.0), sb.span(b, 6.0));
            if sa.out().0 == -sb.out().0 && sa.out().1 == -sb.out().1 {
                let (lo, hi) = if sa.along_x() { (a.y0.max(b.y0), a.y1.min(b.y1)) } else { (a.x0.max(b.x0), a.x1.min(b.x1)) };
                if hi >= lo {
                    // lines that join the same two boxes keep `step` apart, centred on the overlap
                    let mid = (lo + hi) * 0.5 + (lane as f32 - (lanes as f32 - 1.0) * 0.5) * step;
                    let (cl, ch) = (ra.0.max(rb.0), ra.1.min(rb.1));
                    if cl <= ch {
                        (ta, tb) = (mid.clamp(cl, ch), mid.clamp(cl, ch));
                    } else {
                        // no common spot clear of the corners: a spot near one, not a jog
                        let (ha, hb) = (sa.span(a, 2.5), sb.span(b, 2.5));
                        let (cl, ch) = (ha.0.max(hb.0), ha.1.min(hb.1));
                        if cl <= ch {
                            let t = mid.clamp(cl, ch);
                            (ta, tb, ra, rb) = (t, t, (t, t), (t, t));
                        }
                    }
                }
            }
            for (t0, c0) in port_slots(a, sa, ta, used_a, ra) {
                for (t1, c1) in port_slots(b, sb, tb, used_b, rb) {
                    let (p0, p1) = (sa.point(a, t0), sb.point(b, t1));
                    let Some(route) = shapes(p0, sa, p1, sb, leg) else { continue };
                    let m = route.len();
                    let clear = route.windows(2).enumerate().all(|(i, w)| {
                        !pad.iter().any(|o| seg_hits(w[0], w[1], *o, 0.5)) && (i + 2 >= m || !seg_hits(w[0], w[1], pb_box, 0.5)) && (i == 0 || !seg_hits(w[0], w[1], pa_box, 0.5))
                    });
                    if !clear {
                        continue;
                    }
                    let len: f32 = route.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
                    let cost = len + BEND * (m - 2) as f32 + c0 + c1 + route.windows(2).map(|w| clash(w[0], w[1], taken, ORTHO_CROSS)).sum::<f32>();
                    if best.as_ref().is_none_or(|(c, _)| cost < *c - 1e-3) {
                        best = Some((cost, route));
                    }
                }
            }
        }
    }
    if let Some((_, r)) = best {
        return r;
    }
    // something is in the way of every simple shape: round it on the grid, trying other lanes
    // until the ends keep clear of the ones already there
    let mut out = route_grid(a, b, obstacles, taken, lane, None, if leg > LEG { leg } else { MARGIN });
    let at = |p: Pt, used: &[Pt]| used.iter().all(|q| (q.0 - p.0).hypot(q.1 - p.1) >= PORT_GAP - 0.01);
    let ends_clear = |r: &[Pt]| at(r[0], used_a) && at(r[r.len() - 1], used_b);
    if !ends_clear(&out) {
        if let Some(r) = (1..tries).map(|l| route_grid(a, b, obstacles, taken, lane + l, None, if leg > LEG { leg } else { MARGIN })).find(|r| ends_clear(r)) {
            out = r;
        }
    }
    out
}
