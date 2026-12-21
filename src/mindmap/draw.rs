//! Mindmaps end to end: Mermaid text -> model -> two-sided tidy tree -> SVG.
//!
//! The picture is Mermaid 13's own: nodes are drawn by their shape (rounded boxes by default,
//! square, circle, hexagon, cloud and bang outlines) sized by the label plus the shape's padding,
//! edges are cubic curves from a parent's side to a child's, thick near the root and thinner with
//! the indent. The layout is the `tree` engine Mermaid 13 uses by default: the root in the
//! middle, its first branches to the right and the rest to the left (cut where the two sides are
//! closest in height), each side a tidy tree whose levels run outwards, every subtree in a band
//! across the flow and a parent centred on its first and last child. Nothing overlaps and the work
//! is linear.

use std::fmt::Write;

use super::model::{Document, Node, Shape};
use super::{Limits, parse_with};
use crate::look::{Look, mix};
use crate::text::Metrics;

const FONT: f64 = 14.0;
/// the height of one line of text (Arimo at 14 px)
const LH: f64 = 16.1;
/// distance from a line's top to its baseline
const BASE: f64 = 12.67;
/// bold text is this much wider than regular text of the same size
const BOLD: f64 = 1.08;
const DEFAULT_PADDING: f64 = 10.0;
const DEFAULT_MAX_WIDTH: f64 = 200.0;
/// the gaps of Mermaid's tree engine: between siblings, and between levels
const NODE_GAP: f64 = 20.0;
const RANK_GAP: f64 = 40.0;
/// the icon slot: its square, the least height of a node with one, and the glyph's square
const ICON_SLOT: f64 = 50.0;
const ICON_MIN_H: f64 = 60.0;
const ICON_GLYPH: f64 = 40.0;
const RADIUS: f64 = 12.0;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

struct Tm<'a> {
    asc: [f32; 128],
    m: &'a Metrics<'a>,
}

impl<'a> Tm<'a> {
    fn new(m: &'a Metrics<'a>) -> Self {
        let mut asc = [0.0; 128];
        let mut b = [0u8; 4];
        for (i, a) in asc.iter_mut().enumerate().skip(32) {
            *a = m.width((i as u8 as char).encode_utf8(&mut b), FONT as f32);
        }
        Tm { asc, m }
    }

    /// the width of `s` at 14 px
    fn w(&self, s: &str, bold: bool) -> f64 {
        let mut t = 0.0f32;
        for c in s.chars() {
            if (c as u32) < 128 {
                t += self.asc[c as usize];
            } else {
                let mut b = [0u8; 4];
                t += self.m.width(c.encode_utf8(&mut b), FONT as f32);
            }
        }
        t as f64 * if bold { BOLD } else { 1.0 }
    }
}

/// a run of text in one style
#[derive(Clone)]
struct Part {
    text: String,
    bold: bool,
    italic: bool,
}

/// a word of a label: parts in their styles, written with no blank between them
#[derive(Clone)]
struct Word {
    parts: Vec<Part>,
    w: f64,
}

/// a laid-out label: lines of words
struct Label {
    lines: Vec<Vec<Word>>,
    w: f64,
    h: f64,
}

fn decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(end) = rest.find(';').filter(|e| *e <= 10) {
            let name = &rest[1..end];
            let ch = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                "colon" => Some(':'),
                "semi" => Some(';'),
                "num" => Some('#'),
                "percnt" => Some('%'),
                "lpar" => Some('('),
                "rpar" => Some(')'),
                "copy" => Some('©'),
                "reg" => Some('®'),
                "deg" => Some('°'),
                "hellip" => Some('…'),
                "ndash" => Some('–'),
                "mdash" => Some('—'),
                "larr" => Some('←'),
                "rarr" => Some('→'),
                n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32),
                n if n.starts_with('#') => n[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(c) = ch {
                out.push(c);
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

/// A label's hard lines of styled words: `<br>` and a written `\n` break a line, `<b>`/`<i>` style
/// (and `**`, `*`, `__`, `_` in a markdown string), other tags go, entities decode.
fn parse_label(raw: &str, markdown: bool, tm: &Tm) -> Vec<Vec<Word>> {
    struct St<'a> {
        lines: Vec<Vec<Word>>,
        parts: Vec<Part>,
        cur: String,
        bold: bool,
        italic: bool,
        tm: &'a Tm<'a>,
    }
    impl St<'_> {
        /// the text so far becomes a part in the style in force
        fn part(&mut self) {
            if !self.cur.is_empty() {
                let text = decode(&self.cur);
                self.parts.push(Part { text, bold: self.bold, italic: self.italic });
                self.cur.clear();
            }
        }
        fn word(&mut self) {
            self.part();
            if !self.parts.is_empty() {
                let parts = std::mem::take(&mut self.parts);
                let w = parts.iter().map(|p| self.tm.w(&p.text, p.bold)).sum();
                self.lines.last_mut().unwrap().push(Word { parts, w });
            }
        }
        fn line(&mut self) {
            self.word();
            self.lines.push(Vec::new());
        }
    }
    let mut st = St { lines: vec![Vec::new()], parts: Vec::new(), cur: String::new(), bold: false, italic: false, tm };
    // styles from tags and from markdown are kept apart
    let (mut tag_bold, mut tag_italic, mut md_bold, mut md_italic) = (0i32, 0i32, false, false);
    let b = raw.as_bytes();
    let mut i = 0;
    let mut at_line_start = true;
    macro_rules! restyle {
        () => {
            st.part();
            st.bold = md_bold || tag_bold > 0;
            st.italic = md_italic || tag_italic > 0;
        };
    }
    while i < b.len() {
        let c = b[i];
        if c == b'<' {
            if let Some(end) = raw[i..].find('>') {
                let inner = raw[i + 1..i + end].trim();
                let closing = inner.starts_with('/');
                let body = inner.trim_start_matches('/');
                let name: String = body.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
                if body.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                    match name.as_str() {
                        "br" => {
                            st.line();
                            at_line_start = true;
                        }
                        "b" | "strong" => {
                            tag_bold += if closing { -1 } else { 1 };
                            restyle!();
                        }
                        "i" | "em" => {
                            tag_italic += if closing { -1 } else { 1 };
                            restyle!();
                        }
                        _ => {}
                    }
                    i += end + 1;
                    continue;
                }
            }
        }
        if (c == b'\\' && b.get(i + 1) == Some(&b'n')) || c == b'\n' {
            st.line();
            at_line_start = true;
            i += if c == b'\n' { 1 } else { 2 };
            continue;
        }
        if markdown {
            if (c == b'*' || c == b'_') && b.get(i + 1) == Some(&c) {
                md_bold = !md_bold;
                restyle!();
                i += 2;
                continue;
            }
            if c == b'*' || (c == b'_' && (i == 0 || !b[i - 1].is_ascii_alphanumeric() || md_italic)) {
                md_italic = !md_italic;
                restyle!();
                i += 1;
                continue;
            }
            if c == b'`' {
                i += 1;
                continue;
            }
            if at_line_start && (c == b'-' || c == b'*' || c == b'+') && b.get(i + 1) == Some(&b' ') {
                st.cur.push('\u{2022}');
                i += 1;
                at_line_start = false;
                continue;
            }
        }
        if c == b' ' || c == b'\t' {
            st.word();
            i += 1;
            continue;
        }
        at_line_start = false;
        let ch = raw[i..].chars().next().unwrap();
        st.cur.push(ch);
        i += ch.len_utf8();
    }
    st.word();
    st.lines
}

/// wrap at `max` px: words are kept whole
fn wrap(hard: Vec<Vec<Word>>, max: f64, tm: &Tm, root_bold: bool) -> Label {
    let space = tm.w(" ", false);
    let mut lines: Vec<Vec<Word>> = Vec::new();
    let mut width = 0.0f64;
    for mut line in hard {
        if root_bold {
            for w in line.iter_mut() {
                for p in w.parts.iter_mut() {
                    p.bold = true;
                }
                w.w = w.parts.iter().map(|p| tm.w(&p.text, true)).sum();
            }
        }
        let mut cur: Vec<Word> = Vec::new();
        let mut cw = 0.0;
        for w in line {
            let add = if cur.is_empty() { w.w } else { space + w.w };
            if !cur.is_empty() && cw + add > max {
                width = width.max(cw);
                lines.push(std::mem::take(&mut cur));
                cw = w.w;
                cur.push(w);
            } else {
                cw += add;
                cur.push(w);
            }
        }
        width = width.max(cw);
        lines.push(cur);
    }
    let h = lines.len().max(1) as f64 * LH;
    Label { lines, w: width, h }
}

fn esc(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 0x20 && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
}

/// a number to at most two decimals, no trailing zeros
fn num(o: &mut String, v: f64) {
    if !v.is_finite() {
        o.push('0');
        return;
    }
    let r = (v * 100.0).round() / 100.0;
    let r = if r == 0.0 { 0.0 } else { r };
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

// outlines of the cloud and the bang: absolute elliptical arcs from the frame's top-left corner

#[derive(Clone, Copy)]
struct Arc {
    rx: f64,
    ry: f64,
    rot: f64,
    large: bool,
    sweep: bool,
    x: f64,
    y: f64,
}

struct Outline {
    start: (f64, f64),
    arcs: Vec<Arc>,
}

/// v12's relative arcs from the frame's top-left corner, made absolute in a frame centred at 0
fn from_corner(w: f64, h: f64, sweep: bool, steps: &[[f64; 5]]) -> Outline {
    let start = (-w / 2.0, -h / 2.0);
    let (mut x, mut y) = start;
    let arcs = steps
        .iter()
        .map(|&[rx, ry, rot, dx, dy]| {
            x += dx;
            y += dy;
            Arc { rx, ry, rot, large: false, sweep, x, y }
        })
        .collect();
    Outline { start, arcs }
}

fn cloud_outline(w: f64, h: f64) -> Outline {
    let (r1, r2, r3, r4) = (0.15 * w, 0.25 * w, 0.35 * w, 0.2 * w);
    from_corner(
        w,
        h,
        true,
        &[
            [r1, r1, 0.0, w * 0.25, -w * 0.1],
            [r3, r3, 1.0, w * 0.4, -w * 0.1],
            [r2, r2, 1.0, w * 0.35, w * 0.2],
            [r1, r1, 1.0, w * 0.15, h * 0.35],
            [r4, r4, 1.0, -w * 0.15, h * 0.65],
            [r2, r1, 1.0, -w * 0.25, w * 0.15],
            [r3, r3, 1.0, -w * 0.5, 0.0],
            [r1, r1, 1.0, -w * 0.25, -w * 0.15],
            [r1, r1, 1.0, -w * 0.1, -h * 0.35],
            [r4, r4, 1.0, w * 0.1, -h * 0.65],
        ],
    )
}

fn bang_outline(w: f64, h: f64, arc_w: f64) -> Outline {
    let r = 0.15 * arc_w;
    let s = r * 0.8;
    from_corner(
        w,
        h,
        false,
        &[
            [r, r, 1.0, w * 0.25, -h * 0.1],
            [r, r, 1.0, w * 0.25, 0.0],
            [r, r, 1.0, w * 0.25, 0.0],
            [r, r, 1.0, w * 0.25, h * 0.1],
            [r, r, 1.0, w * 0.15, h * 0.33],
            [s, s, 1.0, 0.0, h * 0.34],
            [r, r, 1.0, -w * 0.15, h * 0.33],
            [r, r, 1.0, -w * 0.25, h * 0.15],
            [r, r, 1.0, -w * 0.25, 0.0],
            [r, r, 1.0, -w * 0.25, 0.0],
            [r, r, 1.0, -w * 0.25, -h * 0.15],
            [r, r, 1.0, -w * 0.1, -h * 0.33],
            [s, s, 1.0, 0.0, -h * 0.34],
            [r, r, 1.0, w * 0.1, -h * 0.33],
        ],
    )
}

const TAU: f64 = std::f64::consts::TAU;

fn angle(ux: f64, uy: f64, vx: f64, vy: f64) -> f64 {
    (ux * vy - uy * vx).atan2(ux * vx + uy * vy)
}

/// the box an arc from `from` covers (SVG 1.1 appendix F.6)
fn arc_box(from: (f64, f64), a: &Arc, bx: &mut [f64; 4]) {
    bx[0] = bx[0].min(a.x);
    bx[1] = bx[1].min(a.y);
    bx[2] = bx[2].max(a.x);
    bx[3] = bx[3].max(a.y);
    let (mut rx, mut ry) = (a.rx.abs(), a.ry.abs());
    if rx == 0.0 || ry == 0.0 || (from.0 == a.x && from.1 == a.y) {
        return;
    }
    let phi = a.rot * std::f64::consts::PI / 180.0;
    let (cos, sin) = (phi.cos(), phi.sin());
    let (hx, hy) = ((from.0 - a.x) / 2.0, (from.1 - a.y) / 2.0);
    let x1 = cos * hx + sin * hy;
    let y1 = -sin * hx + cos * hy;
    let lambda = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let k = (if a.large == a.sweep { -1.0 } else { 1.0 }) * (num / den).max(0.0).sqrt();
    let cx1 = k * rx * y1 / ry;
    let cy1 = -k * ry * x1 / rx;
    let cx = cos * cx1 - sin * cy1 + (from.0 + a.x) / 2.0;
    let cy = sin * cx1 + cos * cy1 + (from.1 + a.y) / 2.0;
    let t1 = angle(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = angle((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry);
    if !a.sweep && dt > 0.0 {
        dt -= TAU;
    }
    if a.sweep && dt < 0.0 {
        dt += TAU;
    }
    let on = |t: f64| {
        let along = (((t - t1) * dt.signum()) % TAU + TAU) % TAU;
        along <= dt.abs()
    };
    let tx = (-ry * sin).atan2(rx * cos);
    let ty = (ry * cos).atan2(rx * sin);
    for t in [tx, tx + std::f64::consts::PI, ty, ty + std::f64::consts::PI] {
        if !on(t) {
            continue;
        }
        let px = cx + rx * cos * t.cos() - ry * sin * t.sin();
        let py = cy + rx * sin * t.cos() + ry * cos * t.sin();
        bx[0] = bx[0].min(px);
        bx[1] = bx[1].min(py);
        bx[2] = bx[2].max(px);
        bx[3] = bx[3].max(py);
    }
}

/// [x0, y0, x1, y1] of a closed outline
fn outline_box(o: &Outline) -> [f64; 4] {
    let mut bx = [o.start.0, o.start.1, o.start.0, o.start.1];
    let mut at = o.start;
    for a in &o.arcs {
        arc_box(at, a, &mut bx);
        at = (a.x, a.y);
    }
    bx
}

struct IconView {
    text: String,
    size: f64,
    slot: f64,
    glyph: f64,
    /// the icon's centre from the frame's centre
    at: (f64, f64),
}

struct View {
    shape: Shape,
    label: Label,
    /// the layout box
    w: f64,
    h: f64,
    /// the shape's frame, centred (dx, dy) from the box's centre
    fw: f64,
    fh: f64,
    dx: f64,
    dy: f64,
    /// the label's centre from the frame's centre
    label_at: (f64, f64),
    /// a hexagon's point depth
    point: f64,
    outline: Option<Outline>,
    icon: Option<IconView>,
}

struct Cfg {
    padding: f64,
    max_width: f64,
}

fn cfg_number(v: &serde_json::Value, positive: bool) -> Option<f64> {
    let n = match v {
        serde_json::Value::Number(n) => n.as_f64()?,
        serde_json::Value::String(s) if !s.is_empty() && s.trim() == s && s.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b'-') => s.parse().ok()?,
        _ => return None,
    };
    (n.is_finite() && if positive { n > 0.0 } else { n >= 0.0 }).then_some(n)
}

fn read_cfg(src: &str) -> Cfg {
    let mut c = Cfg { padding: DEFAULT_PADDING, max_width: DEFAULT_MAX_WIDTH };
    if !src.contains("padding") && !src.contains("maxNodeWidth") {
        return c;
    }
    for conf in super::prep::configs(src) {
        if let Some(m) = conf.get("mindmap") {
            if let Some(p) = m.get("padding").and_then(|v| cfg_number(v, false)) {
                c.padding = p;
            }
            if let Some(w) = m.get("maxNodeWidth").and_then(|v| cfg_number(v, true)) {
                c.max_width = w.clamp(120.0, 1200.0);
            }
        }
    }
    c
}

#[allow(unused_assignments)]
fn measure(node: &Node, tm: &Tm, cfg: &Cfg) -> View {
    // a markdown string written as a whole node line (`"`text`"`, no shape) is read as one
    let t = node.label.trim();
    let whole = node.id == node.label && node.shape == Shape::Default && t.len() >= 4 && t.starts_with("\"`") && t.ends_with("`\"");
    let hard = if whole { parse_label(&t[2..t.len() - 2], true, tm) } else { parse_label(&node.label, node.markdown, tm) };
    let root = node.section.is_none();
    let label = wrap(hard, cfg.max_width, tm, root);
    let shape = if node.shape == Shape::Default { Shape::Rounded } else { node.shape };
    let pad = cfg.padding;
    let icon_text = node.icon.as_ref().map(|i| {
        let text = i.text.trim().to_string();
        let full: f64 = text.split('\n').map(|l| tm.w(l, false)).fold(0.0, f64::max);
        let h = text.split('\n').count() as f64 * LH;
        let fit = (ICON_GLYPH / full.max(1.0)).min(ICON_GLYPH / h.max(1.0)).min(1.0);
        (text, FONT * fit)
    });
    let (mut w, mut h, mut arc_w, mut label_at, mut icon) = (0.0, 0.0, 0.0, (0.0, 0.0), None);
    match shape {
        Shape::Circle => {
            let d = label.w.hypot(label.h) + 2.0 * 16.0;
            (w, h, arc_w) = (d, d, d);
            if let Some((text, size)) = icon_text {
                w = d + ICON_SLOT;
                arc_w = w;
                h = d + ICON_SLOT;
                label_at = (0.0, ICON_SLOT / 2.0);
                icon = Some(IconView { text, size, slot: ICON_SLOT, glyph: ICON_GLYPH, at: (0.0, -label.h / 2.0) });
            }
        }
        _ => {
            let (gx, gy, px, py) = match shape {
                Shape::Rounded => (2.0, 2.0, 15.0, 15.0),
                Shape::Rect => (2.0, 2.0, 16.0, 12.0),
                Shape::Cloud => (1.0, 1.0, pad, pad),
                Shape::Bang => (5.0, 4.0, pad, pad),
                _ => (1.0, 1.0, 2.0 * pad, 2.0 * pad), // hexagon, padded elsewhere
            };
            if shape == Shape::Hexagon {
                h = label.h + 32.0;
                w = label.w + 70.0 + 2.0 * h / 3.5;
                arc_w = w;
            } else {
                w = label.w + gx * px;
                h = label.h + gy * py;
                arc_w = w;
                if shape == Shape::Bang {
                    w = w.max(label.w + 20.0);
                    h = h.max(label.h + 20.0);
                }
            }
            if let Some((text, size)) = icon_text {
                w += ICON_SLOT;
                arc_w += ICON_SLOT;
                h = h.max(ICON_MIN_H);
                label_at = (ICON_SLOT / 2.0, 0.0);
                icon = Some(IconView { text, size, slot: ICON_SLOT, glyph: ICON_GLYPH, at: (-label.w / 2.0, 0.0) });
            }
        }
    }
    let point = if shape == Shape::Hexagon { h / 3.5 } else { 0.0 };
    let (bw, bh, dx, dy, outline) = match shape {
        Shape::Cloud | Shape::Bang => {
            let o = if shape == Shape::Cloud { cloud_outline(w, h) } else { bang_outline(w, h, arc_w) };
            let b = outline_box(&o);
            (b[2] - b[0], b[3] - b[1], -(b[0] + b[2]) / 2.0, -(b[1] + b[3]) / 2.0, Some(o))
        }
        _ => (w, h, 0.0, 0.0, None),
    };
    View { shape, label, w: bw, h: bh, fw: w, fh: h, dx, dy, label_at, point, outline, icon }
}

// the tree engine: a two-sided tidy tree

struct Placed {
    x: Vec<f64>,
    y: Vec<f64>,
    side: Vec<i8>,
    /// the bounds of the boxes: x0, y0, x1, y1
    bounds: [f64; 4],
}

/// Mermaid's `tree` engine for one tree: each subtree takes a band across the flow, siblings'
/// bands stack a node gap apart and a parent is centred on its first and last child; the root's
/// first branches go right and the rest left, cut where the sides' heights are closest.
fn layout(doc: &Document, views: &[View]) -> Placed {
    let n = doc.nodes.len();
    let w: Vec<f64> = views.iter().map(|v| v.w).collect();
    let h: Vec<f64> = views.iter().map(|v| v.h).collect();
    // children as linked lists in source order
    let mut first = vec![usize::MAX; n];
    let mut next = vec![usize::MAX; n];
    let mut last = vec![usize::MAX; n];
    for (i, nd) in doc.nodes.iter().enumerate() {
        if let Some(p) = nd.parent {
            if first[p] == usize::MAX {
                first[p] = i;
            } else {
                next[last[p]] = i;
            }
            last[p] = i;
        }
    }
    // nodes are in depth-first order already: a parent before its children
    let mut extent = vec![0.0f64; n];
    let mut rel = vec![0.0f64; n];
    let mut own = vec![0.0f64; n];
    let mut kids = vec![0.0f64; n];
    // stacks the siblings from `from` to `to` (exclusive), returns (middle, total height)
    let stack = |from: usize, to: usize, extent: &[f64], rel: &mut [f64], own: &[f64]| -> (f64, f64) {
        let mut y = 0.0;
        let mut end = from;
        let mut c = from;
        while c != to {
            rel[c] = y;
            y += extent[c] + NODE_GAP;
            end = c;
            c = next[c];
        }
        let stacked = y - NODE_GAP;
        let mid = |c: usize| rel[c] + own[c] + h[c] / 2.0;
        ((mid(from) + mid(end)) / 2.0, stacked)
    };
    for v in (1..n).rev() {
        if first[v] == usize::MAX {
            extent[v] = h[v];
            continue;
        }
        let (middle, stacked) = stack(first[v], usize::MAX, &extent, &mut rel, &own);
        let top = middle - h[v] / 2.0;
        let low = top.min(0.0);
        let high = stacked.max(top + h[v]);
        extent[v] = high - low;
        own[v] = top - low;
        kids[v] = -low;
    }
    let mut x = vec![0.0f64; n];
    let mut y = vec![0.0f64; n];
    let mut side = vec![0i8; n];
    let mut band = vec![0.0f64; n];
    if n == 0 {
        return Placed { x, y, side, bounds: [0.0; 4] };
    }
    // where the first left branch is: cut where the sides' heights are closest (earlier on a tie)
    let mut count = 0usize;
    let mut total = 0.0;
    let mut c = first[0];
    while c != usize::MAX {
        count += 1;
        total += extent[c];
        c = next[c];
    }
    let mut cut = usize::MAX;
    let mut best = f64::INFINITY;
    let (mut right, mut k) = (0.0, 0usize);
    let mut c = first[0];
    while c != usize::MAX && next[c] != usize::MAX {
        right += extent[c];
        k += 1;
        let diff = (2.0 * right - total + (2.0 * k as f64 - count as f64) * NODE_GAP).abs();
        if diff < best {
            best = diff;
            cut = next[c];
        }
        c = next[c];
    }
    for (from, to, dir) in [(first[0], cut, 1i8), (cut, usize::MAX, -1i8)] {
        if from == usize::MAX || from == to {
            continue;
        }
        let (middle, _) = stack(from, to, &extent, &mut rel, &own);
        let mut c = from;
        while c != to {
            band[c] = rel[c] - middle;
            side[c] = dir;
            c = next[c];
        }
    }
    let mut bounds = [-w[0] / 2.0, -h[0] / 2.0, w[0] / 2.0, h[0] / 2.0];
    for v in 0..n {
        if v != 0 {
            y[v] = band[v] + own[v] + h[v] / 2.0;
        }
        let mut c = first[v];
        while c != usize::MAX {
            if v != 0 {
                side[c] = side[v];
                band[c] = band[v] + kids[v] + rel[c];
            }
            x[c] = x[v] + side[c] as f64 * (w[v] / 2.0 + RANK_GAP + w[c] / 2.0);
            c = next[c];
        }
    }
    for v in 1..n {
        bounds[0] = bounds[0].min(x[v] - w[v] / 2.0);
        bounds[1] = bounds[1].min(y[v] - h[v] / 2.0);
        bounds[2] = bounds[2].max(x[v] + w[v] / 2.0);
        bounds[3] = bounds[3].max(y[v] + h[v] / 2.0);
    }
    Placed { x, y, side, bounds }
}

/// Mermaid's edge width by the parent's indent: thick near the root, 2 px at the thinnest
fn edge_width(depth: usize) -> f64 {
    if depth > 10 { 3.0 } else { (10.0 - 2.0 * depth as f64).max(2.0) }
}

struct Paint {
    fill: String,
    stroke: String,
    text: String,
}

fn paints(look: &Look) -> (Paint, Vec<Paint>) {
    let root = Paint { fill: look.node_fill.clone(), stroke: look.line.clone(), text: look.node_text.clone() };
    let t = if look.dark { 0.2 } else { 0.1 };
    let secs = (0..crate::mindmap::SECTIONS)
        .map(|s| {
            let stroke = look.series(s + 1);
            let fill = mix(&stroke, &look.bg, t);
            let text = if crate::look::contrast(&look.text, &fill) >= 4.5 { look.text.clone() } else { look.on(&fill) };
            Paint { fill, stroke, text }
        })
        .collect();
    (root, secs)
}

fn write_label(o: &mut String, l: &Label, cx: f64, cy: f64, fill: &str, extra: &str) {
    let top = cy - l.h / 2.0;
    o.push_str("<text class=\"mindmap-node-label\" fill=\"");
    o.push_str(fill);
    o.push_str("\" text-anchor=\"middle\"");
    o.push_str(extra);
    o.push('>');
    for (i, line) in l.lines.iter().enumerate() {
        o.push_str("<tspan x=\"");
        num(o, cx);
        o.push_str("\" y=\"");
        num(o, top + i as f64 * LH + BASE);
        o.push_str("\">");
        // consecutive text of one style goes in one piece, words a blank apart
        let root = extra.contains("font-weight");
        let mut pieces: Vec<(bool, bool, String)> = Vec::new();
        for (k, word) in line.iter().enumerate() {
            for (j, p) in word.parts.iter().enumerate() {
                let (bd, it) = (p.bold && !root, p.italic);
                if k > 0 && j == 0 {
                    match pieces.last_mut() {
                        Some(last) => last.2.push(' '),
                        None => {}
                    }
                }
                match pieces.last_mut() {
                    Some(last) if last.0 == bd && last.1 == it => last.2.push_str(&p.text),
                    _ => pieces.push((bd, it, p.text.clone())),
                }
            }
        }
        for (bd, it, text) in &pieces {
            if *bd || *it {
                o.push_str("<tspan");
                if *bd {
                    o.push_str(" font-weight=\"700\"");
                }
                if *it {
                    o.push_str(" font-style=\"italic\"");
                }
                o.push('>');
                esc(text, o);
                o.push_str("</tspan>");
            } else {
                esc(text, o);
            }
        }
        o.push_str("</tspan>");
    }
    o.push_str("</text>");
}

fn write_node(o: &mut String, nd: &Node, v: &View, cx: f64, cy: f64, p: &Paint, sw: f64) {
    // the frame's centre
    let (x, y) = (cx + v.dx, cy + v.dy);
    let (w, h) = (v.fw, v.fh);
    let (x0, y0) = (x - w / 2.0, y - h / 2.0);
    let sec = nd.section.map_or("root".to_string(), |s| s.to_string());
    let _ = write!(o, "<g class=\"mindmap-node section-{sec}");
    for c in &nd.classes {
        o.push(' ');
        esc(c, o);
    }
    o.push_str("\">");
    let paint = |o: &mut String, class: &str| {
        let _ = write!(o, " class=\"node-bkg node-{class}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{sw}\"/>", p.fill, p.stroke);
    };
    match v.shape {
        Shape::Circle => {
            o.push_str("<circle cx=\"");
            num(o, x);
            o.push_str("\" cy=\"");
            num(o, y);
            o.push_str("\" r=\"");
            num(o, w / 2.0);
            o.push('"');
            paint(o, "circle");
        }
        Shape::Rect => {
            o.push_str("<rect x=\"");
            num(o, x0);
            o.push_str("\" y=\"");
            num(o, y0);
            o.push_str("\" width=\"");
            num(o, w);
            o.push_str("\" height=\"");
            num(o, h);
            o.push('"');
            paint(o, "rect");
        }
        Shape::Hexagon => {
            let (x1, y1, m) = (x0 + w, y0 + h, v.point);
            o.push_str("<polygon points=\"");
            for (i, (px, py)) in [(x0 + m, y0), (x1 - m, y0), (x1, y), (x1 - m, y1), (x0 + m, y1), (x0, y)].into_iter().enumerate() {
                if i > 0 {
                    o.push(' ');
                }
                num(o, px);
                o.push(',');
                num(o, py);
            }
            o.push('"');
            paint(o, "hexagon");
        }
        Shape::Cloud | Shape::Bang => {
            let out = v.outline.as_ref().unwrap();
            o.push_str("<path d=\"M");
            num(o, x + out.start.0);
            o.push(',');
            num(o, y + out.start.1);
            for a in &out.arcs {
                o.push('A');
                num(o, a.rx);
                o.push(',');
                num(o, a.ry);
                let _ = write!(o, " {} {},{} ", a.rot as i32, a.large as u8, a.sweep as u8);
                num(o, x + a.x);
                o.push(',');
                num(o, y + a.y);
            }
            o.push_str("Z\"");
            paint(o, if v.shape == Shape::Cloud { "cloud" } else { "bang" });
        }
        _ => {
            o.push_str("<rect x=\"");
            num(o, x0);
            o.push_str("\" y=\"");
            num(o, y0);
            o.push_str("\" width=\"");
            num(o, w);
            o.push_str("\" height=\"");
            num(o, h);
            let _ = write!(o, "\" rx=\"{RADIUS}\"");
            paint(o, "rounded");
        }
    }
    if let Some(ic) = &v.icon {
        // the reference as written, shrunk to fit the glyph's square
        let lines: Vec<&str> = ic.text.split('\n').collect();
        let _ = write!(o, "<text class=\"mindmap-icon\" fill=\"{}\" font-size=\"", p.text);
        num(o, ic.size);
        o.push_str("\" text-anchor=\"middle\">");
        let lh = ic.size * LH / FONT;
        let top = y + ic.at.1 - lines.len() as f64 * lh / 2.0;
        for (i, l) in lines.iter().enumerate() {
            o.push_str("<tspan x=\"");
            num(o, x + ic.at.0);
            o.push_str("\" y=\"");
            num(o, top + i as f64 * lh + BASE * ic.size / FONT);
            o.push_str("\">");
            esc(l, o);
            o.push_str("</tspan>");
        }
        o.push_str("</text>");
        let _ = (ic.slot, ic.glyph);
    }
    let extra = if nd.section.is_none() { " font-weight=\"600\"" } else { "" };
    write_label(o, &v.label, x + v.label_at.0, y + v.label_at.1, &p.text, extra);
    o.push_str("</g>");
}

/// Draw a Mermaid mindmap as SVG.
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_with(src, &Limits::NONE)?;
    let cfg = read_cfg(src);
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics);
    let views: Vec<View> = doc.nodes.iter().map(|n| measure(n, &tm, &cfg)).collect();
    let t1 = crate::clock::Instant::now();
    let placed = layout(&doc, &views);
    let t2 = crate::clock::Instant::now();

    let mut notes = Vec::new();
    if doc.nodes.iter().any(|n| n.icon.is_some()) {
        notes.push("::icon(...) is shown as written: eel draws no icon packs".to_string());
    }
    // Mermaid's margin is the padding; keep it wide enough for the strokes
    let pad = cfg.padding.max(2.0);
    let (ox, oy) = (pad - placed.bounds[0], pad - placed.bounds[1]);
    // Mermaid rounds the drawing's size up to whole pixels
    let width = (placed.bounds[2] - placed.bounds[0] + 2.0 * pad).ceil();
    let height = (placed.bounds[3] - placed.bounds[1] + 2.0 * pad).ceil();
    let (root_paint, sec_paints) = paints(&look);
    let mut o = String::with_capacity(512 + doc.nodes.len() * 700);
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"mindmap\" role=\"img\" aria-roledescription=\"mindmap\" viewBox=\"0 0 ");
    num(&mut o, width);
    o.push(' ');
    num(&mut o, height);
    o.push_str("\" width=\"");
    num(&mut o, width);
    o.push_str("\" height=\"");
    num(&mut o, height);
    let _ = write!(o, "\" font-family=\"{}\" font-size=\"14\">", look.font);
    let _ = write!(o, "<rect width=\"100%\" height=\"100%\" fill=\"{}\"/>", look.bg);
    if doc.nodes.len() > 1 {
        o.push_str("<g class=\"mindmap-edges\">");
        for (i, nd) in doc.nodes.iter().enumerate().skip(1) {
            let p = nd.parent.unwrap();
            let dir = placed.side[i] as f64;
            let (ax, ay) = (placed.x[p] + dir * views[p].w / 2.0 + ox, placed.y[p] + oy);
            let (bx, by) = (placed.x[i] - dir * views[i].w / 2.0 + ox, placed.y[i] + oy);
            let mx = (ax + bx) / 2.0;
            let sec = nd.section.unwrap_or(0);
            let depth = doc.nodes[p].level + 1;
            let _ = write!(o, "<path class=\"edge section-edge-{sec} edge-depth-{depth}\" fill=\"none\" stroke=\"{}\" stroke-width=\"", look.line);
            num(&mut o, edge_width(depth));
            o.push_str("\" d=\"M");
            num(&mut o, ax);
            o.push(',');
            num(&mut o, ay);
            o.push('C');
            for (px, py) in [(mx, ay), (mx, by), (bx, by)] {
                num(&mut o, px);
                o.push(',');
                num(&mut o, py);
                o.push(' ');
            }
            o.pop();
            o.push_str("\"/>");
        }
        o.push_str("</g>");
    }
    o.push_str("<g class=\"mindmap-nodes\">");
    for (i, nd) in doc.nodes.iter().enumerate() {
        let (p, sw) = match nd.section {
            None => (&root_paint, 3.0),
            Some(s) => (&sec_paints[s % crate::mindmap::SECTIONS], 2.0),
        };
        write_node(&mut o, nd, &views[i], placed.x[i] + ox, placed.y[i] + oy, p, sw);
    }
    o.push_str("</g></svg>");
    let t3 = crate::clock::Instant::now();
    let ms = |a: crate::clock::Instant, b: crate::clock::Instant| b.duration_since(a).as_secs_f64() * 1000.0;
    Ok(Rendered { svg: o, notes, phases: (ms(t0, t1), ms(t1, t2), ms(t2, t3)) })
}
