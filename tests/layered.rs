//! Invariant tests for the layered layout engine on many generated graphs.

use eel::layered::{layout, Cluster, Direction, Edge, Layout, Node, Params};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
}

struct Graph {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    clusters: Vec<Cluster>,
    dag: bool,
}

fn sizes(n: usize, r: &mut Rng) -> Vec<Node> {
    (0..n).map(|_| Node { w: 30.0 + r.below(90) as f32, h: 20.0 + r.below(40) as f32 }).collect()
}

fn random_dag(n: usize, per: f32, labels: usize, r: &mut Rng) -> Graph {
    let m = (n as f32 * per) as usize;
    let mut edges = vec![];
    for _ in 0..m {
        let a = r.below(n.saturating_sub(1).max(1));
        let b = (a + 1 + r.below((n - a - 1).clamp(1, 12))).min(n - 1);
        if a != b {
            let label = if r.chance(labels) { Some((20.0 + r.below(40) as f32, 14.0)) } else { None };
            edges.push(Edge { from: a, to: b, label, min_len: 0 });
        }
    }
    Graph { nodes: sizes(n, r), edges, clusters: vec![], dag: true }
}

fn with_cycles(mut g: Graph, extra: usize, loops: usize, r: &mut Rng) -> Graph {
    let n = g.nodes.len();
    for _ in 0..extra {
        let a = r.below(n);
        let b = r.below(n);
        g.edges.push(Edge { from: a, to: b, label: None, min_len: 0 });
    }
    for _ in 0..loops {
        let a = r.below(n);
        let label = if r.chance(50) { Some((24.0, 14.0)) } else { None };
        g.edges.push(Edge { from: a, to: a, label, min_len: 0 });
    }
    g.dag = false;
    g
}

fn tree(n: usize, r: &mut Rng) -> Graph {
    let edges = (1..n).map(|i| Edge { from: r.below(i), to: i, label: None, min_len: 0 }).collect();
    Graph { nodes: sizes(n, r), edges, clusters: vec![], dag: true }
}

fn grid(w: usize, h: usize, r: &mut Rng) -> Graph {
    let mut edges = vec![];
    for y in 0..h {
        for x in 0..w {
            if x + 1 < w {
                edges.push(Edge { from: y * w + x, to: y * w + x + 1, label: None, min_len: 0 });
            }
            if y + 1 < h {
                edges.push(Edge { from: y * w + x, to: (y + 1) * w + x, label: None, min_len: 0 });
            }
        }
    }
    Graph { nodes: sizes(w * h, r), edges, clusters: vec![], dag: true }
}

fn bipartite(a: usize, b: usize, per: usize, r: &mut Rng) -> Graph {
    let mut edges = vec![];
    for i in 0..a {
        for _ in 0..per {
            edges.push(Edge { from: i, to: a + r.below(b), label: None, min_len: 0 });
        }
    }
    Graph { nodes: sizes(a + b, r), edges, clusters: vec![], dag: true }
}

/// random nested clusters over the nodes
fn with_clusters(mut g: Graph, nclusters: usize, r: &mut Rng) -> Graph {
    let n = g.nodes.len();
    let mut cl: Vec<Cluster> = (0..nclusters)
        .map(|_| Cluster { nodes: vec![], children: vec![], pad: 8.0 + r.below(8) as f32, title: (40.0 + r.below(60) as f32, 18.0) })
        .collect();
    // parent of cluster c is a smaller index or none
    for c in 1..nclusters {
        if r.chance(60) {
            let p = r.below(c);
            cl[p].children.push(c);
        }
    }
    for v in 0..n {
        if r.chance(75) {
            let c = r.below(nclusters);
            cl[c].nodes.push(v);
        }
    }
    g.clusters = cl;
    g.dag = false; // cluster bodies may force edges upward
    g
}

/// a few big subgraphs of ~30 nodes, mostly internal edges, ~12% across clusters
fn big_subgraphs(n: usize, r: &mut Rng) -> Graph {
    let per = 30;
    let ng = n.div_ceil(per);
    let (mut edges, mut clusters) = (vec![], vec![]);
    for g in 0..ng {
        let (lo, hi) = (g * per, ((g + 1) * per).min(n));
        for i in lo + 1..hi {
            edges.push(Edge { from: lo + r.below(i - lo), to: i, label: None, min_len: 0 });
        }
        clusters.push(Cluster { nodes: (lo..hi).collect(), children: vec![], pad: 10.0, title: (80.0, 18.0) });
    }
    for _ in 0..edges.len() / 8 {
        let (a, b) = (r.below(n), r.below(n));
        if a / per != b / per {
            edges.push(Edge { from: a.min(b), to: a.max(b), label: None, min_len: 0 });
        }
    }
    Graph { nodes: sizes(n, r), edges, clusters, dag: false }
}

/// an outer 'system' cluster holding 4 inner groups, plus free nodes outside every group
fn nested_system(n: usize, r: &mut Rng) -> Graph {
    let free = (n / 10).max(1);
    let groups = 4;
    let gsz = (n - free).div_ceil(groups);
    let mut edges = vec![];
    for i in 1..n {
        let lo = if i < free { 0 } else { free + (i - free) / gsz * gsz };
        let a = if i > lo { lo + r.below(i - lo) } else { r.below(i) };
        let label = if r.chance(15) { Some((30.0, 14.0)) } else { None };
        edges.push(Edge { from: a, to: i, label, min_len: 0 });
    }
    let mut cl = vec![];
    for k in 0..groups {
        let (lo, hi) = (free + k * gsz, (free + (k + 1) * gsz).min(n));
        if lo < hi {
            cl.push(Cluster { nodes: (lo..hi).collect(), children: vec![], pad: 10.0, title: (70.0, 18.0) });
        }
    }
    let ch: Vec<usize> = (0..cl.len()).collect();
    cl.push(Cluster { nodes: vec![], children: ch, pad: 12.0, title: (90.0, 18.0) });
    Graph { nodes: sizes(n, r), edges, clusters: cl, dag: false }
}

type Box4 = (f32, f32, f32, f32);

fn node_box(g: &Graph, l: &Layout, v: usize) -> Box4 {
    (l.pos[v].0, l.pos[v].1, g.nodes[v].w, g.nodes[v].h)
}

fn overlap(a: Box4, b: Box4, eps: f32) -> bool {
    a.0 + a.2 > b.0 + eps && b.0 + b.2 > a.0 + eps && a.1 + a.3 > b.1 + eps && b.1 + b.3 > a.1 + eps
}

fn contains(outer: Box4, inner: Box4, eps: f32) -> bool {
    inner.0 >= outer.0 - eps && inner.1 >= outer.1 - eps && inner.0 + inner.2 <= outer.0 + outer.2 + eps && inner.1 + inner.3 <= outer.1 + outer.3 + eps
}

fn on_boundary(b: Box4, p: (f32, f32), eps: f32) -> bool {
    let inside_x = p.0 >= b.0 - eps && p.0 <= b.0 + b.2 + eps;
    let inside_y = p.1 >= b.1 - eps && p.1 <= b.1 + b.3 + eps;
    if !(inside_x && inside_y) {
        return false;
    }
    (p.0 - b.0).abs() <= eps || (p.0 - b.0 - b.2).abs() <= eps || (p.1 - b.1).abs() <= eps || (p.1 - b.1 - b.3).abs() <= eps
}

fn seg_hits_box(p: (f32, f32), q: (f32, f32), b: Box4, shrink: f32) -> bool {
    // Liang-Barsky against the box shrunk by `shrink`
    let (x0, y0, x1, y1) = (b.0 + shrink, b.1 + shrink, b.0 + b.2 - shrink, b.1 + b.3 - shrink);
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (pp, qq) in [(-dx, p.0 - x0), (dx, x1 - p.0), (-dy, p.1 - y0), (dy, y1 - p.1)] {
        if pp.abs() < 1e-9 {
            if qq < 0.0 {
                return false;
            }
        } else {
            let t = qq / pp;
            if pp < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

fn dist_to_polyline(pt: (f32, f32), route: &[(f32, f32)]) -> f32 {
    let mut best = f32::INFINITY;
    for w in route.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l2 = dx * dx + dy * dy;
        let t = if l2 < 1e-9 { 0.0 } else { (((pt.0 - a.0) * dx + (pt.1 - a.1) * dy) / l2).clamp(0.0, 1.0) };
        let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
        best = best.min(((pt.0 - cx).powi(2) + (pt.1 - cy).powi(2)).sqrt());
    }
    best
}

fn subtree_nodes(g: &Graph, c: usize, out: &mut Vec<usize>, depth: usize) {
    out.extend(&g.clusters[c].nodes);
    if depth > 100 {
        return;
    }
    for &d in &g.clusters[c].children {
        subtree_nodes(g, d, out, depth + 1);
    }
}

fn check(g: &Graph, p: &Params, name: &str) {
    let l = layout(&g.nodes, &g.edges, &g.clusters, p);
    let n = g.nodes.len();
    assert_eq!(l.pos.len(), n, "{name}");
    assert_eq!(l.routes.len(), g.edges.len(), "{name}");
    assert_eq!(l.labels.len(), g.edges.len(), "{name}");
    assert_eq!(l.clusters.len(), g.clusters.len(), "{name}");
    let eps = 0.05;
    for v in 0..n {
        let b = node_box(g, &l, v);
        assert!(b.0.is_finite() && b.1.is_finite(), "{name}: node {v} not finite");
        assert!(b.0 >= -eps && b.1 >= -eps && b.0 + b.2 <= l.size.0 + eps && b.1 + b.3 <= l.size.1 + eps, "{name}: node {v} outside size {:?} {:?}", b, l.size);
    }
    // node boxes do not overlap (sort by x, sweep)
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| l.pos[a].0.partial_cmp(&l.pos[b].0).unwrap());
    for (i, &a) in idx.iter().enumerate() {
        for &b in &idx[i + 1..] {
            if l.pos[b].0 >= l.pos[a].0 + g.nodes[a].w {
                break;
            }
            assert!(!overlap(node_box(g, &l, a), node_box(g, &l, b), eps), "{name}: nodes {a} and {b} overlap: {:?} {:?}", node_box(g, &l, a), node_box(g, &l, b));
        }
    }
    // routes
    for (e, ed) in g.edges.iter().enumerate() {
        let r = &l.routes[e];
        assert!(r.len() >= 2, "{name}: edge {e} has route {:?}", r);
        for q in r {
            assert!(q.0.is_finite() && q.1.is_finite(), "{name}: edge {e} route not finite");
        }
        let (fb, tb) = (node_box(g, &l, ed.from), node_box(g, &l, ed.to));
        assert!(on_boundary(fb, r[0], 0.2), "{name}: edge {e} start {:?} not on box {:?}", r[0], fb);
        assert!(on_boundary(tb, *r.last().unwrap(), 0.2), "{name}: edge {e} end {:?} not on box {:?}", r.last(), tb);
        if ed.from != ed.to && g.dag {
            let (a, b) = (r[0], *r.last().unwrap());
            let ok = match p.direction {
                Direction::TB => b.1 > a.1 - eps,
                Direction::BT => b.1 < a.1 + eps,
                Direction::LR => b.0 > a.0 - eps,
                Direction::RL => b.0 < a.0 + eps,
            };
            assert!(ok, "{name}: edge {e} ({}->{}) does not flow {:?}: {:?} -> {:?}", ed.from, ed.to, p.direction, a, b);
            // strictly monotone along the rank axis
            for w in r.windows(2) {
                let ok = match p.direction {
                    Direction::TB => w[1].1 >= w[0].1 - eps,
                    Direction::BT => w[1].1 <= w[0].1 + eps,
                    Direction::LR => w[1].0 >= w[0].0 - eps,
                    Direction::RL => w[1].0 <= w[0].0 + eps,
                };
                assert!(ok, "{name}: edge {e} route not monotone {:?}", r);
            }
        }
        // no route runs through a node box other than its ends
        if r.len() > 2 || ed.from != ed.to {
            for w in r.windows(2) {
                for v in 0..n {
                    if v == ed.from || v == ed.to {
                        continue;
                    }
                    if n <= 400 {
                        assert!(!seg_hits_box(w[0], w[1], node_box(g, &l, v), 1.0), "{name}: edge {e} ({}->{}) runs through node {v}", ed.from, ed.to);
                    }
                }
            }
        }
        match (ed.label, l.labels[e]) {
            (Some((lw, lh)), Some(tl)) => {
                let lb = (tl.0, tl.1, lw, lh);
                for v in 0..n {
                    assert!(!overlap(lb, node_box(g, &l, v), eps), "{name}: label of edge {e} overlaps node {v}");
                }
                let c = (tl.0 + lw * 0.5, tl.1 + lh * 0.5);
                let d = if ed.from == ed.to { 0.0 } else { dist_to_polyline(c, r) };
                assert!(d <= 0.5 * lw.max(lh) + 1.0, "{name}: label of edge {e} is {d} from its route");
            }
            (None, None) => {}
            (a, b) => panic!("{name}: label mismatch on edge {e}: {:?} vs {:?}", a, b),
        }
    }
    // labels do not overlap one another
    let labs: Vec<(usize, Box4)> = (0..g.edges.len()).filter_map(|e| g.edges[e].label.map(|(w, h)| (e, (l.labels[e].unwrap().0, l.labels[e].unwrap().1, w, h)))).collect();
    if labs.len() < 300 {
        for i in 0..labs.len() {
            for j in i + 1..labs.len() {
                assert!(!overlap(labs[i].1, labs[j].1, eps), "{name}: labels of edges {} and {} overlap", labs[i].0, labs[j].0);
            }
        }
    }
    // clusters
    let nc = g.clusters.len();
    let mut parent = vec![usize::MAX; nc];
    for (c, cl) in g.clusters.iter().enumerate() {
        for &d in &cl.children {
            parent[d] = c;
        }
    }
    let mut members: Vec<Vec<usize>> = vec![vec![]; nc];
    for c in 0..nc {
        subtree_nodes(g, c, &mut members[c], 0);
    }
    for c in 0..nc {
        let rc = l.clusters[c];
        let cl = &g.clusters[c];
        assert!(rc.2 + eps >= cl.title.0 + 2.0 * cl.pad, "{name}: cluster {c} narrower than its title");
        assert!(rc.0 >= -eps && rc.1 >= -eps && rc.0 + rc.2 <= l.size.0 + eps && rc.1 + rc.3 <= l.size.1 + eps, "{name}: cluster {c} outside the layout {:?} {:?}", rc, l.size);
        let is_member: Vec<bool> = {
            let mut m = vec![false; n];
            for &v in &members[c] {
                m[v] = true;
            }
            m
        };
        for v in 0..n {
            let b = node_box(g, &l, v);
            if is_member[v] {
                assert!(contains(rc, b, eps), "{name}: cluster {c} {:?} does not contain its node {v} {:?}", rc, b);
            } else {
                assert!(!overlap(rc, b, eps), "{name}: node {v} lies inside cluster {c} {:?}: {:?}", rc, b);
            }
        }
        if parent[c] != usize::MAX {
            assert!(contains(l.clusters[parent[c]], rc, eps), "{name}: cluster {c} not inside its parent {}", parent[c]);
        }
    }
    // siblings (and any two clusters not nested) do not overlap
    let anc = |mut c: usize, a: usize| {
        while c != usize::MAX {
            if c == a {
                return true;
            }
            c = parent[c];
        }
        false
    };
    for a in 0..nc {
        for b in a + 1..nc {
            if anc(a, b) || anc(b, a) {
                continue;
            }
            assert!(!overlap(l.clusters[a], l.clusters[b], eps), "{name}: clusters {a} {:?} and {b} {:?} overlap", l.clusters[a], l.clusters[b]);
        }
    }
    // determinism
    let l2 = layout(&g.nodes, &g.edges, &g.clusters, p);
    assert_eq!(l.pos, l2.pos, "{name}: not deterministic");
    assert_eq!(l.routes, l2.routes, "{name}: not deterministic (routes)");
    assert_eq!(l.clusters, l2.clusters, "{name}: not deterministic (clusters)");
}

fn all_params() -> Vec<(String, Params)> {
    let mut v = vec![];
    for (dn, d) in [("TB", Direction::TB), ("BT", Direction::BT), ("LR", Direction::LR), ("RL", Direction::RL)] {
        for fast in [false, true] {
            v.push((format!("{dn}{}", if fast { "-fast" } else { "" }), Params { direction: d, fast, ..Params::default() }));
        }
    }
    v
}

#[test]
fn empty_and_tiny() {
    let p = Params::default();
    let l = layout(&[], &[], &[], &p);
    assert!(l.pos.is_empty());
    let l = layout(&[Node { w: 10.0, h: 10.0 }], &[], &[], &p);
    assert_eq!(l.pos, vec![(0.0, 0.0)]);
    assert_eq!(l.size, (10.0, 10.0));
    // invalid indices are ignored, not panics
    let l = layout(&[Node { w: 10.0, h: 10.0 }], &[Edge { from: 0, to: 5, label: None, min_len: 0 }], &[Cluster { nodes: vec![7], children: vec![9, 0], ..Default::default() }], &p);
    assert_eq!(l.pos.len(), 1);
    assert_eq!(l.routes.len(), 1);
}

#[test]
fn random_dags() {
    let mut r = Rng(0x9e3779b97f4a7c15);
    for (name, p) in all_params() {
        for (i, n) in [2usize, 5, 12, 30, 80, 200].into_iter().enumerate() {
            let g = random_dag(n, 1.5, 0, &mut r);
            check(&g, &p, &format!("dag n={n} {name} #{i}"));
        }
    }
}

#[test]
fn labelled_edges() {
    let mut r = Rng(12345);
    for (name, p) in all_params() {
        for n in [3usize, 10, 40, 120] {
            let g = random_dag(n, 1.6, 40, &mut r);
            check(&g, &p, &format!("labels n={n} {name}"));
        }
    }
}

#[test]
fn cycles_loops_multi_edges() {
    let mut r = Rng(777);
    for (name, p) in all_params() {
        for n in [3usize, 8, 25, 90] {
            let g = random_dag(n, 1.2, 20, &mut r);
            let mut g = with_cycles(g, n / 2 + 1, n / 6 + 1, &mut r);
            // parallel and antiparallel edges
            for _ in 0..4 {
                let a = r.below(n);
                let b = r.below(n);
                if a != b {
                    g.edges.push(Edge { from: a, to: b, label: None, min_len: 0 });
                    g.edges.push(Edge { from: a, to: b, label: None, min_len: 0 });
                    g.edges.push(Edge { from: b, to: a, label: None, min_len: 0 });
                }
            }
            check(&g, &p, &format!("cyclic n={n} {name}"));
        }
    }
}

#[test]
fn trees_grids_bipartite_and_components() {
    let mut r = Rng(4242);
    for (name, p) in all_params() {
        check(&tree(150, &mut r), &p, &format!("tree {name}"));
        check(&grid(8, 6, &mut r), &p, &format!("grid {name}"));
        check(&bipartite(15, 20, 3, &mut r), &p, &format!("bipartite {name}"));
        // many components, including isolated nodes
        let mut g = random_dag(60, 0.6, 10, &mut r);
        g.nodes.extend(sizes(15, &mut r));
        check(&g, &p, &format!("components {name}"));
    }
}

#[test]
fn clusters_hold() {
    let mut r = Rng(31337);
    for (name, p) in all_params() {
        for (n, k) in [(6usize, 2usize), (15, 3), (40, 6), (100, 12), (200, 30)] {
            for variant in 0..3 {
                let base = random_dag(n, 1.5, if variant == 1 { 25 } else { 0 }, &mut r);
                let base = if variant == 2 { with_cycles(base, n / 4, 2, &mut r) } else { base };
                let g = with_clusters(base, k, &mut r);
                check(&g, &p, &format!("clusters n={n} k={k} v={variant} {name}"));
            }
        }
    }
}

#[test]
fn clusters_nested_chain_and_empty() {
    let p = Params::default();
    let mut r = Rng(5);
    // deep nesting, a cluster with no nodes, a cluster with only child clusters
    let mut g = random_dag(30, 1.4, 0, &mut r);
    let mut cl = vec![];
    for i in 0..10 {
        cl.push(Cluster { nodes: if i % 3 == 0 { vec![] } else { vec![i * 2, i * 2 + 1] }, children: if i + 1 < 10 { vec![i + 1] } else { vec![] }, pad: 6.0, title: (50.0, 16.0) });
    }
    cl.push(Cluster { nodes: vec![], children: vec![], pad: 6.0, title: (50.0, 16.0) });
    g.clusters = cl;
    g.dag = false;
    for (name, p2) in all_params() {
        check(&g, &p2, &format!("deep {name}"));
    }
    let _ = p;
}

#[test]
fn fast_and_full_agree_on_validity_big() {
    let mut r = Rng(99);
    let g = random_dag(1500, 1.5, 5, &mut r);
    check(&g, &Params { fast: true, ..Params::default() }, "big fast");
    let g = with_clusters(random_dag(1500, 1.5, 0, &mut r), 40, &mut r);
    check(&g, &Params::default(), "big clusters");
}

#[test]
fn long_chain_does_not_overflow_the_stack() {
    let n = 100_000;
    let nodes = vec![Node { w: 20.0, h: 10.0 }; n];
    let edges: Vec<Edge> = (1..n).map(|i| Edge { from: i - 1, to: i, label: None, min_len: 0 }).collect();
    let l = layout(&nodes, &edges, &[], &Params { fast: true, ..Params::default() });
    assert_eq!(l.pos.len(), n);
    assert!(l.pos[n - 1].1 > l.pos[0].1);
}

#[test]
fn many_isolated_nodes() {
    let n = 20_000;
    let nodes = vec![Node { w: 20.0, h: 10.0 }; n];
    let l = layout(&nodes, &[], &[], &Params::default());
    assert_eq!(l.pos.len(), n);
    for i in 0..n.min(200) {
        for j in i + 1..n.min(200) {
            assert!(!overlap((l.pos[i].0, l.pos[i].1, 20.0, 10.0), (l.pos[j].0, l.pos[j].1, 20.0, 10.0), 0.01));
        }
    }
}

#[test]
fn star_and_hub_graphs() {
    let mut r = Rng(1);
    let n = 3000;
    let nodes = sizes(n, &mut r);
    let edges: Vec<Edge> = (1..n).map(|i| Edge { from: 0, to: i, label: None, min_len: 0 }).collect();
    let g = Graph { nodes, edges, clusters: vec![], dag: true };
    check(&g, &Params::default(), "star");
    let edges: Vec<Edge> = (1..n).map(|i| Edge { from: i, to: 0, label: None, min_len: 0 }).collect();
    let g = Graph { nodes: sizes(n, &mut r), edges, clusters: vec![], dag: true };
    check(&g, &Params { direction: Direction::LR, ..Params::default() }, "in-star");
}

#[test]
fn realistic_cluster_shapes() {
    let mut r = Rng(2024);
    for (name, p) in all_params() {
        for n in [20usize, 100, 400] {
            check(&big_subgraphs(n, &mut r), &p, &format!("big n={n} {name}"));
            check(&nested_system(n, &mut r), &p, &format!("nested n={n} {name}"));
        }
    }
}

#[test]
fn min_len_stretches_edges() {
    let n = Node { w: 40.0, h: 20.0 };
    for (name, p) in all_params() {
        let nodes = vec![n; 3];
        let e = |from, to, label, min_len| Edge { from, to, label, min_len };
        let edges = vec![e(0, 1, None, 0), e(1, 2, None, 1), e(0, 2, None, 3)];
        let l = layout(&nodes, &edges, &[], &p);
        let rank_axis = |v: usize| match p.direction {
            Direction::TB => l.pos[v].1,
            Direction::BT => -l.pos[v].1,
            Direction::LR => l.pos[v].0,
            Direction::RL => -l.pos[v].0,
        };
        // C is at least 3 ranks below A: two ranks of A..B..C chain would put it only 2 down
        let (a, c) = (rank_axis(0), rank_axis(2));
        assert!(c - a >= 3.0 * 20.0 + 2.0 * 25.0 - 0.5, "{name}: A->C min_len 3 gave {}", c - a);
        let dummy_free = layout(&nodes, &[e(0, 1, None, 1), e(1, 2, None, 0), e(0, 2, None, 0)], &[], &p);
        let ra = |v: usize| if matches!(p.direction, Direction::TB | Direction::BT) { dummy_free.pos[v].1 } else { dummy_free.pos[v].0 };
        assert!((ra(2) - ra(0)).abs() < (c - a).abs() + 1.0, "{name}");
        // a labelled edge still spans two ranks, a longer min_len wins over it
        let l2 = layout(&nodes[..2], &[e(0, 1, Some((30.0, 14.0)), 4)], &[], &p);
        let d = |v: usize| match p.direction { Direction::TB | Direction::BT => l2.pos[v].1, _ => l2.pos[v].0 };
        assert!((d(1) - d(0)).abs() >= 130.0, "{name}: labelled min_len 4");
    }
}

/// each node links to a random earlier node, half of them to a second one anywhere: lots of long
/// edges, so hundreds of thousands of dummies (exercises the big-graph paths: relabelling,
/// identity initial order, fewer sweeps, parallel routes)
fn long_edge_dag(n: usize, r: &mut Rng) -> Graph {
    let mut edges = vec![];
    for i in 1..n {
        let a = i - 1 - r.below(i.min(30));
        let label = if r.chance(15) { Some((30.0, 16.0)) } else { None };
        edges.push(Edge { from: a, to: i, label, min_len: 0 });
        if r.chance(50) && i > 3 {
            edges.push(Edge { from: r.below(i), to: i, label: None, min_len: 0 });
        }
    }
    Graph { nodes: sizes(n, r), edges, clusters: vec![], dag: true }
}

#[test]
fn long_edge_dags_take_the_big_graph_paths() {
    let mut r = Rng(77);
    let g = long_edge_dag(3600, &mut r);
    check(&g, &Params::default(), "long-edge dag full");
    check(&g, &Params { direction: Direction::LR, fast: true, ..Params::default() }, "long-edge dag fast LR");
    // same graph, single-threaded, must give the same layout as the threaded run
    let a = layout(&g.nodes, &g.edges, &g.clusters, &Params::default());
    let b = layout(&g.nodes, &g.edges, &g.clusters, &Params { threads: 1, ..Params::default() });
    assert_eq!(a.pos, b.pos);
    assert_eq!(a.routes, b.routes);
    // with clusters on top of enough items to relabel
    let g = with_clusters(long_edge_dag(1500, &mut r), 25, &mut r);
    check(&g, &Params::default(), "long-edge dag with clusters");
}

#[test]
fn output_is_identical_whatever_the_thread_count() {
    let mut r = Rng(77);
    let g = with_clusters(random_dag(120, 1.5, 20, &mut r), 8, &mut r);
    let mut g2 = random_dag(60, 1.2, 0, &mut r);
    let offset = g.nodes.len();
    let off_edges: Vec<Edge> = g2.edges.drain(..).map(|e| Edge { from: e.from + offset, to: e.to + offset, ..e }).collect();
    let mut nodes = g.nodes.clone();
    nodes.extend(g2.nodes.iter().copied());
    let mut edges = g.edges.clone();
    edges.extend(off_edges);
    let run = |threads: usize| layout(&nodes, &edges, &g.clusters, &Params { threads, ..Params::default() });
    let one = run(1);
    for threads in [0, 2, 4] {
        let many = run(threads);
        assert_eq!(one.pos, many.pos, "threads={threads}");
        assert_eq!(one.routes, many.routes, "threads={threads}");
        assert_eq!(one.clusters, many.clusters, "threads={threads}");
    }
}

#[test]
fn a_cluster_is_at_least_as_wide_as_its_title_plus_padding() {
    let nodes = vec![Node { w: 20.0, h: 20.0 }; 2];
    let edges = vec![Edge { from: 0, to: 1, label: None, min_len: 0 }];
    let clusters = vec![Cluster { nodes: vec![0, 1], children: vec![], pad: 10.0, title: (300.0, 16.0) }];
    for (name, p) in all_params() {
        let l = layout(&nodes, &edges, &clusters, &p);
        let (w, h) = (l.clusters[0].2, l.clusters[0].3);
        assert!(w >= 300.0 + 20.0 - 0.5, "{name}: cluster {w}x{h}");
    }
}

#[test]
fn a_node_listed_in_two_clusters_belongs_to_the_last() {
    let nodes = vec![Node { w: 20.0, h: 20.0 }; 3];
    let edges = vec![Edge { from: 0, to: 1, label: None, min_len: 0 }, Edge { from: 1, to: 2, label: None, min_len: 0 }];
    let clusters = vec![
        Cluster { nodes: vec![0, 1], children: vec![], pad: 6.0, title: (10.0, 10.0) },
        Cluster { nodes: vec![1, 2], children: vec![], pad: 6.0, title: (10.0, 10.0) },
    ];
    for (name, p) in all_params() {
        let l = layout(&nodes, &edges, &clusters, &p);
        let b = (l.pos[1].0, l.pos[1].1, 20.0, 20.0);
        let c = l.clusters[1];
        assert!(contains((c.0, c.1, c.2, c.3), b, 0.5), "{name}: node 1 outside its last cluster");
    }
}

#[test]
fn a_reversed_edge_keeps_its_min_len_in_its_drawn_direction() {
    let nodes = vec![Node { w: 40.0, h: 20.0 }; 3];
    let e = |from, to, min_len| Edge { from, to, label: None, min_len };
    let edges = vec![e(0, 1, 1), e(1, 2, 1), e(2, 0, 4)];
    for (name, p) in all_params() {
        let l = layout(&nodes, &edges, &[], &p);
        let axis = |v: usize| match p.direction {
            Direction::TB | Direction::BT => l.pos[v].1,
            _ => l.pos[v].0,
        };
        assert!((axis(2) - axis(0)).abs() >= 4.0 * 20.0 + 3.0 * 25.0 - 0.5, "{name}: {}", (axis(2) - axis(0)).abs());
    }
}

#[test]
fn a_cluster_listed_under_two_parents_keeps_the_first() {
    let nodes = vec![Node { w: 20.0, h: 20.0 }; 3];
    let edges = vec![Edge { from: 0, to: 1, label: None, min_len: 0 }, Edge { from: 1, to: 2, label: None, min_len: 0 }];
    let leaf = Cluster { nodes: vec![0], children: vec![], pad: 6.0, title: (10.0, 10.0) };
    let parent = |nodes: Vec<usize>| Cluster { nodes, children: vec![2], pad: 6.0, title: (10.0, 10.0) };
    let clusters = vec![parent(vec![1]), parent(vec![2]), leaf];
    for (name, p) in all_params() {
        let l = layout(&nodes, &edges, &clusters, &p);
        assert!(contains(l.clusters[0], l.clusters[2], 0.5), "{name}: first parent does not hold the child");
    }
}
