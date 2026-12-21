//! State diagrams end to end: model -> layered layout -> SVG.
//!
//! States are rounded boxes (a title, and the other description lines below a divider), `[*]` is
//! a filled circle (a start) or a circle with an inner dot (an end), `<<fork>>` and `<<join>>`
//! are bars, `<<choice>>` is a diamond. Composite states are layout clusters drawn with a title
//! bar, concurrent regions are clusters inside them with dashed dividers between, and a note is a
//! box joined to its state by a dotted line. The drawing and proportions follow what Mermaid 13
//! draws. The SVG is written straight into one pre-sized buffer.

use super::model::{Document, FxMap, Limits};
use crate::flowchart::LabelType;
use crate::flowdraw::{Palette, Style};
use crate::layered;
use crate::scene::{Align, Dash, Head, Kind as Sk, Scene};
use crate::text::Metrics;

/// What [`render`] makes.
pub struct Rendered {
    pub svg: String,
    /// things the text asks for that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent on (parse and build, layout, writing the SVG)
    pub phases: (f64, f64, f64),
    /// the node positions as eel layout JSON, when a layout was asked for (see [`crate::pins`])
    pub layout: Option<String>,
}

const FONT: f32 = 14.0;
const LH: f32 = 16.1;
const MIN_W: f32 = 136.0;
/// where a state's title, a note and a transition label wrap
const WRAP_STATE: f32 = 98.0;
const WRAP_NOTE: f32 = 172.0;
const WRAP_LABEL: f32 = 202.0;
const PAD_X: f32 = 12.0;
const TITLE_H: f32 = 28.1;
const CL_PAD: f32 = 20.0;
const REGION_PAD: f32 = 10.0;
const SW: &str = "2";

/// text widths at the state font, with a table for ASCII
struct Meas<'a> {
    ascii: [f32; 128],
    m: &'a Metrics<'a>,
}

impl<'a> Meas<'a> {
    fn new(m: &'a Metrics<'a>) -> Meas<'a> {
        let mut ascii = [0.0; 128];
        let mut buf = [0u8; 4];
        for (c, w) in ascii.iter_mut().enumerate() {
            *w = m.width((c as u8 as char).encode_utf8(&mut buf), FONT);
        }
        Meas { ascii, m }
    }
    fn w(&self, s: &str) -> f32 {
        let mut t = 0.0;
        let mut buf = [0u8; 4];
        for c in s.chars() {
            t += if (c as u32) < 128 { self.ascii[c as usize] } else { self.m.width(c.encode_utf8(&mut buf), FONT) };
        }
        t
    }
}

/// a number with at most one decimal
fn num(o: &mut String, v: f32) {
    let t = (v * 10.0).round() as i32;
    if t < 0 {
        o.push('-');
    }
    let t = t.unsigned_abs();
    push_u(o, t / 10);
    if t % 10 != 0 {
        o.push('.');
        o.push((b'0' + (t % 10) as u8) as char);
    }
}

fn push_u(o: &mut String, mut v: u32) {
    let mut b = [0u8; 10];
    let mut i = b.len();
    loop {
        i -= 1;
        b[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    // the digits are ASCII
    o.push_str(std::str::from_utf8(&b[i..]).unwrap_or("0"));
}

fn esc(o: &mut String, s: &str) {
    let mut done = 0;
    for (i, c) in s.char_indices() {
        let rep = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            c if (c as u32) < 0x20 => "",
            _ => continue,
        };
        o.push_str(&s[done..i]);
        o.push_str(rep);
        done = i + c.len_utf8();
    }
    o.push_str(&s[done..]);
}

/// a label as lines: `\n` and `<br>` break lines, tags go, entities decode
fn lines_of(text: &str, markdown: bool) -> Vec<String> {
    if !text.contains(['<', '&', '\\', '\n']) && !(markdown && text.contains(['`', '*', '_'])) {
        return vec![text.to_string()];
    }
    let t = text.replace("\\n", "\n");
    let kind = if markdown { LabelType::Markdown } else { LabelType::Text };
    crate::flow::plain_label(&t, kind).split('\n').map(str::to_string).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sh {
    Box,
    Start,
    End,
    Fork,
    Choice,
    Note,
    Hidden,
}

const NONE: u32 = u32::MAX;

struct DNode {
    sh: Sh,
    /// index into the document's states, or NONE
    state: u32,
    w: f32,
    h: f32,
    /// lines in `texts`: `nt` title lines, then `nd` lines below the divider
    t0: u32,
    nt: u32,
    nd: u32,
    style: u32,
}

struct DEdge {
    from: u32,
    to: u32,
    /// label lines in `texts`
    t0: u32,
    nt: u32,
    /// a note's dotted line
    note: bool,
    from_cluster: u32,
    to_cluster: u32,
    /// a link between a composite state and a state inside it: drawn by hand, not laid out
    owner: bool,
}

struct DCluster {
    t0: u32,
    nt: u32,
    region: bool,
    depth: u32,
    style: u32,
    nodes: Vec<usize>,
    children: Vec<usize>,
}

struct Drawing {
    nodes: Vec<DNode>,
    edges: Vec<DEdge>,
    clusters: Vec<DCluster>,
    texts: Vec<String>,
    styles: Vec<Style>,
    direction: layered::Direction,
    /// style properties that were not understood
    skipped: usize,
    /// the clusters, parents before children
    order: Vec<usize>,
}

#[derive(Clone, Copy)]
enum Target {
    Node(u32),
    Cluster(u32),
}

fn direction(d: &str) -> layered::Direction {
    match d {
        "LR" => layered::Direction::LR,
        "RL" => layered::Direction::RL,
        "BT" => layered::Direction::BT,
        _ => layered::Direction::TB,
    }
}

fn build(doc: &Document, me: &Meas, notes: &mut Vec<String>) -> Drawing {
    let dir = direction(doc.direction);
    let vertical_bars = matches!(dir, layered::Direction::LR | layered::Direction::RL);
    let classes: FxMap<&str, &super::model::Class> = doc.classes.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut d = Drawing { nodes: Vec::with_capacity(doc.states.len() + doc.notes.len()), edges: Vec::with_capacity(doc.transitions.len() + doc.notes.len()), clusters: Vec::new(), texts: Vec::with_capacity(doc.states.len() * 2 + doc.transitions.len()), styles: Vec::new(), direction: dir, skipped: 0, order: Vec::new() };
    let mut ids: FxMap<&str, Target> = FxMap::default();
    ids.reserve(doc.states.len() + doc.regions.len());

    // pass 1: a node or a cluster for every state, and a cluster for every region
    let mut state_cluster: Vec<u32> = vec![NONE; doc.states.len()];
    for (i, s) in doc.states.iter().enumerate() {
        let md = s.markdown.as_deref().unwrap_or(&[]);
        let style = style_of(&mut d, &classes, &s.classes, &s.styles);
        if s.kind == "composite" {
            let c = d.clusters.len() as u32;
            let title = s.descriptions.first().map_or(s.id.as_str(), |t| t.as_str());
            let t0 = d.texts.len() as u32;
            let lines = lines_of(title, md.contains(&0));
            let nt = lines.len() as u32;
            d.texts.extend(lines);
            d.clusters.push(DCluster { t0, nt, region: false, depth: 0, style, nodes: Vec::new(), children: Vec::new() });
            ids.insert(&s.id, Target::Cluster(c));
            state_cluster[i] = c;
            if let Some(dr) = s.dir {
                if dr != doc.direction {
                    notes.push(format!("direction {dr} inside composite state `{}` is ignored (the diagram is laid out {})", s.id, doc.direction));
                }
            }
            continue;
        }
        let t0 = d.texts.len() as u32;
        let (sh, w, h, nt, nd) = match s.kind {
            "start" => (Sh::Start, 14.0, 14.0, 0, 0),
            "end" => (Sh::End, 14.0, 14.0, 0, 0),
            "fork" | "join" => {
                if vertical_bars {
                    (Sh::Fork, 10.0, 70.0, 0, 0)
                } else {
                    (Sh::Fork, 70.0, 10.0, 0, 0)
                }
            }
            "choice" => (Sh::Choice, 28.0, 28.0, 0, 0),
            _ => {
                let mut nt = 0;
                let mut nd = 0;
                let mut wmax: f32 = 0.0;
                // a box with a title alone wraps it (Mermaid wraps it at the width of the smallest
                // box); one with lines below the divider does not
                let wraps = s.descriptions.len() <= 1;
                if s.descriptions.is_empty() {
                    nt = push_wrapped(&mut d.texts, me, &s.id, WRAP_STATE, &mut wmax);
                } else {
                    for (k, desc) in s.descriptions.iter().enumerate() {
                        for l in lines_of(desc, md.contains(&k)) {
                            let added = if wraps { push_wrapped(&mut d.texts, me, &l, WRAP_STATE, &mut wmax) } else {
                                wmax = wmax.max(me.w(&l));
                                d.texts.push(l);
                                1
                            };
                            if k == 0 {
                                nt += added;
                            } else {
                                nd += added;
                            }
                        }
                    }
                }
                if s.kind == "embed" {
                    d.texts.push("(embedded diagram)".to_string());
                    wmax = wmax.max(me.w("(embedded diagram)"));
                    nd += 1;
                    notes.push(format!("the embedded diagram block `{}` is drawn as a box; its diagram is not rendered", s.id));
                }
                let n = nt + nd;
                let h = n as f32 * LH + 24.0;
                ((Sh::Box), (wmax + 2.0 * PAD_X).max(MIN_W), h, nt, nd)
            }
        };
        let n = d.nodes.len() as u32;
        d.nodes.push(DNode { sh, state: i as u32, w, h, t0, nt, nd, style });
        ids.insert(&s.id, Target::Node(n));
    }
    for r in &doc.regions {
        let c = d.clusters.len() as u32;
        d.clusters.push(DCluster { t0: 0, nt: 0, region: true, depth: 0, style: NONE, nodes: Vec::new(), children: Vec::new() });
        ids.insert(&r.id, Target::Cluster(c));
    }

    // pass 2: membership
    for (i, s) in doc.states.iter().enumerate() {
        let Some(p) = &s.parent else { continue };
        let Some(&Target::Cluster(pc)) = ids.get(p.as_str()) else { continue };
        let pc = pc as usize;
        match ids.get(s.id.as_str()) {
            Some(Target::Node(n)) if state_cluster[i] == NONE => d.clusters[pc].nodes.push(*n as usize),
            Some(Target::Cluster(c)) => {
                if *c as usize != pc {
                    d.clusters[pc].children.push(*c as usize);
                }
            }
            _ => {}
        }
    }
    for r in &doc.regions {
        if let (Some(&Target::Cluster(c)), Some(&Target::Cluster(p))) = (ids.get(r.id.as_str()), ids.get(r.parent.as_str())) {
            d.clusters[p as usize].children.push(c as usize);
        }
    }
    // a cluster nobody put anything in still needs a box
    for c in 0..d.clusters.len() {
        if d.clusters[c].nodes.is_empty() && d.clusters[c].children.is_empty() {
            let n = d.nodes.len();
            d.nodes.push(DNode { sh: Sh::Hidden, state: NONE, w: 1.0, h: 1.0, t0: 0, nt: 0, nd: 0, style: NONE });
            d.clusters[c].nodes.push(n);
        }
    }

    // who is in what
    let mut node_parent: Vec<u32> = vec![NONE; d.nodes.len()];
    let mut cl_parent: Vec<u32> = vec![NONE; d.clusters.len()];
    for (c, cl) in d.clusters.iter().enumerate() {
        for &n in &cl.nodes {
            node_parent[n] = c as u32;
        }
        for &k in &cl.children {
            cl_parent[k] = c as u32;
        }
    }
    // the transitions, as their ends
    let ends: Vec<(Target, Target, usize)> = doc
        .transitions
        .iter()
        .enumerate()
        .filter_map(|(k, t)| Some((*ids.get(t.from.as_str())?, *ids.get(t.to.as_str())?, k)))
        .collect();
    let (first_a, last_a) = cluster_anchors(&d, &ends, &node_parent);

    // transitions
    for &(from, to, k) in &ends {
        let t = &doc.transitions[k];
        let (a, fc, b, tc) = match (from, to) {
            (Target::Node(a), Target::Node(b)) => (a, NONE, b, NONE),
            (Target::Node(a), Target::Cluster(c)) => (a, NONE, first_a[c as usize], c),
            (Target::Cluster(c), Target::Node(b)) => (last_a[c as usize], c, b, NONE),
            // a loop on a composite state, or a link between two
            (Target::Cluster(c), Target::Cluster(e)) if c == e => (first_a[c as usize], c, first_a[c as usize], c),
            (Target::Cluster(c), Target::Cluster(e)) => (last_a[c as usize], c, first_a[e as usize], e),
        };
        if a == NONE || b == NONE {
            continue;
        }
        // a link between a composite state and something inside it
        let inside = |mut x: u32, of: u32, node: bool| -> bool {
            if node {
                x = node_parent[x as usize];
            }
            let mut steps = 0;
            while x != NONE && steps <= cl_parent.len() {
                if x == of {
                    return true;
                }
                x = cl_parent[x as usize];
                steps += 1;
            }
            false
        };
        let owner = match (from, to) {
            (Target::Cluster(c), Target::Node(n)) | (Target::Node(n), Target::Cluster(c)) => inside(n, c, true),
            (Target::Cluster(c), Target::Cluster(e)) if c != e => inside(c, e, false) || inside(e, c, false),
            _ => false,
        };
        let t0 = d.texts.len() as u32;
        let mut nt = 0;
        if !t.label.is_empty() {
            for l in lines_of(&t.label, false) {
                let mut unused: f32 = 0.0;
                nt += push_wrapped(&mut d.texts, me, &l, WRAP_LABEL, &mut unused);
            }
        }
        d.edges.push(DEdge { from: a, to: b, t0, nt, note: false, from_cluster: fc, to_cluster: tc, owner });
    }

    // notes: a box in the state's composite, and a dotted line to the state
    for n in &doc.notes {
        let (a, ac, home) = match ids.get(n.target.as_str()) {
            Some(Target::Node(a)) => (*a, NONE, node_parent[*a as usize]),
            Some(Target::Cluster(c)) if first_a[*c as usize] != NONE => (first_a[*c as usize], *c, cl_parent[*c as usize]),
            _ => continue,
        };
        let t0 = d.texts.len() as u32;
        let mut wmax: f32 = 0.0;
        let mut nt = 0;
        for l in lines_of(&n.text, false) {
            nt += push_wrapped(&mut d.texts, me, &l, WRAP_NOTE, &mut wmax);
        }
        let nn = d.nodes.len() as u32;
        d.nodes.push(DNode { sh: Sh::Note, state: NONE, w: wmax + 30.0, h: nt as f32 * LH + 30.0, t0, nt, nd: 0, style: NONE });
        if home != NONE {
            d.clusters[home as usize].nodes.push(nn as usize);
        }
        let (from, to, fc, tc) = if n.side == "left" { (nn, a, NONE, ac) } else { (a, nn, ac, NONE) };
        d.edges.push(DEdge { from, to, t0: 0, nt: 0, note: true, from_cluster: fc, to_cluster: tc, owner: false });
    }

    if doc.direction != "TB" && !doc.regions.is_empty() || (doc.direction != "TB" && doc.states.iter().any(|s| s.kind == "composite")) {
        notes.push(format!("composite states follow the diagram's direction ({}); Mermaid lays them out top to bottom unless they set their own `direction`", doc.direction));
    }
    if !doc.links.is_empty() {
        notes.push(format!("{} click link(s) are drawn as links on the state, with no tooltip", doc.links.len()));
    }
    if d.skipped > 0 {
        notes.push(format!("{} style propert{} not understood (only fill, stroke, stroke-width, color and stroke-dasharray are drawn)", d.skipped, if d.skipped == 1 { "y was" } else { "ies were" }));
    }
    d
}

/// The state a link to a composite state is drawn at: for a link into it, a state with no link
/// into it from its siblings (where its flow starts); for a link out of it, the state its flow
/// reaches last. A composite of regions takes the one in the middle. NONE for a composite with
/// nothing in it.
fn cluster_anchors(d: &Drawing, ends: &[(Target, Target, usize)], node_parent: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let nn = d.nodes.len();
    // the links between states of one composite state, as lists of successors
    let mut deg = vec![0u32; nn + 1];
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    for &(f, t, _) in ends {
        if let (Target::Node(a), Target::Node(b)) = (f, t) {
            if a != b && node_parent[a as usize] != NONE && node_parent[a as usize] == node_parent[b as usize] {
                pairs.push((a, b));
                deg[a as usize + 1] += 1;
            }
        }
    }
    for i in 0..nn {
        deg[i + 1] += deg[i];
    }
    let mut succ = vec![0u32; pairs.len()];
    let mut fill = deg.clone();
    for &(a, b) in &pairs {
        succ[fill[a as usize] as usize] = b;
        fill[a as usize] += 1;
    }
    let mut indeg = vec![0u32; nn];
    for &(_, b) in &pairs {
        indeg[b as usize] += 1;
    }
    // depth along the links (back edges left out), by a walk from each state in order
    let mut depth = vec![0u32; nn];
    let mut mark = vec![0u8; nn]; // 0 new, 1 on the stack, 2 done
    let mut pos = vec![0u32; nn];
    let mut order: Vec<u32> = Vec::new();
    let mut stack: Vec<(u32, u32)> = Vec::new();
    let nc = d.clusters.len();
    let mut first = vec![NONE; nc];
    let mut last = vec![NONE; nc];
    for c in 0..nc {
        let members = &d.clusters[c].nodes;
        if members.is_empty() {
            continue;
        }
        order.clear();
        for &m in members {
            if mark[m] != 0 {
                continue;
            }
            stack.push((m as u32, deg[m]));
            mark[m] = 1;
            while let Some(&mut (v, ref mut at)) = stack.last_mut() {
                if *at < deg[v as usize + 1] {
                    let w = succ[*at as usize];
                    *at += 1;
                    if mark[w as usize] == 0 {
                        mark[w as usize] = 1;
                        stack.push((w, deg[w as usize]));
                    }
                } else {
                    mark[v as usize] = 2;
                    order.push(v);
                    stack.pop();
                }
            }
        }
        // reverse postorder is a topological order of what is left once the back edges go
        for (i, &v) in order.iter().rev().enumerate() {
            pos[v as usize] = i as u32;
        }
        for &v in order.iter().rev() {
            for k in deg[v as usize]..deg[v as usize + 1] {
                let w = succ[k as usize] as usize;
                if pos[w] > pos[v as usize] {
                    depth[w] = depth[w].max(depth[v as usize] + 1);
                }
            }
        }
        // where it starts: nothing links into it (a back edge does not count)
        let mut best_first = members[0];
        for &m in members {
            if indeg[m] == 0 {
                best_first = m;
                break;
            }
        }
        let mut best_last = members[0];
        for &m in members {
            let better = depth[m] > depth[best_last] || (depth[m] == depth[best_last] && deg[m + 1] == deg[m] && deg[best_last + 1] != deg[best_last]);
            if better {
                best_last = m;
            }
        }
        first[c] = best_first as u32;
        last[c] = best_last as u32;
    }
    // composites with only regions or composites in them
    let mut done = vec![false; nc];
    for c in 0..nc {
        resolve_anchor(d, c, &mut first, &mut last, &mut done, 0);
    }
    (first, last)
}

fn resolve_anchor(d: &Drawing, c: usize, first: &mut [u32], last: &mut [u32], done: &mut [bool], depth: usize) {
    if done[c] || first[c] != NONE {
        return;
    }
    done[c] = true;
    let kids = &d.clusters[c].children;
    if kids.is_empty() || depth > 1000 {
        return;
    }
    let k = kids[kids.len() / 2];
    resolve_anchor(d, k, first, last, done, depth + 1);
    first[c] = first[k];
    last[c] = last[k];
}

/// `l` onto `out` as lines no wider than `limit` where it has spaces to break at (a word wider than
/// that stays whole); returns the number of lines added and widens `wmax` to the widest
fn push_wrapped(out: &mut Vec<String>, me: &Meas, l: &str, limit: f32, wmax: &mut f32) -> u32 {
    let w = me.w(l);
    if w <= limit || !l.contains(' ') {
        *wmax = wmax.max(w);
        out.push(l.to_string());
        return 1;
    }
    let space = me.w(" ");
    let mut n = 0;
    let (mut line, mut lw) = (String::new(), 0.0f32);
    for word in l.split(' ').filter(|x| !x.is_empty()) {
        let ww = me.w(word);
        if !line.is_empty() && lw + space + ww > limit {
            *wmax = wmax.max(lw);
            out.push(std::mem::take(&mut line));
            n += 1;
            lw = 0.0;
        }
        if !line.is_empty() {
            line.push(' ');
            lw += space;
        }
        line.push_str(word);
        lw += ww;
    }
    *wmax = wmax.max(lw);
    out.push(line);
    n + 1
}

/// the style a state's classes and `style` lines make, as an index (NONE for the default)
fn style_of(d: &mut Drawing, classes: &FxMap<&str, &super::model::Class>, cls: &[String], styles: &[String]) -> u32 {
    if cls.is_empty() && styles.is_empty() {
        return NONE;
    }
    let mut st = Style::default();
    for c in cls {
        if let Some(c) = classes.get(c.as_str()) {
            d.skipped += st.apply(&c.styles);
        }
    }
    d.skipped += st.apply(styles);
    d.styles.push(st);
    (d.styles.len() - 1) as u32
}

/// a path through `pts` with rounded corners
fn smooth(o: &mut String, pts: &[(f32, f32)]) {
    let r = 5.0f32;
    o.push('M');
    num(o, pts[0].0);
    o.push(',');
    num(o, pts[0].1);
    for i in 1..pts.len() {
        if i + 1 == pts.len() {
            o.push('L');
            num(o, pts[i].0);
            o.push(',');
            num(o, pts[i].1);
            break;
        }
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let (l1, l2) = ((b.0 - a.0).hypot(b.1 - a.1), (c.0 - b.0).hypot(c.1 - b.1));
        let k = r.min(l1 / 2.0).min(l2 / 2.0);
        if l1 < 0.01 || l2 < 0.01 || k < 0.5 {
            o.push('L');
            num(o, b.0);
            o.push(',');
            num(o, b.1);
            continue;
        }
        let (p, q) = ((b.0 - (b.0 - a.0) / l1 * k, b.1 - (b.1 - a.1) / l1 * k), (b.0 + (c.0 - b.0) / l2 * k, b.1 + (c.1 - b.1) / l2 * k));
        o.push('L');
        num(o, p.0);
        o.push(',');
        num(o, p.1);
        o.push('Q');
        num(o, b.0);
        o.push(',');
        num(o, b.1);
        o.push(' ');
        num(o, q.0);
        o.push(',');
        num(o, q.1);
    }
}

// edge routes: the layout's routes as right-angled lines with rounded corners, leaving and
// entering the boxes at spread-out points

/// where a line along the flow axis meets the outline of a node: `cross` is the position across
/// the flow, `far` the side away from the origin of the axes (bottom, or right)
fn border_point(n: &DNode, (x, y): (f32, f32), cross: f32, far: bool, vertical: bool) -> (f32, f32) {
    let (cx, cy) = (x + n.w / 2.0, y + n.h / 2.0);
    // work in flow space: `a` across, `b` along; half sizes
    let (ca, cb, ha, hb) = if vertical { (cx, cy, n.w / 2.0, n.h / 2.0) } else { (cy, cx, n.h / 2.0, n.w / 2.0) };
    let da = (cross - ca).clamp(-ha + 0.1, ha - 0.1);
    let reach = match n.sh {
        Sh::Start | Sh::End => (ha * ha - da * da).max(0.0).sqrt(),
        Sh::Choice => hb * (1.0 - da.abs() / ha),
        _ => hb,
    };
    let b = if far { cb + reach } else { cb - reach };
    if vertical { (cx + da, b) } else { (b, cy + da) }
}

type P = (f32, f32);

/// The end `q` of a line that runs into the box of `n` (at `pos`) along `u`, brought to the outline
/// of a round (start, end) or diamond (choice) shape; the line keeps its direction.
fn snap_end(n: &DNode, pos: P, q: P, u: P) -> P {
    if !matches!(n.sh, Sh::Start | Sh::End | Sh::Choice) {
        return q;
    }
    // an end that is not on the box (already on the outline, or on a composite state's border) stays
    let on_box = (q.0 - pos.0).abs() < 0.5 || (q.0 - pos.0 - n.w).abs() < 0.5 || (q.1 - pos.1).abs() < 0.5 || (q.1 - pos.1 - n.h).abs() < 0.5;
    if !on_box {
        return q;
    }
    let (cx, cy) = (pos.0 + n.w / 2.0, pos.1 + n.h / 2.0);
    let horizontal = u.0.abs() > u.1.abs();
    let (da, ha, hb) = if horizontal { (q.1 - cy, n.h / 2.0, n.w / 2.0) } else { (q.0 - cx, n.w / 2.0, n.h / 2.0) };
    let da = da.clamp(-ha + 0.1, ha - 0.1);
    let reach = if n.sh == Sh::Choice { hb * (1.0 - da.abs() / ha) } else { (ha * ha - da * da).max(0.0).sqrt() };
    // u points into the box: the outline is `reach` before the centre
    if horizontal { (cx - u.0.signum() * reach, cy + da) } else { (cx + da, cy - u.1.signum() * reach) }
}

/// The edge routes as drawn. Everything here is in flow space: `(a, b)` with `a` along the flow
/// (down for TB, right for LR) and `b` across it.
fn final_routes(d: &Drawing, g: &Geo, me: &Meas) -> (Vec<Vec<(f32, f32)>>, Vec<Option<(f32, f32)>>) {
    let vertical = matches!(d.direction, layered::Direction::TB | layered::Direction::BT);
    let fs = |p: P| -> P { if vertical { (p.1, p.0) } else { p } };
    let un = |p: P| -> P { if vertical { (p.1, p.0) } else { p } };
    let ne = d.edges.len();

    // the rows of nodes (nodes of a rank are centred on one line): their extent along the flow
    let mut rows: Vec<(f32, f32, f32)> = d
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.sh != Sh::Hidden)
        .map(|(i, n)| {
            let (px, py) = g.pos[i];
            if vertical { (py + n.h / 2.0, py, py + n.h) } else { (px + n.w / 2.0, px, px + n.w) }
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::new();
    let mut last_c = f32::NEG_INFINITY;
    for (c, lo, hi) in rows {
        if c - last_c < 1.0 {
            let m = merged.last_mut().unwrap();
            m.0 = m.0.min(lo);
            m.1 = m.1.max(hi);
        } else {
            merged.push((lo, hi));
            last_c = c;
        }
    }
    // where the row holding `a` ends, in the direction `dir`
    let row_edge = |a: f32, dir: f32| -> f32 {
        let i = merged.partition_point(|r| r.1 + 0.5 < a);
        match merged.get(i) {
            Some(&(lo, hi)) if lo - 0.5 <= a => {
                if dir > 0.0 { hi } else { lo }
            }
            _ => a + dir * 8.0,
        }
    };

    // the ports: (node, far side, position across the flow of the other end, edge, is the end)
    let mut ports: Vec<(u32, bool, f32, u32, bool)> = Vec::with_capacity(ne * 2);
    for (k, e) in d.edges.iter().enumerate() {
        let r = &g.routes[k];
        if r.len() < 2 || e.from == e.to || g.fixed[k] {
            continue;
        }
        for (end, node, other, nb) in [(false, e.from as usize, e.to as usize, r[1]), (true, e.to as usize, e.from as usize, r[r.len() - 2])] {
            let n = &d.nodes[node];
            let (px, py) = g.pos[node];
            let c = fs((px + n.w / 2.0, py + n.h / 2.0));
            let q = fs(nb);
            // a direct link points at the other box; a longer one at its next track
            let across = if r.len() == 2 { fs((g.pos[other].0 + d.nodes[other].w / 2.0, g.pos[other].1 + d.nodes[other].h / 2.0)).1 } else { q.1 };
            ports.push((node as u32, q.0 >= c.0, across, k as u32, end));
        }
    }
    ports.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)).then(a.3.cmp(&b.3)));
    let mut cross = vec![[0.0f32; 2]; ne];
    let mut far = vec![[false; 2]; ne];
    let mut xs: Vec<f32> = Vec::new();
    let mut i = 0;
    while i < ports.len() {
        let mut j = i;
        while j < ports.len() && ports[j].0 == ports[i].0 && ports[j].1 == ports[i].1 {
            j += 1;
        }
        let n = &d.nodes[ports[i].0 as usize];
        let (px, py) = g.pos[ports[i].0 as usize];
        let (c, half) = if vertical { (px + n.w / 2.0, n.w / 2.0) } else { (py + n.h / 2.0, n.h / 2.0) };
        let cnt = j - i;
        // each end goes where the other end is, when the box is wide enough to be met there
        let (lo, hi) = if half > 8.0 { (c - half + 8.0, c + half - 8.0) } else { (c, c) };
        let spacing = if cnt > 1 { 16.0f32.min((hi - lo) / (cnt - 1) as f32) } else { 0.0 };
        xs.clear();
        xs.extend(ports[i..j].iter().map(|p| p.2.clamp(lo, hi)));
        for m in 1..cnt {
            xs[m] = xs[m].max(xs[m - 1] + spacing);
        }
        if xs[cnt - 1] > hi {
            xs[cnt - 1] = hi;
            for m in (0..cnt - 1).rev() {
                xs[m] = xs[m].min(xs[m + 1] - spacing);
            }
        }
        for (m, p) in ports[i..j].iter().enumerate() {
            cross[p.3 as usize][p.4 as usize] = xs[m];
            far[p.3 as usize][p.4 as usize] = p.1;
        }
        i = j;
    }

    // from a composite state's border out towards `nb`: the points up to the track `nb` is on
    let leave = |r: (f32, f32, f32, f32), c: f32, nb: P| -> Vec<P> {
        // the rectangle in flow space: along [a0, a1], across [b0, b1]
        let (a0, a1, b0, b1) = if vertical { (r.1, r.1 + r.3, r.0, r.0 + r.2) } else { (r.0, r.0 + r.2, r.1, r.1 + r.3) };
        let q = fs(nb);
        let cb = c.clamp(b0 + 8.0, (b1 - 8.0).max(b0 + 8.0));
        if q.0 < a0 {
            vec![(a0, cb)]
        } else if q.0 > a1 {
            vec![(a1, cb)]
        } else {
            // the track passes beside it: out through the side
            let lo = if vertical { a0 + TITLE_H + 8.0 } else { a0 + 8.0 };
            let a = q.0.clamp(lo.min(a1 - 8.0), (a1 - 8.0).max(lo.min(a1 - 8.0)));
            let edge = if q.1 < (b0 + b1) / 2.0 { b0 } else { b1 };
            vec![(a, edge), (a, q.1)]
        }
    };

    let rect_has = |r: (f32, f32, f32, f32), p: P| p.0 >= r.0 && p.0 <= r.0 + r.2 && p.1 >= r.1 && p.1 <= r.1 + r.3;
    let mut labels = g.labels.clone();
    let mut out = Vec::with_capacity(ne);
    for (k, e) in d.edges.iter().enumerate() {
        let r = &g.routes[k];
        if e.owner {
            // straight along the flow between a composite state's border and the state inside it
            let rect_of = |n: u32, c: u32| -> (f32, f32, f32, f32) {
                if c != NONE {
                    g.cl_rect[c as usize]
                } else {
                    (g.pos[n as usize].0, g.pos[n as usize].1, d.nodes[n as usize].w, d.nodes[n as usize].h)
                }
            };
            let flow = |rc: (f32, f32, f32, f32)| -> (f32, f32, f32, f32) { if vertical { (rc.1, rc.1 + rc.3, rc.0, rc.0 + rc.2) } else { (rc.0, rc.0 + rc.2, rc.1, rc.1 + rc.3) } };
            let (ra, rb) = (flow(rect_of(e.from, e.from_cluster)), flow(rect_of(e.to, e.to_cluster)));
            // the outer end is the one that is a composite state holding the other
            let from_outer = e.from_cluster != NONE && (rb.0 >= ra.0 && rb.1 <= ra.1);
            let (outer, inner) = if from_outer { (ra, rb) } else { (rb, ra) };
            // beside the middle, so it clears the title and what comes down the middle
            let off = if from_outer { -((inner.3 - inner.2) / 4.0).min(24.0) } else { ((inner.3 - inner.2) / 4.0).min(24.0) };
            let c = ((inner.2 + inner.3) / 2.0 + off).clamp(outer.2 + 8.0, (outer.3 - 8.0).max(outer.2 + 8.0));
            let pts: Vec<P> = if from_outer { vec![(outer.0, c), (inner.0, c)] } else { vec![(inner.1, c), (outer.1, c)] };
            let pts: Vec<P> = pts.into_iter().map(un).collect();
            place_label(d, me, k, &pts, &mut labels);
            out.push(pts);
            continue;
        }
        if r.len() < 2 {
            out.push(Vec::new());
            continue;
        }
        if g.fixed[k] {
            // re-routed after a drag: right-angled already, with its ends on the sides of the
            // boxes; only the round and diamond shapes need the ends brought to their outline
            let mut pts = r.clone();
            let m = pts.len();
            let (a, b) = (e.from as usize, e.to as usize);
            pts[0] = snap_end(&d.nodes[a], g.pos[a], pts[0], (pts[0].0 - pts[1].0, pts[0].1 - pts[1].1));
            pts[m - 1] = snap_end(&d.nodes[b], g.pos[b], pts[m - 1], (pts[m - 1].0 - pts[m - 2].0, pts[m - 1].1 - pts[m - 2].1));
            out.push(pts);
            continue;
        }
        if e.from == e.to {
            // a loop on a composite state goes round the state, not round the box inside it
            let mut pts = r.clone();
            if e.from_cluster != NONE && e.from_cluster == e.to_cluster {
                let rc = g.cl_rect[e.from_cluster as usize];
                let n = e.from as usize;
                let (right, bottom) = (g.pos[n].0 + d.nodes[n].w, g.pos[n].1 + d.nodes[n].h);
                let beyond_x = pts.iter().fold(f32::NEG_INFINITY, |m, p| m.max(p.0)) > right + 0.1;
                let (dx, dy) = if beyond_x { (rc.0 + rc.2 - right, 0.0) } else { (0.0, rc.1 + rc.3 - bottom) };
                for p in pts.iter_mut() {
                    p.0 += dx;
                    p.1 += dy;
                }
                if let Some((lx, ly)) = labels[k] {
                    labels[k] = Some((lx + dx, ly + dy));
                }
            }
            out.push(pts);
            continue;
        }
        let (a, b) = (e.from as usize, e.to as usize);
        let centre = |n: usize| (g.pos[n].0 + d.nodes[n].w / 2.0, g.pos[n].1 + d.nodes[n].h / 2.0);
        let mut inner = &r[1..r.len() - 1];
        // the route's points that are level with the composite state it leaves or enters were only
        // there to get round it: they go when the other end is beyond it
        let along = |rc: (f32, f32, f32, f32)| if vertical { (rc.1, rc.1 + rc.3) } else { (rc.0, rc.0 + rc.2) };
        if e.from_cluster != NONE {
            let rc = g.cl_rect[e.from_cluster as usize];
            let (a0, a1) = along(rc);
            let oa = fs(centre(b)).0;
            while let Some((f, rest)) = inner.split_first() {
                let fa = fs(*f).0;
                let gone = (oa > a1 && fa <= a1 + 0.5) || (oa < a0 && fa >= a0 - 0.5) || rect_has(rc, *f);
                if !gone {
                    break;
                }
                inner = rest;
            }
        }
        if e.to_cluster != NONE {
            let rc = g.cl_rect[e.to_cluster as usize];
            let (a0, a1) = along(rc);
            let oa = fs(centre(a)).0;
            while let Some((l, rest)) = inner.split_last() {
                let la = fs(*l).0;
                let gone = (oa > a1 && la <= a1 + 0.5) || (oa < a0 && la >= a0 - 0.5) || rect_has(rc, *l);
                if !gone {
                    break;
                }
                inner = rest;
            }
        }
        let first_nb = inner.first().copied().unwrap_or_else(|| centre(b));
        let last_nb = inner.last().copied().unwrap_or_else(|| centre(a));
        let head: Vec<P> = if e.from_cluster != NONE {
            leave(g.cl_rect[e.from_cluster as usize], cross[k][0], first_nb)
        } else {
            vec![fs(border_point(&d.nodes[a], g.pos[a], cross[k][0], far[k][0], vertical))]
        };
        let mut tail: Vec<P> = if e.to_cluster != NONE {
            leave(g.cl_rect[e.to_cluster as usize], cross[k][1], last_nb)
        } else {
            vec![fs(border_point(&d.nodes[b], g.pos[b], cross[k][1], far[k][1], vertical))]
        };
        tail.reverse();
        let mut pts: Vec<P> = Vec::with_capacity(r.len() * 2 + 4);
        pts.extend_from_slice(&head);
        let mut prev = *pts.last().unwrap();
        let goal = tail[0];
        for q in inner.iter().map(|&q| fs(q)).chain(std::iter::once(goal)).chain(tail[1..].iter().copied()) {
            // right angles: along the flow, across, along the flow; the step across is made
            // just past the row it leaves, where there is room
            if (prev.1 - q.1).abs() > 0.5 && (prev.0 - q.0).abs() > 0.5 {
                let dir = if q.0 > prev.0 { 1.0 } else { -1.0 };
                let mut run = row_edge(prev.0, dir) + dir * 12.0;
                if (run - q.0) * dir > -6.0 {
                    run = (prev.0 + q.0) / 2.0;
                }
                pts.push((run, prev.1));
                pts.push((run, q.1));
            }
            pts.push(q);
            prev = q;
        }
        let pts: Vec<P> = pts.into_iter().map(un).collect();
        // the label stays where the layout made room for it, if the line still goes by it
        place_label(d, me, k, &pts, &mut labels);
        out.push(pts);
    }
    (out, labels)
}

/// the label of edge `k` stays where the layout made room for it if the line still goes by it;
/// else it goes to the middle of the longest straight run
fn place_label(d: &Drawing, me: &Meas, k: usize, pts: &[P], labels: &mut [Option<P>]) {
    let e = &d.edges[k];
    if e.nt == 0 || pts.len() < 2 {
        return;
    }
    let mut lw: f32 = 0.0;
    for j in 0..e.nt {
        lw = lw.max(me.w(&d.texts[(e.t0 + j) as usize]));
    }
    let (lw, lh) = (lw + 8.0, e.nt as f32 * LH + 8.0);
    if let Some((lx, ly)) = labels[k] {
        let c = (lx + lw / 2.0, ly + lh / 2.0);
        if pts.windows(2).any(|w| seg_dist(c, w[0], w[1]) <= 6.0) {
            return;
        }
    }
    if let Some(w) = pts.windows(2).max_by(|x, y| seg_len(x[0], x[1]).total_cmp(&seg_len(y[0], y[1]))) {
        let m = ((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0);
        labels[k] = Some((m.0 - lw / 2.0, m.1 - lh / 2.0));
    }
}

fn seg_len(a: P, b: P) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// the distance from `p` to the segment `a`-`b`
fn seg_dist(p: P, a: P, b: P) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-9 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) };
    (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
}

struct Geo {
    pos: Vec<(f32, f32)>,
    routes: Vec<Vec<(f32, f32)>>,
    /// edges a drag re-routed end to end: drawn as the layout has them
    fixed: Vec<bool>,
    labels: Vec<Option<(f32, f32)>>,
    /// (x, y, w, h) per drawn cluster, in `d.clusters` order
    cl_rect: Vec<(f32, f32, f32, f32)>,
    size: (f32, f32),
}

/// where the canvas sits: the routes and labels may reach past what the layout measured (a loop on
/// a composite state), and a title needs room above
struct Canvas {
    /// the extent of the drawing itself
    size: (f32, f32),
    x0: f32,
    title_h: f32,
    w: f32,
    h: f32,
}

fn canvas(doc: &Document, d: &Drawing, g: &Geo, finals: &[Vec<P>], labels: &[Option<P>], me: &Meas) -> Canvas {
    let mut size = g.size;
    for r in finals {
        for p in r {
            size.0 = size.0.max(p.0);
            size.1 = size.1.max(p.1);
        }
    }
    for (k, e) in d.edges.iter().enumerate() {
        if let (Some(Some((lx, ly))), true) = (labels.get(k), e.nt > 0) {
            let mut lw: f32 = 0.0;
            for j in 0..e.nt {
                lw = lw.max(me.w(&d.texts[(e.t0 + j) as usize]));
            }
            size.0 = size.0.max(lx + lw + 8.0);
            size.1 = size.1.max(ly + e.nt as f32 * LH + 8.0);
        }
    }
    let title_h = if doc.title.is_some() { 34.0 } else { 0.0 };
    let (mut w, h) = (size.0 + 20.0, size.1 + 20.0 + title_h);
    let mut x0 = -10.0f32;
    let title_w = doc.title.as_ref().map_or(0.0, |t| me.w(t) * 18.0 / FONT + 20.0);
    if title_w > w {
        x0 -= (title_w - w) / 2.0;
        w = title_w;
    }
    Canvas { size, x0, title_h, w, h }
}

fn draw(doc: &Document, d: &Drawing, g: &Geo, p: &Palette, me: &Meas) -> String {
    let (finals, labels) = final_routes(d, g, me);
    let Canvas { size, x0, title_h, w, h } = canvas(doc, d, g, &finals, &labels, me);
    let mut o = String::with_capacity(1536 + d.nodes.len() * 300 + d.edges.len() * 260 + d.texts.len() * 60);
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"");
    num(&mut o, x0);
    o.push(' ');
    num(&mut o, -10.0 - title_h);
    o.push(' ');
    num(&mut o, w);
    o.push(' ');
    num(&mut o, h);
    o.push_str("\" width=\"");
    num(&mut o, w);
    o.push_str("\" height=\"");
    num(&mut o, h);
    o.push_str("\" font-family=\"");
    o.push_str(&p.font);
    o.push_str("\" font-size=\"14\">");
    if !doc.acc_title.is_empty() {
        o.push_str("<title>");
        esc(&mut o, &doc.acc_title);
        o.push_str("</title>");
    }
    if !doc.acc_descr.is_empty() {
        o.push_str("<desc>");
        esc(&mut o, &doc.acc_descr);
        o.push_str("</desc>");
    }
    o.push_str("<rect x=\"");
    num(&mut o, x0);
    o.push_str("\" y=\"");
    num(&mut o, -10.0 - title_h);
    o.push_str("\" width=\"");
    num(&mut o, w);
    o.push_str("\" height=\"");
    num(&mut o, h);
    o.push_str("\" fill=\"");
    o.push_str(&p.bg);
    o.push_str("\"/>");
    o.push_str("<style>.s{fill:");
    o.push_str(&p.node_fill);
    o.push_str(";stroke:");
    o.push_str(&p.node_stroke);
    o.push_str(";stroke-width:2}.e{fill:none;stroke:");
    o.push_str(&p.line);
    o.push_str(";stroke-width:2}</style><defs><marker id=\"a\" viewBox=\"0 0 10 10\" refX=\"10\" refY=\"5\" markerWidth=\"10.5\" markerHeight=\"12.8\" markerUnits=\"userSpaceOnUse\" orient=\"auto\" preserveAspectRatio=\"none\"><path d=\"M0,0L10,5L0,10Z\" fill=\"");
    o.push_str(&p.line);
    o.push_str("\"/></marker></defs>");
    if let Some(t) = &doc.title {
        o.push_str("<text x=\"");
        num(&mut o, size.0 / 2.0);
        o.push_str("\" y=\"");
        num(&mut o, -10.0);
        o.push_str("\" text-anchor=\"middle\" font-size=\"18\" fill=\"");
        o.push_str(&p.text);
        o.push_str("\">");
        esc(&mut o, t);
        o.push_str("</text>");
    }

    // composite states and regions, outermost first
    for &i in &d.order {
        let c = &d.clusters[i];
        let (x, y, cw, ch) = g.cl_rect[i];
        if cw <= 0.0 || ch <= 0.0 {
            continue;
        }
        if c.region {
            continue;
        }
        let st = (c.style != NONE).then(|| &d.styles[c.style as usize]);
        let fill = st.and_then(|s| s.fill.as_deref());
        let stroke = st.and_then(|s| s.stroke.as_deref()).unwrap_or(&p.node_stroke);
        let sw = st.and_then(|s| s.stroke_width.as_deref()).unwrap_or(SW);
        let inner = fill.unwrap_or(if c.depth % 2 == 0 { &p.bg } else { &p.cluster_fill });
        o.push_str("<g class=\"cluster\"><rect x=\"");
        num(&mut o, x);
        o.push_str("\" y=\"");
        num(&mut o, y);
        o.push_str("\" width=\"");
        num(&mut o, cw);
        o.push_str("\" height=\"");
        num(&mut o, ch);
        o.push_str("\" rx=\"12\" fill=\"");
        o.push_str(fill.unwrap_or(&p.node_fill));
        o.push_str("\" stroke=\"");
        o.push_str(stroke);
        o.push_str("\" stroke-width=\"");
        o.push_str(sw);
        o.push_str("\"/><rect x=\"");
        num(&mut o, x);
        o.push_str("\" y=\"");
        num(&mut o, y + TITLE_H);
        o.push_str("\" width=\"");
        num(&mut o, cw);
        o.push_str("\" height=\"");
        num(&mut o, (ch - TITLE_H).max(0.0));
        o.push_str("\" fill=\"");
        o.push_str(inner);
        o.push_str("\" stroke=\"");
        o.push_str(stroke);
        o.push_str("\" stroke-width=\"");
        o.push_str(sw);
        o.push_str("\"/>");
        // the title, on the node colour
        let color = st.and_then(|s| s.color.as_deref()).unwrap_or(&p.node_text);
        for j in 0..c.nt {
            o.push_str("<text x=\"");
            num(&mut o, x + cw / 2.0);
            o.push_str("\" y=\"");
            num(&mut o, y + 20.7 + j as f32 * LH);
            o.push_str("\" text-anchor=\"middle\" fill=\"");
            o.push_str(color);
            o.push_str("\">");
            esc(&mut o, &d.texts[(c.t0 + j) as usize]);
            o.push_str("</text>");
        }
        // dashed dividers between concurrent regions
        let regions: Vec<usize> = c.children.iter().copied().filter(|&k| d.clusters[k].region).collect();
        if regions.len() > 1 {
            let mut rs: Vec<(f32, f32, f32, f32)> = regions.iter().map(|&k| g.cl_rect[k]).collect();
            let horizontal = matches!(d.direction, layered::Direction::LR | layered::Direction::RL);
            if horizontal {
                rs.sort_by(|a, b| a.1.total_cmp(&b.1));
            } else {
                rs.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
            for k in 1..rs.len() {
                let (a, b) = (rs[k - 1], rs[k]);
                o.push_str("<path d=\"");
                if horizontal {
                    let m = ((a.1 + a.3) + b.1) / 2.0;
                    o.push('M');
                    num(&mut o, x);
                    o.push(',');
                    num(&mut o, m);
                    o.push('H');
                    num(&mut o, x + cw);
                } else {
                    let m = ((a.0 + a.2) + b.0) / 2.0;
                    o.push('M');
                    num(&mut o, m);
                    o.push(',');
                    num(&mut o, y + TITLE_H);
                    o.push('V');
                    num(&mut o, y + ch);
                }
                o.push_str("\" fill=\"none\" stroke=\"");
                o.push_str(stroke);
                o.push_str("\" stroke-width=\"");
                o.push_str(sw);
                o.push_str("\" stroke-dasharray=\"10 10\"/>");
            }
        }
        o.push_str("</g>");
    }

    // transitions and the dotted lines of notes
    o.push_str("<g class=\"edges\">");
    for (k, e) in d.edges.iter().enumerate() {
        let pts = &finals[k];
        if pts.len() < 2 {
            continue;
        }
        o.push_str("<path class=\"e\" d=\"");
        smooth(&mut o, pts);
        if e.note {
            o.push_str("\" stroke-dasharray=\"5\"/>");
        } else {
            o.push_str("\" marker-end=\"url(#a)\"/>");
        }
    }
    o.push_str("</g>");

    // states
    let (note_fill, note_stroke, note_text) = (p.note_fill.as_str(), p.note_stroke.as_str(), p.note_text.as_str());
    o.push_str("<g class=\"nodes\" text-anchor=\"middle\" fill=\"");
    o.push_str(&p.node_text);
    o.push_str("\">");
    for (i, n) in d.nodes.iter().enumerate() {
        if n.sh == Sh::Hidden {
            continue;
        }
        let (x, y) = g.pos[i];
        let (cx, cy) = (x + n.w / 2.0, y + n.h / 2.0);
        let st = (n.style != NONE).then(|| &d.styles[n.style as usize]);
        let link = (n.state != NONE).then(|| doc.links.iter().find(|l| l.id == doc.states[n.state as usize].id)).flatten();
        if let Some(l) = link {
            o.push_str("<a href=\"");
            esc(&mut o, &l.url);
            o.push_str("\">");
        }
        o.push_str("<g class=\"node\"");
        if n.state != NONE {
            o.push_str(" data-id=\"");
            esc(&mut o, &doc.states[n.state as usize].id);
            o.push('"');
        }
        o.push('>');
        match n.sh {
            Sh::Start => {
                o.push_str("<circle cx=\"");
                num(&mut o, cx);
                o.push_str("\" cy=\"");
                num(&mut o, cy);
                o.push_str("\" r=\"7\" fill=\"");
                o.push_str(&p.line);
                o.push_str("\"/>");
            }
            Sh::End => {
                o.push_str("<circle cx=\"");
                num(&mut o, cx);
                o.push_str("\" cy=\"");
                num(&mut o, cy);
                o.push_str("\" r=\"7\" fill=\"");
                o.push_str(&p.node_fill);
                o.push_str("\" stroke=\"");
                o.push_str(&p.line);
                o.push_str("\" stroke-width=\"2\"/><circle cx=\"");
                num(&mut o, cx);
                o.push_str("\" cy=\"");
                num(&mut o, cy);
                o.push_str("\" r=\"2.5\" fill=\"");
                o.push_str(&p.node_stroke);
                o.push_str("\" stroke=\"");
                o.push_str(&p.node_stroke);
                o.push_str("\" stroke-width=\"2\"/>");
            }
            Sh::Fork => {
                o.push_str("<rect x=\"");
                num(&mut o, x);
                o.push_str("\" y=\"");
                num(&mut o, y);
                o.push_str("\" width=\"");
                num(&mut o, n.w);
                o.push_str("\" height=\"");
                num(&mut o, n.h);
                o.push_str("\" fill=\"");
                o.push_str(&p.line);
                o.push_str("\"/>");
            }
            Sh::Choice => {
                // a diamond with softened tips
                let (r, k) = (14.0f32, 1.41f32);
                o.push_str("<path ");
                shape_attrs(&mut o, st);
                o.push_str(" d=\"M");
                num(&mut o, cx - k);
                o.push(',');
                num(&mut o, cy - r + k);
                o.push('Q');
                num(&mut o, cx);
                o.push(',');
                num(&mut o, cy - r);
                o.push(' ');
                num(&mut o, cx + k);
                o.push(',');
                num(&mut o, cy - r + k);
                o.push('L');
                num(&mut o, cx + r - k);
                o.push(',');
                num(&mut o, cy - k);
                o.push('Q');
                num(&mut o, cx + r);
                o.push(',');
                num(&mut o, cy);
                o.push(' ');
                num(&mut o, cx + r - k);
                o.push(',');
                num(&mut o, cy + k);
                o.push('L');
                num(&mut o, cx + k);
                o.push(',');
                num(&mut o, cy + r - k);
                o.push('Q');
                num(&mut o, cx);
                o.push(',');
                num(&mut o, cy + r);
                o.push(' ');
                num(&mut o, cx - k);
                o.push(',');
                num(&mut o, cy + r - k);
                o.push('L');
                num(&mut o, cx - r + k);
                o.push(',');
                num(&mut o, cy + k);
                o.push('Q');
                num(&mut o, cx - r);
                o.push(',');
                num(&mut o, cy);
                o.push(' ');
                num(&mut o, cx - r + k);
                o.push(',');
                num(&mut o, cy - k);
                o.push_str("Z\"/>");
            }
            Sh::Note => {
                o.push_str("<rect x=\"");
                num(&mut o, x);
                o.push_str("\" y=\"");
                num(&mut o, y);
                o.push_str("\" width=\"");
                num(&mut o, n.w);
                o.push_str("\" height=\"");
                num(&mut o, n.h);
                o.push_str("\" fill=\"");
                o.push_str(note_fill);
                o.push_str("\" stroke=\"");
                o.push_str(note_stroke);
                o.push_str("\" stroke-width=\"2\"/>");
                for j in 0..n.nt {
                    o.push_str("<text x=\"");
                    num(&mut o, cx);
                    o.push_str("\" y=\"");
                    num(&mut o, y + 15.0 + 12.67 + j as f32 * LH);
                    o.push_str("\" fill=\"");
                    o.push_str(note_text);
                    o.push_str("\">");
                    esc(&mut o, &d.texts[(n.t0 + j) as usize]);
                    o.push_str("</text>");
                }
            }
            Sh::Box => {
                o.push_str("<rect ");
                shape_attrs(&mut o, st);
                o.push_str(" x=\"");
                num(&mut o, x);
                o.push_str("\" y=\"");
                num(&mut o, y);
                o.push_str("\" width=\"");
                num(&mut o, n.w);
                o.push_str("\" height=\"");
                num(&mut o, n.h);
                o.push_str("\" rx=\"5\"/>");
                let color = st.and_then(|s| s.color.as_deref());
                let stroke = st.and_then(|s| s.stroke.as_deref()).unwrap_or(&p.node_stroke);
                let mut ty = y + 8.0 + 12.67;
                for j in 0..n.nt {
                    text_line(&mut o, cx, ty, color, &d.texts[(n.t0 + j) as usize]);
                    ty += LH;
                }
                if n.nd > 0 {
                    let dy = y + 8.0 + n.nt as f32 * LH + 4.0;
                    o.push_str("<path d=\"M");
                    num(&mut o, x);
                    o.push(',');
                    num(&mut o, dy);
                    o.push('H');
                    num(&mut o, x + n.w);
                    o.push_str("\" stroke=\"");
                    o.push_str(stroke);
                    o.push_str("\" stroke-width=\"");
                    o.push_str(st.and_then(|s| s.stroke_width.as_deref()).unwrap_or(SW));
                    o.push_str("\"/>");
                    ty = dy + 4.0 + 12.67;
                    for j in 0..n.nd {
                        text_line(&mut o, cx, ty, color, &d.texts[(n.t0 + n.nt + j) as usize]);
                        ty += LH;
                    }
                }
            }
            Sh::Hidden => {}
        }
        o.push_str("</g>");
        if link.is_some() {
            o.push_str("</a>");
        }
    }
    o.push_str("</g>");

    // transition labels last, on a background so the line behind does not cross the text
    o.push_str("<g class=\"labels\" text-anchor=\"middle\" fill=\"");
    o.push_str(&p.text);
    o.push_str("\">");
    for (k, e) in d.edges.iter().enumerate() {
        let (Some(Some((lx, ly))), true) = (labels.get(k), e.nt > 0) else { continue };
        let mut lw: f32 = 0.0;
        for j in 0..e.nt {
            lw = lw.max(me.w(&d.texts[(e.t0 + j) as usize]));
        }
        let (lw, lh) = (lw + 8.0, e.nt as f32 * LH + 8.0);
        o.push_str("<rect x=\"");
        num(&mut o, *lx);
        o.push_str("\" y=\"");
        num(&mut o, *ly);
        o.push_str("\" width=\"");
        num(&mut o, lw);
        o.push_str("\" height=\"");
        num(&mut o, lh);
        o.push_str("\" rx=\"6\" fill=\"");
        o.push_str(&p.label_bg);
        o.push_str("\" stroke=\"");
        o.push_str(&p.line);
        o.push_str("\"/>");
        for j in 0..e.nt {
            text_line(&mut o, lx + lw / 2.0, ly + 4.0 + 11.4 + j as f32 * LH, None, &d.texts[(e.t0 + j) as usize]);
        }
    }
    o.push_str("</g></svg>");
    o
}

// the same drawing as shapes, for the other file formats

fn dash_of(d: &Option<String>) -> Dash {
    if d.is_some() { Dash::Dashed } else { Dash::Solid }
}

fn width_of(s: Option<&str>, default: f32) -> f32 {
    s.and_then(|v| v.trim_end_matches("px").parse::<f32>().ok()).filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(default)
}

/// a block of text lines whose first baseline is `baseline`, centred on `cx`
#[allow(clippy::too_many_arguments)]
fn put_text(sc: &mut Scene, role: &'static str, name: &str, group: Option<usize>, me: &Meas, cx: f32, baseline: f32, lines: &[&str], size: f32, color: &str) {
    let k = size / FONT;
    let w = lines.iter().map(|l| me.w(l)).fold(0.0, f32::max) * k;
    sc.push(role, name, group, Sk::Text { x: cx - w / 2.0, y: baseline - 12.67 * k, w, h: LH * k * lines.len() as f32, text: lines.join("\n"), size, line_h: LH * k, bold: false, italic: false, underline: false, align: Align::Center, color: color.to_string() });
}

/// a state's shape is the one that moves with it; notes have no id to pin
fn pin_node(sc: &mut Scene, item: usize, name: &str, pos: (f32, f32)) {
    if !name.is_empty() {
        sc.pin(item, name, pos);
    }
}

fn to_scene(doc: &Document, d: &Drawing, g: &Geo, p: &Palette, me: &Meas) -> Scene {
    let (finals, labels) = final_routes(d, g, me);
    let c = canvas(doc, d, g, &finals, &labels, me);
    let mut sc = Scene::new(c.x0, -10.0 - c.title_h, c.w, c.h, &p.bg, "State diagram");
    let lines = |t0: u32, n: u32| -> Vec<&str> { (0..n).map(|j| d.texts[(t0 + j) as usize].as_str()).collect() };
    if let Some(t) = &doc.title {
        put_text(&mut sc, "title", t, None, me, c.size.0 / 2.0, -10.0, &[t.as_str()], 18.0, &p.text);
    }

    // composite states, outermost first
    let mut cluster_item = vec![usize::MAX; d.clusters.len()];
    for &i in &d.order {
        let cl = &d.clusters[i];
        let (x, y, cw, ch) = g.cl_rect[i];
        if cw <= 0.0 || ch <= 0.0 || cl.region {
            continue;
        }
        let st = (cl.style != NONE).then(|| &d.styles[cl.style as usize]);
        let fill = st.and_then(|s| s.fill.as_deref());
        let stroke = st.and_then(|s| s.stroke.as_deref()).unwrap_or(&p.node_stroke);
        let sw = width_of(st.and_then(|s| s.stroke_width.as_deref()), 2.0);
        let inner = fill.unwrap_or(if cl.depth % 2 == 0 { &p.bg } else { &p.cluster_fill });
        let name = lines(cl.t0, cl.nt).join(" ");
        let gr = sc.group();
        cluster_item[i] = sc.push("composite", &name, Some(gr), Sk::Rect { x, y, w: cw, h: ch, radius: 12.0, fill: Some(fill.unwrap_or(&p.node_fill).to_string()), stroke: Some(stroke.to_string()), sw, dash: Dash::Solid });
        sc.push("composite", &name, Some(gr), Sk::Rect { x, y: y + TITLE_H, w: cw, h: (ch - TITLE_H).max(0.0), radius: 0.0, fill: Some(inner.to_string()), stroke: Some(stroke.to_string()), sw, dash: Dash::Solid });
        let color = st.and_then(|s| s.color.as_deref()).unwrap_or(&p.node_text);
        if cl.nt > 0 {
            put_text(&mut sc, "composite-title", &name, Some(gr), me, x + cw / 2.0, y + 20.7, &lines(cl.t0, cl.nt), FONT, color);
        }
        let regions: Vec<usize> = cl.children.iter().copied().filter(|&k| d.clusters[k].region).collect();
        if regions.len() > 1 {
            let mut rs: Vec<(f32, f32, f32, f32)> = regions.iter().map(|&k| g.cl_rect[k]).collect();
            let horizontal = matches!(d.direction, layered::Direction::LR | layered::Direction::RL);
            if horizontal {
                rs.sort_by(|a, b| a.1.total_cmp(&b.1));
            } else {
                rs.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
            for k in 1..rs.len() {
                let (a, b) = (rs[k - 1], rs[k]);
                if horizontal {
                    let m = ((a.1 + a.3) + b.1) / 2.0;
                    sc.push("region-divider", &name, Some(gr), Sk::Rule { x1: x, y1: m, x2: x + cw, y2: m, stroke: stroke.to_string(), sw, dash: Dash::Dashed });
                } else {
                    let m = ((a.0 + a.2) + b.0) / 2.0;
                    sc.push("region-divider", &name, Some(gr), Sk::Rule { x1: m, y1: y + TITLE_H, x2: m, y2: y + ch, stroke: stroke.to_string(), sw, dash: Dash::Dashed });
                }
            }
        }
    }

    // states
    let mut node_item = vec![usize::MAX; d.nodes.len()];
    for (i, n) in d.nodes.iter().enumerate() {
        if n.sh == Sh::Hidden {
            continue;
        }
        let (x, y) = g.pos[i];
        let (cx, cy) = (x + n.w / 2.0, y + n.h / 2.0);
        let st = (n.style != NONE).then(|| &d.styles[n.style as usize]);
        let name = if n.state != NONE { doc.states[n.state as usize].id.clone() } else { String::new() };
        let stroke = st.and_then(|s| s.stroke.clone()).unwrap_or_else(|| p.node_stroke.clone());
        let fill = st.and_then(|s| s.fill.clone()).unwrap_or_else(|| p.node_fill.clone());
        let sw = width_of(st.and_then(|s| s.stroke_width.as_deref()), 2.0);
        let dash = dash_of(&st.and_then(|s| s.dash.clone()));
        match n.sh {
            Sh::Start => {
                node_item[i] = sc.push("start", &name, None, Sk::Ellipse { x: cx - 7.0, y: cy - 7.0, w: 14.0, h: 14.0, fill: Some(p.line.clone()), stroke: None, sw: 0.0 });
                pin_node(&mut sc, node_item[i], &name, (x, y));
            }
            Sh::End => {
                let gr = sc.group();
                node_item[i] = sc.push("end", &name, Some(gr), Sk::Ellipse { x: cx - 7.0, y: cy - 7.0, w: 14.0, h: 14.0, fill: Some(p.node_fill.clone()), stroke: Some(p.line.clone()), sw: 2.0 });
                pin_node(&mut sc, node_item[i], &name, (x, y));
                sc.push("end", &name, Some(gr), Sk::Ellipse { x: cx - 2.5, y: cy - 2.5, w: 5.0, h: 5.0, fill: Some(p.node_stroke.clone()), stroke: Some(p.node_stroke.clone()), sw: 2.0 });
            }
            Sh::Fork => {
                node_item[i] = sc.push("fork", &name, None, Sk::Rect { x, y, w: n.w, h: n.h, radius: 0.0, fill: Some(p.line.clone()), stroke: None, sw: 0.0, dash: Dash::Solid });
                pin_node(&mut sc, node_item[i], &name, (x, y));
            }
            Sh::Choice => {
                node_item[i] = sc.push("choice", &name, None, Sk::Diamond { x: cx - 14.0, y: cy - 14.0, w: 28.0, h: 28.0, fill: Some(fill), stroke: Some(stroke), sw });
                pin_node(&mut sc, node_item[i], &name, (x, y));
            }
            Sh::Note => {
                let gr = sc.group();
                node_item[i] = sc.push("note", &name, Some(gr), Sk::Rect { x, y, w: n.w, h: n.h, radius: 0.0, fill: Some(p.note_fill.clone()), stroke: Some(p.note_stroke.clone()), sw: 2.0, dash: Dash::Solid });
                if n.nt > 0 {
                    put_text(&mut sc, "note", &name, Some(gr), me, cx, y + 15.0 + 12.67, &lines(n.t0, n.nt), FONT, &p.note_text);
                }
            }
            Sh::Box => {
                let gr = sc.group();
                node_item[i] = sc.push("state", &name, Some(gr), Sk::Rect { x, y, w: n.w, h: n.h, radius: 5.0, fill: Some(fill), stroke: Some(stroke.clone()), sw, dash });
                pin_node(&mut sc, node_item[i], &name, (x, y));
                let color = st.and_then(|s| s.color.as_deref()).unwrap_or(&p.node_text);
                if n.nt > 0 {
                    put_text(&mut sc, "state-title", &name, Some(gr), me, cx, y + 8.0 + 12.67, &lines(n.t0, n.nt), FONT, color);
                }
                if n.nd > 0 {
                    let dy = y + 8.0 + n.nt as f32 * LH + 4.0;
                    sc.push("divider", &name, Some(gr), Sk::Rule { x1: x, y1: dy, x2: x + n.w, y2: dy, stroke, sw: width_of(st.and_then(|s| s.stroke_width.as_deref()), 2.0), dash: Dash::Solid });
                    put_text(&mut sc, "state-description", &name, Some(gr), me, cx, dy + 4.0 + 12.67, &lines(n.t0 + n.nt, n.nd), FONT, color);
                }
            }
            Sh::Hidden => {}
        }
    }

    // transitions and the dotted lines of notes
    for (k, e) in d.edges.iter().enumerate() {
        let pts = &finals[k];
        if pts.len() < 2 {
            continue;
        }
        let end_of = |node: u32, cluster: u32| -> Option<usize> {
            let it = if cluster != NONE { cluster_item.get(cluster as usize).copied() } else { node_item.get(node as usize).copied() };
            it.filter(|&i| i != usize::MAX)
        };
        let (from, to) = (end_of(e.from, e.from_cluster), end_of(e.to, e.to_cluster));
        let (dash, end) = if e.note { (Dash::Dotted, Head::None) } else { (Dash::Solid, Head::Filled) };
        let name = if e.note { "note".to_string() } else { format!("{}", k) };
        sc.push(if e.note { "note-link" } else { "transition" }, &name, None, Sk::Link { pts: pts.clone(), color: p.line.clone(), sw: 2.0, dash, start: Head::None, end, from, to, rounded: true });
    }

    // transition labels
    for (k, e) in d.edges.iter().enumerate() {
        let (Some(Some((lx, ly))), true) = (labels.get(k), e.nt > 0) else { continue };
        let mut lw: f32 = 0.0;
        for j in 0..e.nt {
            lw = lw.max(me.w(&d.texts[(e.t0 + j) as usize]));
        }
        let (lw, lh) = (lw + 8.0, e.nt as f32 * LH + 8.0);
        let ls = lines(e.t0, e.nt);
        let name = ls.join(" ");
        let gr = sc.group();
        sc.push("label", &name, Some(gr), Sk::Rect { x: *lx, y: *ly, w: lw, h: lh, radius: 6.0, fill: Some(p.label_bg.clone()), stroke: Some(p.line.clone()), sw: 1.0, dash: Dash::Solid });
        put_text(&mut sc, "label", &name, Some(gr), me, lx + lw / 2.0, ly + 4.0 + 11.4, &ls, FONT, &p.text);
    }
    sc.fit();
    sc
}

/// `class="s"` or the attributes of a custom style
fn shape_attrs(o: &mut String, st: Option<&Style>) {
    match st {
        None => o.push_str("class=\"s\""),
        Some(s) => {
            o.push_str("class=\"s\" style=\"");
            if let Some(v) = &s.fill {
                o.push_str("fill:");
                o.push_str(v);
                o.push(';');
            }
            if let Some(v) = &s.stroke {
                o.push_str("stroke:");
                o.push_str(v);
                o.push(';');
            }
            if let Some(v) = &s.stroke_width {
                o.push_str("stroke-width:");
                o.push_str(v);
                o.push(';');
            }
            if let Some(v) = &s.dash {
                o.push_str("stroke-dasharray:");
                o.push_str(v);
                o.push(';');
            }
            o.push('"');
        }
    }
}

fn text_line(o: &mut String, x: f32, y: f32, color: Option<&str>, text: &str) {
    o.push_str("<text x=\"");
    num(o, x);
    o.push_str("\" y=\"");
    num(o, y);
    o.push('"');
    if let Some(c) = color {
        o.push_str(" fill=\"");
        o.push_str(c);
        o.push('"');
    }
    o.push('>');
    esc(o, text);
    o.push_str("</text>");
}

/// Parse, lay out and draw a state diagram. `theme` is a preset name or a theme file (see
/// [`crate::look`]); the diagram's own `themeVariables` apply on top. `fast` trades layout
/// quality for speed.
pub fn render(src: &str, theme: &str, fast: bool) -> Result<Rendered, String> {
    render_with(src, theme, fast, None)
}

/// [`render`] with states pinned to the positions in `pins` (the rest laid out as usual, edges
/// routed around the pinned boxes). With `Some`, the SVG carries its layout in a `<metadata>`
/// block and `layout` has the same JSON.
pub fn render_with(src: &str, theme: &str, fast: bool, pins: Option<&crate::pins::Pins>) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let palette = Palette::resolve(Some(theme), Some(src), "paper")?;
    let doc = super::parse_with(src, &Limits::NONE)?;
    render_doc(&doc, &palette, fast, t0, pins)
}

/// [`render`] for an already parsed diagram
pub fn render_document(doc: &Document, theme: &str, fast: bool) -> Result<Rendered, String> {
    let palette = Palette::resolve(Some(theme), None, "paper")?;
    render_doc(doc, &palette, fast, crate::clock::Instant::now(), None)
}

fn render_doc(doc: &Document, palette: &Palette, fast: bool, t0: crate::clock::Instant, pins: Option<&crate::pins::Pins>) -> Result<Rendered, String> {
    let (mut svg, notes, phases, layout) = render_doc_with(doc, palette, fast, t0, pins, draw)?;
    if let Some(j) = &layout {
        svg = crate::pins::embed(&svg, j);
    }
    Ok(Rendered { svg, notes, phases, layout })
}

/// the same drawing as a [`Scene`] for the other file formats: the same layout, routes and label
/// places as [`render`]'s SVG
pub fn scene(src: &str, theme: &str, fast: bool) -> Result<(Scene, Vec<String>), String> {
    scene_with(src, theme, fast, None)
}

/// [`scene`] with states pinned (see [`render_with`])
pub fn scene_with(src: &str, theme: &str, fast: bool, pins: Option<&crate::pins::Pins>) -> Result<(Scene, Vec<String>), String> {
    let t0 = crate::clock::Instant::now();
    let palette = Palette::resolve(Some(theme), Some(src), "paper")?;
    let doc = super::parse_with(src, &Limits::NONE)?;
    let (sc, notes, _, _) = render_doc_with(&doc, &palette, fast, t0, pins, to_scene)?;
    Ok((sc, notes))
}

/// What is wrong with the drawing of `src` laid out with `pins`: boxes on top of each other,
/// lines through boxes, lines that meet a box at one point or run alongside each other, crossings,
/// bends and detours, counted on the lines as drawn (see [`crate::flow::Check`]).
pub fn check(src: &str, fast: bool, pins: Option<&crate::pins::Pins>) -> Result<crate::flow::Check, String> {
    let palette = Palette::resolve(Some("paper"), Some(src), "paper")?;
    let doc = super::parse_with(src, &Limits::NONE)?;
    let (c, ..) = render_doc_with(&doc, &palette, fast, crate::clock::Instant::now(), pins, |doc, d, g, _, me| {
        let (finals, _) = final_routes(d, g, me);
        let names: Vec<String> = d.nodes.iter().enumerate().map(|(i, n)| if n.state != NONE { doc.states[n.state as usize].id.clone() } else { format!("#{i}") }).collect();
        let rects: Vec<crate::pinned::Rect> = d.nodes.iter().enumerate().map(|(i, n)| crate::pinned::Rect { x0: g.pos[i].0, y0: g.pos[i].1, x1: g.pos[i].0 + n.w, y1: g.pos[i].1 + n.h }).collect();
        let ends: Vec<(usize, usize)> = d.edges.iter().map(|e| (e.from as usize, e.to as usize)).collect();
        crate::flow::measure(&names, &rects, &ends, &finals, crate::flow::EdgeStyle::Orthogonal)
    })?;
    Ok(c)
}

fn render_doc_with<T>(doc: &Document, palette: &Palette, fast: bool, t0: crate::clock::Instant, pins: Option<&crate::pins::Pins>, out: impl FnOnce(&Document, &Drawing, &Geo, &Palette, &Meas) -> T) -> Result<(T, Vec<String>, (f64, f64, f64), Option<String>), String> {
    let m = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let me = Meas::new(&m);
    let mut notes = Vec::new();
    let mut d = build(doc, &me, &mut notes);
    // clusters: parents before children, and each one's depth
    let order = cluster_order(&mut d);
    d.order = order.clone();
    let t1 = t0.elapsed();

    let nodes: Vec<layered::Node> = d.nodes.iter().map(|n| layered::Node { w: n.w, h: n.h }).collect();
    let lay_of: Vec<usize> = (0..d.edges.len()).filter(|&k| !d.edges[k].owner).collect();
    let edges: Vec<layered::Edge> = lay_of
        .iter()
        .map(|&k| &d.edges[k])
        .map(|e| layered::Edge {
            from: e.from as usize,
            to: e.to as usize,
            label: (e.nt > 0).then(|| {
                let mut w: f32 = 0.0;
                for j in 0..e.nt {
                    w = w.max(me.w(&d.texts[(e.t0 + j) as usize]));
                }
                (w + 8.0, e.nt as f32 * LH + 8.0)
            }),
            min_len: 1,
        })
        .collect();
    // the layout's clusters, in `order`
    let mut new_of = vec![0usize; d.clusters.len()];
    for (new, &old) in order.iter().enumerate() {
        new_of[old] = new;
    }
    let lay_clusters: Vec<layered::Cluster> = order
        .iter()
        .map(|&old| {
            let c = &d.clusters[old];
            let (title, pad) = if c.region {
                ((0.0, 0.0), REGION_PAD)
            } else {
                let mut tw: f32 = 0.0;
                for j in 0..c.nt {
                    tw = tw.max(me.w(&d.texts[(c.t0 + j) as usize]));
                }
                ((tw, TITLE_H + (c.nt.max(1) - 1) as f32 * LH), CL_PAD)
            };
            layered::Cluster { nodes: c.nodes.clone(), children: c.children.iter().map(|&k| new_of[k]).collect(), pad, title }
        })
        .collect();
    // a state's id names its node; notes and hidden helpers cannot be pinned
    let ids: Vec<Option<&str>> = d.nodes.iter().map(|n| (n.state != NONE && n.sh != Sh::Hidden).then(|| doc.states[n.state as usize].id.as_str())).collect();
    let (pinned, unknown) = pins.map_or((vec![], vec![]), |p| crate::pins::resolve(p, &ids));
    if let Some(n) = crate::pins::unknown_note(&unknown) {
        notes.push(n);
    }
    // a line to or from a composite state meets its border, which the drawing works out itself
    let own_edges: Vec<bool> = lay_of.iter().map(|&k| d.edges[k].from_cluster != NONE || d.edges[k].to_cluster != NONE).collect();
    // lines are named by the states at their ends; a start or end marker is `[*]`
    let ends: Vec<(String, String)> = lay_of.iter().map(|&k| (ids[d.edges[k].from as usize].unwrap_or("[*]").to_string(), ids[d.edges[k].to as usize].unwrap_or("[*]").to_string())).collect();
    let keys: Vec<Option<String>> = crate::pins::edge_keys(&ends).into_iter().enumerate().map(|(i, key)| (!d.edges[lay_of[i]].note).then_some(key)).collect();
    let vias = pins.map_or(vec![], |p| crate::pins::resolve_vias(&p.vias, &keys).0);
    let mut params = layered::Params { direction: d.direction, fast, pins: pinned, own_edges, vias, ..Default::default() };
    // the geometry of a layout as the drawing sees it
    let geo_of = |lay: layered::Layout| -> Geo {
        let mut cl_rect = vec![(0.0, 0.0, 0.0, 0.0); d.clusters.len()];
        for (old, r) in cl_rect.iter_mut().enumerate() {
            if let Some(&x) = lay.clusters.get(new_of[old]) {
                *r = x;
            }
        }
        // routes and label places by edge (a link to a composite state's own content has none)
        let mut routes: Vec<Vec<(f32, f32)>> = vec![Vec::new(); d.edges.len()];
        let mut labels: Vec<Option<(f32, f32)>> = vec![None; d.edges.len()];
        let mut fixed = vec![false; d.edges.len()];
        for (i, (r, l)) in lay.routes.into_iter().zip(lay.labels).enumerate() {
            routes[lay_of[i]] = r;
            labels[lay_of[i]] = l;
            fixed[lay_of[i]] = lay.fixed.get(i).copied().unwrap_or(false);
        }
        Geo { pos: lay.pos, routes, fixed, labels, cl_rect, size: lay.size }
    };
    if !params.pins.is_empty() {
        // the lines that a pin leaves alone stay as they are drawn without it
        let natural = geo_of(layered::layout(&nodes, &edges, &lay_clusters, &layered::Params { pins: vec![], vias: vec![], ..params.clone() }));
        let (finals, labels) = final_routes(&d, &natural, &me);
        params.drawn = Some(layered::Drawn { routes: lay_of.iter().map(|&k| finals[k].clone()).collect(), labels: lay_of.iter().map(|&k| labels[k]).collect() });
    }
    let lay = layered::layout(&nodes, &edges, &lay_clusters, &params);
    let via_used = lay.via_used.clone();
    let t2 = t0.elapsed();

    let geo = geo_of(lay);
    let layout = pins.map(|_| {
        let list: Vec<_> = ids.iter().enumerate().filter_map(|(i, id)| id.map(|id| (id.to_string(), geo.pos[i], (nodes[i].w, nodes[i].h)))).collect();
        let (finals, _) = final_routes(&d, &geo, &me);
        let routes: Vec<Vec<(f32, f32)>> = lay_of.iter().map(|&k| finals[k].clone()).collect();
        let lines: Vec<_> = crate::pins::edges_out(&ends, &routes, &via_used, pins.map(|p| &p.vias), true).into_iter().zip(&keys).filter_map(|(e, k)| k.as_ref().map(|_| e)).collect();
        crate::pins::layout_json_with(&list, &lines)
    });
    let svg = out(doc, &d, &geo, palette, &me);
    let t3 = t0.elapsed();
    let ms = |x: std::time::Duration| x.as_secs_f64() * 1000.0;
    Ok((svg, notes, (ms(t1), ms(t2 - t1), ms(t3 - t2)), layout))
}

/// the clusters with parents before children (breadth first from the roots); sets each one's depth
fn cluster_order(d: &mut Drawing) -> Vec<usize> {
    let n = d.clusters.len();
    let mut has_parent = vec![false; n];
    for c in &d.clusters {
        for &k in &c.children {
            has_parent[k] = true;
        }
    }
    let mut order = Vec::with_capacity(n);
    let mut seen = vec![false; n];
    for r in 0..n {
        if !has_parent[r] {
            seen[r] = true;
            order.push(r);
        }
    }
    let mut i = 0;
    while i < order.len() {
        let c = order[i];
        i += 1;
        let depth = d.clusters[c].depth + if d.clusters[c].region { 0 } else { 1 };
        let kids = d.clusters[c].children.clone();
        for k in kids {
            if !seen[k] {
                seen[k] = true;
                d.clusters[k].depth = depth;
                order.push(k);
            }
        }
    }
    // anything left is in a loop of parents (not possible from the parser): take it as it is
    for (c, s) in seen.iter().enumerate() {
        if !s {
            order.push(c);
        }
    }
    order
}
