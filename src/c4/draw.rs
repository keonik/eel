//! C4 diagrams end to end: Mermaid text -> model -> grid layout -> SVG.
//!
//! The picture follows what Mermaid 13 draws: elements in a grid (rows of `c4ShapeInRow`),
//! boundaries as frames around theirs, relations as straight lines with 10 px arrowheads and
//! their label in a small rounded tag, a person as a head over a body, databases as cylinders,
//! queues as cylinders on their side. See `layout.rs` for what is and is not ported.

use std::collections::HashMap;
use std::fmt::Write;

use serde_json::Value;

use super::layout::*;
use super::model::{Boundary, Element, Fields, Relation};
use super::{Limits, parse_with};
use crate::flow::plain_label;
use crate::flowchart::LabelType;
use crate::look::{Look, parse_color};
use crate::text::Metrics;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

/// the line height of text, in ems (Arimo's ascent, descent and line gap)
pub(crate) const LINE: f64 = 1.15;
/// the baseline's distance from a line's top, in ems
pub(crate) const ASCENT: f64 = 0.905;
/// bold text is this much wider than regular text of the same size
const BOLD: f64 = 1.05;

struct Cfg {
    margin_x: f64,
    margin_y: f64,
    shape_margin: f64,
    shape_padding: f64,
    width: f64,
    next_line_padding_x: f64,
    shape_in_row: usize,
    boundary_in_row: usize,
    wrap: bool,
    wrap_all: bool,
    use_max_width: bool,
    c4: serde_json::Map<String, Value>,
    /// the theme named in the text's config, when it names one
    theme: Option<String>,
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|n| n.is_finite())
}

fn cfg_of(src: &str) -> Cfg {
    let mut c = Cfg {
        margin_x: 50.0,
        margin_y: 10.0,
        shape_margin: 50.0,
        shape_padding: 20.0,
        width: 216.0,
        next_line_padding_x: 0.0,
        shape_in_row: 4,
        boundary_in_row: 2,
        wrap: true,
        wrap_all: false,
        use_max_width: true,
        c4: serde_json::Map::new(),
        theme: None,
    };
    let mut root_wrap = None;
    if src.contains("c4") || src.contains("wrap") || src.contains("useMaxWidth") || src.contains("theme") {
        for cfg in crate::flowchart::configs(src) {
            if let Some(Value::String(t)) = cfg.get("theme") {
                c.theme = Some(t.clone());
            }
            if let Some(Value::Bool(b)) = cfg.get("wrap") {
                root_wrap = Some(*b);
            }
            if let Some(Value::Object(m)) = cfg.get("c4") {
                for (k, v) in m {
                    c.c4.insert(k.clone(), v.clone());
                }
            }
        }
    }
    let get = |k: &str| c.c4.get(k).and_then(num);
    let len = |k: &str, to: &mut f64| {
        if let Some(n) = get(k).filter(|n| *n >= 0.0) {
            *to = n;
        }
    };
    let (mut mx, mut my, mut sm, mut sp, mut w) = (c.margin_x, c.margin_y, c.shape_margin, c.shape_padding, c.width);
    len("diagramMarginX", &mut mx);
    len("diagramMarginY", &mut my);
    len("c4ShapeMargin", &mut sm);
    len("c4ShapePadding", &mut sp);
    len("width", &mut w);
    let nl = get("nextLinePaddingX");
    let sir = get("c4ShapeInRow").filter(|n| n.fract() == 0.0 && *n >= 1.0);
    let bir = get("c4BoundaryInRow").filter(|n| n.fract() == 0.0 && *n >= 1.0);
    let section_wrap = match c.c4.get("wrap") {
        Some(Value::Bool(b)) => *b,
        _ => true,
    };
    c.use_max_width = !matches!(c.c4.get("useMaxWidth"), Some(Value::Bool(false)));
    (c.margin_x, c.margin_y, c.shape_margin, c.shape_padding, c.width) = (mx, my, sm, sp, w);
    if let Some(n) = nl {
        c.next_line_padding_x = n;
    }
    if let Some(n) = sir {
        c.shape_in_row = n.min(1e6) as usize;
    }
    if let Some(n) = bir {
        c.boundary_in_row = n.min(1e6) as usize;
    }
    c.wrap = root_wrap.unwrap_or(section_wrap);
    c.wrap_all = root_wrap == Some(true);
    c
}

impl Cfg {
    fn font_size(&self, prefix: &str, default: f64) -> f64 {
        match self.c4.get(&format!("{prefix}FontSize")) {
            Some(v) => num(v).or_else(|| v.as_str().and_then(|s| s.trim().trim_end_matches("px").parse::<f64>().ok())).filter(|s| *s > 0.0 && *s < 1000.0).unwrap_or(default),
            None => default,
        }
    }
}

pub(crate) struct Tm<'a> {
    asc: [f64; 128],
    m: &'a Metrics<'a>,
}

impl<'a> Tm<'a> {
    pub(crate) fn new(m: &'a Metrics<'a>) -> Self {
        let mut asc = [0.0; 128];
        let mut b = [0u8; 4];
        for (i, a) in asc.iter_mut().enumerate().skip(32) {
            *a = m.width((i as u8 as char).encode_utf8(&mut b), 1.0) as f64;
        }
        Tm { asc, m }
    }

    /// the width of `s` at `size` px
    pub(crate) fn w(&self, s: &str, size: f64, bold: bool) -> f64 {
        let mut t = 0.0;
        for c in s.chars() {
            if (c as u32) < 128 {
                t += self.asc[c as usize];
            } else {
                let mut b = [0u8; 4];
                t += self.m.width(c.encode_utf8(&mut b), 1.0) as f64;
            }
        }
        t * size * if bold { BOLD } else { 1.0 }
    }
}

/// a measured text: its lines, and its box
#[derive(Clone)]
pub(crate) struct Txt {
    pub(crate) lines: Vec<String>,
    pub(crate) w: f64,
    pub(crate) h: f64,
    pub(crate) size: f64,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
}

impl Txt {
    pub(crate) fn lh(&self) -> f64 {
        self.size * LINE
    }
}

/// a text as plain lines: tags go, entities decode
pub(crate) fn plain(s: &str, markdown: bool) -> String {
    plain_label(s, if markdown { LabelType::Markdown } else { LabelType::Text })
}

pub(crate) fn measure(tm: &Tm, text: &str, size: f64, wrap_w: f64, bold: bool, italic: bool) -> Option<Txt> {
    if text.trim().is_empty() {
        return None;
    }
    let mut lines: Vec<String> = vec![];
    for para in text.split('\n') {
        if !wrap_w.is_finite() {
            lines.push(para.trim_end().to_string());
            continue;
        }
        let mut cur = String::new();
        let mut cw = 0.0;
        let space = tm.w(" ", size, bold);
        for word in para.split_whitespace() {
            let ww = tm.w(word, size, bold);
            if cur.is_empty() {
                cur.push_str(word);
                cw = ww;
            } else if cw + space + ww <= wrap_w {
                cur.push(' ');
                cur.push_str(word);
                cw += space + ww;
            } else {
                lines.push(std::mem::take(&mut cur));
                cur.push_str(word);
                cw = ww;
            }
        }
        lines.push(cur);
    }
    let w = lines.iter().map(|l| tm.w(l, size, bold)).fold(0.0, f64::max);
    let h = lines.len() as f64 * size * LINE;
    Some(Txt { lines, w, h, size, bold, italic })
}

fn field_text(f: &Fields, name: &str, value: &str, notes: &mut bool) -> String {
    let md = f.markdown.as_ref().is_some_and(|m| m.iter().any(|x| x == name)) && value.len() >= 2;
    if md {
        *notes = true;
    }
    plain(if md { &value[1..value.len() - 1] } else { value }, md)
}

struct ENode {
    sections: [Option<Txt>; 3],
    text_h: f64,
    shape: Shape,
    dx: f64,
    dy: f64,
}

struct RelDraw {
    route: Route,
    start_arrow: bool,
    end_arrow: bool,
    label: Option<Txt>,
    techn: Option<Txt>,
    /// the label box: centre x, top, width, height
    lbox: (f64, f64, f64, f64),
    rel: usize,
}

pub(crate) fn n(o: &mut String, v: f64) {
    let v = if v.is_finite() { v } else { 0.0 };
    let r = (v * 100.0).round() / 100.0;
    if r == r.trunc() && r.abs() < 1e15 {
        let _ = write!(o, "{}", r as i64);
    } else {
        let _ = write!(o, "{r}");
    }
}

pub(crate) fn esc(s: &str, out: &mut String) {
    let b = s.as_bytes();
    let mut done = 0;
    for (i, &c) in b.iter().enumerate() {
        let rep = match c {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            0..=8 | 11..=31 => "",
            _ => continue,
        };
        out.push_str(&s[done..i]);
        out.push_str(rep);
        done = i + 1;
    }
    out.push_str(&s[done..]);
}

/// a colour from the text, kept only when it is one a viewer will read as a colour
fn user_color(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Some(c) = parse_color(t) {
        return Some(if t.starts_with('#') || t.starts_with("rgb") || t.starts_with("hsl") { t.to_string() } else { c });
    }
    // a CSS colour name: letters only
    if t.len() <= 24 && t.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Some(t.to_ascii_lowercase());
    }
    None
}

/// the palette of an element kind: `(fill, stroke)`
fn kind_colors(kind: &str, c4: &serde_json::Map<String, Value>) -> (String, String) {
    let (fill, stroke) = match kind_parts(kind) {
        ("person", _) if kind.starts_with("external_") => ("#686868", "#8A8A8A"),
        ("person", _) => ("#08427B", "#073B6F"),
        ("system", _) if kind.starts_with("external_") => ("#999999", "#8A8A8A"),
        ("system", _) => ("#1168BD", "#3C7FC0"),
        ("container", _) if kind.starts_with("external_") => ("#B3B3B3", "#A6A6A6"),
        ("container", _) => ("#438DD5", "#3C7FC0"),
        (_, _) if kind.starts_with("external_") => ("#CCCCCC", "#BFBFBF"),
        _ => ("#85BBF0", "#78A8D8"),
    };
    let own = |part: &str, default: &str| c4.get(&format!("{kind}_{part}_color")).and_then(|v| v.as_str()).and_then(user_color).unwrap_or_else(|| default.to_string());
    (own("bg", fill), own("border", stroke))
}

/// Draw a Mermaid C4 diagram as SVG. `theme` is a preset name or a theme file; `fast` is accepted
/// for symmetry with the other diagrams (a grid has nothing to trade).
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_with(src, &Limits::NONE)?;
    let cfg = cfg_of(src);
    let t1 = crate::clock::Instant::now();
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics);
    let mut notes: Vec<String> = vec![];
    let mut md_seen = false;

    // ---- elements: three text sections and the shape around them
    // Mermaid 13's shape rows: the classic family pads a cylinder, a queue and a framed rectangle by
    // `2 * c4ShapePadding`; every other theme by 24, 12 and 28 / 12
    let theme_name = cfg.theme.as_deref().unwrap_or(theme);
    let classic = matches!(theme_name, "classic" | "classic-dark" | "forest" | "neutral" | "base");
    let room = Room {
        pad: cfg.shape_padding,
        least: cfg.width,
        cyl: if classic { (2.0 * cfg.shape_padding, 2.0 * cfg.shape_padding) } else { (24.0, 24.0) },
        queue: if classic { (2.0 * cfg.shape_padding, 2.0 * cfg.shape_padding) } else { (12.0, 12.0) },
        subroutine: if classic { (2.0 * cfg.shape_padding, 2.0 * cfg.shape_padding) } else { (28.0, 12.0) },
    };
    let wrap_w = if cfg.wrap { (cfg.width - 2.0 * cfg.shape_padding).max(MIN_WRAP) } else { f64::INFINITY };
    let mut enodes: Vec<ENode> = Vec::with_capacity(doc.elements.len());
    let mut gboxes: Vec<GBox> = Vec::with_capacity(doc.elements.len());
    for e in &doc.elements {
        let size = cfg.font_size(e.kind, 14.0);
        let name = field_text(&e.f, "label", &e.f.label, &mut md_seen);
        let (family, _) = kind_parts(e.kind);
        let stereo = match family {
            "person" => "Person",
            "system" => "Software System",
            "container" => "Container",
            _ => "Component",
        };
        let techn = e.f.techn.as_deref().filter(|t| !t.is_empty()).map(|t| field_text(&e.f, "techn", t, &mut md_seen));
        let ty = match techn {
            Some(t) if !t.trim().is_empty() => format!("[{stereo}: {t}]"),
            _ => format!("[{stereo}]"),
        };
        let descr = e.f.descr.as_deref().map(|d| field_text(&e.f, "descr", d, &mut md_seen));
        let sections = [
            measure(&tm, &name, size, wrap_w, true, false),
            measure(&tm, &ty, size * TYPE_SCALE, wrap_w, false, false),
            descr.and_then(|d| measure(&tm, &d, size * DESCR_SCALE, wrap_w, false, false)),
        ];
        let (mut tw, mut text_h, mut count) = (0.0f64, 0.0, 0);
        for s in sections.iter().flatten() {
            tw = tw.max(s.w);
            text_h += s.h;
            count += 1;
        }
        text_h += (count as f64 - 1.0).max(0.0) * SECTION_GAP;
        let shape = shape_of(e.kind, e.f.shape.as_deref(), e.f.sprite.as_deref(), e.f.tags.as_deref());
        let (w, h, dx, dy) = shape_size(shape, tw, text_h, &room);
        let pm = if shape == Shape::Person { Some(port_middle(shape, w, h)) } else { None };
        gboxes.push(GBox { x: 0.0, y: 0.0, w, h, port_middle: pm, gap_after: 0.0 });
        enodes.push(ENode { sections, text_h, shape, dx, dy });
    }

    let (parents, _moved) = broken_cycles(&doc);
    let nb = doc.boundaries.len();
    let mut groups: Vec<Group> = Vec::with_capacity(nb + 1);
    // groups[0] is the top level; boundary i is groups[i + 1] until sorted into `order`
    let mk = |index: i64, parent: i64| Group { index, parent, depth: 0, kids: vec![], nodes: vec![], head: 0.0, head_w: 0.0, dir: None, b: GBox::default() };
    groups.push(mk(-1, -1));
    for i in 0..nb {
        groups.push(mk(i as i64, parents[i]));
    }
    for i in 0..nb {
        let p = (parents[i] + 1) as usize;
        groups[p].kids.push(i + 1);
    }
    for (i, e) in doc.elements.iter().enumerate() {
        let p = if e.parent >= 0 && (e.parent as usize) < nb { e.parent as usize + 1 } else { 0 };
        groups[p].nodes.push(i);
    }
    // breadth first
    let mut order_ix: Vec<usize> = vec![0];
    let mut k = 0;
    while k < order_ix.len() {
        let g = order_ix[k];
        let kids = groups[g].kids.clone();
        order_ix.extend(kids);
        k += 1;
    }
    // directions
    let top_dir = dir_of(doc.direction);
    for &g in &order_ix {
        let d = if groups[g].index < 0 { top_dir } else { doc.boundaries[groups[g].index as usize].direction.and_then(|d| dir_of(Some(d))).or(groups[(groups[g].parent + 1) as usize].dir) };
        groups[g].dir = d;
    }
    // re-index kids to positions in `order`
    let mut pos = vec![0usize; groups.len()];
    for (i, &g) in order_ix.iter().enumerate() {
        pos[g] = i;
    }
    let mut taken: Vec<Option<Group>> = groups.into_iter().map(Some).collect();
    let mut order: Vec<Group> = order_ix.iter().map(|&g| taken[g].take().unwrap()).collect();
    for g in order.iter_mut() {
        for k in g.kids.iter_mut() {
            *k = pos[*k];
        }
    }
    // ---- relation labels, measured for the gaps and the routing
    let dynamic = doc.c4_type == "C4Dynamic";
    let msg_size = cfg.font_size("message", 12.0);
    let rel_wrap = |room: f64| if cfg.wrap_all { room } else { f64::INFINITY };
    let measure_rel = |r: &Relation, i: usize, room: f64, md: &mut bool| -> (Option<Txt>, Option<Txt>) {
        let mut label = field_text(&r.f, "label", &r.f.label, md);
        if dynamic {
            label = format!("{}: {label}", i + 1);
        }
        let techn = r.f.techn.as_deref().filter(|t| !t.is_empty()).map(|t| format!("[{}]", field_text(&r.f, "techn", t, md)));
        (measure(&tm, &label, msg_size, rel_wrap(room), false, false), techn.and_then(|t| measure(&tm, &t, msg_size, rel_wrap(room), false, true)))
    };
    let alias_first = first_by_alias(doc.elements.iter().map(|e| e.alias.as_str()));
    let tag_step = msg_size * LINE + LABEL_ROOM_Y + 2.0 * BESIDE_GAP;
    // tags between neighbours widen the gap between them
    {
        let mut between: HashMap<(usize, usize), Vec<(f64, f64)>> = HashMap::new();
        for (i, r) in doc.relations.iter().enumerate() {
            let (Some(&a), Some(&b)) = (alias_first.get(r.from.as_str()), alias_first.get(r.to.as_str())) else { continue };
            if a == b {
                continue;
            }
            let (l, t) = measure_rel(r, i, NARROW, &mut md_seen);
            let lw = l.iter().chain(t.iter()).map(|x| x.w).fold(0.0, f64::max) + if l.is_some() || t.is_some() { LABEL_ROOM_X } else { 0.0 };
            let lh = l.iter().chain(t.iter()).map(|x| x.h).sum::<f64>() + LABEL_ROOM_Y;
            let step = tag_step.max(if l.is_some() || t.is_some() { lh + 2.0 * BESIDE_GAP } else { 0.0 });
            between.entry((a.min(b), a.max(b))).or_default().push((if l.is_some() || t.is_some() { lw } else { 0.0 }, step));
        }
        for g in &order {
            for w in g.nodes.windows(2) {
                let (p, q) = (w[0], w[1]);
                let Some(tags) = between.get(&(p.min(q), p.max(q))) else { continue };
                let side = |i: usize| port_box(&Outline { id: 0, x: 0.0, y: 0.0, w: gboxes[i].w, h: gboxes[i].h, form: Form::Shape(enodes[i].shape) }).h;
                let room_shared = (side(p).min(side(q)) / 2.0 - PORT_INSET).max(0.0);
                let widest = |parity: usize| tags.iter().enumerate().filter(|(i, _)| i % 2 == parity).map(|(_, t)| t.0).fold(0.0, f64::max);
                let both = widest(0).max(widest(1));
                if both == 0.0 {
                    continue;
                }
                let step = tags.iter().map(|t| t.1).fold(0.0, f64::max);
                let stagger = stack_of(tags.len(), room_shared, step) == Stack::Stagger;
                let across = if stagger { widest(0) + widest(1) + TAG_CLEAR } else { both };
                gboxes[p].gap_after = across + 2.0 * TAG_END_CLEAR;
            }
        }
    }

    let spacing = Spacing {
        shape_gap_x: 2.0 * cfg.shape_margin,
        shape_gap_y: 2.0 * cfg.shape_margin,
        group_gap_x: cfg.margin_x,
        group_gap_y: cfg.shape_margin + cfg.margin_y,
        pad: cfg.shape_margin,
        next_line_padding_x: cfg.next_line_padding_x,
        head_pad_x: BOUNDARY_HEAD_PAD_X,
        shape_in_row: doc.shape_in_row.map_or(cfg.shape_in_row, |v| v.min(1e6) as usize),
        boundary_in_row: doc.boundary_in_row.map_or(cfg.boundary_in_row, |v| v.min(1e6) as usize),
    };
    let bsize = cfg.font_size("boundary", 14.0);
    let mut headers: Vec<[Option<Txt>; 3]> = vec![[None, None, None]; order.len()];
    {
        let order_index: Vec<i64> = order.iter().map(|g| g.index).collect();
        place_grid(&mut order, &mut gboxes, &spacing, |gi, content_w| {
            let b: &Boundary = &doc.boundaries[order_index[gi] as usize];
            let ww = if cfg.wrap_all { content_w.max(cfg.width) } else { f64::INFINITY };
            let label = measure(&tm, &field_text(&b.f, "label", &b.f.label, &mut md_seen), bsize + 2.0, ww, true, false);
            let ty = b.f.r#type.as_deref().filter(|t| !t.is_empty()).and_then(|t| {
                let s = format!("[{}]", field_text(&b.f, "type", t, &mut md_seen));
                measure(&tm, &s, bsize, ww, false, false)
            });
            let descr = b.f.descr.as_deref().and_then(|d| measure(&tm, &field_text(&b.f, "descr", d, &mut md_seen), (bsize - 2.0).max(1.0), ww, false, false));
            let mut head = BOUNDARY_LABEL_TOP + label.as_ref().map_or(0.0, |t| t.h);
            if let Some(t) = &ty {
                head += BOUNDARY_TYPE_GAP + t.h;
            }
            if let Some(t) = &descr {
                head += BOUNDARY_DESCR_GAP + t.h;
            }
            let head_w = [&label, &ty, &descr].iter().map(|t| t.as_ref().map_or(0.0, |t| t.w)).fold(0.0, f64::max);
            headers[gi] = [label, ty, descr];
            (head, head_w)
        });
    }

    let mut shapes: Vec<Outline> = Vec::with_capacity(enodes.len());
    for (i, nd) in enodes.iter().enumerate() {
        let g = &gboxes[i];
        shapes.push(Outline { id: i, x: g.x, y: g.y, w: g.w, h: g.h, form: Form::Shape(nd.shape) });
    }
    // frames by boundary index
    let mut frames: Vec<Outline> = (0..nb).map(|i| Outline { id: enodes.len() + i, x: 0.0, y: 0.0, w: 0.0, h: 0.0, form: Form::Frame }).collect();
    for g in &order {
        if g.index >= 0 {
            frames[g.index as usize] = Outline { id: enodes.len() + g.index as usize, x: g.b.x, y: g.b.y, w: g.b.w, h: g.b.h, form: Form::Frame };
        }
    }
    let mut frame_first: HashMap<&str, usize> = HashMap::new();
    for (i, b) in doc.boundaries.iter().enumerate() {
        frame_first.entry(b.alias.as_str()).or_insert(i);
    }
    // an element first, then a boundary (Mermaid's `getC4Shape`)
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum End {
        El(usize),
        Fr(usize),
    }
    let end_of = |alias: &str| -> Option<End> { alias_first.get(alias).map(|&i| End::El(i)).or_else(|| frame_first.get(alias).map(|&i| End::Fr(i))) };
    let outline_of = |e: End| match e {
        End::El(i) => shapes[i],
        End::Fr(i) => frames[i],
    };

    struct Drawn {
        rel: usize,
        a: End,
        b: End,
    }
    let mut drawn: Vec<Drawn> = vec![];
    for (i, r) in doc.relations.iter().enumerate() {
        if let (Some(a), Some(b)) = (end_of(&r.from), end_of(&r.to)) {
            drawn.push(Drawn { rel: i, a, b });
        }
    }
    // relations joining the same pair are shifted apart
    let mut group_count: HashMap<(End, End), usize> = HashMap::new();
    let key = |a: End, b: End| -> (End, End) {
        let ka = match a {
            End::El(i) => (0, i),
            End::Fr(i) => (1, i),
        };
        let kb = match b {
            End::El(i) => (0, i),
            End::Fr(i) => (1, i),
        };
        if ka <= kb { (a, b) } else { (b, a) }
    };
    let mut pair_tag: HashMap<(End, End), f64> = HashMap::new();
    // the first end of a pair's first relation: the side the others are counted from
    let mut pair_first: HashMap<(End, End), End> = HashMap::new();
    for d in &drawn {
        *group_count.entry(key(d.a, d.b)).or_insert(0) += 1;
        let (l, t) = measure_rel(&doc.relations[d.rel], d.rel, NARROW, &mut md_seen);
        let lh = l.iter().chain(t.iter()).map(|x| x.h).sum::<f64>() + LABEL_ROOM_Y;
        let step = tag_step.max(if l.is_some() || t.is_some() { lh + 2.0 * BESIDE_GAP } else { 0.0 });
        pair_first.entry(key(d.a, d.b)).or_insert(d.a);
        let e = pair_tag.entry(key(d.a, d.b)).or_insert(0.0);
        *e = e.max(step);
    }
    let mut seen: HashMap<(End, End), usize> = HashMap::new();
    let mut pair_step: HashMap<(End, End), f64> = HashMap::new();
    let mut rels: Vec<RelDraw> = Vec::with_capacity(drawn.len());
    let mut lanes = Lanes::default();
    for f in &frames {
        lanes.frame(f);
    }
    let mut blockers: Vec<(f64, f64, f64, f64)> = vec![];
    for (i, s) in shapes.iter().enumerate() {
        let _ = i;
        if let Form::Shape(Shape::Person) = s.form {
            let p = person_parts(s.x, s.y, s.w, s.h);
            blockers.push((p.head.0 - p.head.2, p.head.1 - p.head.2, p.head.0 + p.head.2, p.head.1 + p.head.2));
            blockers.push((p.body.0, p.body.1, p.body.0 + p.body.2, p.body.1 + p.body.3));
        } else {
            blockers.push((s.x, s.y, s.x + s.w, s.y + s.h));
        }
    }
    for g in &order {
        if g.index < 0 {
            continue;
        }
        let h = &headers[order.iter().position(|o| std::ptr::eq(o, g)).unwrap_or(0)];
        if h.iter().any(|t| t.is_some()) {
            let hw = g.head_w;
            let y = g.b.y + BOUNDARY_LABEL_TOP;
            blockers.push((g.b.x + (g.b.w - hw) / 2.0, y, g.b.x + (g.b.w + hw) / 2.0, g.b.y + g.head));
        }
    }
    let mut placed: Vec<(f64, f64, f64, f64)> = vec![];
    for d in &drawn {
        let r = &doc.relations[d.rel];
        let (oa, ob) = (outline_of(d.a), outline_of(d.b));
        let k = key(d.a, d.b);
        let count = group_count[&k];
        let nth = *seen.entry(k).and_modify(|c| *c += 1).or_insert(0);
        let same = d.a == d.b;
        let (mut shift, mut tagged, mut spaced, mut stagger) = (0.0, false, false, None::<bool>);
        if !same && count >= 2 {
            let (ka, kb) = (outline_of(k.0), outline_of(k.1));
            let tag_step_pair = pair_tag[&k];
            let across_pair = !ka.contains(&kb) && !kb.contains(&ka) && (kb.cx() - ka.cx()).abs() > (kb.cy() - ka.cy()).abs();
            tagged = tag_step_pair > 0.0 && across_pair;
            let step = *pair_step.entry(k).or_insert_with(|| (2.0 * PAIR_SHIFT).max(if tagged { tag_step_pair } else { 0.0 }).min(2.0 * pair_room(&ka, &kb) / (count as f64 - 1.0)));
            let side = ((count as f64 - 1.0) / 2.0 - nth as f64) * step;
            let first_a = pair_first[&k];
            shift = if d.a == first_a { side } else { -side };
            if tagged && step >= tag_step_pair / 2.0 {
                spaced = true;
                if step < tag_step_pair {
                    stagger = Some((nth % 2 == 0) == (d.a == first_a));
                }
            }
        }
        let _ = tagged;
        let mut rt = route(&oa, &ob, shift, same, nth, count, &shapes, &mut lanes);
        if spaced && !rt.looped && rt.points.len() == 4 {
            rt.n = (0.0, 0.0);
        }
        let (label, techn) = measure_rel(r, d.rel, rt.room, &mut md_seen);
        let lw = label.iter().chain(techn.iter()).map(|t| t.w).fold(0.0, f64::max) + LABEL_ROOM_X;
        let lh = label.iter().chain(techn.iter()).map(|t| t.h).sum::<f64>() + LABEL_ROOM_Y;
        let has_label = label.is_some() || techn.is_some();
        let (mut cx, mut top) = (rt.stretch[0], rt.stretch[1]);
        if has_label {
            let off = |v: Option<f64>| v.unwrap_or(0.0).clamp(-MAX_OFFSET, MAX_OFFSET);
            let beside = rt.n.0.abs() * (lw / 2.0) + rt.n.1.abs() * (lh / 2.0) + BESIDE_GAP;
            let aside = if rt.lean > 0.0 { (beside - 14.0).min(rt.lean).max(0.0) } else { beside };
            let given = (rt.n.0 * aside + off(r.offset_x), rt.n.1 * aside + off(r.offset_y));
            let (p0, p1) = ((rt.stretch[0], rt.stretch[1]), (rt.stretch[2], rt.stretch[3]));
            let hits = |bx: &(f64, f64, f64, f64), v: &(f64, f64, f64, f64)| bx.0 < v.2 && bx.2 > v.0 && bx.1 < v.3 && bx.3 > v.1;
            let mut best: Option<(f64, (f64, f64))> = None;
            // a staggered tag keeps to one end of its line
            let moved = r.offset_x.is_some_and(|v| v != 0.0) || r.offset_y.is_some_and(|v| v != 0.0);
            let mut ats: Vec<f64> = vec![];
            if let (Some(start), false) = (stagger, moved) {
                let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
                let len = dx.hypot(dy);
                let t = (TAG_END_CLEAR + (dx.abs() * lw + dy.abs() * lh) / len / 2.0) / len;
                if t <= 0.5 {
                    ats.push(if start { t } else { 1.0 - t });
                }
            }
            ats.extend([0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8]);
            for &at in &ats {
                let x = p0.0 + (p1.0 - p0.0) * at + given.0;
                let y = p0.1 + (p1.1 - p0.1) * at + given.1 - lh / 2.0;
                let bx = (x - lw / 2.0 - TAG_CLEAR, y - TAG_CLEAR, x + lw / 2.0 + TAG_CLEAR, y + lh + TAG_CLEAR);
                let cost = blockers.iter().filter(|v| hits(&bx, v)).count() + placed.iter().filter(|v| hits(&bx, v)).count();
                if best.is_none_or(|b| (cost as f64) < b.0) {
                    best = Some((cost as f64, (x, y)));
                }
                if cost == 0 {
                    break;
                }
            }
            let (x, y) = best.map_or((p0.0, p0.1), |b| b.1);
            (cx, top) = (x, y);
            placed.push((cx - lw / 2.0, top, cx + lw / 2.0, top + lh));
        }
        let kind = r.kind.as_str();
        rels.push(RelDraw {
            route: rt,
            start_arrow: kind == "birel" || kind == "rel_b",
            end_arrow: kind != "rel_b",
            label,
            techn,
            lbox: (cx, top, if has_label { lw } else { 0.0 }, if has_label { lh } else { 0.0 }),
            rel: d.rel,
        });
    }
    if md_seen {
        notes.push("markdown labels are drawn as plain text".into());
    }

    let title = doc.title.as_deref().and_then(|t| measure(&tm, &plain(t, false), 16.0, f64::INFINITY, false, false));
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut grow = |x: f64, y: f64, w: f64, h: f64| {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + w);
        y1 = y1.max(y + h);
    };
    for g in &order {
        if g.index >= 0 {
            grow(g.b.x, g.b.y, g.b.w, g.b.h);
        }
    }
    for g in &gboxes {
        grow(g.x, g.y, g.w, g.h);
    }
    for r in &rels {
        for p in r.route.points.chunks_exact(2) {
            grow(p[0], p[1], 0.0, 0.0);
        }
        if r.route.looped {
            for c in r.route.controls {
                grow(c.0, c.1, 0.0, 0.0);
            }
        }
        if r.lbox.2 > 0.0 {
            grow(r.lbox.0 - r.lbox.2 / 2.0, r.lbox.1, r.lbox.2, r.lbox.3);
        }
    }
    if x0 == f64::INFINITY {
        (x0, y0, x1, y1) = (0.0, 0.0, 0.0, 0.0);
    }
    let content_w = (x1 - x0).max(title.as_ref().map_or(0.0, |t| t.w));
    let content_h = y1 - y0;
    let title_row = if title.is_some() { TITLE_ROW } else { 0.0 };
    let ox = cfg.margin_x - x0 + (content_w - (x1 - x0)) / 2.0;
    let oy = cfg.margin_y + title_row - y0;
    let width = content_w + 2.0 * cfg.margin_x;
    let height = title_row + content_h + 2.0 * cfg.margin_y;
    let t2 = crate::clock::Instant::now();

    let mut o = String::with_capacity(2048 + enodes.len() * 900 + rels.len() * 700);
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"mermaid mermaid-c4\" role=\"img\" aria-roledescription=\"c4\" viewBox=\"0 0 ");
    n(&mut o, width);
    o.push(' ');
    n(&mut o, height);
    if cfg.use_max_width {
        o.push_str("\" width=\"100%\" style=\"max-width:");
        n(&mut o, width);
        o.push_str("px\" font-family=\"");
    } else {
        o.push_str("\" width=\"");
        n(&mut o, width);
        o.push_str("\" height=\"");
        n(&mut o, height);
        o.push_str("\" font-family=\"");
    }
    esc(&look.font, &mut o);
    o.push_str("\">");
    if !doc.acc_title.trim().is_empty() {
        o.push_str("<title>");
        esc(doc.acc_title.trim(), &mut o);
        o.push_str("</title>");
    }
    if !doc.acc_descr.trim().is_empty() {
        o.push_str("<desc>");
        esc(doc.acc_descr.trim(), &mut o);
        o.push_str("</desc>");
    }
    let _ = write!(o, "<rect x=\"0\" y=\"0\" width=\"");
    n(&mut o, width);
    o.push_str("\" height=\"");
    n(&mut o, height);
    let _ = write!(o, "\" fill=\"{}\"/>", look.bg);
    if let Some(t) = &title {
        let cx = cfg.margin_x + content_w / 2.0;
        let top = cfg.margin_y + (TITLE_ROW - t.h) / 2.0;
        text_at(&mut o, t, cx, top, "c4-title", &look.text, None);
    }
    // boundaries, parents first
    if nb > 0 {
        o.push_str("<g class=\"c4-boundaries\">");
        for (gi, g) in order.iter().enumerate() {
            if g.index < 0 {
                continue;
            }
            let b = &doc.boundaries[g.index as usize];
            let fill = b.f.bg_color.as_deref().and_then(user_color);
            let stroke = b.f.border_color.as_deref().and_then(user_color).unwrap_or_else(|| look.line.clone());
            let text_c = match &fill {
                Some(f) => parse_color(f).map_or_else(|| look.text.clone(), |c| look.on(&c)),
                None => look.text.clone(),
            };
            let _ = write!(o, "<g class=\"c4-boundary{}\" data-id=\"", if b.node_kind.is_some() { " c4-deployment-node" } else { "" });
            esc(&b.alias, &mut o);
            o.push_str("\"><rect x=\"");
            n(&mut o, g.b.x + ox);
            o.push_str("\" y=\"");
            n(&mut o, g.b.y + oy);
            o.push_str("\" width=\"");
            n(&mut o, g.b.w);
            o.push_str("\" height=\"");
            n(&mut o, g.b.h);
            o.push_str("\" rx=\"2.5\" fill=\"");
            o.push_str(fill.as_deref().unwrap_or("none"));
            o.push_str("\" stroke=\"");
            esc(&stroke, &mut o);
            o.push_str("\" stroke-width=\"1\"");
            if b.node_kind.is_none() {
                o.push_str(" stroke-dasharray=\"7 7\"");
            }
            o.push_str("/>");
            let cx = g.b.x + ox + g.b.w / 2.0;
            let mut y = g.b.y + oy + BOUNDARY_LABEL_TOP;
            let classes = ["c4-boundary-label", "c4-boundary-type", "c4-boundary-descr"];
            let gaps = [0.0, BOUNDARY_TYPE_GAP, BOUNDARY_DESCR_GAP];
            for (k, t) in headers[gi].iter().enumerate() {
                if let Some(t) = t {
                    y += gaps[k];
                    text_at(&mut o, t, cx, y, classes[k], &text_c, Some(&b.alias));
                    y += t.h;
                }
            }
            o.push_str("</g>");
        }
        o.push_str("</g>");
    }
    // elements
    if !enodes.is_empty() {
        o.push_str("<g class=\"c4-elements\">");
        for (i, (e, nd)) in doc.elements.iter().zip(&enodes).enumerate() {
            draw_element(&mut o, e, nd, &gboxes[i], ox, oy, &look, &cfg);
        }
        o.push_str("</g>");
    }
    // relations
    if !rels.is_empty() {
        o.push_str("<g class=\"c4-relations\">");
        for r in &rels {
            draw_relation(&mut o, &doc.relations[r.rel], r, ox, oy, &look);
        }
        o.push_str("</g>");
    }
    o.push_str("</svg>");
    let t3 = crate::clock::Instant::now();
    Ok(Rendered { svg: o, notes, phases: ((t1 - t0).as_secs_f64() * 1e3, (t2 - t1).as_secs_f64() * 1e3, (t3 - t2).as_secs_f64() * 1e3) })
}

/// a text block whose box has its top-left at `(cx - w / 2, top)`, centred on `cx`
pub(crate) fn text_at(o: &mut String, t: &Txt, cx: f64, top: f64, class: &str, fill: &str, data_id: Option<&str>) {
    let _ = write!(o, "<text class=\"{class}\"");
    if let Some(id) = data_id {
        o.push_str(" data-id=\"");
        esc(id, o);
        o.push('"');
    }
    o.push_str(" fill=\"");
    esc(fill, o);
    o.push_str("\" font-size=\"");
    n(o, t.size);
    o.push('"');
    if t.bold {
        o.push_str(" font-weight=\"bold\"");
    }
    if t.italic {
        o.push_str(" font-style=\"italic\"");
    }
    o.push_str(" text-anchor=\"middle\" xml:space=\"preserve\">");
    for (i, l) in t.lines.iter().enumerate() {
        o.push_str("<tspan x=\"");
        n(o, cx);
        o.push_str("\" y=\"");
        n(o, top + i as f64 * t.lh() + t.size * ASCENT);
        o.push_str("\">");
        esc(l, o);
        o.push_str("</tspan>");
    }
    o.push_str("</text>");
}

#[allow(clippy::too_many_arguments)]
fn draw_element(o: &mut String, e: &Element, nd: &ENode, b: &GBox, ox: f64, oy: f64, look: &Look, _cfg: &Cfg) {
    let (kfill, kstroke) = kind_colors(e.kind, &_cfg.c4);
    let fill = e.f.bg_color.as_deref().and_then(user_color).unwrap_or(kfill);
    let stroke = e.f.border_color.as_deref().and_then(user_color).unwrap_or(kstroke);
    let ink = match e.f.font_color.as_deref().and_then(user_color) {
        Some(c) => c,
        None => look.on(&parse_color(&fill).unwrap_or_else(|| "#1168bd".into())),
    };
    let (x, y, w, h) = (b.x + ox, b.y + oy, b.w, b.h);
    let kind_class = e.kind;
    let ext = if e.kind.starts_with("external_") { " c4-external" } else { "" };
    let _ = write!(o, "<g class=\"node c4-shape c4-{kind_class}{ext}\" data-id=\"");
    esc(&e.alias, o);
    o.push_str("\">");
    let paint = format!("class=\"label-container\" fill=\"{}\" stroke=\"{}\" stroke-width=\"2\"", escaped(&fill), escaped(&stroke));
    let line = format!("fill=\"none\" stroke=\"{}\" stroke-width=\"2\"", escaped(&stroke));
    let f = |v: f64| {
        let mut s = String::new();
        n(&mut s, v);
        s
    };
    match nd.shape {
        Shape::Rounded => {
            let _ = write!(o, "<rect {paint} x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"12\"/>", f(x), f(y), f(w), f(h));
        }
        Shape::Person => {
            let p = person_parts(x, y, w, h);
            let _ = write!(o, "<rect {paint} x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"12\"/>", f(p.body.0), f(p.body.1), f(p.body.2), f(p.body.3));
            let _ = write!(o, "<circle {paint} cx=\"{}\" cy=\"{}\" r=\"{}\"/>", f(p.head.0), f(p.head.1), f(p.head.2));
        }
        Shape::Cyl => {
            let rx = w / 2.0;
            let ry = cap_ry(w).min(h / 2.0);
            let (l, r, t, bt) = (x, x + w, y + ry, y + h - ry);
            let _ = write!(o, "<path {paint} d=\"M{},{}A{},{} 0 0 1 {},{}L{},{}A{},{} 0 0 1 {},{}Z\"/>", f(l), f(t), f(rx), f(ry), f(r), f(t), f(r), f(bt), f(rx), f(ry), f(l), f(bt));
            let _ = write!(o, "<path {line} d=\"M{},{}A{},{} 0 0 0 {},{}\"/>", f(l), f(t), f(rx), f(ry), f(r), f(t));
        }
        Shape::HCyl => {
            let ry = h / 2.0;
            let rx = queue_rx(h).min(w / 2.0);
            let (l, r, t, bt) = (x + rx, x + w - rx, y, y + h);
            let _ = write!(o, "<path {paint} d=\"M{},{}L{},{}A{},{} 0 0 1 {},{}L{},{}A{},{} 0 0 1 {},{}Z\"/>", f(l), f(t), f(r), f(t), f(rx), f(ry), f(r), f(bt), f(l), f(bt), f(rx), f(ry), f(l), f(t));
            let _ = write!(o, "<path {line} d=\"M{},{}A{},{} 0 0 0 {},{}\"/>", f(r), f(t), f(rx), f(ry), f(r), f(bt));
        }
        Shape::FrRect => {
            let _ = write!(o, "<rect {paint} x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>", f(x), f(y), f(w), f(h));
            let (l, r) = (x + FRAME_INSET, x + w - FRAME_INSET);
            let _ = write!(o, "<path {line} d=\"M{},{}L{},{}M{},{}L{},{}\"/>", f(l), f(y), f(l), f(y + h), f(r), f(y), f(r), f(y + h));
        }
    }
    let _ = write!(o, "<g class=\"label\" data-id=\"");
    esc(&e.alias, o);
    o.push_str("\">");
    let cx = x + w / 2.0 + nd.dx;
    let mut ty = y + h / 2.0 + nd.dy - nd.text_h / 2.0;
    for (s, class) in nd.sections.iter().zip(["c4-name", "c4-type", "c4-descr"]) {
        if let Some(t) = s {
            text_at(o, t, cx, ty, class, &ink, None);
            ty += t.h + SECTION_GAP;
        }
    }
    o.push_str("</g></g>");
}

fn escaped(s: &str) -> String {
    let mut o = String::new();
    esc(s, &mut o);
    o
}

pub(crate) fn arrowhead(o: &mut String, p: (f64, f64), d: (f64, f64), fill: &str) {
    let half = ARROW / 2.0;
    let (bx, by) = (p.0 - d.0 * ARROW, p.1 - d.1 * ARROW);
    o.push_str("<path class=\"marker\" d=\"M");
    n(o, p.0);
    o.push(',');
    n(o, p.1);
    o.push('L');
    n(o, bx - d.1 * half);
    o.push(',');
    n(o, by + d.0 * half);
    o.push('L');
    n(o, bx + d.1 * half);
    o.push(',');
    n(o, by - d.0 * half);
    let _ = write!(o, "Z\" fill=\"{fill}\" stroke=\"none\"/>");
}

fn draw_relation(o: &mut String, rel: &Relation, r: &RelDraw, ox: f64, oy: f64, look: &Look) {
    let stroke = rel.f.line_color.as_deref().and_then(user_color).unwrap_or_else(|| look.line.clone());
    let text = rel.f.text_color.as_deref().and_then(user_color).unwrap_or_else(|| look.text.clone());
    let id = format!("{}->{}", rel.from, rel.to);
    o.push_str("<g class=\"c4-relation\" data-id=\"");
    esc(&id, o);
    o.push_str("\">");
    if let Some(d) = rel.f.descr.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        o.push_str("<title>");
        esc(&plain(d, false), o);
        o.push_str("</title>");
    }
    let rt = &r.route;
    let pts: Vec<(f64, f64)> = rt.points.chunks_exact(2).map(|p| (p[0] + ox, p[1] + oy)).collect();
    let (p0, p1) = (pts[0], pts[pts.len() - 1]);
    let trim = |arrow: bool| if arrow { ARROW } else { 0.0 };
    let from = (p0.0 - rt.sd.0 * trim(r.start_arrow), p0.1 - rt.sd.1 * trim(r.start_arrow));
    let to = (p1.0 - rt.ed.0 * trim(r.end_arrow), p1.1 - rt.ed.1 * trim(r.end_arrow));
    o.push_str("<path class=\"c4-rel c4-rel-");
    o.push_str(&rel.kind);
    o.push_str("\" d=\"M");
    n(o, from.0);
    o.push(',');
    n(o, from.1);
    if rt.looped {
        o.push('C');
        n(o, rt.controls[0].0 + ox);
        o.push(',');
        n(o, rt.controls[0].1 + oy);
        o.push(' ');
        n(o, rt.controls[1].0 + ox);
        o.push(',');
        n(o, rt.controls[1].1 + oy);
        o.push(' ');
    } else {
        // corners rounded 8 px, as Mermaid draws its bent lines
        let sg = |v: f64| if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 };
        for i in 1..pts.len().saturating_sub(1) {
            let (prev, at, next) = (pts[i - 1], pts[i], pts[i + 1]);
            let (ix, iy, jx, jy) = (sg(at.0 - prev.0), sg(at.1 - prev.1), sg(next.0 - at.0), sg(next.1 - at.1));
            let rr = 8.0f64.min((at.0 - prev.0 + at.1 - prev.1).abs() / 2.0).min((next.0 - at.0 + next.1 - at.1).abs() / 2.0);
            o.push('L');
            n(o, at.0 - ix * rr);
            o.push(',');
            n(o, at.1 - iy * rr);
            o.push('Q');
            n(o, at.0);
            o.push(',');
            n(o, at.1);
            o.push(' ');
            n(o, at.0 + jx * rr);
            o.push(',');
            n(o, at.1 + jy * rr);
        }
        o.push('L');
    }
    n(o, to.0);
    o.push(',');
    n(o, to.1);
    o.push_str("\" fill=\"none\" stroke=\"");
    esc(&stroke, o);
    o.push_str("\" stroke-width=\"1\"/>");
    if r.start_arrow {
        arrowhead(o, p0, (rt.sd.0, rt.sd.1), &stroke);
    }
    if r.end_arrow {
        arrowhead(o, p1, rt.ed, &stroke);
    }
    if r.lbox.2 > 0.0 {
        let (cx, top, w, h) = (r.lbox.0 + ox, r.lbox.1 + oy, r.lbox.2, r.lbox.3);
        o.push_str("<g class=\"edgeLabel\" data-id=\"");
        esc(&id, o);
        o.push_str("\"><rect x=\"");
        n(o, cx - w / 2.0);
        o.push_str("\" y=\"");
        n(o, top);
        o.push_str("\" width=\"");
        n(o, w);
        o.push_str("\" height=\"");
        n(o, h);
        let _ = write!(o, "\" rx=\"6\" fill=\"{}\" stroke=\"", look.label_bg);
        esc(&stroke, o);
        o.push_str("\" stroke-width=\"1\"/>");
        let mut y = top + LABEL_ROOM_Y / 2.0;
        for t in r.label.iter().chain(r.techn.iter()) {
            text_at(o, t, cx, y, "c4-label", &text, None);
            y += t.h;
        }
        o.push_str("</g>");
    }
    o.push_str("</g>");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_a_context_diagram() {
        let r = render("C4Context\ntitle T\nPerson(a, \"A\", \"d\")\nSystem(b, \"B\")\nRel(a, b, \"uses\", \"HTTP\")", "paper", false).unwrap();
        assert!(r.svg.starts_with("<svg") && r.svg.ends_with("</svg>"));
        assert!(r.svg.contains("c4-person") && r.svg.contains("uses"));
    }

    #[test]
    fn boundaries_and_loops() {
        let r = render("C4Container\nBoundary(b, \"B\") {\n Container(a, \"A\", \"Go\")\n ContainerDb(d, \"D\")\n}\nRel(a, a, \"self\")\nRel(a, d, \"x\")\nRel(d, a, \"y\")", "midnight", false).unwrap();
        assert!(r.svg.contains("c4-boundary") && r.svg.contains("C"));
    }
}
