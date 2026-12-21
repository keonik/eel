//! Cynefin diagrams end to end: Mermaid text -> model -> layout -> SVG.
//!
//! The picture is Mermaid 13's: four quadrants (complex, complicated above; chaotic, clear below)
//! on a canvas of 800 x 600 px, the confusion ellipse on their meeting point, a wavy vertical
//! fold and horizontal horizon drawn from a seeded generator, the cliff between chaotic and
//! clear, the domains' names and decision models, the items as badges stepping down from each
//! domain's centre, and transitions as curves between domain centres.

use std::collections::HashMap;
use std::fmt::Write;

use super::label::read_lines;
use super::model::{DOMAIN_NAMES, Document};
use super::{Limits, parse_with};
use crate::look::{Look, mix, readable};
use crate::text::Metrics;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

// Mermaid's lengths (`cynefinRenderer.ts`)
const ELLIPSE_R: f64 = 0.15;
const LABEL_DY: f64 = -30.0;
const CONFUSION_LABEL_DY: f64 = -10.0;
const MODEL_DY: f64 = -10.0;
const PRACTICE_DY: f64 = 5.0;
const DISORDER_DY: f64 = 8.0;
const BADGE_H: f64 = 26.0;
const BADGE_PAD_X: f64 = 10.0;
const BADGE_GAP: f64 = 4.0;
const BADGE_RADIUS: f64 = 4.0;
const QUAD_TOP: f64 = 25.0;
const QUAD_TOP_BARE: f64 = 15.0;
const CONF_TOP: f64 = 22.0;
const CONF_TOP_BARE: f64 = 14.0;
const MAX_CONFUSION: usize = 3;
const BADGE_STROKE: f64 = 1.0;
const ARROW_BEND: f64 = 0.15;
const ARROW_LABEL_DY: f64 = -6.0;
const ARROW_MARKER_BOX: f64 = 10.0;
const ARROW_REF_X: f64 = 9.0;
const ARROW_REF_Y: f64 = 5.0;
const ARROW_MARKER_W: f64 = 6.0;
const TITLE_PAD_SHARE: f64 = -0.5;
const TITLE_SIZE_DELTA: f64 = 2.0;
const ELLIPSE_STROKE: f64 = 1.5;
const SEGMENTS: usize = 7;
const JITTER_SPAN: f64 = 2.0;
const CONTROL_SHARE: f64 = 1.5;
const LINE_HEIGHT: f64 = 1.15;
const ASCENT: f64 = 0.905;
// the classic family's lengths, which the other themes fall back to
const DOMAIN_FONT: f64 = 16.0;
const ITEM_FONT: f64 = 12.0;
const BOUNDARY_W: f64 = 2.0;
const CLIFF_W: f64 = 4.0;
const ARROW_W: f64 = 2.0;

const QUADRANTS: [&str; 4] = ["complex", "complicated", "chaotic", "clear"];
const DOMAINS: [&str; 5] = ["complex", "complicated", "chaotic", "clear", "confusion"];

fn meta(name: &str) -> (&'static str, &'static str) {
    match name {
        "complex" => ("Probe \u{2192} Sense \u{2192} Respond", "Emergent Practices"),
        "complicated" => ("Sense \u{2192} Analyse \u{2192} Respond", "Good Practices"),
        "clear" => ("Sense \u{2192} Categorise \u{2192} Respond", "Best Practices"),
        "chaotic" => ("Act \u{2192} Sense \u{2192} Respond", "Novel Practices"),
        _ => ("", "Disorder"),
    }
}

fn title_of(name: &str) -> String {
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn to_i32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    v.trunc().rem_euclid(4294967296.0) as u32 as i32
}

fn seeded_random(seed: f64) -> f64 {
    let mut t = to_i32(seed + f64::from(0x6d2b79f5u32));
    t = (t ^ ((t as u32) >> 15) as i32).wrapping_mul(t | 1);
    t ^= t.wrapping_add((t ^ ((t as u32) >> 7) as i32).wrapping_mul(t | 61));
    f64::from((t ^ ((t as u32) >> 14) as i32) as u32) / 4294967296.0
}

fn hash_string(s: &str) -> f64 {
    let mut hash: i32 = 0;
    for u in s.encode_utf16() {
        hash = (hash << 5).wrapping_sub(hash).wrapping_add(i32::from(u));
    }
    f64::from(hash)
}

#[derive(Clone, Copy, Default, Debug)]
struct Pt {
    x: f64,
    y: f64,
}

struct Curve {
    from: Pt,
    segs: Vec<(Pt, Pt, Pt)>,
}

impl Curve {
    fn map_y(&self, f: impl Fn(f64) -> f64) -> Curve {
        let at = |p: Pt| Pt { x: p.x, y: f(p.y) };
        Curve { from: at(self.from), segs: self.segs.iter().map(|&(a, b, c)| (at(a), at(b), at(c))).collect() }
    }

    fn bbox(&self, b: &mut Bounds) {
        let mut p = self.from;
        b.point(p.x, p.y);
        for &(c1, c2, to) in &self.segs {
            let (xl, xh) = cubic_range(p.x, c1.x, c2.x, to.x);
            let (yl, yh) = cubic_range(p.y, c1.y, c2.y, to.y);
            b.point(xl, yl);
            b.point(xh, yh);
            p = to;
        }
    }
}

fn cubic_range(p0: f64, p1: f64, p2: f64, p3: f64) -> (f64, f64) {
    let (mut lo, mut hi) = (p0.min(p3), p0.max(p3));
    let (a0, b0, c0) = (-p0 + 3.0 * p1 - 3.0 * p2 + p3, 2.0 * (p0 - 2.0 * p1 + p2), p1 - p0);
    let scale = a0.abs().max(b0.abs()).max(c0.abs());
    let mut roots = vec![];
    if scale > 0.0 {
        let (a, b, c) = (a0 / scale, b0 / scale, c0 / scale);
        if a == 0.0 {
            roots.push(-c / b);
        } else {
            let disc = b * b - 4.0 * a * c;
            if disc >= 0.0 {
                let s = disc.sqrt();
                roots.push((-b + s) / (2.0 * a));
                roots.push((-b - s) / (2.0 * a));
            }
        }
    }
    for t in roots {
        if !(t > 0.0 && t < 1.0) {
            continue;
        }
        let u = 1.0 - t;
        let v = u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3;
        lo = lo.min(v);
        hi = hi.max(v);
    }
    (lo, hi)
}

fn quad_range(p0: f64, p1: f64, p2: f64) -> (f64, f64) {
    let (mut lo, mut hi) = (p0.min(p2), p0.max(p2));
    let d = p0 - 2.0 * p1 + p2;
    if d != 0.0 {
        let t = (p0 - p1) / d;
        if t > 0.0 && t < 1.0 {
            let u = 1.0 - t;
            let v = u * u * p0 + 2.0 * u * t * p1 + t * t * p2;
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    (lo, hi)
}

fn direction(i: usize) -> f64 {
    if i % 2 == 0 { 1.0 } else { -1.0 }
}

fn fold_curve(width: f64, height: f64, seed: f64, amp: f64) -> Curve {
    let cx = width / 2.0;
    let step = height / SEGMENTS as f64;
    let pts: Vec<Pt> = (0..=SEGMENTS).map(|i| Pt { x: cx + seeded_random(seed + i as f64 * 17.0) * amp * JITTER_SPAN - amp, y: i as f64 * step }).collect();
    let segs = (0..SEGMENTS)
        .map(|i| {
            let (p0, p1) = (pts[i], pts[i + 1]);
            let mid = (p0.y + p1.y) / 2.0;
            let off = amp * CONTROL_SHARE * direction(i) * seeded_random(seed + i as f64 * 31.0 + 7.0);
            (Pt { x: p0.x + off, y: mid }, Pt { x: p1.x - off, y: mid }, p1)
        })
        .collect();
    Curve { from: pts[0], segs }
}

fn horizon_curve(width: f64, height: f64, seed: f64, amp: f64) -> Curve {
    let s = seed + 100.0;
    let cy = height / 2.0;
    let step = width / SEGMENTS as f64;
    let pts: Vec<Pt> = (0..=SEGMENTS).map(|i| Pt { x: i as f64 * step, y: cy + seeded_random(s + i as f64 * 23.0) * amp * JITTER_SPAN - amp }).collect();
    let segs = (0..SEGMENTS)
        .map(|i| {
            let (p0, p1) = (pts[i], pts[i + 1]);
            let mid = (p0.x + p1.x) / 2.0;
            let off = amp * CONTROL_SHARE * direction(i) * seeded_random(s + i as f64 * 37.0 + 11.0);
            (Pt { x: mid, y: p0.y + off }, Pt { x: mid, y: p1.y - off }, p1)
        })
        .collect();
    Curve { from: pts[0], segs }
}

fn cliff_curve(width: f64, height: f64) -> Curve {
    let cx = width / 2.0;
    let top = height * 0.5;
    let amp = width * 0.03;
    let at = |fx: f64, fy: f64| Pt { x: cx + amp * fx, y: top + (height - top) * fy };
    Curve { from: Pt { x: cx, y: top }, segs: vec![(at(1.0, 0.2), at(-1.5, 0.55), at(0.5, 0.75)), (at(-1.0, 0.85), at(0.3, 0.95), at(0.0, 1.0))] }
}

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

    fn width(&self, s: &str, size: f64, bold: bool) -> f64 {
        if !bold {
            return f64::from(self.regular.width(s, size as f32));
        }
        let upem = f64::from(self.bold.units_per_em());
        let t: f64 = s.chars().map(|ch| self.bold.glyph_index(ch).and_then(|g| self.bold.glyph_hor_advance(g)).map_or(upem * 0.6, f64::from)).sum();
        t * size / upem
    }
}

/// a measured label: lines, the box it takes, its line height and first baseline
struct Text {
    lines: Vec<String>,
    w: f64,
    h: f64,
    lh: f64,
    base: f64,
}

fn measure(f: &Fonts, text: &str, size: f64, bold: bool, markdown: bool, fixed: bool) -> Text {
    let lines: Vec<String> = if fixed { vec![text.to_string()] } else { read_lines(text, markdown) };
    let lines = if lines.is_empty() { vec![String::new()] } else { lines };
    let w = lines.iter().map(|l| f.width(l, size, bold)).fold(0.0, f64::max);
    let lh = size * LINE_HEIGHT;
    Text { h: lines.len() as f64 * lh, lines, w, lh, base: size * ASCENT }
}

impl Text {
    fn extra(&self) -> f64 {
        (self.h - self.lh).max(0.0)
    }
}

/// a text centred on (cx, cy)
struct Placed {
    x: f64,
    y: f64,
    t: Text,
}

fn centred(t: Text, cx: f64, cy: f64) -> Placed {
    Placed { x: cx - t.w / 2.0, y: cy - t.h / 2.0, t }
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
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if !self.any {
            *self = Bounds { x0: x, y0: y, x1: x, y1: y, any: true };
            return;
        }
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.point(x, y);
        self.point(x + w, y + h);
    }
    fn grown(&mut self, x: f64, y: f64, w: f64, h: f64, d: f64) {
        self.rect(x - d, y - d, w + 2.0 * d, h + 2.0 * d);
    }
}

struct Opts {
    width: f64,
    height: f64,
    padding: f64,
    descriptions: bool,
    amplitude: f64,
    seed: f64,
}

fn options(set: &serde_json::Map<String, serde_json::Value>) -> Opts {
    let num = |k: &str| match set.get(k) {
        Some(serde_json::Value::Number(n)) => n.as_f64().filter(|v| v.is_finite()),
        _ => None,
    };
    // Mermaid's own bounds (positive sizes that keep the canvas finite), and a canvas of at most a
    // million pixels a side, which an SVG reader can still draw
    let fits = |w: f64, h: f64, p: f64| ((w + 2.0 * p) * 16.0).is_finite() && ((h + 2.0 * p) * 16.0).is_finite() && w + 2.0 * p <= 1e6 && h + 2.0 * p <= 1e6;
    let mut o = Opts { width: 800.0, height: 600.0, padding: 40.0, descriptions: true, amplitude: 8.0, seed: 0.0 };
    if let Some(v) = num("width").filter(|v| *v >= 1.0) {
        if fits(v, o.height, o.padding) {
            o.width = v;
        }
    }
    if let Some(v) = num("height").filter(|v| *v >= 1.0) {
        if fits(o.width, v, o.padding) {
            o.height = v;
        }
    }
    if let Some(v) = num("padding").filter(|v| *v >= 0.0) {
        if fits(o.width, o.height, v) {
            o.padding = v;
        }
    }
    if let Some(v) = num("boundaryAmplitude") {
        o.amplitude = v.clamp(0.0, 50.0);
    }
    if let Some(v) = num("seed") {
        o.seed = v;
    }
    if let Some(v) = set.get("showDomainDescriptions") {
        o.descriptions = match v {
            serde_json::Value::Bool(b) => *b,
            serde_json::Value::Null => false,
            serde_json::Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
            serde_json::Value::String(s) => !s.is_empty(),
            _ => true,
        };
    }
    o
}

struct Quad {
    name: &'static str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    cx: f64,
    cy: f64,
}

struct Badge {
    domain: &'static str,
    id: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    label: Placed,
}

struct Trans {
    from: &'static str,
    to: &'static str,
    start: Pt,
    ctl: Pt,
    end: Pt,
    head: [Pt; 3],
    label: Option<Placed>,
}

struct Layout {
    o: Opts,
    rows: (f64, f64),
    quads: Vec<Quad>,
    ellipse: (f64, f64, f64, f64),
    fold: Curve,
    horizon: Curve,
    cliff: Curve,
    labels: Vec<(&'static str, Placed)>,
    subtitles: Vec<(&'static str, Placed)>,
    items: Vec<Badge>,
    overflow: Option<Badge>,
    trans: Vec<Trans>,
    title: Option<Placed>,
    declared: Vec<&'static str>,
    vb: (f64, f64, f64, f64),
}

fn first_badge_top(name: &str, desc: bool) -> f64 {
    if name == "confusion" {
        if desc { CONF_TOP } else { CONF_TOP_BARE }
    } else if desc {
        QUAD_TOP
    } else {
        QUAD_TOP_BARE
    }
}

fn layout(doc: &Document, o: Opts, f: &Fonts, seed_name: &str) -> Layout {
    let hw = o.width / 2.0;
    let hh = o.height / 2.0;
    let declared = |name: &str| doc.domains.iter().find(|d| d.name == name);
    // items, measured once: they size the rows and fill the badges
    let mut lists: HashMap<&str, Vec<Text>> = HashMap::new();
    for name in DOMAINS {
        if let Some(d) = declared(name) {
            if !d.items.is_empty() {
                let shown = if name == "confusion" { &d.items[..d.items.len().min(MAX_CONFUSION)] } else { &d.items[..] };
                lists.insert(name, shown.iter().map(|i| measure(f, &i.label, ITEM_FONT, false, i.markdown, false)).collect());
            }
        }
    }
    let row = |names: [&str; 2]| {
        let mut height = hh;
        for n in names {
            if let Some(ls) = lists.get(n) {
                let mut end = hh / 2.0 + first_badge_top(n, o.descriptions);
                for t in ls {
                    end += BADGE_H + t.extra() + BADGE_GAP;
                }
                height = height.max(end);
            }
        }
        height
    };
    let rows = (row(["complex", "complicated"]), row(["chaotic", "clear"]));
    let total_h = rows.0 + rows.1;
    let seed = if o.seed.is_finite() && o.seed != 0.0 { o.seed } else { hash_string(seed_name) };
    let fold = fold_curve(o.width, total_h, seed, o.amplitude);
    let mut horizon = horizon_curve(o.width, o.height, seed, o.amplitude);
    let mut cliff = cliff_curve(o.width, o.height);
    if rows.0 != hh || rows.1 != hh {
        horizon = horizon.map_y(|y| y - hh + rows.0);
        cliff = cliff.map_y(|y| rows.0 + (y - hh) * (rows.1 / hh));
    }
    let corner = |n: &str| match n {
        "complex" => (0.0, 0.0, rows.0),
        "complicated" => (hw, 0.0, rows.0),
        "chaotic" => (0.0, rows.0, rows.1),
        _ => (hw, rows.0, rows.1),
    };
    let quads: Vec<Quad> = QUADRANTS
        .iter()
        .map(|&name| {
            let (x, y, h) = corner(name);
            Quad { name, x, y, w: hw, h, cx: x + hw / 2.0, cy: y + hh / 2.0 }
        })
        .collect();
    let (ex, ey, erx, ery) = (o.width / 2.0, rows.0, o.width * ELLIPSE_R, o.height * ELLIPSE_R);
    let center = |n: &str| if n == "confusion" { (ex, ey) } else { let q = quads.iter().find(|q| q.name == n).unwrap(); (q.cx, q.cy) };
    // names and subtitles
    let desc = o.descriptions;
    let mut labels = vec![];
    for q in &quads {
        labels.push((q.name, centred(measure(f, &title_of(q.name), DOMAIN_FONT, true, false, true), q.cx, q.cy + if desc { LABEL_DY } else { 0.0 })));
    }
    labels.push(("confusion", centred(measure(f, "Confusion", DOMAIN_FONT, true, false, true), ex, ey + if desc { CONFUSION_LABEL_DY } else { 0.0 })));
    let mut subtitles = vec![];
    if desc {
        let sub = ITEM_FONT - 1.0;
        for q in &quads {
            let (m, p) = meta(q.name);
            subtitles.push((q.name, centred(measure(f, m, sub, false, false, true), q.cx, q.cy + MODEL_DY)));
            subtitles.push((q.name, centred(measure(f, p, sub, false, false, true), q.cx, q.cy + PRACTICE_DY)));
        }
        subtitles.push(("confusion", centred(measure(f, "Disorder", sub, false, false, true), ex, ey + DISORDER_DY)));
    }
    // badges
    let mut items = vec![];
    let mut overflow = None;
    for name in DOMAINS {
        let (Some(d), Some(texts)) = (declared(name), lists.remove(name)) else { continue };
        let (cx, cy) = center(name);
        let mut top = cy + first_badge_top(name, desc);
        let mut badge = |t: Text, id: String| {
            let w = t.w + BADGE_PAD_X * 2.0;
            let h = BADGE_H + t.extra();
            let b = Badge { domain: name, id, x: cx - w / 2.0, y: top, w, h, label: centred(t, cx, top + h / 2.0) };
            top += h + BADGE_GAP;
            b
        };
        let shown = texts.len();
        for (t, item) in texts.into_iter().zip(d.items.iter()) {
            items.push(badge(t, item.label.clone()));
        }
        let more = d.items.len() - shown;
        if more > 0 {
            overflow = Some(badge(measure(f, &format!("+{more} more"), ITEM_FONT, false, false, true), String::new()));
        }
    }
    // transitions
    let trans_font = ITEM_FONT - 1.0;
    let mut trans = vec![];
    for t in &doc.transitions {
        if t.from == t.to {
            continue;
        }
        let (s, e) = (center(t.from), center(t.to));
        let (dx, dy) = (e.0 - s.0, e.1 - s.1);
        let len = dx.hypot(dy);
        let bend = len * ARROW_BEND;
        let (nx, ny) = if len == 0.0 { (0.0, 0.0) } else { (-dy / len, dx / len) };
        let ctl = Pt { x: (s.0 + e.0) / 2.0 + nx * bend, y: (s.1 + e.1) / 2.0 + ny * bend };
        let end = Pt { x: e.0, y: e.1 };
        // the marker: `M 0 0 L 10 5 L 0 10 z`, `markerWidth 6` stroke widths wide, `refX 9 refY 5`
        let (ux0, uy0) = (end.x - ctl.x, end.y - ctl.y);
        let l = ux0.hypot(uy0);
        let (ux, uy) = if l == 0.0 { (1.0, 0.0) } else { (ux0 / l, uy0 / l) };
        let unit = ARROW_MARKER_W * ARROW_W / ARROW_MARKER_BOX;
        let at = |mx: f64, my: f64| {
            let (along, across) = ((mx - ARROW_REF_X) * unit, (my - ARROW_REF_Y) * unit);
            Pt { x: end.x + along * ux - across * uy, y: end.y + along * uy + across * ux }
        };
        let head = [at(0.0, 0.0), at(ARROW_MARKER_BOX, ARROW_REF_Y), at(0.0, ARROW_MARKER_BOX)];
        let label = t.label.as_ref().map(|l| {
            let text = measure(f, l, trans_font, false, t.markdown, false);
            // the last line's baseline 6 above the control point; more lines grow up
            let y = ctl.y + ARROW_LABEL_DY - text.base - text.extra();
            Placed { x: ctl.x - text.w / 2.0, y, t: text }
        });
        trans.push(Trans { from: t.from, to: t.to, start: Pt { x: s.0, y: s.1 }, ctl, end, head, label });
    }
    let title = doc.title.as_ref().map(|t| {
        let text = measure(f, t, DOMAIN_FONT + TITLE_SIZE_DELTA, true, false, false);
        let last = o.padding * TITLE_PAD_SHARE;
        let y = last + text.lh / 2.0 - text.h;
        Placed { x: o.width / 2.0 - text.w / 2.0, y, t: text }
    });
    // bounds: v12's viewBox, grown over everything drawn
    let mut b = Bounds::default();
    b.rect(-o.padding, -o.padding, o.width + 2.0 * o.padding, total_h.max(o.height) + 2.0 * o.padding);
    for q in &quads {
        b.rect(q.x, q.y, q.w, q.h);
    }
    b.grown(ex - erx, ey - ery, 2.0 * erx, 2.0 * ery, ELLIPSE_STROKE / 2.0);
    let mut cb = Bounds::default();
    fold.bbox(&mut cb);
    b.grown(cb.x0, cb.y0, cb.x1 - cb.x0, cb.y1 - cb.y0, BOUNDARY_W / 2.0);
    let mut cb = Bounds::default();
    horizon.bbox(&mut cb);
    b.grown(cb.x0, cb.y0, cb.x1 - cb.x0, cb.y1 - cb.y0, BOUNDARY_W / 2.0);
    let mut cb = Bounds::default();
    cliff.bbox(&mut cb);
    b.grown(cb.x0, cb.y0, cb.x1 - cb.x0, cb.y1 - cb.y0, CLIFF_W / 2.0);
    for (_, p) in labels.iter().chain(subtitles.iter()) {
        b.rect(p.x, p.y, p.t.w, p.t.h);
    }
    for bd in items.iter().chain(overflow.iter()) {
        b.grown(bd.x, bd.y, bd.w, bd.h, BADGE_STROKE / 2.0);
        b.rect(bd.label.x, bd.label.y, bd.label.t.w, bd.label.t.h);
    }
    for t in &trans {
        let (xl, xh) = quad_range(t.start.x, t.ctl.x, t.end.x);
        let (yl, yh) = quad_range(t.start.y, t.ctl.y, t.end.y);
        b.grown(xl, yl, xh - xl, yh - yl, ARROW_W / 2.0);
        for p in t.head {
            b.point(p.x, p.y);
        }
        if let Some(l) = &t.label {
            b.rect(l.x, l.y, l.t.w, l.t.h);
        }
    }
    if let Some(t) = &title {
        b.rect(t.x, t.y, t.t.w, t.t.h);
    }
    let vb = (b.x0 + o.padding, b.y0 + o.padding, b.x1 - b.x0, b.y1 - b.y0);
    Layout { declared: doc.domains.iter().map(|d| d.name).collect(), o, rows, quads, ellipse: (ex, ey, erx, ery), fold, horizon, cliff, labels, subtitles, items, overflow, trans, title, vb }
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

fn curve_d(o: &mut String, c: &Curve) {
    o.push('M');
    num(o, c.from.x);
    o.push(',');
    num(o, c.from.y);
    for (i, (a, b, t)) in c.segs.iter().enumerate() {
        o.push(if i == 0 { 'C' } else { ' ' });
        for (j, p) in [a, b, t].iter().enumerate() {
            if j > 0 {
                o.push(' ');
            }
            num(o, p.x);
            o.push(',');
            num(o, p.y);
        }
    }
}

struct Style {
    bold: bool,
    italic: bool,
}

/// a text: one `<text>`, a `<tspan>` per line when it has several, centred on its box
fn text_el(o: &mut String, p: &Placed, class: &str, id: &str, fill: &str, size: f64, st: &Style, dx: f64, dy: f64) {
    if p.t.lines.iter().all(|s| s.is_empty()) {
        return;
    }
    let _ = write!(o, "<text class=\"{class}\"");
    if !id.is_empty() {
        o.push_str(" data-id=\"");
        esc(id, o);
        o.push('"');
    }
    let _ = write!(o, " fill=\"{fill}\" font-size=\"{size}\"");
    if st.bold {
        o.push_str(" font-weight=\"bold\"");
    }
    if st.italic {
        o.push_str(" font-style=\"italic\"");
    }
    o.push_str(" text-anchor=\"middle\">");
    let cx = p.x + p.t.w / 2.0 - dx;
    for (i, line) in p.t.lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        o.push_str("<tspan");
        attr(o, "x", cx);
        attr(o, "y", p.y - dy + p.t.base + i as f64 * p.t.lh);
        o.push('>');
        esc(line, o);
        o.push_str("</tspan>");
    }
    o.push_str("</text>");
}

/// the fill of a domain: the series colour, tinted toward the canvas
struct Paints {
    series: [String; 5],
    tint: [String; 5],
    badge: [String; 5],
    boundary: String,
    cliff: String,
    arrow: String,
    text: String,
}

fn domain_ix(name: &str) -> usize {
    DOMAINS.iter().position(|d| *d == name).unwrap_or(0)
}

fn paints(look: &Look) -> Paints {
    // complex, complicated, chaotic, clear, confusion: green, blue, orange, yellow, purple
    let series = [1usize, 6, 2, 4, 3].map(|i| look.series(i));
    let tint = |t: f32| series.clone().map(|c| mix(&c, &look.bg, t));
    // Mermaid's cliff is dark red (light red on dark canvases); pulled to a contrast that reads
    let cliff = readable(if look.dark { "#ff6b6b" } else { "#8b0000" }, &look.bg, 3.0);
    Paints { tint: tint(0.16), badge: tint(0.26), series, boundary: look.line.clone(), cliff, arrow: look.line.clone(), text: look.text.clone() }
}

fn write_svg(l: &Layout, look: &Look, title: &str, desc: &str) -> String {
    let p = paints(look);
    let mut o = String::with_capacity(4096 + l.items.len() * 500);
    let (vx, vy) = (l.vb.0, l.vb.1);
    let (vw, vh) = (l.vb.2.ceil(), l.vb.3.ceil());
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"");
    for (i, v) in [vx, vy, vw, vh].iter().enumerate() {
        if i > 0 {
            o.push(' ');
        }
        num(&mut o, *v);
    }
    o.push_str("\" width=\"");
    num(&mut o, vw);
    o.push_str("\" height=\"");
    num(&mut o, vh);
    let _ = write!(o, "\" font-family=\"{}\" role=\"img\" aria-roledescription=\"cynefin\">", look.font);
    if !title.is_empty() {
        o.push_str("<title>");
        esc(title, &mut o);
        o.push_str("</title>");
    }
    if !desc.is_empty() {
        o.push_str("<desc>");
        esc(desc, &mut o);
        o.push_str("</desc>");
    }
    o.push_str("<rect");
    attr(&mut o, "x", vx);
    attr(&mut o, "y", vy);
    attr(&mut o, "width", vw);
    attr(&mut o, "height", vh);
    let _ = write!(o, " fill=\"{}\"/>", look.bg);
    o.push_str("<g transform=\"translate(");
    num(&mut o, l.o.padding);
    o.push(',');
    num(&mut o, l.o.padding);
    o.push_str(")\"><g class=\"cynefin-backgrounds\">");
    for q in &l.quads {
        let _ = write!(o, "<rect class=\"cynefinDomain\" data-id=\"{}\"", q.name);
        if l.declared.contains(&q.name) {
            let _ = write!(o, " data-ast=\"d:{}\"", q.name);
        }
        attr(&mut o, "x", q.x);
        attr(&mut o, "y", q.y);
        attr(&mut o, "width", q.w);
        attr(&mut o, "height", q.h);
        let _ = write!(o, " fill=\"{}\" fill-opacity=\"0.16\" stroke=\"none\"/>", p.series[domain_ix(q.name)]);
    }
    o.push_str("</g><g class=\"cynefin-boundaries\">");
    for c in [&l.fold, &l.horizon] {
        let _ = write!(o, "<path class=\"cynefinBoundary\" fill=\"none\" stroke=\"{}\" stroke-width=\"{BOUNDARY_W}\" stroke-dasharray=\"6 3\" d=\"", p.boundary);
        curve_d(&mut o, c);
        o.push_str("\"/>");
    }
    let _ = write!(o, "<path class=\"cynefinCliff\" d=\"");
    curve_d(&mut o, &l.cliff);
    let _ = write!(o, "\" fill=\"none\" stroke=\"{}\" stroke-width=\"{CLIFF_W}\"/></g>", p.cliff);
    let (ex, ey, rx, ry) = l.ellipse;
    o.push_str("<path class=\"cynefinConfusion\" data-id=\"confusion\"");
    if l.declared.contains(&"confusion") {
        o.push_str(" data-ast=\"d:confusion\"");
    }
    o.push_str(" d=\"M");
    num(&mut o, ex - rx);
    o.push(',');
    num(&mut o, ey);
    for to in [ex + rx, ex - rx] {
        o.push('A');
        num(&mut o, rx);
        o.push(',');
        num(&mut o, ry);
        o.push_str(" 0 1,1 ");
        num(&mut o, to);
        o.push(',');
        num(&mut o, ey);
    }
    let _ = write!(o, "Z\" fill=\"{}\" fill-opacity=\"0.2\" stroke=\"{}\" stroke-width=\"{ELLIPSE_STROKE}\" stroke-dasharray=\"4 2\"/>", p.series[4], p.boundary);
    // the labels sit on a domain's tint over the canvas: pull the ink to a readable contrast
    let ink = |d: &str| readable(&p.text, &mix(&p.tint[domain_ix(d)], &look.bg, 1.0), 4.5);
    o.push_str("<g class=\"cynefin-labels\">");
    for (d, t) in &l.labels {
        text_el(&mut o, t, "cynefinDomainLabel", d, &ink(d), DOMAIN_FONT, &Style { bold: true, italic: false }, 0.0, 0.0);
    }
    o.push_str("</g>");
    if l.o.descriptions {
        o.push_str("<g class=\"cynefin-subtitles\">");
        for (d, t) in &l.subtitles {
            text_el(&mut o, t, "cynefinSubtitle", d, &ink(d), ITEM_FONT - 1.0, &Style { bold: false, italic: true }, 0.0, 0.0);
        }
        o.push_str("</g>");
    }
    o.push_str("<g class=\"cynefin-items\">");
    for (k, b) in l.items.iter().chain(l.overflow.iter()).enumerate() {
        let is_more = l.overflow.is_some() && k == l.items.len();
        let fill = &p.badge[domain_ix(b.domain)];
        o.push_str("<g");
        if !is_more {
            o.push_str(" data-id=\"");
            esc(&b.id, &mut o);
            let _ = write!(o, "\" data-ast=\"i:{}/", b.domain);
            esc(&b.id, &mut o);
            o.push('"');
        }
        o.push_str(" transform=\"translate(");
        num(&mut o, b.x);
        o.push(',');
        num(&mut o, b.y);
        let _ = write!(o, ")\"><rect class=\"{}\"", if is_more { "cynefinItemOverflow" } else { "cynefinItem" });
        attr(&mut o, "x", 0.0);
        attr(&mut o, "y", 0.0);
        attr(&mut o, "width", b.w);
        attr(&mut o, "height", b.h);
        let _ = write!(o, " rx=\"{BADGE_RADIUS}\" ry=\"{BADGE_RADIUS}\" fill=\"{fill}\" stroke=\"{}\" stroke-width=\"{BADGE_STROKE}\"", p.boundary);
        if is_more {
            o.push_str(" stroke-dasharray=\"3 2\"");
        }
        o.push_str("/>");
        let ink = readable(&p.text, fill, 4.5);
        text_el(&mut o, &b.label, "cynefinItemText", "", &ink, ITEM_FONT, &Style { bold: false, italic: false }, b.x, b.y);
        o.push_str("</g>");
    }
    o.push_str("</g>");
    if !l.trans.is_empty() {
        o.push_str("<g class=\"cynefin-arrows\">");
        for t in &l.trans {
            let id = format!("{}-{}", t.from, t.to);
            let _ = write!(o, "<path class=\"cynefinArrowLine\" data-id=\"{id}\" d=\"M");
            num(&mut o, t.start.x);
            o.push(',');
            num(&mut o, t.start.y);
            o.push('Q');
            num(&mut o, t.ctl.x);
            o.push(',');
            num(&mut o, t.ctl.y);
            o.push(' ');
            num(&mut o, t.end.x);
            o.push(',');
            num(&mut o, t.end.y);
            let _ = write!(o, "\" fill=\"none\" stroke=\"{}\" stroke-width=\"{ARROW_W}\"/><path class=\"cynefinArrowHead\" data-id=\"{id}\" d=\"M", p.arrow);
            for (i, h) in t.head.iter().enumerate() {
                if i > 0 {
                    o.push('L');
                }
                num(&mut o, h.x);
                o.push(',');
                num(&mut o, h.y);
            }
            let _ = write!(o, "Z\" fill=\"{}\" stroke=\"none\"/>", p.arrow);
            if let Some(lb) = &t.label {
                text_el(&mut o, lb, "cynefinArrowLabel", &id, &p.text, ITEM_FONT - 1.0, &Style { bold: false, italic: false }, 0.0, 0.0);
            }
        }
        o.push_str("</g>");
    }
    if let Some(t) = &l.title {
        text_el(&mut o, t, "cynefinTitle", "title", &p.text, DOMAIN_FONT + TITLE_SIZE_DELTA, &Style { bold: true, italic: false }, 0.0, 0.0);
    }
    let _ = l.rows;
    o.push_str("</g></svg>");
    o
}

/// parse, lay out and draw a cynefin diagram. `theme` is a preset name or a theme file (see
/// [`crate::look`]), with the diagram's own `themeVariables` on top; `fast` is accepted for the
/// shape the other diagram types share. The boundaries' random waves come from the `seed` of the
/// `cynefin` config, or, with none, from a fixed seed (Mermaid seeds with the diagram's id).
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc: Document = parse_with(src, &Limits::NONE)?;
    let set = crate::shared::prep::settings(src, "cynefin");
    let opts = options(&set.section);
    let t1 = crate::clock::Instant::now();
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let fonts = Fonts::new(&metrics);
    let lay = layout(&doc, opts, &fonts, "eel-cynefin");
    let t2 = crate::clock::Instant::now();
    let _ = DOMAIN_NAMES;
    let svg = write_svg(&lay, &look, &doc.acc_title, &doc.acc_descr);
    let t3 = crate::clock::Instant::now();
    let mut notes = vec![];
    if doc.domains.iter().any(|d| d.items.iter().any(|i| i.markdown)) || doc.transitions.iter().any(|t| t.markdown) {
        notes.push("markdown strings are drawn as plain text".into());
    }
    let ms = |a: crate::clock::Instant, b: crate::clock::Instant| b.duration_since(a).as_secs_f64() * 1000.0;
    Ok(Rendered { svg, notes, phases: (ms(t0, t1), ms(t1, t2), ms(t2, t3)) })
}
