//! Ishikawa (fishbone) diagrams end to end: Mermaid text -> model -> layout -> SVG.
//!
//! The geometry is Mermaid 13's: the effect's head at the right end of a horizontal spine,
//! causes alternating above and below it as bones at 82 degrees, each cause's label in a box at
//! the bone's end, sub-causes on slots along the bone (even depths horizontal, odd depths
//! parallel to the cause bone), each with a small arrowhead at its start.

use std::fmt::Write;

use super::label::read_lines;
use super::model::{Cause, Document};
use super::{Limits, parse_with};
use crate::look::Look;
use crate::text::Metrics;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

// Mermaid's lengths (`ishikawaRenderer.ts`)
const SPINE_BASE: f64 = 250.0;
const SIDE_POOL: f64 = 500.0;
const SIDE_MIN: f64 = 75.0;
const SLOT_FACTOR: f64 = 2.0;
const LEAF_FACTOR: f64 = 0.2;
const BONE_STUB: f64 = 30.0;
const BONE_BASE: f64 = 60.0;
const BONE_PER_CHILD: f64 = 5.0;
const FIRST_PAIR_X: f64 = -20.0;
const LABEL_OFFSET: f64 = 11.0;
const BOX_PAD_X: f64 = 20.0;
const BOX_PAD_Y: f64 = 2.0;
const HEAD_MIN_W: f64 = 60.0;
const HEAD_MIN_H: f64 = 40.0;
const HEAD_PAD_X: f64 = 6.0;
const HEAD_PAD_Y: f64 = 40.0;
const HEAD_LINES: f64 = 2.0;
const HEAD_CONTROL: f64 = 2.4;
const HEAD_NUDGE: f64 = 3.0;
const HEAD_FONT: f64 = 14.0;
const EFFECT_WRAP: f64 = 110.0;
const SUB_WRAP: f64 = 144.0;
const WRAP_REF: f64 = 16.0;
const ARROW: f64 = 6.0;
const BONE_STROKE: f64 = 2.0;
const SUB_STROKE: f64 = 1.0;
const OUTLINE: f64 = 2.0;
const LINE_HEIGHT: f64 = 1.15;
const ASCENT: f64 = 0.905;
/// the themes of Mermaid's classic family draw in 16 px text, the others in 14 px
const CLASSIC: [&str; 5] = ["classic", "classic-dark", "forest", "neutral", "base"];

fn angle() -> (f64, f64) {
    let a = 82.0_f64.to_radians();
    (a.cos(), a.sin())
}

#[derive(Clone, Copy, Debug)]
struct Seg {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn grow(self, d: f64) -> Rect {
        Rect { x: self.x - d, y: self.y - d, w: self.w + 2.0 * d, h: self.h + 2.0 * d }
    }
}

/// a laid out label: its lines, the box its text takes, and the text point that placed it
struct Label {
    r: Rect,
    lines: Vec<String>,
    widths: Vec<f64>,
    line_height: f64,
    baseline: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Cause,
    Align,
    Up,
    Down,
}

struct Bone {
    seg: Seg,
    stroke: f64,
    /// tip, left, right of the arrowhead; none for a bone of no length
    arrow: Option<[(f64, f64); 3]>,
}

struct Sub {
    id: String,
    bone: Bone,
    label: Label,
    kind: Kind,
}

struct CauseL {
    id: String,
    bone: Bone,
    label: Label,
    bx: Rect,
    subs: Vec<Sub>,
}

struct Head {
    top_y: f64,
    bottom_y: f64,
    cx: f64,
    label: Label,
}

/// Lay `text` out at `size`, wrapped at `max_width` (a word wider than that stays whole)
fn measure(m: &Fonts, text: &str, size: f64, bold: bool, max_width: f64) -> Label {
    let w = |s: &str| if bold { m.bold_width(s, size) } else { f64::from(m.regular.width(s, size as f32)) };
    let markdown = text.len() >= 4 && text.starts_with("\"`") && text.ends_with("`\"");
    let src = if markdown { &text[1..text.len() - 1] } else { text };
    let read = read_lines(src, markdown);
    let mut lines: Vec<String> = Vec::new();
    for line in &read {
        if line.is_empty() {
            lines.push(String::new());
            continue;
        }
        if max_width.is_infinite() || w(line) <= max_width {
            lines.push(line.clone());
            continue;
        }
        let space = w(" ");
        let (mut start, mut cur_w, mut end, mut at) = (0usize, 0.0f64, 0usize, 0usize);
        for word in line.split(' ') {
            let ww = w(word);
            if at == start {
                cur_w = ww;
            } else if cur_w + space + ww <= max_width {
                cur_w += space + ww;
            } else {
                lines.push(line[start..end].to_string());
                start = at;
                cur_w = ww;
            }
            end = at + word.len();
            at = end + 1;
        }
        lines.push(line[start..end].to_string());
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    let widths: Vec<f64> = lines.iter().map(|l| w(l)).collect();
    let width = widths.iter().copied().fold(0.0, f64::max);
    let lh = size * LINE_HEIGHT;
    Label { r: Rect { x: 0.0, y: 0.0, w: width, h: lines.len() as f64 * lh }, lines, widths, line_height: lh, baseline: size * ASCENT }
}

/// the regular face, and the same variable font at weight 700 for the effect (Mermaid measures
/// and draws the head's text in the bold face)
struct Fonts<'a> {
    regular: &'a Metrics<'a>,
    bold: ttf_parser::Face<'static>,
}

impl Fonts<'_> {
    fn new<'a>(regular: &'a Metrics<'a>) -> Fonts<'a> {
        let mut bold = ttf_parser::Face::parse(include_bytes!("../../assets/Arimo.ttf"), 0).expect("font parses");
        bold.set_variation(ttf_parser::Tag::from_bytes(b"wght"), 700.0);
        Fonts { regular, bold }
    }

    fn bold_width(&self, s: &str, size: f64) -> f64 {
        let upem = f64::from(self.bold.units_per_em());
        let mut t = 0.0;
        for ch in s.chars() {
            let adv = self.bold.glyph_index(ch).and_then(|g| self.bold.glyph_hor_advance(g)).map_or(upem * 0.6, f64::from);
            t += adv;
        }
        t * size / upem
    }
}

fn place(mut l: Label, kind: Kind, ax: f64, ay: f64) -> Label {
    let (w, h) = (l.r.w, l.r.h);
    let extra = (h - l.line_height).max(0.0) / 2.0;
    let mut x = ax - w;
    let mut y = ay - h / 2.0;
    match kind {
        Kind::Cause => x = ax - w / 2.0,
        Kind::Up => y = ay - extra - l.baseline,
        Kind::Down => y = ay - extra,
        Kind::Align => {}
    }
    l.r = Rect { x, y, w, h };
    l
}

fn arrow_of(s: Seg, stroke: f64) -> Option<[(f64, f64); 3]> {
    let len = (s.x2 - s.x1).hypot(s.y2 - s.y1);
    if len == 0.0 {
        return None;
    }
    let size = ARROW * stroke;
    let (ux, uy) = ((s.x2 - s.x1) / len, (s.y2 - s.y1) / len);
    let base = (s.x1 + ux * size, s.y1 + uy * size);
    let (px, py) = (-uy * size / 2.0, ux * size / 2.0);
    Some([(s.x1, s.y1), (base.0 + px, base.1 + py), (base.0 - px, base.1 - py)])
}

fn bone(seg: Seg, stroke: f64) -> Bone {
    Bone { seg, stroke, arrow: arrow_of(seg, stroke) }
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn count(c: &Cause) -> usize {
    // descendants, without recursion deeper than Mermaid's own nesting limit allows
    let mut n = 0;
    let mut stack: Vec<&Cause> = c.causes.iter().collect();
    while let Some(x) = stack.pop() {
        n += 1;
        stack.extend(x.causes.iter());
    }
    n
}

struct Entry<'a> {
    cause: &'a Cause,
    id: String,
    depth: usize,
    parent: Option<usize>,
}

/// Mermaid's `flattenTree`: one entry per descendant, each sibling list reversed on the upper
/// side, and each entry's slot along the cause's bone
fn flatten<'a>(cause: &'a Cause, cid: &str, upper: bool) -> (Vec<Entry<'a>>, Vec<usize>) {
    struct Frame<'a> {
        nodes: Vec<&'a Cause>,
        ids: Vec<String>,
        at: usize,
        owner: Option<usize>,
        depth: usize,
    }
    let order = |c: &'a Cause, id: &str| -> (Vec<&'a Cause>, Vec<String>) {
        let mut v: Vec<(&Cause, String)> = c.causes.iter().enumerate().map(|(i, k)| (k, format!("{id}.{}", i + 1))).collect();
        if upper {
            v.reverse();
        }
        v.into_iter().unzip()
    };
    let mut entries: Vec<Entry> = vec![];
    let mut slots: Vec<usize> = vec![];
    let mut next = 0;
    let (nodes, ids) = order(cause, cid);
    let mut stack = vec![Frame { nodes, ids, at: 0, owner: None, depth: 2 }];
    while let Some(f) = stack.last_mut() {
        if f.at >= f.nodes.len() {
            let f = stack.pop().unwrap();
            if f.depth % 2 == 0 {
                if let Some(o) = f.owner {
                    slots[o] = next;
                    next += 1;
                }
            }
            continue;
        }
        let child = f.nodes[f.at];
        let id = f.ids[f.at].clone();
        f.at += 1;
        let (owner, depth) = (f.owner, f.depth);
        let index = entries.len();
        entries.push(Entry { cause: child, id: id.clone(), depth, parent: owner });
        slots.push(0);
        let flat = depth % 2 == 0;
        if flat {
            slots[index] = next;
            next += 1;
        }
        if !child.causes.is_empty() {
            let (nodes, ids) = order(child, &id);
            stack.push(Frame { nodes, ids, at: 0, owner: Some(index), depth: depth + 1 });
        } else if !flat {
            slots[index] = next;
            next += 1;
        }
    }
    (entries, slots)
}

struct ParentBone {
    seg: Seg,
    child_count: usize,
    placed: usize,
}

struct Cfg {
    padding: f64,
    font: f64,
}

struct Layout {
    spine_y: f64,
    spine: Option<Seg>,
    head: Option<Head>,
    causes: Vec<CauseL>,
    bounds: Rect,
    head_font: f64,
}

fn layout(doc: &Document, cfg: &Cfg, m: &Fonts) -> Layout {
    let (cos, sin) = angle();
    let pad = cfg.padding;
    let Some(effect) = &doc.effect else {
        return Layout { spine_y: SPINE_BASE, spine: None, head: None, causes: vec![], bounds: Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }.grow(pad), head_font: HEAD_FONT };
    };
    let fs = cfg.font;
    // each side's length
    let mut stats = [(0usize, 0usize); 2];
    for (i, c) in doc.causes.iter().enumerate() {
        let n = count(c);
        let s = &mut stats[i % 2];
        s.0 += n;
        s.1 = s.1.max(n);
    }
    let total = stats[0].0 + stats[1].0;
    let share = |n: usize| if total > 0 { SIDE_MIN.max(SIDE_POOL * (n as f64 / total as f64)) } else { SPINE_BASE };
    let slot = SLOT_FACTOR * fs;
    let sides = [share(stats[0].0).max(stats[0].1 as f64 * slot), share(stats[1].0).max(stats[1].1 as f64 * slot)];
    let spine_y = sides[0].max(SPINE_BASE);

    // head
    let text = measure(m, &effect.text, HEAD_FONT, true, EFFECT_WRAP * HEAD_FONT / WRAP_REF);
    let hw = HEAD_MIN_W.max(text.r.w + HEAD_PAD_X);
    let hh = HEAD_MIN_H.max(text.r.h * HEAD_LINES + HEAD_PAD_Y);
    let (tw, th) = (text.r.w, text.r.h);
    let mut hl = text;
    hl.r = Rect { x: (hw - tw) / 2.0 + HEAD_NUDGE, y: spine_y - th / 2.0, w: tw, h: th };
    let head = Head { top_y: spine_y - hh / 2.0, bottom_y: spine_y + hh / 2.0, cx: hw * HEAD_CONTROL, label: hl };

    let sub_wrap = SUB_WRAP * fs / WRAP_REF;
    let mut pairs_out: Vec<CauseL> = Vec::with_capacity(doc.causes.len());
    let mut spine_x = if doc.causes.is_empty() { 0.0 } else { FIRST_PAIR_X };
    let mut p = 0;
    while p * 2 < doc.causes.len() {
        struct Member<'a> {
            cause: &'a Cause,
            id: String,
            upper: bool,
            seg: Seg,
            dy: f64,
            label: Label,
            bx: Rect,
        }
        let mut members: Vec<Member> = vec![];
        for index in [p * 2, p * 2 + 1] {
            let Some(cause) = doc.causes.get(index) else { continue };
            let upper = index % 2 == 0;
            let dir = if upper { -1.0 } else { 1.0 };
            let text = measure(m, &cause.text, fs, false, f64::INFINITY);
            let length = sides[index % 2] * if cause.causes.is_empty() { LEAF_FACTOR } else { 1.0 };
            let clear = (text.r.h / 2.0 + BOX_PAD_Y - LABEL_OFFSET) / sin;
            let line_len = length.max(clear);
            let dy = sin * line_len * dir;
            let seg = Seg { x1: spine_x, y1: spine_y, x2: spine_x - cos * line_len, y2: spine_y + dy };
            let label = place(text, Kind::Cause, seg.x2, seg.y2 + LABEL_OFFSET * dir);
            let r = label.r;
            let bx = Rect { x: r.x - BOX_PAD_X, y: r.y - BOX_PAD_Y, w: r.w + 2.0 * BOX_PAD_X, h: r.h + 2.0 * BOX_PAD_Y };
            members.push(Member { cause, id: format!("{}", index + 1), upper, seg, dy, label, bx });
        }
        // a pair whose cause boxes would reach over the head's back starts further left
        let mut over = 0.0f64;
        for mb in &members {
            if mb.bx.y < head.bottom_y && mb.bx.y + mb.bx.h > head.top_y {
                over = over.max(mb.bx.x + mb.bx.w);
            }
        }
        let mut left = f64::INFINITY;
        for mut mb in members {
            if over != 0.0 {
                mb.seg.x1 -= over;
                mb.seg.x2 -= over;
                mb.label.r.x -= over;
                mb.bx.x -= over;
            }
            let seg = mb.seg;
            let dir = if mb.upper { -1.0 } else { 1.0 };
            let cid = format!("cause:{}", mb.id);
            let (entries, slots) = flatten(mb.cause, &mb.id, mb.upper);
            let nslots = entries.len();
            let slot_y = |s: usize| seg.y1 + mb.dy * ((s + 1) as f64 / (nslots + 1) as f64);
            let mut cause_parent = ParentBone { seg, child_count: mb.cause.causes.len(), placed: 0 };
            let mut parents: std::collections::HashMap<usize, ParentBone> = Default::default();
            let odd = if mb.upper { Kind::Up } else { Kind::Down };
            let mut subs: Vec<Sub> = Vec::with_capacity(entries.len());
            for (i, e) in entries.iter().enumerate() {
                let y = slot_y(slots[i]);
                let parent = match e.parent {
                    None => &mut cause_parent,
                    Some(pi) => parents.get_mut(&pi).unwrap(),
                };
                let from = parent.seg;
                let child_count = e.cause.causes.len();
                let (sub, kind);
                if e.depth % 2 == 0 {
                    let reach = from.y2 - from.y1;
                    let x0 = lerp(from.x1, from.x2, if reach != 0.0 { (y - from.y1) / reach } else { 0.5 });
                    let len = if child_count > 0 { BONE_BASE + child_count as f64 * BONE_PER_CHILD } else { BONE_STUB };
                    sub = Seg { x1: x0, y1: y, x2: x0 - len, y2: y };
                    kind = Kind::Align;
                } else {
                    let nth = parent.placed;
                    parent.placed += 1;
                    let x0 = lerp(from.x1, from.x2, (parent.child_count - nth) as f64 / (parent.child_count + 1) as f64);
                    sub = Seg { x1: x0, y1: from.y1, x2: x0 - cos * ((y - from.y1) / (sin * dir)), y2: y };
                    kind = odd;
                }
                if child_count > 0 {
                    parents.insert(i, ParentBone { seg: sub, child_count, placed: 0 });
                }
                let text = measure(m, &e.cause.text, fs, false, sub_wrap);
                let label = place(text, kind, sub.x2, y);
                left = left.min(label.r.x);
                subs.push(Sub { id: format!("cause:{}", e.id), bone: bone(sub, SUB_STROKE), label, kind });
            }
            left = left.min(mb.label.r.x);
            pairs_out.push(CauseL { id: cid, bone: bone(seg, BONE_STROKE), label: mb.label, bx: mb.bx, subs });
        }
        spine_x = left;
        p += 1;
    }
    let spine = Seg { x1: spine_x, y1: spine_y, x2: 0.0, y2: spine_y };
    // bounds: everything drawn, strokes included
    let mut b = Bounds::default();
    b.rect(Rect { x: spine.x1.min(spine.x2), y: spine_y, w: (spine.x2 - spine.x1).abs(), h: 0.0 }.grow(BONE_STROKE / 2.0));
    // the head's outline: its back, the curve's extremes
    b.rect(Rect { x: 0.0, y: head.top_y, w: head.cx / 2.0, h: head.bottom_y - head.top_y }.grow(OUTLINE / 2.0));
    b.rect(head.label.r);
    let bone_box = |b: &mut Bounds, bn: &Bone| {
        let s = bn.seg;
        b.rect(Rect { x: s.x1.min(s.x2), y: s.y1.min(s.y2), w: (s.x2 - s.x1).abs(), h: (s.y2 - s.y1).abs() }.grow(bn.stroke / 2.0));
        if let Some(a) = bn.arrow {
            for (x, y) in a {
                b.point(x, y);
            }
        }
    };
    for c in &pairs_out {
        bone_box(&mut b, &c.bone);
        b.rect(c.bx.grow(OUTLINE / 2.0));
        b.rect(c.label.r);
        for s in &c.subs {
            bone_box(&mut b, &s.bone);
            b.rect(s.label.r);
        }
    }
    let bounds = b.rect_out().grow(pad);
    Layout { spine_y, spine: Some(spine), head: Some(head), causes: pairs_out, bounds, head_font: HEAD_FONT }
}

#[derive(Default)]
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    any: bool,
}

impl Bounds {
    fn point(&mut self, x: f64, y: f64) {
        if !self.any {
            *self = Bounds { x0: x, y0: y, x1: x, y1: y, any: true };
            return;
        }
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }
    fn rect(&mut self, r: Rect) {
        self.point(r.x, r.y);
        self.point(r.x + r.w, r.y + r.h);
    }
    fn rect_out(&self) -> Rect {
        Rect { x: self.x0, y: self.y0, w: self.x1 - self.x0, h: self.y1 - self.y0 }
    }
}

fn num(o: &mut String, v: f64) {
    if !v.is_finite() {
        o.push('0');
        return;
    }
    let r = (v * 100.0).round() / 100.0;
    if r == 0.0 {
        o.push('0');
        return;
    }
    let start = o.len();
    let _ = write!(o, "{r:.2}");
    if o[start..].contains('.') {
        while o.ends_with('0') {
            o.pop();
        }
        if o.ends_with('.') {
            o.pop();
        }
    }
}

fn esc(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 32 && !matches!(c, '\t' | '\n' | '\r') => {}
            c if matches!(c as u32, 0xfffe | 0xffff) => {}
            c => out.push(c),
        }
    }
}

fn attr(o: &mut String, name: &str, v: f64) {
    let _ = write!(o, " {name}=\"");
    num(o, v);
    o.push('"');
}

fn line_el(o: &mut String, class: &str, id: &str, s: Seg, stroke: f64, color: &str) {
    let _ = write!(o, "<line class=\"{class}\" data-id=\"");
    esc(id, o);
    o.push('"');
    attr(o, "x1", s.x1);
    attr(o, "y1", s.y1);
    attr(o, "x2", s.x2);
    attr(o, "y2", s.y2);
    let _ = write!(o, " fill=\"none\" stroke=\"{color}\" stroke-width=\"{stroke}\"/>");
}

fn bone_el(o: &mut String, class: &str, id: &str, b: &Bone, color: &str) {
    line_el(o, class, id, b.seg, b.stroke, color);
    if let Some([t, l, r]) = b.arrow {
        o.push_str("<path class=\"ishikawa-arrow\" data-id=\"");
        esc(id, o);
        o.push_str("\" d=\"M");
        for (i, (x, y)) in [t, l, r].iter().enumerate() {
            if i > 0 {
                o.push('L');
            }
            num(o, *x);
            o.push(',');
            num(o, *y);
        }
        let _ = write!(o, "Z\" fill=\"{color}\"/>");
    }
}

/// a label's lines, each `<tspan>` centred on the label's middle or right-aligned to its box
fn text_el(o: &mut String, l: &Label, class: &str, id: &str, fill: &str, size: f64, weight: Option<u32>, end: bool) {
    if l.lines.iter().all(|s| s.is_empty()) {
        return;
    }
    let _ = write!(o, "<text class=\"{class}\" data-id=\"");
    esc(id, o);
    let _ = write!(o, "\" fill=\"{fill}\" font-size=\"{size}\"");
    if let Some(w) = weight {
        let _ = write!(o, " font-weight=\"{w}\"");
    }
    o.push_str(if end { " text-anchor=\"start\">" } else { " text-anchor=\"middle\">" });
    let cx = l.r.x + l.r.w / 2.0;
    for (i, line) in l.lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let y = l.r.y + l.baseline + i as f64 * l.line_height;
        let x = if end { l.r.x + l.r.w - l.widths[i] } else { cx };
        o.push_str("<tspan");
        attr(o, "x", x);
        attr(o, "y", y);
        o.push('>');
        esc(line, o);
        o.push_str("</tspan>");
    }
    o.push_str("</text>");
}

fn write_svg(lay: &Layout, look: &Look, cfg: &Cfg, title: &str) -> String {
    let mut o = String::with_capacity(2048 + lay.causes.len() * 900);
    let mut b = lay.bounds;
    b.w = b.w.ceil();
    b.h = b.h.ceil();
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"");
    for (i, v) in [b.x, b.y, b.w, b.h].iter().enumerate() {
        if i > 0 {
            o.push(' ');
        }
        num(&mut o, *v);
    }
    o.push_str("\" width=\"");
    num(&mut o, b.w);
    o.push_str("\" height=\"");
    num(&mut o, b.h);
    let _ = write!(o, "\" font-family=\"{}\" role=\"img\" aria-roledescription=\"ishikawa\">", look.font);
    if !title.is_empty() {
        o.push_str("<title>");
        esc(title, &mut o);
        o.push_str("</title>");
    }
    o.push_str("<rect");
    attr(&mut o, "x", b.x);
    attr(&mut o, "y", b.y);
    attr(&mut o, "width", b.w);
    attr(&mut o, "height", b.h);
    let _ = write!(o, " fill=\"{}\"/>", look.bg);
    let (Some(head), Some(spine)) = (&lay.head, lay.spine) else {
        o.push_str("</svg>");
        return o;
    };
    let line = &look.line;
    let fill = &look.node_fill;
    let ink = &look.node_text;
    o.push_str("<g class=\"ishikawa\">");
    line_el(&mut o, "ishikawa-spine", "effect", spine, BONE_STROKE, line);
    o.push_str("<g class=\"ishikawa-head-group\" data-ast=\"effect\"><path class=\"ishikawa-head\" d=\"M0,");
    num(&mut o, head.top_y);
    o.push_str("L0,");
    num(&mut o, head.bottom_y);
    o.push_str("Q");
    num(&mut o, head.cx);
    o.push(',');
    num(&mut o, lay.spine_y);
    o.push_str(" 0,");
    num(&mut o, head.top_y);
    let _ = write!(o, "Z\" fill=\"{fill}\" stroke=\"{line}\" stroke-width=\"{OUTLINE}\"/>");
    text_el(&mut o, &head.label, "ishikawa-head-label", "effect", ink, lay.head_font, Some(600), false);
    o.push_str("</g>");
    for pair in lay.causes.chunks(2) {
        o.push_str("<g class=\"ishikawa-pair\">");
        for c in pair {
            bone_el(&mut o, "ishikawa-branch", &c.id, &c.bone, line);
            let _ = write!(o, "<g class=\"ishikawa-label-group\" data-ast=\"{}\"><rect class=\"ishikawa-label-box\"", c.id);
            attr(&mut o, "x", c.bx.x);
            attr(&mut o, "y", c.bx.y);
            attr(&mut o, "width", c.bx.w);
            attr(&mut o, "height", c.bx.h);
            let _ = write!(o, " fill=\"{fill}\" stroke=\"{line}\" stroke-width=\"{OUTLINE}\"/>");
            text_el(&mut o, &c.label, "ishikawa-label cause", &c.id, ink, cfg.font, None, false);
            o.push_str("</g>");
            for s in &c.subs {
                let _ = write!(o, "<g class=\"ishikawa-sub-group\" data-ast=\"{}\">", s.id);
                bone_el(&mut o, "ishikawa-sub-branch", &s.id, &s.bone, line);
                let class = match s.kind {
                    Kind::Align => "ishikawa-label align",
                    Kind::Up => "ishikawa-label up",
                    Kind::Down => "ishikawa-label down",
                    Kind::Cause => "ishikawa-label cause",
                };
                text_el(&mut o, &s.label, class, &s.id, &look.text, cfg.font, None, true);
                o.push_str("</g>");
            }
        }
        o.push_str("</g>");
    }
    o.push_str("</g></svg>");
    o
}

/// parse, lay out and draw an ishikawa diagram. `theme` is a preset name or a theme file (see
/// [`crate::look`]), with the diagram's own `themeVariables` on top; `fast` is accepted for the
/// shape the other diagram types share.
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc: Document = parse_with(src, &Limits::NONE)?;
    let set = crate::shared::prep::settings(src, "ishikawa");
    let name = set.theme.as_deref().unwrap_or(theme);
    let mut cfg = Cfg { padding: 20.0, font: if CLASSIC.contains(&name) { 16.0 } else { 14.0 } };
    let pad = match set.section.get("diagramPadding") {
        Some(serde_json::Value::Number(n)) => n.as_f64(),
        Some(serde_json::Value::String(t)) => t.trim().parse::<f64>().ok(),
        _ => None,
    };
    if let Some(p) = pad.filter(|p| p.is_finite() && *p >= 0.0) {
        cfg.padding = p;
    }
    let t1 = crate::clock::Instant::now();
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let fonts = Fonts::new(&metrics);
    let lay = layout(&doc, &cfg, &fonts);
    let t2 = crate::clock::Instant::now();
    let title = doc.title.as_deref().map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty()).or_else(|| lay.head.as_ref().map(|h| h.label.lines.join(" ").split_whitespace().collect::<Vec<_>>().join(" "))).unwrap_or_default();
    let svg = write_svg(&lay, &look, &cfg, &title);
    let t3 = crate::clock::Instant::now();
    let mut notes = vec![];
    if doc.effect.is_none() {
        notes.push("no effect: nothing is drawn".into());
    }
    let ms = |a: crate::clock::Instant, b: crate::clock::Instant| b.duration_since(a).as_secs_f64() * 1000.0;
    Ok(Rendered { svg, notes, phases: (ms(t0, t1), ms(t1, t2), ms(t2, t3)) })
}
