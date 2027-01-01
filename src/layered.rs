
use std::sync::atomic::{AtomicUsize, Ordering};

const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    TB,
    BT,
    LR,
    RL,
}

#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub label: Option<(f32, f32)>,
    pub min_len: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Cluster {
    pub nodes: Vec<usize>,
    pub children: Vec<usize>,
    pub pad: f32,
    pub title: (f32, f32),
}

#[derive(Clone, Debug)]
pub struct Params {
    pub direction: Direction,
    pub node_gap: f32,
    pub rank_gap: f32,
    pub edge_gap: f32,
    pub fan: f32,
    pub fast: bool,
    pub sweeps: usize,
    pub threads: usize,
    pub pins: Vec<(usize, (f32, f32))>,
    /// give a moved edge end a short first leg on the line from the box centre, for drawings that
    pub port_stubs: bool,
    /// edges (by index) the drawing routes by its own rules even after a drag; with `port_stubs`
    pub own_edges: Vec<bool>,
    /// the lines of the layout without pins as the drawing finishes them (right-angled, ends on
    pub drawn: Option<Drawn>,
    pub vias: Vec<(usize, Vec<(f32, f32)>)>,
    pub keep_waypoints: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub routes: Vec<Vec<(f32, f32)>>,
    pub labels: Vec<Option<(f32, f32)>>,
}

impl Default for Params {
    fn default() -> Self {
        Params { direction: Direction::TB, node_gap: 50.0, rank_gap: 50.0, edge_gap: 20.0, fan: 10.0, fast: false, sweeps: 0, threads: 0, pins: Vec::new(), port_stubs: false, own_edges: Vec::new(), drawn: None, vias: Vec::new(), keep_waypoints: false }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub pos: Vec<(f32, f32)>,
    pub routes: Vec<Vec<(f32, f32)>>,
    pub labels: Vec<Option<(f32, f32)>>,
    pub clusters: Vec<(f32, f32, f32, f32)>,
    pub size: (f32, f32),
    /// edges whose route a drag has re-routed end to end (ends on the sides facing the other
    pub fixed: Vec<bool>,
    /// edges whose route runs through the bend points they were given (the others were reset)
    pub via_used: Vec<bool>,
}

type Pt = (f32, f32);

fn san(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

#[derive(Clone, Copy, Debug)]
struct CInfo {
    parent: u32,
    xlo: f32,
    xhi: f32,
    ylo: f32,
    yhi: f32,
    min_w: f32,
    min_h: f32,
}

struct CompIn<'a> {
    sizes: Vec<Pt>,
    node_cl: Vec<u32>,
    edges: Vec<(u32, u32)>,
    elabel: Vec<Option<Pt>>,
    emin: Vec<u32>,
    cl: Vec<CInfo>,
    p: &'a Params,
}

#[derive(Default)]
struct CompOut {
    pos: Vec<Pt>,
    routes: Vec<Vec<Pt>>,
    labels: Vec<Option<Pt>>,
    clusters: Vec<(f32, f32, f32, f32)>,
    w: f32,
    h: f32,
}

struct Dsu(Vec<u32>);
impl Dsu {
    fn new(n: usize) -> Self {
        Dsu((0..n as u32).collect())
    }
    fn find(&mut self, mut x: u32) -> u32 {
        while self.0[x as usize] != x {
            let p = self.0[x as usize];
            self.0[x as usize] = self.0[p as usize];
            x = self.0[x as usize];
        }
        x
    }
    fn union(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            let (lo, hi) = if a < b { (a, b) } else { (b, a) };
            self.0[hi as usize] = lo;
        }
    }
}

pub fn layout(nodes: &[Node], edges: &[Edge], clusters: &[Cluster], p: &Params) -> Layout {
    let mut lay = layout_auto(nodes, edges, clusters, p);
    if !p.pins.is_empty() {
        crate::pinned::apply(nodes, edges, clusters, p, &mut lay);
    }
    if !p.vias.is_empty() {
        crate::pinned::apply_vias(nodes, edges, p, &mut lay);
    }
    lay
}

fn layout_auto(nodes: &[Node], edges: &[Edge], clusters: &[Cluster], p: &Params) -> Layout {
    let n_user = nodes.len();
    let nc = clusters.len();
    let swap = matches!(p.direction, Direction::LR | Direction::RL);
    let sw = |a: Pt| if swap { (a.1, a.0) } else { a };

    let mut sizes: Vec<Pt> = nodes.iter().map(|n| sw((san(n.w), san(n.h)))).collect();

    let mut cpar = vec![NONE; nc];
    for (c, cl) in clusters.iter().enumerate() {
        for &d in &cl.children {
            if d < nc && d != c && cpar[d] == NONE {
                cpar[d] = c as u32;
            }
        }
    }
    let mut ncl = vec![NONE; n_user];
    for (c, cl) in clusters.iter().enumerate() {
        for &v in &cl.nodes {
            if v < n_user {
                ncl[v] = c as u32;
            }
        }
    }
    let mut corder: Vec<u32> = Vec::with_capacity(nc);
    if nc > 0 {
        let mut cs = vec![0u32; nc + 1];
        for c in 0..nc {
            if cpar[c] != NONE {
                cs[cpar[c] as usize + 1] += 1;
            }
        }
        for i in 0..nc {
            cs[i + 1] += cs[i];
        }
        let mut cl_list = vec![0u32; cs[nc] as usize];
        let mut fill = cs.clone();
        for c in 0..nc {
            if cpar[c] != NONE {
                cl_list[fill[cpar[c] as usize] as usize] = c as u32;
                fill[cpar[c] as usize] += 1;
            }
        }
        let mut seen = vec![false; nc];
        let bfs = |start: usize, corder: &mut Vec<u32>, seen: &mut Vec<bool>| {
            let from = corder.len();
            seen[start] = true;
            corder.push(start as u32);
            let mut i = from;
            while i < corder.len() {
                let c = corder[i] as usize;
                i += 1;
                for &d in &cl_list[cs[c] as usize..cs[c + 1] as usize] {
                    if !seen[d as usize] {
                        seen[d as usize] = true;
                        corder.push(d);
                    }
                }
            }
        };
        for c in 0..nc {
            if cpar[c] == NONE {
                bfs(c, &mut corder, &mut seen);
            }
        }
        for c in 0..nc {
            if !seen[c] {
                cpar[c] = NONE;
                bfs(c, &mut corder, &mut seen);
            }
        }
        let mut has_child = vec![false; nc];
        for c in 0..nc {
            if cpar[c] != NONE {
                has_child[cpar[c] as usize] = true;
            }
        }
        let mut direct = vec![0u32; nc];
        for &o in &ncl {
            if o != NONE {
                direct[o as usize] += 1;
            }
        }
        for c in 0..nc {
            if direct[c] == 0 && !has_child[c] {
                sizes.push((1.0, 1.0));
                ncl.push(c as u32);
            }
        }
    }
    let n_total = sizes.len();

    let cinfo: Vec<CInfo> = clusters
        .iter()
        .enumerate()
        .map(|(c, cl)| {
            let pad = san(cl.pad);
            let (tw, th) = (san(cl.title.0), san(cl.title.1));
            let mut ci = CInfo { parent: cpar[c], xlo: pad, xhi: pad, ylo: pad, yhi: pad, min_w: tw + 2.0 * pad, min_h: 0.0 };
            match p.direction {
                Direction::TB => ci.ylo += th,
                Direction::BT => ci.yhi += th,
                Direction::LR | Direction::RL => {
                    ci.xlo += th;
                    ci.min_w = th + 2.0 * pad;
                    ci.min_h = tw + 2.0 * pad;
                }
            }
            ci
        })
        .collect();

    let mut dsu = Dsu::new(n_total + nc);
    let mut e_ok = vec![false; edges.len()];
    for (e, ed) in edges.iter().enumerate() {
        if ed.from < n_user && ed.to < n_user {
            e_ok[e] = true;
            dsu.union(ed.from as u32, ed.to as u32);
        }
    }
    for v in 0..n_total {
        if ncl[v] != NONE {
            dsu.union(v as u32, (n_total + ncl[v] as usize) as u32);
        }
    }
    for c in 0..nc {
        if cpar[c] != NONE {
            dsu.union((n_total + c) as u32, n_total as u32 + cpar[c]);
        }
    }
    let mut comp_id = vec![NONE; n_total + nc];
    let mut ncomp = 0usize;
    let mut node_comp = vec![0u32; n_total];
    for v in 0..n_total {
        let r = dsu.find(v as u32) as usize;
        if comp_id[r] == NONE {
            comp_id[r] = ncomp as u32;
            ncomp += 1;
        }
        node_comp[v] = comp_id[r];
    }
    let bucket = |ks: &[u32]| -> (Vec<u32>, Vec<u32>) {
        let mut st = vec![0u32; ncomp + 1];
        for &k in ks {
            if k != NONE {
                st[k as usize + 1] += 1;
            }
        }
        for i in 0..ncomp {
            st[i + 1] += st[i];
        }
        let mut fill = st.clone();
        let mut list = vec![0u32; st[ncomp] as usize];
        for (i, &k) in ks.iter().enumerate() {
            if k != NONE {
                list[fill[k as usize] as usize] = i as u32;
                fill[k as usize] += 1;
            }
        }
        (st, list)
    };
    let (cn_s, cn_l) = bucket(&node_comp);
    let ekeys: Vec<u32> = (0..edges.len()).map(|e| if e_ok[e] { node_comp[edges[e].from] } else { NONE }).collect();
    let (ce_s, ce_l) = bucket(&ekeys);
    let mut cl_comp = vec![NONE; nc];
    for c in 0..nc {
        cl_comp[c] = comp_id[dsu.find((n_total + c) as u32) as usize];
    }
    let (cc_s, cc_l) = {
        let mut st = vec![0u32; ncomp + 1];
        for c in 0..nc {
            st[cl_comp[c] as usize + 1] += 1;
        }
        for i in 0..ncomp {
            st[i + 1] += st[i];
        }
        let mut fill = st.clone();
        let mut list = vec![0u32; nc];
        for &c in &corder {
            let k = cl_comp[c as usize] as usize;
            list[fill[k] as usize] = c;
            fill[k] += 1;
        }
        (st, list)
    };

    let mut loc_node = vec![0u32; n_total];
    for k in 0..ncomp {
        for (i, &v) in cn_l[cn_s[k] as usize..cn_s[k + 1] as usize].iter().enumerate() {
            loc_node[v as usize] = i as u32;
        }
    }
    let mut loc_cl = vec![0u32; nc];
    for k in 0..ncomp {
        for (i, &c) in cc_l[cc_s[k] as usize..cc_s[k + 1] as usize].iter().enumerate() {
            loc_cl[c as usize] = i as u32;
        }
    }

    let build = |k: usize| -> Option<CompIn> {
        let nodes_k = &cn_l[cn_s[k] as usize..cn_s[k + 1] as usize];
        let edges_k = &ce_l[ce_s[k] as usize..ce_s[k + 1] as usize];
        let cls_k = &cc_l[cc_s[k] as usize..cc_s[k + 1] as usize];
        if nodes_k.len() == 1 && edges_k.is_empty() && cls_k.is_empty() {
            return None;
        }
        Some(CompIn {
            sizes: nodes_k.iter().map(|&v| sizes[v as usize]).collect(),
            node_cl: nodes_k.iter().map(|&v| if ncl[v as usize] == NONE { NONE } else { loc_cl[ncl[v as usize] as usize] }).collect(),
            edges: edges_k.iter().map(|&e| (loc_node[edges[e as usize].from], loc_node[edges[e as usize].to])).collect(),
            elabel: edges_k.iter().map(|&e| edges[e as usize].label.map(|l| sw((san(l.0), san(l.1))))).collect(),
            emin: edges_k.iter().map(|&e| edges[e as usize].min_len).collect(),
            cl: cls_k
                .iter()
                .map(|&c| {
                    let mut ci = cinfo[c as usize];
                    if ci.parent != NONE {
                        ci.parent = loc_cl[ci.parent as usize];
                    }
                    ci
                })
                .collect(),
            p,
        })
    };

    let mut outs: Vec<CompOut> = (0..ncomp).map(|_| CompOut::default()).collect();
    let big: Vec<usize> = {
        let mut b: Vec<usize> = (0..ncomp).filter(|&k| (cn_s[k + 1] - cn_s[k]) as usize >= 1500).collect();
        b.sort_by_key(|&k| std::cmp::Reverse(cn_s[k + 1] - cn_s[k]));
        b
    };
    let threads = if p.threads == 0 { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) } else { p.threads };
    let mut done = vec![false; ncomp];
    if big.len() >= 2 && threads >= 2 {
        let next = AtomicUsize::new(0);
        let results: Vec<(usize, CompOut)> = crate::par::scope(|sc| {
            let hs: Vec<_> = (0..threads.min(big.len()))
                .map(|_| {
                    let (next, big, build) = (&next, &big, &build);
                    sc.spawn(move || {
                        let mut mine = vec![];
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            if i >= big.len() {
                                break;
                            }
                            let k = big[i];
                            if let Some(inp) = build(k) {
                                mine.push((k, layout_comp(&inp)));
                            }
                        }
                        mine
                    })
                })
                .collect();
            hs.into_iter().flat_map(|h| h.join().expect("layout thread")).collect()
        });
        for (k, o) in results {
            outs[k] = o;
            done[k] = true;
        }
    }
    for k in 0..ncomp {
        if done[k] {
            continue;
        }
        match build(k) {
            Some(inp) => outs[k] = layout_comp(&inp),
            None => {
                let v = cn_l[cn_s[k] as usize] as usize;
                outs[k] = CompOut { pos: vec![(0.0, 0.0)], w: sizes[v].0, h: sizes[v].1, ..Default::default() };
            }
        }
    }

    let gap = p.node_gap.max(0.0);
    let total_area: f64 = outs.iter().map(|o| (o.w + gap) as f64 * (o.h + gap) as f64).sum();
    let max_w = outs.iter().fold(0.0f32, |a, o| a.max(o.w));
    let target = (total_area * 2.5).sqrt() as f32;
    let row_w = if ncomp <= 1 { f32::INFINITY } else { max_w.max(target) };
    let mut off = vec![(0.0f32, 0.0f32); ncomp];
    let (mut cx, mut cy, mut row_h, mut tot_w) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for k in 0..ncomp {
        let o = &outs[k];
        if cx > 0.0 && cx + o.w > row_w {
            cy += row_h + gap;
            cx = 0.0;
            row_h = 0.0;
        }
        off[k] = (cx, cy);
        cx += o.w + gap;
        row_h = row_h.max(o.h);
        tot_w = tot_w.max(cx - gap);
    }
    let (iw, ih) = (tot_w.max(0.0), if ncomp == 0 { 0.0 } else { cy + row_h });

    let dir = p.direction;
    let tp = |x: f32, y: f32| -> Pt {
        match dir {
            Direction::TB => (x, y),
            Direction::BT => (x, ih - y),
            Direction::LR => (y, x),
            Direction::RL => (ih - y, x),
        }
    };
    let trect = |x: f32, y: f32, h: f32| -> Pt {
        match dir {
            Direction::TB => (x, y),
            Direction::BT => (x, ih - y - h),
            Direction::LR => (y, x),
            Direction::RL => (ih - y - h, x),
        }
    };
    let mut out = Layout {
        pos: vec![(0.0, 0.0); n_user],
        routes: vec![Vec::new(); edges.len()],
        labels: vec![None; edges.len()],
        clusters: vec![(0.0, 0.0, 0.0, 0.0); nc],
        size: if swap { (ih, iw) } else { (iw, ih) },
        fixed: Vec::new(),
        via_used: Vec::new(),
    };
    for k in 0..ncomp {
        let (ox, oy) = off[k];
        let o = &mut outs[k];
        for (i, &v) in cn_l[cn_s[k] as usize..cn_s[k + 1] as usize].iter().enumerate() {
            if (v as usize) < n_user {
                let (x, y) = (o.pos[i].0 + ox, o.pos[i].1 + oy);
                out.pos[v as usize] = trect(x, y, sizes[v as usize].1);
            }
        }
        for (i, &e) in ce_l[ce_s[k] as usize..ce_s[k + 1] as usize].iter().enumerate() {
            let r = std::mem::take(&mut o.routes[i]);
            out.routes[e as usize] = r.into_iter().map(|(x, y)| tp(x + ox, y + oy)).collect();
            if let Some((lx, ly)) = o.labels[i] {
                let lh = edges[e as usize].label.map(|l| sw((san(l.0), san(l.1))).1).unwrap_or(0.0);
                out.labels[e as usize] = Some(trect(lx + ox, ly + oy, lh));
            }
        }
        for (i, &c) in cc_l[cc_s[k] as usize..cc_s[k + 1] as usize].iter().enumerate() {
            let (x, y, w, h) = o.clusters[i];
            let (fx, fy) = trect(x + ox, y + oy, h);
            out.clusters[c as usize] = if swap { (fx, fy, h, w) } else { (fx, fy, w, h) };
        }
    }
    out
}

struct G {
    n: usize,
    nr: usize,
    w: Vec<f32>,
    h: Vec<f32>,
    rank: Vec<u32>,
    par: Vec<u32>,
    kind: Vec<u8>,
    up_s: Vec<u32>,
    up_n: Vec<u32>,
    up_g: Vec<u32>,
    dn_s: Vec<u32>,
    dn_n: Vec<u32>,
    dn_g: Vec<u32>,
    up_w: Vec<u32>,
    dn_w: Vec<u32>,
    ns: usize,
    rs: Vec<u32>,
    ord: Vec<u32>,
    pos: Vec<u32>,
}

impl G {
    #[inline]
    fn up(&self, v: usize) -> std::ops::Range<usize> {
        self.up_s[v] as usize..self.up_s[v + 1] as usize
    }
    #[inline]
    fn dn(&self, v: usize) -> std::ops::Range<usize> {
        self.dn_s[v] as usize..self.dn_s[v + 1] as usize
    }
    #[inline]
    fn rank_range(&self, r: usize) -> std::ops::Range<usize> {
        self.rs[r] as usize..self.rs[r + 1] as usize
    }
    fn set_pos(&mut self) {
        for r in 0..self.nr {
            let rg = self.rank_range(r);
            for k in rg.clone() {
                self.pos[self.ord[k] as usize] = (k - rg.start) as u32;
            }
        }
    }
}

fn prefix(counts: &mut [u32]) {
    for i in 1..counts.len() {
        counts[i] += counts[i - 1];
    }
}

fn lca(cl: &[CInfo], depth: &[u32], mut x: u32, mut y: u32) -> u32 {
    while x != y {
        if x == NONE || y == NONE {
            return NONE;
        }
        if depth[x as usize] >= depth[y as usize] {
            x = cl[x as usize].parent;
        } else {
            y = cl[y as usize].parent;
        }
    }
    x
}

struct Prof(Option<crate::clock::Instant>, f64);
impl Prof {
    fn new() -> Prof {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let on = *ON.get_or_init(|| std::env::var_os("EEL_LAYERED_PROF").is_some());
        Prof(if on { Some(crate::clock::Instant::now()) } else { None }, 0.0)
    }
    fn lap(&mut self) -> f64 {
        match self.0 {
            Some(t) => {
                let now = t.elapsed().as_secs_f64() * 1000.0;
                let d = now - self.1;
                self.1 = now;
                d
            }
            None => 0.0,
        }
    }
    fn mark(&mut self, label: &str) {
        if label.is_empty() {
            self.lap();
            return;
        }
        if let Some(t) = self.0 {
            let now = t.elapsed().as_secs_f64() * 1000.0;
            eprintln!("  layered {:>9.3} ms  {label}", now - self.1);
            self.1 = now;
        }
    }
}

fn layout_comp(inp: &CompIn) -> CompOut {
    let mut prof = Prof::new();
    let p = inp.p;
    let n = inp.sizes.len();
    let m = inp.edges.len();
    let ncl = inp.cl.len();
    let cl = &inp.cl;

    let mut is_loop = vec![false; m];
    let mut loop_cnt = vec![0u32; n];
    let mut loop_idx = vec![0u32; m];
    let mut loop_lw = vec![0f32; n];
    let mut loop_lh = vec![0f32; n];
    let mut loop_lab_y = vec![0f32; m];
    for e in 0..m {
        let (a, b) = inp.edges[e];
        if a == b {
            let a = a as usize;
            is_loop[e] = true;
            loop_idx[e] = loop_cnt[a];
            loop_cnt[a] += 1;
            if let Some((lw, lh)) = inp.elabel[e] {
                loop_lw[a] = loop_lw[a].max(lw);
                loop_lab_y[e] = loop_lh[a];
                loop_lh[a] += lh;
            }
        }
    }
    let loop_dist = (p.node_gap * 0.3).max(8.0);
    let loop_ext: Vec<f32> = (0..n)
        .map(|v| {
            if loop_cnt[v] == 0 {
                0.0
            } else {
                loop_dist * loop_cnt[v] as f32 + if loop_lw[v] > 0.0 { 4.0 + loop_lw[v] } else { 0.0 }
            }
        })
        .collect();

    let mut cdepth = vec![0u32; ncl];
    for c in 0..ncl {
        if cl[c].parent != NONE {
            cdepth[c] = cdepth[cl[c].parent as usize] + 1;
        }
    }
    let (rev, nrank) = rank_levels(inp, &is_loop, &cdepth, p);

    prof.mark("rank");
    let oriented = |e: usize| -> (u32, u32) {
        let (a, b) = inp.edges[e];
        if rev[e] { (b, a) } else { (a, b) }
    };
    let mut ast = vec![0u32; n + 1];
    for e in 0..m {
        if !is_loop[e] {
            ast[oriented(e).0 as usize + 1] += 1;
        }
    }
    prefix(&mut ast);
    let mut ael = vec![0u32; ast[n] as usize];
    {
        let mut fill = ast.clone();
        for e in 0..m {
            if !is_loop[e] {
                let a = oriented(e).0 as usize;
                ael[fill[a] as usize] = e as u32;
                fill[a] += 1;
            }
        }
    }
    let mut le_a: Vec<u32> = Vec::new();
    let mut le_b: Vec<u32> = Vec::new();
    let mut le_gs: Vec<u32> = Vec::new();
    let mut le_label: Vec<Option<Pt>> = Vec::new();
    let mut e_le = vec![0u32; m];
    let mut e_mem = vec![0u32; m];
    {
        let mut stamp = vec![NONE; n];
        let mut gid = vec![0u32; n];
        for a in 0..n {
            for &e in &ael[ast[a] as usize..ast[a + 1] as usize] {
                let e = e as usize;
                let b = oriented(e).1 as usize;
                let lab = inp.elabel[e];
                if lab.is_none() && stamp[b] == a as u32 {
                    let le = gid[b] as usize;
                    e_le[e] = le as u32;
                    e_mem[e] = le_gs[le];
                    le_gs[le] += 1;
                } else {
                    let le = le_a.len();
                    le_a.push(a as u32);
                    le_b.push(b as u32);
                    le_gs.push(1);
                    le_label.push(lab);
                    e_le[e] = le as u32;
                    e_mem[e] = 0;
                    if lab.is_none() {
                        stamp[b] = a as u32;
                        gid[b] = le as u32;
                    }
                }
            }
        }
    }
    let nl = le_a.len();
    let nr = nrank.iter().copied().max().unwrap_or(0) as usize + 1;

    prof.mark("layout edges");
    let extra: usize = (0..nl).map(|le| (nrank[le_b[le] as usize] - nrank[le_a[le] as usize]) as usize - 1).sum();
    let hier = ncl > 0 && n + extra <= 30_000;
    let cap = n + extra + 8;
    let mut g = G {
        n: 0,
        nr,
        w: Vec::with_capacity(cap),
        h: Vec::with_capacity(cap),
        rank: Vec::with_capacity(cap),
        par: Vec::with_capacity(cap),
        kind: Vec::with_capacity(cap),
        up_s: Vec::new(),
        up_n: Vec::new(),
        up_g: Vec::new(),
        dn_s: Vec::new(),
        dn_n: Vec::new(),
        dn_g: Vec::new(),
        up_w: Vec::new(),
        dn_w: Vec::new(),
        ns: 0,
        rs: Vec::new(),
        ord: Vec::new(),
        pos: Vec::new(),
    };
    for v in 0..n {
        g.w.push(inp.sizes[v].0 + loop_ext[v]);
        g.h.push(inp.sizes[v].1);
        g.rank.push(nrank[v]);
        g.par.push(inp.node_cl[v]);
        g.kind.push(0);
    }
    let mut chain_s = vec![0u32; nl + 1];
    let mut chain: Vec<u32> = Vec::with_capacity(extra);
    let mut label_item = vec![NONE; nl];
    let (mut nsmin, mut nsmax) = (vec![u32::MAX; ncl], vec![0u32; ncl]);
    if ncl > 0 {
        for v in 0..n {
            let c = inp.node_cl[v];
            if c != NONE {
                nsmin[c as usize] = nsmin[c as usize].min(nrank[v]);
                nsmax[c as usize] = nsmax[c as usize].max(nrank[v]);
            }
        }
        for c in (0..ncl).rev() {
            let q = cl[c].parent;
            if q != NONE && nsmin[c] != u32::MAX {
                nsmin[q as usize] = nsmin[q as usize].min(nsmin[c]);
                nsmax[q as usize] = nsmax[q as usize].max(nsmax[c]);
            }
        }
    }
    let covering = |mut c: u32, stop: u32, j: u32| -> Option<(u32, u32)> {
        while c != stop && c != NONE {
            let ci = c as usize;
            if nsmin[ci] <= j && j <= nsmax[ci] {
                return Some((c, cdepth[ci]));
            }
            c = cl[ci].parent;
        }
        None
    };
    for le in 0..nl {
        chain_s[le] = chain.len() as u32;
        let (a, b) = (le_a[le] as usize, le_b[le] as usize);
        let span = nrank[b] - nrank[a];
        let lc = if ncl > 0 { lca(cl, &cdepth, inp.node_cl[a], inp.node_cl[b]) } else { NONE };
        let par_at = |j: u32| -> u32 {
            if !hier {
                return lc;
            }
            let r = nrank[a] + j;
            match (covering(inp.node_cl[a], lc, r), covering(inp.node_cl[b], lc, r)) {
                (Some((ca, da)), Some((cb, db))) => if db > da { cb } else { ca },
                (Some((ca, _)), None) => ca,
                (None, Some((cb, _))) => cb,
                (None, None) => lc,
            }
        };
        let lab_j = if le_label[le].is_some() { span / 2 } else { 0 };
        let dw = if le_gs[le] > 1 { (le_gs[le] - 1) as f32 * p.fan } else { 0.0 };
        for j in 1..span {
            let id = g.w.len() as u32;
            if j == lab_j {
                let (lw, lh) = le_label[le].unwrap();
                g.w.push(lw);
                g.h.push(lh);
                g.kind.push(2);
                label_item[le] = id;
            } else {
                g.w.push(dw);
                g.h.push(0.0);
                g.kind.push(1);
            }
            g.rank.push(nrank[a] + j);
            g.par.push(par_at(j));
            chain.push(id);
        }
    }
    chain_s[nl] = chain.len() as u32;

    let mut cminr = vec![u32::MAX; ncl];
    let mut cmaxr = vec![0u32; ncl];
    if ncl > 0 {
        for i in 0..g.w.len() {
            let c = g.par[i];
            if c != NONE {
                let c = c as usize;
                cminr[c] = cminr[c].min(g.rank[i]);
                cmaxr[c] = cmaxr[c].max(g.rank[i]);
            }
        }
        for c in (0..ncl).rev() {
            let pc = cl[c].parent;
            if pc != NONE && cminr[c] != u32::MAX {
                let pc = pc as usize;
                cminr[pc] = cminr[pc].min(cminr[c]);
                cmaxr[pc] = cmaxr[pc].max(cmaxr[c]);
            }
        }
        let mut chs = vec![0u32; ncl + 1];
        for c in 0..ncl {
            if cl[c].parent != NONE {
                chs[cl[c].parent as usize + 1] += 1;
            }
        }
        prefix(&mut chs);
        let mut chl = vec![0u32; chs[ncl] as usize];
        {
            let mut fill = chs.clone();
            for c in 0..ncl {
                if cl[c].parent != NONE {
                    let q = cl[c].parent as usize;
                    chl[fill[q] as usize] = c as u32;
                    fill[q] += 1;
                }
            }
        }
        let ni = g.w.len();
        let mut ms = vec![0u32; ncl + 1];
        for i in 0..ni {
            if g.par[i] != NONE {
                ms[g.par[i] as usize + 1] += 1;
            }
        }
        prefix(&mut ms);
        let mut ml = vec![0u32; ms[ncl] as usize];
        {
            let mut fill = ms.clone();
            for i in 0..ni {
                if g.par[i] != NONE {
                    let c = g.par[i] as usize;
                    ml[fill[c] as usize] = i as u32;
                    fill[c] += 1;
                }
            }
        }
        let mut cover: Vec<i32> = Vec::new();
        for c in 0..ncl {
            if cminr[c] == u32::MAX {
                continue;
            }
            let (lo, hi) = (cminr[c], cmaxr[c]);
            let len = (hi - lo + 1) as usize;
            cover.clear();
            cover.resize(len + 1, 0);
            for &i in &ml[ms[c] as usize..ms[c + 1] as usize] {
                let r = (g.rank[i as usize] - lo) as usize;
                cover[r] += 1;
                cover[r + 1] -= 1;
            }
            for &d in &chl[chs[c] as usize..chs[c + 1] as usize] {
                let d = d as usize;
                if cminr[d] != u32::MAX {
                    cover[(cminr[d] - lo) as usize] += 1;
                    cover[(cmaxr[d] - lo) as usize + 1] -= 1;
                }
            }
            let mut run = 0;
            for r in 0..len {
                run += cover[r];
                if run == 0 {
                    g.w.push(0.0);
                    g.h.push(0.0);
                    g.rank.push(lo + r as u32);
                    g.par.push(c as u32);
                    g.kind.push(3);
                }
            }
        }
    }
    let ni = g.w.len();
    g.n = ni;

    prof.mark("items");
    let seg_weight = |g: &G, u: u32, d: u32, gs: u32| -> u32 {
        let (ku, kd) = (g.kind[u as usize] != 0, g.kind[d as usize] != 0);
        (if ku && kd { 8 } else if ku || kd { 2 } else { 1 }) * gs
    };
    g.up_s = vec![0u32; ni + 1];
    g.dn_s = vec![0u32; ni + 1];
    let mut ns = 0usize;
    for le in 0..nl {
        let (a, b) = (le_a[le] as usize, le_b[le] as usize);
        g.dn_s[a + 1] += 1;
        g.up_s[b + 1] += 1;
        let k = (chain_s[le + 1] - chain_s[le]) as usize;
        ns += k + 1;
    }
    for &d in &chain {
        g.up_s[d as usize + 1] += 1;
        g.dn_s[d as usize + 1] += 1;
    }
    prefix(&mut g.up_s);
    prefix(&mut g.dn_s);
    g.ns = ns;
    g.up_n = vec![0; ns];
    g.up_g = vec![0; ns];
    g.up_w = vec![0; ns];
    g.dn_n = vec![0; ns];
    g.dn_g = vec![0; ns];
    g.dn_w = vec![0; ns];
    {
        let mut fu: Vec<u32> = g.up_s[..ni].to_vec();
        let mut fd: Vec<u32> = g.dn_s[..ni].to_vec();
        let mut sid = 0u32;
        for le in 0..nl {
            let gs = le_gs[le];
            let mut prev = le_a[le];
            let chain_le = &chain[chain_s[le] as usize..chain_s[le + 1] as usize];
            for step in 0..=chain_le.len() {
                let d = if step < chain_le.len() { chain_le[step] } else { le_b[le] };
                let w = seg_weight(&g, prev, d, gs);
                let (iu, id) = (fu[d as usize] as usize, fd[prev as usize] as usize);
                g.up_n[iu] = prev;
                g.up_g[iu] = sid;
                g.up_w[iu] = w;
                fu[d as usize] += 1;
                g.dn_n[id] = d;
                g.dn_g[id] = sid;
                g.dn_w[id] = w;
                fd[prev as usize] += 1;
                sid += 1;
                prev = d;
            }
        }
    }

    prof.mark("segments+csr");
    g.rs = vec![0u32; nr + 1];
    for i in 0..ni {
        g.rs[g.rank[i] as usize + 1] += 1;
    }
    prefix(&mut g.rs);
    g.ord = vec![0u32; ni];
    g.pos = vec![0u32; ni];
    if ni > 100_000 && p.sweeps == 0 {
        let mut fill: Vec<u32> = g.rs[..nr].to_vec();
        for v in 0..ni {
            let r = g.rank[v] as usize;
            g.ord[fill[r] as usize] = v as u32;
            fill[r] += 1;
        }
    } else {
        let mut fill: Vec<u32> = g.rs[..nr].to_vec();
        let mut seen = vec![false; ni];
        let mut stack: Vec<u32> = Vec::new();
        for pass in 0..3 {
            for s in 0..ni {
                if seen[s] {
                    continue;
                }
                let ok = match pass {
                    0 => g.rank[s] == 0,
                    1 => g.up_s[s] == g.up_s[s + 1],
                    _ => true,
                };
                if !ok {
                    continue;
                }
                stack.push(s as u32);
                while let Some(v) = stack.pop() {
                    let v = v as usize;
                    if seen[v] {
                        continue;
                    }
                    seen[v] = true;
                    let r = g.rank[v] as usize;
                    g.ord[fill[r] as usize] = v as u32;
                    fill[r] += 1;
                    for e in g.dn(v).rev() {
                        let d = g.dn_n[e];
                        if !seen[d as usize] {
                            stack.push(d);
                        }
                    }
                }
            }
        }
    }
    g.set_pos();

    prof.mark("initial order");
    let mut relabeled: Option<(G, Vec<u32>, Vec<u32>)> = if ni > 30_000 { Some(relabel(&g, p.threads)) } else { None };
    let gm: &mut G = match relabeled.as_mut() {
        Some((g2, _, _)) => g2,
        None => &mut g,
    };
    if ncl == 0 {
        order_plain(gm, p);
    } else {
        order_hier(gm, p, cl, &cdepth);
    }

    prof.mark("ordering");
    let mut sep_after = vec![0f32; ni];
    for r in 0..nr {
        let rg = gm.rank_range(r);
        for k in rg.start..rg.end.saturating_sub(1) {
            let (a, b) = (gm.ord[k] as usize, gm.ord[k + 1] as usize);
            let ga = if gm.kind[a] == 0 { p.node_gap } else { p.edge_gap };
            let gb = if gm.kind[b] == 0 { p.node_gap } else { p.edge_gap };
            let mut s = (gm.w[a] + gm.w[b]) * 0.5 + (ga + gb) * 0.5;
            if ncl > 0 && gm.par[a] != gm.par[b] {
                let (mut ca, mut cb) = (gm.par[a], gm.par[b]);
                while ca != cb {
                    let da = if ca == NONE { -1 } else { cdepth[ca as usize] as i32 };
                    let db = if cb == NONE { -1 } else { cdepth[cb as usize] as i32 };
                    if da >= db {
                        s += cl[ca as usize].xhi;
                        ca = cl[ca as usize].parent;
                    } else {
                        s += cl[cb as usize].xlo;
                        cb = cl[cb as usize].parent;
                    }
                }
            }
            sep_after[k] = s;
        }
    }
    let mut xc = brandes_koepf(gm, &sep_after, p);
    if let Some((g2, nid, inv)) = relabeled {
        for k in 0..ni {
            g.ord[k] = inv[g2.ord[k] as usize];
        }
        g.set_pos();
        let mut old = vec![0f32; ni];
        for v in 0..ni {
            old[v] = xc[nid[v] as usize];
        }
        xc = old;
    }


    prof.mark("sep+bk");
    let mut hmax = vec![0f32; nr];
    let mut has_real = vec![false; nr];
    for i in 0..ni {
        let r = g.rank[i] as usize;
        hmax[r] = hmax[r].max(g.h[i]);
        if g.kind[i] == 0 {
            has_real[r] = true;
        }
    }
    let mut ytop = vec![0f32; nr];
    let mut ctop = vec![0f32; ncl];
    let mut cbot = vec![0f32; ncl];
    {
        let mut te = vec![0f32; ncl];
        let mut tmax = vec![0f32; ncl];
        let mut need_top = vec![0f32; nr + 1];
        for c in (0..ncl).rev() {
            if cminr[c] == u32::MAX {
                continue;
            }
            te[c] = cl[c].ylo + tmax[c];
            let q = cl[c].parent;
            if q != NONE && cminr[q as usize] == cminr[c] {
                tmax[q as usize] = tmax[q as usize].max(te[c]);
            }
            let r = cminr[c] as usize;
            need_top[r] = need_top[r].max(te[c]);
        }
        let mut ends: Vec<u32> = (0..ncl as u32).filter(|&c| cminr[c as usize] != u32::MAX).collect();
        ends.sort_unstable_by_key(|&c| (cmaxr[c as usize], std::cmp::Reverse(cdepth[c as usize])));
        let mut chs = vec![0u32; ncl + 1];
        for c in 0..ncl {
            if cl[c].parent != NONE {
                chs[cl[c].parent as usize + 1] += 1;
            }
        }
        prefix(&mut chs);
        let mut chl = vec![0u32; chs[ncl] as usize];
        {
            let mut fill = chs.clone();
            for c in 0..ncl {
                if cl[c].parent != NONE {
                    let q = cl[c].parent as usize;
                    chl[fill[q] as usize] = c as u32;
                    fill[q] += 1;
                }
            }
        }
        let mut y = 0f32;
        let mut ep = 0;
        for r in 0..nr {
            ytop[r] = y;
            let yend = y + hmax[r];
            let mut reserve = 0f32;
            while ep < ends.len() && cmaxr[ends[ep] as usize] as usize == r {
                let c = ends[ep] as usize;
                ep += 1;
                let mut t = ytop[cminr[c] as usize];
                let mut b = yend;
                for &d in &chl[chs[c] as usize..chs[c + 1] as usize] {
                    if cminr[d as usize] != u32::MAX {
                        t = t.min(ctop[d as usize]);
                        b = b.max(cbot[d as usize]);
                    }
                }
                ctop[c] = t - cl[c].ylo;
                cbot[c] = (b + cl[c].yhi).max(ctop[c] + cl[c].min_h);
                reserve = reserve.max(cbot[c] - yend);
            }
            if r + 1 < nr {
                let base = if has_real[r] && has_real[r + 1] { p.rank_gap } else { p.rank_gap * 0.5 };
                let nt = need_top[r + 1];
                let gapv = if reserve > 0.0 || nt > 0.0 { base.max(reserve + nt + base * 0.4) } else { base };
                y = yend + gapv;
            } else {
                y = yend;
            }
        }
    }
    let mut yc = vec![0f32; ni];
    for i in 0..ni {
        let r = g.rank[i] as usize;
        yc[i] = ytop[r] + hmax[r] * 0.5;
    }

    prof.mark("y");
    let mut cl_lr: Vec<(f32, f32)> = vec![(0.0, 0.0); ncl];
    if ncl > 0 {
        cluster_fix(&g, cl, &cdepth, p, hier, &mut xc, &mut cl_lr);
    }

    let (mut minx, mut maxx) = (f32::INFINITY, f32::NEG_INFINITY);
    for i in 0..ni {
        minx = minx.min(xc[i] - g.w[i] * 0.5);
        maxx = maxx.max(xc[i] + g.w[i] * 0.5);
    }
    let (mut miny, mut maxy) = (0f32, ytop[nr - 1] + hmax[nr - 1]);
    for c in 0..ncl {
        if cminr[c] != u32::MAX {
            minx = minx.min(cl_lr[c].0);
            maxx = maxx.max(cl_lr[c].1);
            miny = miny.min(ctop[c]);
            maxy = maxy.max(cbot[c]);
        }
    }
    let (sx, sy) = (-minx, -miny);

    prof.mark("bounds");
    let mut out = CompOut { w: maxx - minx, h: maxy - miny, ..Default::default() };
    out.pos = (0..n).map(|v| (xc[v] - g.w[v] * 0.5 + sx, yc[v] - g.h[v] * 0.5 + sy)).collect();
    out.clusters = (0..ncl).map(|c| (cl_lr[c].0 + sx, ctop[c] + sy, cl_lr[c].1 - cl_lr[c].0, cbot[c] - ctop[c])).collect();
    out.routes = vec![Vec::new(); m];
    out.labels = vec![None; m];
    let center = |v: usize| -> Pt { (xc[v] - g.w[v] * 0.5 + inp.sizes[v].0 * 0.5 + sx, yc[v] + sy) };
    let routing = Routing { g: &g, xc: &xc, yc: &yc, ytop: &ytop, hmax: &hmax, sx, sy };
    let do_range = |e0: usize, routes: &mut [Vec<Pt>], labels: &mut [Option<Pt>]| {
    let mut pts: Vec<Pt> = Vec::new();
    for e in e0..e0 + routes.len() {
        let (a0, _) = inp.edges[e];
        if is_loop[e] {
            let v = a0 as usize;
            let (bx, by) = center(v);
            let (sw_, sh_) = inp.sizes[v];
            let xr = bx + sw_ * 0.5;
            let k = loop_cnt[v].max(1) as f32;
            let j = loop_idx[e] as f32;
            let d = loop_dist * (j + 1.0);
            let hb = sh_ * 0.5 * (0.4 + 0.5 * j / k);
            routes[e - e0] = vec![(xr, by - hb), (xr + d, by - hb), (xr + d, by + hb), (xr, by + hb)];
            if let Some((_, lh)) = inp.elabel[e] {
                let tot = loop_lh[v];
                let _ = lh;
                labels[e - e0] = Some((xr + loop_dist * loop_cnt[v] as f32 + 4.0, by - tot * 0.5 + loop_lab_y[e]));
            }
            continue;
        }
        let le = e_le[e] as usize;
        let (a, b) = (le_a[le] as usize, le_b[le] as usize);
        let gs = le_gs[le];
        let off = if gs > 1 { (e_mem[e] as f32 - (gs - 1) as f32 * 0.5) * p.fan } else { 0.0 };
        let (pa, pb) = (center(a), center(b));
        let ch = &chain[chain_s[le] as usize..chain_s[le + 1] as usize];
        pts.clear();
        pts.push(pa);
        let mut prev_item = a;
        let mut prev_pt = pa;
        for step in 0..=ch.len() {
            let (t, q) = if step < ch.len() {
                let d = ch[step] as usize;
                (d, (xc[d] + off + sx, yc[d] + sy))
            } else {
                (b, pb)
            };
            if gs > 1 && ch.is_empty() {
                let yb = ytop[g.rank[prev_item] as usize] + hmax[g.rank[prev_item] as usize] + sy;
                let yt = ytop[g.rank[t] as usize] + sy;
                let mid = ((prev_pt.0 + q.0) * 0.5 + off, (yb + yt) * 0.5);
                push_seg(&mut pts, &routing, prev_pt, mid, Some(prev_item), None);
                push_seg(&mut pts, &routing, mid, q, None, Some(t));
            } else {
                push_seg(&mut pts, &routing, prev_pt, q, Some(prev_item), Some(t));
            }
            prev_item = t;
            prev_pt = q;
        }
        let mut w = 1;
        for i in 1..pts.len() - 1 {
            let (p0, p1, p2) = (pts[w - 1], pts[i], pts[i + 1]);
            let cr = (p1.0 - p0.0) * (p2.1 - p1.1) - (p1.1 - p0.1) * (p2.0 - p1.0);
            let dt = (p1.0 - p0.0) * (p2.0 - p1.0) + (p1.1 - p0.1) * (p2.1 - p1.1);
            let scale = (p1.0 - p0.0).abs() + (p1.1 - p0.1).abs() + (p2.0 - p1.0).abs() + (p2.1 - p1.1).abs();
            if p.keep_waypoints || !(cr.abs() <= 1e-3 * scale && dt > 0.0) {
                pts[w] = p1;
                w += 1;
            }
        }
        let last = pts[pts.len() - 1];
        pts[w] = last;
        pts.truncate(w + 1);
        let np = pts.len();
        pts[0] = clip(pa, inp.sizes[a], pts[1]);
        pts[np - 1] = clip(pb, inp.sizes[b], pts[np - 2]);
        let mut route = pts.clone();
        if rev[e] {
            route.reverse();
        }
        routes[e - e0] = route;
        let li_ = label_item[le];
        if li_ != NONE && inp.elabel[e].is_some() {
            let i = li_ as usize;
            labels[e - e0] = Some((xc[i] - g.w[i] * 0.5 + sx, yc[i] - g.h[i] * 0.5 + sy));
        }
    }
    };
    {
        let t = if p.threads == 0 { std::thread::available_parallelism().map(|x| x.get()).unwrap_or(1) } else { p.threads }.min(8);
        if m < 20_000 || t < 2 || ni < 200_000 {
            do_range(0, &mut out.routes, &mut out.labels);
        } else {
            let chunk = m.div_ceil(t);
            let bounds: Vec<usize> = (0..=t).map(|i| (i * chunk).min(m)).collect();
            let (rc, lc) = (split_at_bounds(&mut out.routes, &bounds), split_at_bounds(&mut out.labels, &bounds));
            crate::par::scope(|sc| {
                for (i, (r, l)) in rc.into_iter().zip(lc).enumerate() {
                    let do_range = &do_range;
                    let e0 = bounds[i];
                    sc.spawn(move || do_range(e0, r, l));
                }
            });
        }
    }
    prof.mark("routes");
    out
}

fn clip(c: Pt, sz: Pt, toward: Pt) -> Pt {
    let (dx, dy) = (toward.0 - c.0, toward.1 - c.1);
    let (hw, hh) = (sz.0 * 0.5, sz.1 * 0.5);
    if dx.abs() < 1e-6 && dy.abs() < 1e-6 {
        return (c.0, c.1 + hh);
    }
    let tx = if dx.abs() > 1e-9 { hw / dx.abs() } else { f32::INFINITY };
    let ty = if dy.abs() > 1e-9 { hh / dy.abs() } else { f32::INFINITY };
    let t = tx.min(ty);
    (c.0 + dx * t, c.1 + dy * t)
}

fn count_crossings(g: &G, fen: &mut Vec<u64>) -> u64 {
    let mut total = 0u64;
    for r in 0..g.nr.saturating_sub(1) {
        let low = g.rank_range(r + 1);
        let llen = low.len();
        fen.clear();
        fen.resize(llen + 1, 0);
        let mut inserted = 0u64;
        for k in g.rank_range(r) {
            let v = g.ord[k] as usize;
            for e in g.dn(v) {
                let q = g.pos[g.dn_n[e] as usize] as usize;
                let w = g.dn_w[e] as u64;
                let mut i = q + 1;
                let mut le = 0u64;
                while i > 0 {
                    le += fen[i];
                    i &= i - 1;
                }
                total += w * (inserted - le);
            }
            for e in g.dn(v) {
                let q = g.pos[g.dn_n[e] as usize] as usize;
                let w = g.dn_w[e] as u64;
                let mut i = q + 1;
                while i <= llen {
                    fen[i] += w;
                    i += i & i.wrapping_neg();
                }
                inserted += w;
            }
        }
    }
    total
}

fn reorder_rank(g: &mut G, r: usize, use_up: bool, keys: &mut Vec<u64>, slots: &mut Vec<u32>, tmp: &mut Vec<u32>) {
    let rg = g.rank_range(r);
    let b0 = rg.start;
    keys.clear();
    slots.clear();
    for k in rg.clone() {
        let v = g.ord[k] as usize;
        let range = if use_up { g.up(v) } else { g.dn(v) };
        if range.is_empty() {
            continue;
        }
        let (mut s, mut ws) = (0u64, 0u64);
        for e in range {
            let (nb, w) = if use_up { (g.up_n[e], g.up_w[e] as u64) } else { (g.dn_n[e], g.dn_w[e] as u64) };
            s += g.pos[nb as usize] as u64 * w;
            ws += w;
        }
        let bary = s as f32 / ws as f32;
        keys.push(((bary.to_bits() as u64) << 32) | (k - b0) as u64);
        slots.push((k - b0) as u32);
    }
    if keys.len() < 2 {
        return;
    }
    keys.sort_unstable();
    tmp.clear();
    tmp.extend_from_slice(&g.ord[rg.clone()]);
    for (t, &key) in keys.iter().enumerate() {
        let src = (key & 0xffff_ffff) as usize;
        let dst = slots[t] as usize;
        let v = tmp[src];
        g.ord[b0 + dst] = v;
        g.pos[v as usize] = dst as u32;
    }
}

fn transpose(g: &mut G, same_parent: bool) -> bool {
    let mut any = false;
    for r in 0..g.nr {
        let rg = g.rank_range(r);
        if rg.len() < 2 {
            continue;
        }
        for k in rg.start..rg.end - 1 {
            let (u, v) = (g.ord[k] as usize, g.ord[k + 1] as usize);
            if same_parent && g.par[u] != g.par[v] {
                continue;
            }
            let (mut c_uv, mut c_vu) = (0u64, 0u64);
            for side in 0..2 {
                let (ru, rv) = if side == 0 { (g.up(u), g.up(v)) } else { (g.dn(u), g.dn(v)) };
                if ru.len() * rv.len() > 2048 {
                    c_uv = 0;
                    c_vu = 0;
                    break;
                }
                for eu in ru.clone() {
                    let (a, wa) = if side == 0 { (g.up_n[eu], g.up_w[eu]) } else { (g.dn_n[eu], g.dn_w[eu]) };
                    let pa = g.pos[a as usize];
                    for ev in rv.clone() {
                        let (b, wb) = if side == 0 { (g.up_n[ev], g.up_w[ev]) } else { (g.dn_n[ev], g.dn_w[ev]) };
                        let pb = g.pos[b as usize];
                        let w = wa as u64 * wb as u64;
                        if pa > pb {
                            c_uv += w;
                        } else if pa < pb {
                            c_vu += w;
                        }
                    }
                }
            }
            if c_vu < c_uv {
                g.ord.swap(k, k + 1);
                g.pos[u] = (k + 1 - rg.start) as u32;
                g.pos[v] = (k - rg.start) as u32;
                any = true;
            }
        }
    }
    any
}

fn sweep_budget(g: &G, p: &Params) -> usize {
    if p.sweeps > 0 {
        return p.sweeps;
    }
    let work = (g.n + g.up_n.len()).max(1);
    let (maxit, budget) = if p.fast { (4usize, 1_000_000usize) } else { (40usize, 1_000_000usize) };
    (budget / work).clamp(2, maxit)
}

fn order_plain(g: &mut G, p: &Params) {
    order_plain_lim(g, p, None);
}

fn order_plain_lim(g: &mut G, p: &Params, stall_lim: Option<usize>) {
    if g.nr < 2 {
        return;
    }
    let iters = sweep_budget(g, p);
    let mut prof = Prof::new();
    let (mut t_sweep, mut t_tr, mut t_cnt, mut done) = (0.0, 0.0, 0.0, 0);
    let (mut keys, mut slots, mut tmp, mut fen) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    if g.n > 1_000_000 && p.sweeps == 0 {
        for r in 1..g.nr {
            reorder_rank(g, r, true, &mut keys, &mut slots, &mut tmp);
        }
        for r in (0..g.nr - 1).rev() {
            reorder_rank(g, r, false, &mut keys, &mut slots, &mut tmp);
        }
        prof.mark("order(huge)");
        return;
    }
    let mut best = count_crossings(g, &mut fen);
    let mut best_ord = g.ord.clone();
    let mut stall = 0;
    let big = g.n > 10_000;
    for _ in 0..iters {
        if best == 0 {
            break;
        }
        done += 1;
        prof.mark("");
        for r in 1..g.nr {
            reorder_rank(g, r, true, &mut keys, &mut slots, &mut tmp);
        }
        for r in (0..g.nr - 1).rev() {
            reorder_rank(g, r, false, &mut keys, &mut slots, &mut tmp);
        }
        let t = prof.lap();
        t_sweep += t;
        if !p.fast {
            transpose(g, false);
        }
        t_tr += prof.lap();
        let c = count_crossings(g, &mut fen);
        t_cnt += prof.lap();
        if prof.0.is_some() {
            eprintln!("    iter {done}: crossings {c}");
        }
        if c < best {
            if big && (best - c) * 200 < best {
                stall += 1;
            } else {
                stall = 0;
            }
            best = c;
            best_ord.copy_from_slice(&g.ord);
        } else {
            stall += 1;
        }
        if stall >= stall_lim.unwrap_or(if big { 3 } else { 6 }) {
            break;
        }
    }
    if prof.0.is_some() {
        eprintln!("  order: items {} segs {} ranks {} | {done}/{iters} iters, sweeps {t_sweep:.1} ms, transpose {t_tr:.1} ms, count {t_cnt:.1} ms, best {best}", g.n, g.up_n.len(), g.nr);
    }
    g.ord.copy_from_slice(&best_ord);
    g.set_pos();
}

const CL_FLAG: u32 = 1 << 31;

struct HierScratch {
    stamp: Vec<u32>,
    epoch: u32,
    present: Vec<u32>,
    bsum: Vec<f32>,
    bpos: Vec<f32>,
    bcnt: Vec<u32>,
    entries: Vec<(u32, f32, u32, u32)>,
    glo: Vec<u32>,
    ghi: Vec<u32>,
    out: Vec<u32>,
    stack: Vec<(u32, u32)>,
    cl_keys: Vec<f32>,
    cl_ids: Vec<(f32, u32, usize)>,
    gcl: Vec<(u32, u32, u32)>,
}

fn cluster_pi(g: &G, cl: &[CInfo], pi: &mut [f32]) {
    let ncl = cl.len();
    let mut sum = vec![0f64; ncl];
    let mut cnt = vec![0u32; ncl];
    for r in 0..g.nr {
        let rg = g.rank_range(r);
        let len = rg.len() as f64;
        for k in g.rank_range(r) {
            let v = g.ord[k] as usize;
            let c = g.par[v];
            if c != NONE {
                sum[c as usize] += (g.pos[v] as f64 + 0.5) / len;
                cnt[c as usize] += 1;
            }
        }
    }
    for c in (0..ncl).rev() {
        let q = cl[c].parent;
        if q != NONE {
            sum[q as usize] += sum[c];
            cnt[q as usize] += cnt[c];
        }
    }
    for c in 0..ncl {
        pi[c] = if cnt[c] > 0 { (sum[c] / cnt[c] as f64) as f32 } else { 0.0 };
    }
}

fn hier_sort(g: &mut G, r: usize, key: &[f32], pi: &[f32], cl: &[CInfo], cdepth: &[u32], active: i32, sc: &mut HierScratch) {
    let ncl = cl.len();
    let depth = |c: u32| -> i32 { if c == NONE { -1 } else { cdepth[c as usize] as i32 } };
    let rg = g.rank_range(r);
    sc.epoch += 1;
    let epoch = sc.epoch;
    sc.present.clear();
    for k in rg.clone() {
        let mut c = g.par[g.ord[k] as usize];
        while c != NONE && sc.stamp[c as usize] != epoch {
            sc.stamp[c as usize] = epoch;
            sc.present.push(c);
            sc.bsum[c as usize] = 0.0;
            sc.bpos[c as usize] = 0.0;
            sc.bcnt[c as usize] = 0;
            c = cl[c as usize].parent;
        }
    }
    for k in rg.clone() {
        let v = g.ord[k] as usize;
        let c = g.par[v];
        if c != NONE {
            sc.bsum[c as usize] += key[v];
            sc.bpos[c as usize] += g.pos[v] as f32;
            sc.bcnt[c as usize] += 1;
        }
    }
    if sc.present.len() > 1 {
        sc.present.sort_unstable_by(|a, b| b.cmp(a));
        for i in 0..sc.present.len() {
            let c = sc.present[i] as usize;
            let q = cl[c].parent;
            if q != NONE {
                let q = q as usize;
                sc.bsum[q] += sc.bsum[c];
                sc.bpos[q] += sc.bpos[c];
                sc.bcnt[q] += sc.bcnt[c];
            }
        }
    }
    let slot = |c: u32| -> usize { if c == NONE { ncl } else { c as usize } };
    sc.ghi[ncl] = 0;
    sc.glo[ncl] = 0;
    for &c in &sc.present {
        sc.ghi[c as usize] = 0;
        sc.glo[c as usize] = 0;
    }
    for k in rg.clone() {
        sc.ghi[slot(g.par[g.ord[k] as usize])] += 1;
    }
    for &c in &sc.present {
        let q = slot(cl[c as usize].parent);
        sc.ghi[q] += 1;
        sc.glo[q] += 1;
    }
    sc.gcl.clear();
    let mut off = 0u32;
    {
        let mut place = |q: usize, sc: &mut HierScratch| {
            let cnt = sc.ghi[q];
            sc.gcl.push((q as u32, off, sc.glo[q]));
            sc.glo[q] = off;
            sc.ghi[q] = off;
            off += cnt;
        };
        if sc.ghi[ncl] > 0 {
            place(ncl, sc);
        }
        for i in 0..sc.present.len() {
            let c = sc.present[i] as usize;
            if sc.ghi[c] > 0 {
                place(c, sc);
            }
        }
    }
    let total = off as usize;
    sc.entries.clear();
    sc.entries.resize(total, (0, 0.0, 0, 0));
    for k in rg.clone() {
        let v = g.ord[k];
        let par = g.par[v as usize];
        let kv = if depth(par) == active { key[v as usize] } else { g.pos[v as usize] as f32 };
        let q = slot(par);
        sc.entries[sc.ghi[q] as usize] = (q as u32, kv, (k + ncl + 1) as u32, v);
        sc.ghi[q] += 1;
    }
    for i in 0..sc.present.len() {
        let c = sc.present[i];
        let qc = cl[c as usize].parent;
        let sum = if depth(qc) == active { sc.bsum[c as usize] } else { sc.bpos[c as usize] };
        let q = slot(qc);
        sc.entries[sc.ghi[q] as usize] = (q as u32, sum / sc.bcnt[c as usize] as f32, c, c | CL_FLAG);
        sc.ghi[q] += 1;
    }
    for gi in 0..sc.gcl.len() {
        let (q, lo, ncls) = sc.gcl[gi];
        let (i, j) = (lo as usize, sc.ghi[q as usize] as usize);
        let qd = if q as usize == ncl { -1 } else { cdepth[q as usize] as i32 };
        if ncls == 0 && qd != active {
            continue;
        }
        if ncls > 1 {
            sc.cl_keys.clear();
            sc.cl_ids.clear();
            for t in i..j {
                let e = sc.entries[t];
                if e.3 & CL_FLAG != 0 {
                    sc.cl_keys.push(e.1);
                    sc.cl_ids.push((pi[(e.3 & !CL_FLAG) as usize], e.3 & !CL_FLAG, t));
                }
            }
            sc.cl_keys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            sc.cl_ids.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
            for (k, &(_, _, t)) in sc.cl_ids.iter().enumerate() {
                sc.entries[t].1 = sc.cl_keys[k];
            }
        }
        sc.entries[i..j].sort_unstable_by_key(|e| ((e.1.to_bits() as u64) << 32) | e.2 as u64);
    }
    sc.out.clear();
    sc.stack.clear();
    if sc.gcl.first().is_some_and(|&(q, _, _)| q as usize == ncl) {
        sc.stack.push((sc.glo[ncl], sc.ghi[ncl]));
    }
    while let Some(top) = sc.stack.last_mut() {
        if top.0 >= top.1 {
            sc.stack.pop();
            continue;
        }
        let e = sc.entries[top.0 as usize];
        top.0 += 1;
        if e.3 & CL_FLAG == 0 {
            sc.out.push(e.3);
        } else {
            let c = (e.3 & !CL_FLAG) as usize;
            sc.stack.push((sc.glo[c], sc.ghi[c]));
        }
    }
    debug_assert_eq!(sc.out.len(), rg.len());
    for (t, &v) in sc.out.iter().enumerate() {
        g.ord[rg.start + t] = v;
        g.pos[v as usize] = t as u32;
    }
}

fn order_hier(g: &mut G, p: &Params, cl: &[CInfo], cdepth: &[u32]) {
    let ncl = cl.len();
    let mut sc = HierScratch {
        stamp: vec![0; ncl],
        epoch: 0,
        present: Vec::new(),
        bsum: vec![0.0; ncl],
        bpos: vec![0.0; ncl],
        bcnt: vec![0; ncl],
        entries: Vec::new(),
        glo: vec![0; ncl + 1],
        ghi: vec![0; ncl + 1],
        out: Vec::new(),
        stack: Vec::new(),
        cl_keys: Vec::new(),
        cl_ids: Vec::new(),
        gcl: Vec::new(),
    };
    let mut pi = vec![0f32; ncl];
    let mut key = vec![0f32; g.n];
    let mut anc = vec![NONE; g.n];
    let mut nk = vec![0f32; g.n];
    let mut fen = Vec::new();
    let maxd = cdepth.iter().copied().max().unwrap_or(0) as i32;
    let rank_len: Vec<f64> = (0..g.nr).map(|r| g.rank_range(r).len() as f64).collect();
    let iters = sweep_budget(g, p).min(if p.fast { 2 } else { 5 });
    const ROOT: u32 = NONE - 1;
    let mut prof = Prof::new();
    let flat_lim = Some(2);
    let work = g.n + g.up_n.len();
    let flat_sweeps = if work > 150_000 { 1 } else if work > 60_000 { 2 } else { 4 };
    order_plain_lim(g, &Params { sweeps: if p.sweeps > 0 { p.sweeps } else { flat_sweeps }, ..p.clone() }, flat_lim);
    prof.mark("hier: flat order");
    cluster_pi(g, cl, &mut pi);
    for r in 0..g.nr {
        for k in g.rank_range(r) {
            let v = g.ord[k] as usize;
            key[v] = g.pos[v] as f32;
        }
        hier_sort(g, r, &key, &pi, cl, cdepth, i32::MIN, &mut sc);
    }
    if g.nr < 2 {
        return;
    }
    prof.mark("hier: enforce");
    let mut best = count_crossings(g, &mut fen);
    let mut best_ord = g.ord.clone();
    for active in (-1..=maxd).rev() {
        for v in 0..g.n {
            let mut c = g.par[v];
            let mut d = if c == NONE { -1 } else { cdepth[c as usize] as i32 };
            if d < active {
                anc[v] = NONE;
                continue;
            }
            while d > active {
                c = cl[c as usize].parent;
                d -= 1;
            }
            anc[v] = if active < 0 { ROOT } else { c };
        }
        let mut rank_live = vec![false; g.nr];
        for v in 0..g.n {
            if anc[v] != NONE {
                rank_live[g.rank[v] as usize] = true;
            }
        }
        g.ord.copy_from_slice(&best_ord);
        g.set_pos();
        prof.mark("hier: anc");
        let mut stall = 0;
        let lim: u32 = 1;
        for _ in 0..iters {
            cluster_pi(g, cl, &mut pi);
            {
                let mut sum = vec![0f64; ncl];
                let mut cnt = vec![0u32; ncl];
                for v in 0..g.n {
                    let pv = g.par[v];
                    if anc[v] == NONE || pv == NONE || cdepth[pv as usize] as i32 <= active {
                        continue;
                    }
                    let (mut s, mut w) = (0f64, 0f64);
                    for side in 0..2 {
                        let range = if side == 0 { g.up(v) } else { g.dn(v) };
                        for e in range {
                            let (nb, sw_) = if side == 0 { (g.up_n[e], g.up_w[e]) } else { (g.dn_n[e], g.dn_w[e]) };
                            if anc[nb as usize] != anc[v] {
                                continue;
                            }
                            let len = rank_len[g.rank[nb as usize] as usize];
                            let wt = sw_ as f64;
                            s += (g.pos[nb as usize] as f64 + 0.5) / len * wt;
                            w += wt;
                        }
                    }
                    nk[v] = if w > 0.0 { (s / w) as f32 } else { ((g.pos[v] as f64 + 0.5) / rank_len[g.rank[v] as usize]) as f32 };
                    let mut c = g.par[v];
                    while c != NONE && cdepth[c as usize] as i32 > active {
                        sum[c as usize] += nk[v] as f64;
                        cnt[c as usize] += 1;
                        c = cl[c as usize].parent;
                    }
                }
                for c in 0..ncl {
                    if cdepth[c] as i32 == active + 1 && cnt[c] > 0 {
                        pi[c] = (sum[c] / cnt[c] as f64) as f32;
                    }
                }
            }
            prof.mark("hier: pi");
            for dir in 0..2 {
                let up = dir == 0;
                let ranks: Vec<usize> = if up { (1..g.nr).collect() } else { (0..g.nr - 1).rev().collect() };
                for r in ranks {
                    if !rank_live[r] {
                        continue;
                    }
                    for k in g.rank_range(r) {
                        let v = g.ord[k] as usize;
                        let range = if up { g.up(v) } else { g.dn(v) };
                        let (mut s, mut ws) = (0f32, 0f32);
                        if anc[v] != NONE {
                            for e in range {
                                let (nb, sw_) = if up { (g.up_n[e], g.up_w[e]) } else { (g.dn_n[e], g.dn_w[e]) };
                                if anc[nb as usize] != anc[v] {
                                    continue;
                                }
                                let w = sw_ as f32;
                                s += g.pos[nb as usize] as f32 * w;
                                ws += w;
                            }
                        }
                        key[v] = if ws > 0.0 { s / ws } else { g.pos[v] as f32 };
                    }
                    hier_sort(g, r, &key, &pi, cl, cdepth, active, &mut sc);
                }
            }
            prof.mark("hier: sweeps");
            if !p.fast {
                transpose(g, true);
            }
            prof.mark("hier: transpose");
            let c = count_crossings(g, &mut fen);
            prof.mark("hier: count");
            let gain_small = c >= best || (best - c) * 200 < best;
            if c < best {
                best = c;
                best_ord.copy_from_slice(&g.ord);
            }
            if gain_small {
                stall += 1;
            } else {
                stall = 0;
            }
            if stall >= lim {
                break;
            }
        }
    }
    if Prof::new().0.is_some() {
        eprintln!("  hier: final weighted crossings {best}");
    }
    g.ord.copy_from_slice(&best_ord);
    g.set_pos();
}

fn bk_variant(g: &G, sep_after: &[f32], marked: &[bool], down: bool, mirror: bool) -> Vec<f32> {
    let (ni, nr) = (g.n, g.nr);
    let mut prof = Prof::new();
    let mut root: Vec<u32> = (0..ni as u32).collect();
    let mut align: Vec<u32> = root.clone();
    let mut cand: Vec<(u32, u32, u32)> = Vec::new();
    for ri in 0..nr {
        let r = if down { ri } else { nr - 1 - ri };
        let rb = g.rank_range(r);
        let len = rb.len();
        let mut rr: i64 = -1;
        for kv in 0..len {
            let a = if mirror { len - 1 - kv } else { kv };
            let v = g.ord[rb.start + a] as usize;
            let range = if down { g.up(v) } else { g.dn(v) };
            if range.is_empty() {
                continue;
            }
            if range.len() == 1 {
                let e = range.start;
                let (u, sg) = if down { (g.up_n[e], g.up_g[e]) } else { (g.dn_n[e], g.dn_g[e]) };
                let ulen = g.rank_range(g.rank[u as usize] as usize).len() as u32;
                let pu = g.pos[u as usize];
                let vp = if mirror { ulen - 1 - pu } else { pu };
                if align[v] == v as u32 && !marked[sg as usize] && rr < vp as i64 {
                    align[u as usize] = v as u32;
                    root[v] = root[u as usize];
                    align[v] = root[v];
                    rr = vp as i64;
                }
                continue;
            }
            cand.clear();
            for e in range {
                let (u, sg) = if down { (g.up_n[e], g.up_g[e]) } else { (g.dn_n[e], g.dn_g[e]) };
                let ulen = g.rank_range(g.rank[u as usize] as usize).len() as u32;
                let pu = g.pos[u as usize];
                cand.push((if mirror { ulen - 1 - pu } else { pu }, u, sg));
            }
            if cand.len() > 1 {
                cand.sort_unstable();
            }
            let d = cand.len();
            let (m0, m1) = ((d - 1) / 2, d / 2);
            for step in 0..2 {
                if step == 1 && m1 == m0 {
                    break;
                }
                let mi = if step == 0 { m0 } else { m1 };
                if align[v] == v as u32 {
                    let (vp, u, sg) = cand[mi];
                    if !marked[sg as usize] && rr < vp as i64 {
                        align[u as usize] = v as u32;
                        root[v] = root[u as usize];
                        align[v] = root[v];
                        rr = vp as i64;
                    }
                }
            }
        }
    }
    prof.mark("  bk align");
    let mut bf: Vec<u32> = Vec::with_capacity(ni);
    let mut bt: Vec<u32> = Vec::with_capacity(ni);
    let mut bw: Vec<f32> = Vec::with_capacity(ni);
    for r in 0..nr {
        let rb = g.rank_range(r);
        let len = rb.len();
        for kv in 1..len {
            let (ap, ac, si) = if mirror { (len - kv, len - kv - 1, len - kv - 1) } else { (kv - 1, kv, kv - 1) };
            let (vp, vc) = (g.ord[rb.start + ap] as usize, g.ord[rb.start + ac] as usize);
            let (ru, rv) = (root[vp], root[vc]);
            if ru != rv {
                bf.push(ru);
                bt.push(rv);
                bw.push(sep_after[rb.start + si]);
            }
        }
    }
    let ne = bf.len();
    let mut bs = vec![0u32; ni + 1];
    let mut indeg = vec![0u32; ni];
    for e in 0..ne {
        bs[bf[e] as usize + 1] += 1;
        indeg[bt[e] as usize] += 1;
    }
    prefix(&mut bs);
    let mut ot = vec![0u32; ne];
    let mut ow = vec![0f32; ne];
    {
        let mut fill = bs.clone();
        for e in 0..ne {
            let f = bf[e] as usize;
            ot[fill[f] as usize] = bt[e];
            ow[fill[f] as usize] = bw[e];
            fill[f] += 1;
        }
    }
    let mut xs = vec![0f32; ni];
    let mut queue: Vec<u32> = Vec::new();
    for v in 0..ni {
        if root[v] == v as u32 && indeg[v] == 0 {
            queue.push(v as u32);
        }
    }
    let mut head = 0;
    while head < queue.len() {
        let u = queue[head] as usize;
        head += 1;
        for e in bs[u] as usize..bs[u + 1] as usize {
            let v = ot[e] as usize;
            let cand_x = xs[u] + ow[e];
            if cand_x > xs[v] {
                xs[v] = cand_x;
            }
            indeg[v] -= 1;
            if indeg[v] == 0 {
                queue.push(v as u32);
            }
        }
    }
    prof.mark("  bk compact");
    (0..ni).map(|v| if mirror { -xs[root[v] as usize] } else { xs[root[v] as usize] }).collect()
}

fn brandes_koepf(g: &G, sep_after: &[f32], p: &Params) -> Vec<f32> {
    let (ni, nr) = (g.n, g.nr);
    let mut prof = Prof::new();
    let mut marked = vec![false; g.ns];
    for r in 0..nr.saturating_sub(1) {
        let (ub, lb) = (g.rank_range(r), g.rank_range(r + 1));
        let (ulen, llen) = (ub.len(), lb.len());
        if ulen == 0 || llen == 0 {
            continue;
        }
        let (mut k0, mut l) = (0usize, 0usize);
        for l1 in 0..llen {
            let v = g.ord[lb.start + l1] as usize;
            let mut inner = None;
            if g.kind[v] != 0 {
                let up = g.up(v);
                if up.len() == 1 {
                    let u = g.up_n[up.start] as usize;
                    if g.kind[u] != 0 {
                        inner = Some(g.pos[u] as usize);
                    }
                }
            }
            if l1 == llen - 1 || inner.is_some() {
                let k1 = inner.unwrap_or(ulen - 1);
                while l <= l1 {
                    let w = g.ord[lb.start + l] as usize;
                    for e in g.up(w) {
                        let k = g.pos[g.up_n[e] as usize] as usize;
                        if k < k0 || k > k1 {
                            marked[g.up_g[e] as usize] = true;
                        }
                    }
                    l += 1;
                }
                k0 = k1;
            }
        }
    }
    prof.mark("BK conflicts");
    let variants: &[(bool, bool)] = if p.fast || (ni > 1_000_000 && p.sweeps == 0) { &[(true, false), (true, true)] } else { &[(true, false), (true, true), (false, false), (false, true)] };
    let xs: Vec<Vec<f32>> = if ni >= 40_000 && p.threads != 1 {
        crate::par::scope(|sc| {
            let hs: Vec<_> = variants
                .iter()
                .map(|&(d, m)| {
                    let marked = &marked;
                    sc.spawn(move || bk_variant(g, sep_after, marked, d, m))
                })
                .collect();
            hs.into_iter().map(|h| h.join().expect("bk thread")).collect()
        })
    } else {
        variants.iter().map(|&(d, m)| bk_variant(g, sep_after, &marked, d, m)).collect()
    };
    prof.mark("BK variants");
    let ext: Vec<(f32, f32)> = xs
        .iter()
        .map(|x| {
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for i in 0..ni {
                lo = lo.min(x[i] - g.w[i] * 0.5);
                hi = hi.max(x[i] + g.w[i] * 0.5);
            }
            (lo, hi)
        })
        .collect();
    let mut s = 0;
    for k in 1..xs.len() {
        if ext[k].1 - ext[k].0 < ext[s].1 - ext[s].0 {
            s = k;
        }
    }
    let shifts: Vec<f32> = variants.iter().enumerate().map(|(k, &(_, m))| if m { ext[s].1 - ext[k].1 } else { ext[s].0 - ext[k].0 }).collect();
    (0..ni)
        .map(|i| {
            if xs.len() == 4 {
                let mut c = [xs[0][i] + shifts[0], xs[1][i] + shifts[1], xs[2][i] + shifts[2], xs[3][i] + shifts[3]];
                c.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                (c[1] + c[2]) * 0.5
            } else {
                (xs[0][i] + shifts[0] + xs[1][i] + shifts[1]) * 0.5
            }
        })
        .collect()
}

fn cluster_fix(g: &G, cl: &[CInfo], cdepth: &[u32], p: &Params, refine: bool, x: &mut [f32], lr: &mut [(f32, f32)]) {
    let (ni, ncl) = (g.n, cl.len());
    let nv = ni + 2 * ncl;
    let lv = |c: usize| (ni + 2 * c) as u32;
    let rv = |c: usize| (ni + 2 * c + 1) as u32;
    let mut ce: Vec<(u32, u32, f32)> = Vec::with_capacity(3 * ni + 3 * ncl);
    for i in 0..ni {
        let c = g.par[i];
        if c != NONE {
            let c = c as usize;
            ce.push((lv(c), i as u32, cl[c].xlo + g.w[i] * 0.5));
            ce.push((i as u32, rv(c), g.w[i] * 0.5 + cl[c].xhi));
        }
    }
    for c in 0..ncl {
        let q = cl[c].parent;
        if q != NONE {
            ce.push((lv(q as usize), lv(c), cl[q as usize].xlo));
            ce.push((rv(c), rv(q as usize), cl[q as usize].xhi));
        }
        ce.push((lv(c), rv(c), cl[c].min_w));
    }
    let depth = |c: u32| -> i32 { if c == NONE { -1 } else { cdepth[c as usize] as i32 } };
    for r in 0..g.nr {
        let rg = g.rank_range(r);
        for k in rg.start..rg.end.saturating_sub(1) {
            let (a, b) = (g.ord[k] as usize, g.ord[k + 1] as usize);
            let ga = if g.kind[a] == 0 { p.node_gap } else { p.edge_gap };
            let gb = if g.kind[b] == 0 { p.node_gap } else { p.edge_gap };
            let gap = (ga + gb) * 0.5;
            let (mut pa, mut pb) = (g.par[a], g.par[b]);
            let (mut ea, mut eb) = (a as u32, b as u32);
            let (mut ac, mut bc) = (false, false);
            while pa != pb {
                if depth(pa) >= depth(pb) {
                    ea = pa;
                    ac = true;
                    pa = cl[pa as usize].parent;
                } else {
                    eb = pb;
                    bc = true;
                    pb = cl[pb as usize].parent;
                }
            }
            let (fv, fo) = if ac { (rv(ea as usize), 0.0) } else { (ea, g.w[ea as usize] * 0.5) };
            let (tv, to) = if bc { (lv(eb as usize), 0.0) } else { (eb, g.w[eb as usize] * 0.5) };
            ce.push((fv, tv, fo + gap + to));
        }
    }
    let ne = ce.len();
    let mut is_ = vec![0u32; nv + 1];
    for &(_, t, _) in &ce {
        is_[t as usize + 1] += 1;
    }
    prefix(&mut is_);
    let mut ic = vec![0u32; ne];
    let mut cl_ = vec![0u32; ne];
    let mut cr_ = vec![0u32; ne];
    let mut cg_ = vec![0f32; ne];
    {
        let mut fill = is_.clone();
        for (k, &(f, t, s)) in ce.iter().enumerate() {
            ic[fill[t as usize] as usize] = k as u32;
            fill[t as usize] += 1;
            cl_[k] = f;
            cr_[k] = t;
            cg_[k] = s;
        }
    }
    let mut cs = vec![0u32; nv + 1];
    let mut indeg = vec![0u32; nv];
    for &(f, t, _) in &ce {
        cs[f as usize + 1] += 1;
        indeg[t as usize] += 1;
    }
    prefix(&mut cs);
    let mut ot = vec![0u32; ne];
    let mut ow = vec![0f32; ne];
    {
        let mut fill = cs.clone();
        for &(f, t, s) in &ce {
            ot[fill[f as usize] as usize] = t;
            ow[fill[f as usize] as usize] = s;
            fill[f as usize] += 1;
        }
    }
    drop(ce);

    let mut v0 = vec![0f32; nv];
    v0[..ni].copy_from_slice(&x[..ni]);
    let mut tmin = vec![f32::INFINITY; ncl];
    let mut tmax = vec![f32::NEG_INFINITY; ncl];
    for i in 0..ni {
        let c = g.par[i];
        if c != NONE {
            tmin[c as usize] = tmin[c as usize].min(x[i] - g.w[i] * 0.5);
            tmax[c as usize] = tmax[c as usize].max(x[i] + g.w[i] * 0.5);
        }
    }
    for c in (0..ncl).rev() {
        let l = if tmin[c].is_finite() { tmin[c] - cl[c].xlo } else { 0.0 };
        let r = if tmax[c].is_finite() { (tmax[c] + cl[c].xhi).max(l + cl[c].min_w) } else { l + cl[c].min_w };
        v0[lv(c) as usize] = l;
        v0[rv(c) as usize] = r;
        let q = cl[c].parent;
        if q != NONE {
            tmin[q as usize] = tmin[q as usize].min(l);
            tmax[q as usize] = tmax[q as usize].max(r);
        }
    }

    let mut topo: Vec<u32> = Vec::with_capacity(nv);
    for v in 0..nv {
        if indeg[v] == 0 {
            topo.push(v as u32);
        }
    }
    let mut head = 0;
    while head < topo.len() {
        let u = topo[head] as usize;
        head += 1;
        for e in cs[u] as usize..cs[u + 1] as usize {
            let v = ot[e] as usize;
            indeg[v] -= 1;
            if indeg[v] == 0 {
                topo.push(v as u32);
            }
        }
    }
    let solved = topo.len() == nv;
    let xf: Vec<f32> = if solved {
        let mut xr = v0.clone();
        for &u in &topo {
            let u = u as usize;
            for e in cs[u] as usize..cs[u + 1] as usize {
                let v = ot[e] as usize;
                let c = xr[u] + ow[e];
                if c > xr[v] {
                    xr[v] = c;
                }
            }
        }
        let mut xl = v0.clone();
        for &u in topo.iter().rev() {
            let u = u as usize;
            for e in cs[u] as usize..cs[u + 1] as usize {
                let c = xl[ot[e] as usize] - ow[e];
                if c < xl[u] {
                    xl[u] = c;
                }
            }
        }
        let mut xf: Vec<f32> = (0..nv).map(|i| (xr[i] + xl[i]) * 0.5).collect();
        if refine {
            let cons = Cons { is_: &is_, ic: &ic, l: &cl_, r: &cr_, gap: &cg_ };
            refine_hier(g, cl, cdepth, &cons, p.fast, &mut xf);
        }
        xf
    } else {
        v0
    };
    x[..ni].copy_from_slice(&xf[..ni]);

    tmin.iter_mut().for_each(|v| *v = f32::INFINITY);
    tmax.iter_mut().for_each(|v| *v = f32::NEG_INFINITY);
    for i in 0..ni {
        let c = g.par[i];
        if c != NONE {
            tmin[c as usize] = tmin[c as usize].min(xf[i] - g.w[i] * 0.5);
            tmax[c as usize] = tmax[c as usize].max(xf[i] + g.w[i] * 0.5);
        }
    }
    for c in (0..ncl).rev() {
        let mut l = if tmin[c].is_finite() { tmin[c] - cl[c].xlo } else { xf[lv(c) as usize] };
        let mut r = if tmax[c].is_finite() { tmax[c] + cl[c].xhi } else { xf[rv(c) as usize] };
        let need = cl[c].min_w;
        if r - l < need {
            let extra = need - (r - l);
            let (lo, hi) = if solved { (xf[lv(c) as usize], xf[rv(c) as usize] - need) } else { (f32::NEG_INFINITY, f32::INFINITY) };
            l = (l - extra * 0.5).min(hi).max(lo);
            r = l + need;
        }
        lr[c] = (l, r);
        let q = cl[c].parent;
        if q != NONE {
            tmin[q as usize] = tmin[q as usize].min(l);
            tmax[q as usize] = tmax[q as usize].max(r);
        }
    }
}

struct Cons<'a> {
    is_: &'a [u32],
    ic: &'a [u32],
    l: &'a [u32],
    r: &'a [u32],
    gap: &'a [f32],
}

#[derive(Clone, Copy, PartialEq)]
struct HeapC(f32, u32);
impl Eq for HeapC {}
impl PartialOrd for HeapC {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for HeapC {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}

struct Vpsc {
    blk: Vec<u32>,
    off: Vec<f32>,
    pos: Vec<f32>,
    wsum: Vec<f32>,
    wd: Vec<f32>,
    mem: Vec<Vec<u32>>,
    heap: Vec<std::collections::BinaryHeap<HeapC>>,
}

impl Vpsc {
    fn new(nv: usize) -> Vpsc {
        Vpsc {
            blk: vec![0; nv],
            off: vec![0.0; nv],
            pos: vec![0.0; nv],
            wsum: vec![0.0; nv],
            wd: vec![0.0; nv],
            mem: vec![Vec::new(); nv],
            heap: (0..nv).map(|_| std::collections::BinaryHeap::new()).collect(),
        }
    }
    #[inline]
    fn x(&self, v: u32) -> f32 {
        self.pos[self.blk[v as usize] as usize] + self.off[v as usize]
    }
    #[inline]
    fn slack(&self, c: &Cons, k: u32) -> f32 {
        let k = k as usize;
        self.x(c.r[k]) - self.x(c.l[k]) - c.gap[k]
    }
    fn solve(&mut self, c: &Cons, topo: &[u32], d: &[f32], w: &[f32], out: &mut [f32]) {
        if (0..c.l.len()).all(|k| d[c.r[k] as usize] - d[c.l[k] as usize] >= c.gap[k] - 1e-3) {
            out[..d.len()].copy_from_slice(d);
            return;
        }
        for &v in topo {
            let vi = v as usize;
            self.blk[vi] = v;
            self.off[vi] = 0.0;
            self.pos[vi] = d[vi];
            self.wsum[vi] = w[vi];
            self.wd[vi] = w[vi] * d[vi];
            self.mem[vi].clear();
            self.mem[vi].push(v);
            self.heap[vi].clear();
            for &k in &c.ic[c.is_[vi] as usize..c.is_[vi + 1] as usize] {
                let s = self.slack(c, k);
                self.heap[vi].push(HeapC(s, k));
            }
            let mut b = vi;
            loop {
                let mut found = None;
                while let Some(&HeapC(s0, k)) = self.heap[b].peek() {
                    let ku = k as usize;
                    if self.blk[c.l[ku] as usize] as usize == b {
                        self.heap[b].pop();
                        continue;
                    }
                    let s = self.slack(c, k);
                    if (s - s0).abs() > 1e-3 {
                        self.heap[b].pop();
                        self.heap[b].push(HeapC(s, k));
                        continue;
                    }
                    found = Some((s, k));
                    break;
                }
                let Some((s, k)) = found else { break };
                if s >= -1e-3 {
                    break;
                }
                let ku = k as usize;
                let a = self.blk[c.l[ku] as usize] as usize;
                let (lv, rv) = (c.l[ku] as usize, c.r[ku] as usize);
                let (keep, gone, shift) = if self.mem[a].len() > self.mem[b].len() {
                    (a, b, self.off[lv] + c.gap[ku] - self.off[rv])
                } else {
                    (b, a, self.off[rv] - c.gap[ku] - self.off[lv])
                };
                let moved = std::mem::take(&mut self.mem[gone]);
                for &m in &moved {
                    let mi = m as usize;
                    self.off[mi] += shift;
                    self.blk[mi] = keep as u32;
                    self.wsum[keep] += w[mi];
                    self.wd[keep] += w[mi] * (d[mi] - self.off[mi]);
                }
                self.mem[keep].extend_from_slice(&moved);
                self.mem[gone] = moved;
                self.mem[gone].clear();
                let gh = std::mem::take(&mut self.heap[gone]);
                if self.heap[keep].len() < gh.len() {
                    let mut gh = gh;
                    gh.extend(self.heap[keep].drain());
                    self.heap[keep] = gh;
                } else {
                    self.heap[keep].extend(gh);
                }
                self.pos[keep] = self.wd[keep] / self.wsum[keep];
                b = keep;
            }
        }
        for &v in topo {
            let vi = v as usize;
            let mut xv = self.x(v);
            for &k in &c.ic[c.is_[vi] as usize..c.is_[vi + 1] as usize] {
                let k = k as usize;
                xv = xv.max(out[c.l[k] as usize] + c.gap[k]);
            }
            out[vi] = xv;
        }
    }
}

fn refine_hier(g: &G, cl: &[CInfo], cdepth: &[u32], c: &Cons, fast: bool, x: &mut [f32]) {
    let (ni, ncl) = (g.n, cl.len());
    let root = ncl;
    let lvl = |p: u32| if p == NONE { root } else { p as usize };
    let owner = |v: usize| -> usize { if v < ni { lvl(g.par[v]) } else { lvl(cl[(v - ni) / 2].parent) } };
    let ent_of = |v: usize| -> u32 { if v < ni { v as u32 } else { (ni + (v - ni) / 2) as u32 } };
    let ne = c.l.len();
    let mut cks = vec![0u32; ncl + 2];
    let cl_of = |k: usize| -> Option<usize> {
        let (f, t) = (c.l[k] as usize, c.r[k] as usize);
        let o = owner(f);
        if o == owner(t) && ent_of(f) != ent_of(t) { Some(o) } else { None }
    };
    for k in 0..ne {
        if let Some(o) = cl_of(k) {
            cks[o + 1] += 1;
        }
    }
    prefix(&mut cks);
    let mut ckl = vec![0u32; cks[ncl + 1] as usize];
    {
        let mut fill = cks.clone();
        for k in 0..ne {
            if let Some(o) = cl_of(k) {
                ckl[fill[o] as usize] = k as u32;
                fill[o] += 1;
            }
        }
    }
    let mut segs: Vec<(u32, u32, f32, u32)> = Vec::new();
    for u in 0..ni {
        for e in g.dn(u) {
            let v = g.dn_n[e] as usize;
            let l = if ncl == 0 { root } else { lvl(lca(cl, cdepth, g.par[u], g.par[v])) };
            segs.push((u as u32, v as u32, g.dn_w[e] as f32, l as u32));
        }
    }
    segs.sort_unstable_by_key(|s| s.3);
    let mut sgs = vec![0u32; ncl + 2];
    for s in &segs {
        sgs[s.3 as usize + 1] += 1;
    }
    prefix(&mut sgs);
    let mut es = vec![0u32; ncl + 2];
    for i in 0..ni {
        es[lvl(g.par[i]) + 1] += 1;
    }
    for k in 0..ncl {
        es[lvl(cl[k].parent) + 1] += 1;
    }
    prefix(&mut es);
    let mut el = vec![0u32; es[ncl + 1] as usize];
    {
        let mut fill = es.clone();
        for i in 0..ni {
            let o = lvl(g.par[i]);
            el[fill[o] as usize] = i as u32;
            fill[o] += 1;
        }
        for k in 0..ncl {
            let o = lvl(cl[k].parent);
            el[fill[o] as usize] = (ni + k) as u32;
            fill[o] += 1;
        }
    }
    let nent = ni + ncl;
    let mut top: Vec<u32> = (0..ni).map(|i| i as u32).collect();
    let mut rel = vec![0f32; ni];
    let mut xref: Vec<f32> = (0..nent).map(|e| if e < ni { x[e] } else { x[ni + 2 * (e - ni)] }).collect();
    let mut cw = vec![0f32; ncl];
    let mut brel = vec![(0f32, 0f32); ncl];
    let mut btop: Vec<u32> = (0..ncl).map(|k| (ni + k) as u32).collect();
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); nent];
    let mut cmembers: Vec<Vec<u32>> = vec![Vec::new(); ncl];

    let mut loc = vec![u32::MAX; nent];
    let mut vp = Vpsc::new(es.windows(2).map(|w| (w[1] - w[0]) as usize).max().unwrap_or(0).max(1));
    let (mut d, mut w, mut nx, mut cur, mut prev, mut y) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut lp: Vec<(u32, u32, f32, f32)> = Vec::new();
    let mut half: Vec<f32> = Vec::new();
    let tol = 0.25f32;
    let gam = 0.1f32;
    let (mut lis, mut lic, mut ll, mut lr, mut lg, mut indeg, mut topo) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut los, mut lot): (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new());
    let beta = 0.05f32;
    let lam = 0.15f32;
    let order: Vec<usize> = (0..ncl).rev().chain(std::iter::once(root)).collect();
    for &lv_ in &order {
        let ents = &el[es[lv_] as usize..es[lv_ + 1] as usize];
        let k = ents.len();
        if k == 0 {
            if lv_ < ncl {
                cw[lv_] = cl[lv_].min_w;
            }
            continue;
        }
        for (j, &e) in ents.iter().enumerate() {
            loc[e as usize] = j as u32;
        }
        let at = |v: usize, top: &[u32], rel: &[f32], btop: &[u32], brel: &[(f32, f32)], cw: &[f32]| -> (u32, f32) {
            if v < ni {
                (top[v], rel[v])
            } else {
                let kk = (v - ni) / 2;
                let right = (v - ni) % 2 == 1;
                let b = btop[kk];
                let (l, r) = if b as usize == ni + kk { (0.0, cw[kk]) } else { brel[kk] };
                (b, if right { r } else { l })
            }
        };
        ll.clear();
        lr.clear();
        lg.clear();
        for &kk in &ckl[cks[lv_] as usize..cks[lv_ + 1] as usize] {
            let kk = kk as usize;
            let (ef, of) = at(c.l[kk] as usize, &top, &rel, &btop, &brel, &cw);
            let (et, ot) = at(c.r[kk] as usize, &top, &rel, &btop, &brel, &cw);
            let (lf, lt) = (loc[ef as usize], loc[et as usize]);
            if lf == u32::MAX || lt == u32::MAX || lf == lt {
                continue;
            }
            ll.push(lf);
            lr.push(lt);
            lg.push(c.gap[kk] + of - ot);
        }
        let nc = ll.len();
        lis.clear();
        lis.resize(k + 1, 0u32);
        for &t in &lr {
            lis[t as usize + 1] += 1;
        }
        prefix(&mut lis);
        lic.clear();
        lic.resize(nc, 0u32);
        {
            let mut fill = lis.clone();
            for j in 0..nc {
                lic[fill[lr[j] as usize] as usize] = j as u32;
                fill[lr[j] as usize] += 1;
            }
        }
        indeg.clear();
        indeg.resize(k, 0u32);
        for &t in &lr {
            indeg[t as usize] += 1;
        }
        los.clear();
        los.resize(k + 1, 0u32);
        for &f in &ll {
            los[f as usize + 1] += 1;
        }
        prefix(&mut los);
        lot.clear();
        lot.resize(nc, 0u32);
        {
            let mut fill = los.clone();
            for j in 0..nc {
                lot[fill[ll[j] as usize] as usize] = lr[j];
                fill[ll[j] as usize] += 1;
            }
        }
        topo.clear();
        for v in 0..k {
            if indeg[v] == 0 {
                topo.push(v as u32);
            }
        }
        let mut h = 0;
        while h < topo.len() {
            let u = topo[h] as usize;
            h += 1;
            for &v in &lot[los[u] as usize..los[u + 1] as usize] {
                indeg[v as usize] -= 1;
                if indeg[v as usize] == 0 {
                    topo.push(v);
                }
            }
        }
        if topo.len() == k {
            let lc = Cons { is_: &lis, ic: &lic, l: &ll, r: &lr, gap: &lg };
            cur.clear();
            cur.extend(ents.iter().map(|&e| xref[e as usize]));
            d.resize(k, 0.0);
            w.resize(k, 0.0);
            nx.resize(k, 0.0);
            let lsegs = &segs[sgs[lv_] as usize..sgs[lv_ + 1] as usize];
            lp.clear();
            for &(u, v, ww, _) in lsegs {
                let port = |e: u32, r: f32| -> f32 {
                    let e = e as usize;
                    if e < ni { r } else { let m = cw[e - ni] * 0.5; m + lam * (r - m) }
                };
                let (eu, ev) = (top[u as usize], top[v as usize]);
                let (ju, jv) = (loc[eu as usize], loc[ev as usize]);
                if ju == jv || ju == u32::MAX || jv == u32::MAX {
                    continue;
                }
                let (ru, rv) = (port(eu, rel[u as usize]), port(ev, rel[v as usize]));
                lp.push((ju, jv, ru - rv, ww));
            }
            let iters = if fast || k > 20_000 { 8 } else if k > 2_000 { 30 } else { 60 };
            prev.clear();
            prev.extend_from_slice(&cur);
            y.clear();
            y.extend_from_slice(&cur);
            let mut t = 1f32;
            half.clear();
            half.extend(ents.iter().map(|&e| { let e = e as usize; if e < ni { 0.0 } else { cw[e - ni] * 0.5 } }));
            for _ in 0..iters {
                let mut ctr = 0f32;
                for j in 0..k {
                    ctr += y[j] + half[j];
                }
                ctr /= k as f32;
                for j in 0..k {
                    d[j] = beta * y[j] + gam * (ctr - half[j]);
                    w[j] = beta + gam;
                }
                for &(ju, jv, off, ww) in &lp {
                    let (ju, jv) = (ju as usize, jv as usize);
                    d[ju] += ww * (y[jv] - off);
                    w[ju] += ww;
                    d[jv] += ww * (y[ju] + off);
                    w[jv] += ww;
                }
                for j in 0..k {
                    d[j] = 0.5 * (y[j] + d[j] / w[j]);
                }
                vp.solve(&lc, &topo, &d, &w, &mut nx);
                let (mut delta, mut dot) = (0f32, 0f32);
                for j in 0..k {
                    delta = delta.max((nx[j] - cur[j]).abs());
                    dot += (y[j] - nx[j]) * (nx[j] - cur[j]);
                }
                let tn = (1.0 + (1.0 + 4.0 * t * t).sqrt()) * 0.5;
                let mut mom = (t - 1.0) / tn;
                t = tn;
                if dot > 0.0 {
                    t = 1.0;
                    mom = 0.0;
                }
                std::mem::swap(&mut prev, &mut cur);
                std::mem::swap(&mut cur, &mut nx);
                for j in 0..k {
                    y[j] = cur[j] + mom * (cur[j] - prev[j]);
                }
                if delta < tol {
                    break;
                }
            }
            for (j, &e) in ents.iter().enumerate() {
                xref[e as usize] = cur[j];
            }
        }
        for &e in ents {
            loc[e as usize] = u32::MAX;
        }
        if lv_ == root {
            break;
        }
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &e in ents {
            let e = e as usize;
            if e < ni {
                lo = lo.min(xref[e] - g.w[e] * 0.5);
                hi = hi.max(xref[e] + g.w[e] * 0.5);
            } else {
                lo = lo.min(xref[e]);
                hi = hi.max(xref[e] + cw[e - ni]);
            }
        }
        let (mut l, r0) = (lo - cl[lv_].xlo, hi + cl[lv_].xhi);
        let need = cl[lv_].min_w;
        if r0 - l < need {
            l -= (need - (r0 - l)) * 0.5;
        }
        let me = ni + lv_;
        xref[me] = l;
        cw[lv_] = (r0 - l).max(need);
        let mut mine: Vec<u32> = Vec::new();
        let mut cmine: Vec<u32> = Vec::new();
        for &e in ents {
            let e = e as usize;
            if e < ni {
                top[e] = me as u32;
                rel[e] = xref[e] - l;
                mine.push(e as u32);
            } else {
                let kk = e - ni;
                let s = xref[e] - l;
                for &i in &members[e] {
                    top[i as usize] = me as u32;
                    rel[i as usize] += s;
                }
                mine.extend(std::mem::take(&mut members[e]));
                for &q in &cmembers[kk] {
                    btop[q as usize] = me as u32;
                    brel[q as usize].0 += s;
                    brel[q as usize].1 += s;
                }
                cmine.extend(std::mem::take(&mut cmembers[kk]));
                btop[kk] = me as u32;
                brel[kk] = (s, s + cw[kk]);
                cmine.push(kk as u32);
            }
        }
        members[me] = mine;
        cmembers[lv_] = cmine;
    }
    for i in 0..ni {
        let t = top[i] as usize;
        x[i] = if t == i { xref[i] } else { xref[t] + rel[i] };
    }
    for kk in 0..ncl {
        let b = btop[kk] as usize;
        let (l, r) = if b == ni + kk { (xref[b], xref[b] + cw[kk]) } else { (xref[b] + brel[kk].0, xref[b] + brel[kk].1) };
        x[ni + 2 * kk] = l;
        x[ni + 2 * kk + 1] = r;
    }
}

struct Routing<'a> {
    g: &'a G,
    xc: &'a [f32],
    yc: &'a [f32],
    ytop: &'a [f32],
    hmax: &'a [f32],
    sx: f32,
    sy: f32,
}

fn seg_box(p: Pt, q: Pt, x0: f32, y0: f32, x1: f32, y1: f32) -> bool {
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (pp, qq) in [(-dx, p.0 - x0), (dx, x1 - p.0), (-dy, p.1 - y0), (dy, y1 - p.1)] {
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

impl Routing<'_> {
    fn hits(&self, it: usize, p: Pt, q: Pt, toward_right: bool) -> bool {
        let g = self.g;
        let rg = g.rank_range(g.rank[it] as usize);
        let k = rg.start + g.pos[it] as usize;
        let (xmin, xmax) = (p.0.min(q.0), p.0.max(q.0));
        let mut j = k as isize;
        loop {
            j += if toward_right { 1 } else { -1 };
            if j < rg.start as isize || j >= rg.end as isize {
                return false;
            }
            let i = g.ord[j as usize] as usize;
            let (l, r) = (self.xc[i] - g.w[i] * 0.5 + self.sx, self.xc[i] + g.w[i] * 0.5 + self.sx);
            if toward_right && l > xmax || !toward_right && r < xmin {
                return false;
            }
            if g.h[i] > 0.0 && g.w[i] > 0.0 {
                let (t, b) = (self.yc[i] - g.h[i] * 0.5 + self.sy, self.yc[i] + g.h[i] * 0.5 + self.sy);
                if seg_box(p, q, l + 0.5, t + 0.5, r - 0.5, b - 0.5) {
                    return true;
                }
            }
        }
    }
}

fn push_seg(pts: &mut Vec<Pt>, rt: &Routing, p: Pt, q: Pt, s: Option<usize>, t: Option<usize>) {
    if (p.0 - q.0).abs() > 1e-4 {
        let right = q.0 > p.0;
        let hit = s.is_some_and(|s| rt.hits(s, p, q, right)) || t.is_some_and(|t| rt.hits(t, p, q, !right));
        if hit {
            if let Some(s) = s {
                let r = rt.g.rank[s] as usize;
                pts.push((p.0, rt.ytop[r] + rt.hmax[r] + rt.sy));
            }
            if let Some(t) = t {
                let r = rt.g.rank[t] as usize;
                pts.push((q.0, rt.ytop[r] + rt.sy));
            }
        }
    }
    pts.push(q);
}

fn rank_levels(inp: &CompIn, is_loop: &[bool], cdepth: &[u32], p: &Params) -> (Vec<bool>, Vec<u32>) {
    let n = inp.sizes.len();
    let m = inp.edges.len();
    let ncl = inp.cl.len();
    let cl = &inp.cl;
    let root = ncl;
    let node_cl = &inp.node_cl;
    let lvl_of = |c: u32| if c == NONE { root } else { c as usize };

    let mut dns = vec![0u32; ncl + 2];
    for v in 0..n {
        dns[lvl_of(node_cl[v]) + 1] += 1;
    }
    prefix(&mut dns);
    let mut dnl = vec![0u32; n];
    {
        let mut fill = dns.clone();
        for v in 0..n {
            let l = lvl_of(node_cl[v]);
            dnl[fill[l] as usize] = v as u32;
            fill[l] += 1;
        }
    }
    let mut chs = vec![0u32; ncl + 2];
    for c in 0..ncl {
        chs[lvl_of(cl[c].parent) + 1] += 1;
    }
    prefix(&mut chs);
    let mut chl = vec![0u32; ncl];
    {
        let mut fill = chs.clone();
        for c in 0..ncl {
            let l = lvl_of(cl[c].parent);
            chl[fill[l] as usize] = c as u32;
            fill[l] += 1;
        }
    }
    let (mut lo, mut hi) = (vec![0u32; ncl], vec![0u32; ncl]);
    let mut by_dfs: Vec<u32> = Vec::new();
    if ncl > 0 {
        by_dfs.reserve(n);
        let mut stack: Vec<(u32, u32)> = Vec::new();
        for ti in chs[root]..chs[root + 1] {
            let t = chl[ti as usize] as usize;
            lo[t] = by_dfs.len() as u32;
            by_dfs.extend_from_slice(&dnl[dns[t] as usize..dns[t + 1] as usize]);
            stack.push((t as u32, 0));
            while let Some(top) = stack.last_mut() {
                let c = top.0 as usize;
                if chs[c] + top.1 < chs[c + 1] {
                    let d = chl[(chs[c] + top.1) as usize] as usize;
                    top.1 += 1;
                    lo[d] = by_dfs.len() as u32;
                    by_dfs.extend_from_slice(&dnl[dns[d] as usize..dns[d + 1] as usize]);
                    stack.push((d as u32, 0));
                } else {
                    hi[c] = by_dfs.len() as u32;
                    stack.pop();
                }
            }
        }
    }

    let depth = |c: u32| -> i32 { if c == NONE { -1 } else { cdepth[c as usize] as i32 } };
    let mut arc_lv: Vec<u32> = Vec::with_capacity(m);
    let mut arc_ea: Vec<u32> = Vec::with_capacity(m);
    let mut arc_eb: Vec<u32> = Vec::with_capacity(m);
    let mut arc_e: Vec<u32> = Vec::with_capacity(m);
    for e in 0..m {
        if is_loop[e] {
            continue;
        }
        let (u, v) = inp.edges[e];
        let (mut pa, mut pb) = (node_cl[u as usize], node_cl[v as usize]);
        let (mut ea, mut eb) = (u, v);
        while pa != pb {
            if depth(pa) >= depth(pb) {
                ea = (n + pa as usize) as u32;
                pa = cl[pa as usize].parent;
            } else {
                eb = (n + pb as usize) as u32;
                pb = cl[pb as usize].parent;
            }
        }
        arc_lv.push(lvl_of(pa) as u32);
        arc_ea.push(ea);
        arc_eb.push(eb);
        arc_e.push(e as u32);
    }
    let na = arc_e.len();
    let mut as_ = vec![0u32; ncl + 2];
    for k in 0..na {
        as_[arc_lv[k] as usize + 1] += 1;
    }
    prefix(&mut as_);
    let mut arcs = vec![0u32; na];
    if ncl == 0 {
        for k in 0..na {
            arcs[k] = k as u32;
        }
    } else {
        let mut fill = as_.clone();
        for k in 0..na {
            let l = arc_lv[k] as usize;
            arcs[fill[l] as usize] = k as u32;
            fill[l] += 1;
        }
    }

    let mut rev = vec![false; m];
    let stacked = true;
    let mut chh = vec![1i32; ncl];
    let mut lrank = vec![0i32; n];
    let mut eidx = vec![0u32; n + ncl];
    let mut ents: Vec<u32> = Vec::new();
    let minlen = |e: usize| -> i32 { (inp.emin[e].min(1 << 20) as i32).max(if inp.elabel[e].is_some() { 2 } else { 1 }) };
    let rounds = if p.fast { 1 } else { 2 };
    let (mut os, mut oa, mut color, mut it, mut stack) = (Vec::<u32>::new(), Vec::<u32>::new(), Vec::<u8>::new(), Vec::<u32>::new(), Vec::<u32>::new());
    let (mut arev, mut aw, mut ca, mut cb) = (Vec::<bool>::new(), Vec::<i32>::new(), Vec::<u32>::new(), Vec::<u32>::new());
    let (mut ocs, mut oco, mut ics, mut ico, mut indeg, mut topo, mut base) = (Vec::<u32>::new(), Vec::<u32>::new(), Vec::<u32>::new(), Vec::<u32>::new(), Vec::<u32>::new(), Vec::<u32>::new(), Vec::<i32>::new());
    for lvl in (0..ncl).rev().chain(std::iter::once(root)) {
        let (a0, a1) = (as_[lvl] as usize, as_[lvl + 1] as usize);
        if a0 == a1 {
            if lvl < ncl {
                let mut mx = 0;
                for &v in &by_dfs[lo[lvl] as usize..hi[lvl] as usize] {
                    mx = mx.max(lrank[v as usize]);
                }
                chh[lvl] = mx + 1;
            }
            continue;
        }
        ents.clear();
        ents.extend_from_slice(&dnl[dns[lvl] as usize..dns[lvl + 1] as usize]);
        for i in chs[lvl]..chs[lvl + 1] {
            ents.push((n + chl[i as usize] as usize) as u32);
        }
        let ne = ents.len();
        for (i, &x) in ents.iter().enumerate() {
            eidx[x as usize] = i as u32;
        }
        let na = a1 - a0;
        os.clear();
        os.resize(ne + 1, 0);
        for &k in &arcs[a0..a1] {
            os[eidx[arc_ea[k as usize] as usize] as usize + 1] += 1;
        }
        prefix(&mut os);
        oa.clear();
        oa.resize(na, 0);
        {
            ocs.clear();
            ocs.extend_from_slice(&os);
            for (j, &k) in arcs[a0..a1].iter().enumerate() {
                let t = eidx[arc_ea[k as usize] as usize] as usize;
                oa[ocs[t] as usize] = j as u32;
                ocs[t] += 1;
            }
        }
        color.clear();
        color.resize(ne, 0);
        it.clear();
        it.extend_from_slice(&os[..ne]);
        arev.clear();
        arev.resize(na, false);
        {
            indeg.clear();
            indeg.resize(ne, 0);
            for &k in &arcs[a0..a1] {
                indeg[eidx[arc_eb[k as usize] as usize] as usize] += 1;
            }
            for pass in 0..2 {
                for s in 0..ne {
                    if color[s] != 0 || (pass == 0 && indeg[s] != 0) {
                        continue;
                    }
                    color[s] = 1;
                    stack.push(s as u32);
                    while let Some(&u) = stack.last() {
                        let u = u as usize;
                        if it[u] < os[u + 1] {
                            let j = oa[it[u] as usize] as usize;
                            it[u] += 1;
                            let v = eidx[arc_eb[arcs[a0 + j] as usize] as usize] as usize;
                            match color[v] {
                                0 => {
                                    color[v] = 1;
                                    stack.push(v as u32);
                                }
                                1 => arev[j] = true,
                                _ => {}
                            }
                        } else {
                            color[u] = 2;
                            stack.pop();
                        }
                    }
                }
            }
        }
        ca.clear();
        cb.clear();
        aw.clear();
        for j in 0..na {
            let k = arcs[a0 + j] as usize;
            let e = arc_e[k] as usize;
            let (u, v) = inp.edges[e];
            let (ia, ib) = (eidx[arc_ea[k] as usize], eidx[arc_eb[k] as usize]);
            let hgt = |x: u32| -> i32 { if (x as usize) < n { 0 } else { chh[x as usize - n] - 1 } };
            let (ua, ub) = (lrank[u as usize], lrank[v as usize]);
            if arev[j] {
                rev[e] = true;
                ca.push(ib);
                cb.push(ia);
                aw.push(if stacked { hgt(arc_eb[k]) + minlen(e) } else { ub + minlen(e) - ua });
            } else {
                ca.push(ia);
                cb.push(ib);
                aw.push(if stacked { hgt(arc_ea[k]) + minlen(e) } else { ua + minlen(e) - ub });
            }
        }
        ocs.clear();
        ocs.resize(ne + 1, 0);
        ics.clear();
        ics.resize(ne + 1, 0);
        for j in 0..na {
            ocs[ca[j] as usize + 1] += 1;
            ics[cb[j] as usize + 1] += 1;
        }
        prefix(&mut ocs);
        prefix(&mut ics);
        oco.clear();
        oco.resize(na, 0);
        ico.clear();
        ico.resize(na, 0);
        {
            let mut fo: Vec<u32> = ocs.clone();
            let mut fi: Vec<u32> = ics.clone();
            for j in 0..na {
                oco[fo[ca[j] as usize] as usize] = j as u32;
                fo[ca[j] as usize] += 1;
                ico[fi[cb[j] as usize] as usize] = j as u32;
                fi[cb[j] as usize] += 1;
            }
        }
        indeg.clear();
        indeg.extend((0..ne).map(|v| ics[v + 1] - ics[v]));
        topo.clear();
        for v in 0..ne {
            if indeg[v] == 0 {
                topo.push(v as u32);
            }
        }
        base.clear();
        base.resize(ne, 0);
        let mut head = 0;
        while head < topo.len() {
            let u = topo[head] as usize;
            head += 1;
            for q in ocs[u] as usize..ocs[u + 1] as usize {
                let j = oco[q] as usize;
                let v = cb[j] as usize;
                let c = base[u] + aw[j];
                if c > base[v] {
                    base[v] = c;
                }
                indeg[v] -= 1;
                if indeg[v] == 0 {
                    topo.push(v as u32);
                }
            }
        }
        for _ in 0..rounds {
            for &u in topo.iter().rev() {
                let u = u as usize;
                let (od, id) = (ocs[u + 1] - ocs[u], ics[u + 1] - ics[u]);
                if od > id {
                    let hi_ = (ocs[u]..ocs[u + 1]).map(|q| {
                        let j = oco[q as usize] as usize;
                        base[cb[j] as usize] - aw[j]
                    });
                    if let Some(h) = hi_.min() {
                        if h > base[u] {
                            base[u] = h;
                        }
                    }
                }
            }
            for &u in topo.iter() {
                let u = u as usize;
                let (od, id) = (ocs[u + 1] - ocs[u], ics[u + 1] - ics[u]);
                if id > od {
                    let lo_ = (ics[u]..ics[u + 1]).map(|q| {
                        let j = ico[q as usize] as usize;
                        base[ca[j] as usize] + aw[j]
                    });
                    if let Some(l) = lo_.max() {
                        if l < base[u] {
                            base[u] = l;
                        }
                    }
                }
            }
        }
        let mut minr = i32::MAX;
        for (i, &x) in ents.iter().enumerate() {
            let b = base[i];
            if (x as usize) < n {
                lrank[x as usize] += b;
                minr = minr.min(lrank[x as usize]);
            } else {
                let c = x as usize - n;
                for &v in &by_dfs[lo[c] as usize..hi[c] as usize] {
                    lrank[v as usize] += b;
                    minr = minr.min(lrank[v as usize]);
                }
            }
        }
        if minr != 0 && minr != i32::MAX {
            for &x in ents.iter() {
                if (x as usize) < n {
                    lrank[x as usize] -= minr;
                } else {
                    let c = x as usize - n;
                    for &v in &by_dfs[lo[c] as usize..hi[c] as usize] {
                        lrank[v as usize] -= minr;
                    }
                }
            }
        }
        if lvl < ncl {
            let mut mx = 0;
            for &v in &by_dfs[lo[lvl] as usize..hi[lvl] as usize] {
                mx = mx.max(lrank[v as usize]);
            }
            chh[lvl] = mx + 1;
        }
    }
    let rank: Vec<u32> = lrank.iter().map(|&r| r.max(0) as u32).collect();
    (rev, rank)
}

fn split_at_bounds<'a, T>(mut v: &'a mut [T], bounds: &[usize]) -> Vec<&'a mut [T]> {
    let mut out = Vec::with_capacity(bounds.len().saturating_sub(1));
    for i in 1..bounds.len() {
        let (a, b) = std::mem::take(&mut v).split_at_mut(bounds[i] - bounds[i - 1]);
        out.push(a);
        v = b;
    }
    out
}

fn relabel(g: &G, threads: usize) -> (G, Vec<u32>, Vec<u32>) {
    let n = g.n;
    let mut nid = vec![0u32; n];
    let mut inv = vec![0u32; n];
    {
        let mut fill: Vec<u32> = g.rs[..g.nr].to_vec();
        for v in 0..n {
            let r = g.rank[v] as usize;
            nid[v] = fill[r];
            inv[fill[r] as usize] = v as u32;
            fill[r] += 1;
        }
    }
    let mut up_s = vec![0u32; n + 1];
    let mut dn_s = vec![0u32; n + 1];
    for k in 0..n {
        let v = inv[k] as usize;
        up_s[k + 1] = up_s[k] + (g.up_s[v + 1] - g.up_s[v]);
        dn_s[k + 1] = dn_s[k] + (g.dn_s[v + 1] - g.dn_s[v]);
    }
    let ns = g.ns;
    let (mut w, mut hh, mut rank, mut par, mut kind) = (vec![0f32; n], vec![0f32; n], vec![0u32; n], vec![0u32; n], vec![0u8; n]);
    let (mut up_n, mut up_g, mut up_w) = (vec![0u32; ns], vec![0u32; ns], vec![0u32; ns]);
    let (mut dn_n, mut dn_g, mut dn_w) = (vec![0u32; ns], vec![0u32; ns], vec![0u32; ns]);
    let t = if threads == 0 { std::thread::available_parallelism().map(|x| x.get()).unwrap_or(1) } else { threads }.min(8).max(1);
    let chunk = n.div_ceil(t).max(1);
    let ib: Vec<usize> = (0..=t).map(|i| (i * chunk).min(n)).collect();
    let ub: Vec<usize> = ib.iter().map(|&k| up_s[k] as usize).collect();
    let db: Vec<usize> = ib.iter().map(|&k| dn_s[k] as usize).collect();
    {
        let (cw, ch, cr, cp, ck) = (split_at_bounds(&mut w, &ib), split_at_bounds(&mut hh, &ib), split_at_bounds(&mut rank, &ib), split_at_bounds(&mut par, &ib), split_at_bounds(&mut kind, &ib));
        let (cun, cug, cuw) = (split_at_bounds(&mut up_n, &ub), split_at_bounds(&mut up_g, &ub), split_at_bounds(&mut up_w, &ub));
        let (cdn, cdg, cdw) = (split_at_bounds(&mut dn_n, &db), split_at_bounds(&mut dn_g, &db), split_at_bounds(&mut dn_w, &db));
        let (nid, inv, up_s, dn_s) = (&nid, &inv, &up_s, &dn_s);
        let work = |i: usize, w: &mut [f32], hh: &mut [f32], rk: &mut [u32], pr: &mut [u32], kd: &mut [u8], un: &mut [u32], ug: &mut [u32], uw: &mut [u32], dn: &mut [u32], dg: &mut [u32], dw: &mut [u32]| {
            let (k0, k1) = (ib[i], ib[i + 1]);
            let (ubase, dbase) = (up_s[k0] as usize, dn_s[k0] as usize);
            for k in k0..k1 {
                let v = inv[k] as usize;
                w[k - k0] = g.w[v];
                hh[k - k0] = g.h[v];
                rk[k - k0] = g.rank[v];
                pr[k - k0] = g.par[v];
                kd[k - k0] = g.kind[v];
                let mut o = up_s[k] as usize - ubase;
                for e in g.up(v) {
                    un[o] = nid[g.up_n[e] as usize];
                    ug[o] = g.up_g[e];
                    uw[o] = g.up_w[e];
                    o += 1;
                }
                let mut o = dn_s[k] as usize - dbase;
                for e in g.dn(v) {
                    dn[o] = nid[g.dn_n[e] as usize];
                    dg[o] = g.dn_g[e];
                    dw[o] = g.dn_w[e];
                    o += 1;
                }
            }
        };
        crate::par::scope(|sc| {
            let mut it = (cw.into_iter().zip(ch).zip(cr).zip(cp).zip(ck)).zip((cun.into_iter().zip(cug).zip(cuw)).zip(cdn.into_iter().zip(cdg).zip(cdw)));
            let mut i = 0;
            while let Some((((((w, hh), rk), pr), kd), (((un, ug), uw), ((dn, dg), dw)))) = it.next() {
                let work = &work;
                if t == 1 {
                    work(i, w, hh, rk, pr, kd, un, ug, uw, dn, dg, dw);
                } else {
                    sc.spawn(move || work(i, w, hh, rk, pr, kd, un, ug, uw, dn, dg, dw));
                }
                i += 1;
            }
        });
    }
    let mut h = G {
        n,
        nr: g.nr,
        w,
        h: hh,
        rank,
        par,
        kind,
        up_s,
        up_n,
        up_g,
        up_w,
        dn_s,
        dn_n,
        dn_g,
        dn_w,
        ns,
        rs: g.rs.clone(),
        ord: g.ord.iter().map(|&v| nid[v as usize]).collect(),
        pos: vec![0; n],
    };
    h.set_pos();
    (h, nid, inv)
}
