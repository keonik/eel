//! Architecture diagrams end to end: Mermaid text -> model -> `compass` layout -> SVG.
//!
//! The layout is a port of Mermaid 13's own `compass` engine (see `compass.rs`), so services,
//! junctions and groups land where Mermaid puts them. The drawing follows Mermaid's renderer:
//! edges first (3 px lines, square corners, `iconSize / 6` arrowheads, labels hung under a level
//! line, turned up a vertical one and across a bend), then services (an `iconSize` icon with its
//! label under it; the seven built-in icons are Mermaid's own art) and junctions (nothing), then
//! the dashed group boxes with their icon and title.

use std::collections::HashMap;
use std::fmt::Write;

use super::compass::{self, LEdge, LGraph, LGroup, LNode, Laid, side_index};
use super::grid::{LEFT, RIGHT};
use super::icons;
use super::{Document, Limits, parse_with};
use super::entities::decode_entities;
use crate::look::Look;

const ARROW_DIV: f64 = 6.0;
const ARROW_TIP: f64 = 2.0;
const GROUP_ICON_RATIO: f64 = 0.75;
const GROUP_LABEL_GAP: f64 = 4.0;
const SERVICE_CORNER: f64 = 5.0;
const ICON_TEXT_MARGIN: f64 = 1.0;
const BEND_TURN: f64 = 45.0;
const EDGE_W: f64 = 3.0;
const GROUP_W: f64 = 2.0;
const DASH: f64 = 8.0;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

/// Arimo's regular advances in 1/1000 em for U+0020-U+007E and U+00A0-U+00FF (Mermaid's table)
const ARIMO: &str = "7q7q9vfgfgopij5b9999atg87q997q7qfgfgfgfgfgfgfgfgfgfg7q7qg8g8g8fgs7ijijk2k2ijgzlmk27qdwijfgn5k2lmijlmk2ijgzk2ijq8ijijgz7q7q7qd1fg99fgfgdwfgfg7qfgfg6666dw66n5fgfgfgfg99dw7qfgdwk2dwdwdw9a789ag87q99fgfgfgfg78fg99khaafgg800khfcb4f9999999g0ex999999a5fgn6n6n6gzijijijijijijrsk2ijijijij7q7q7q7qk2k2lmlmlmlmlmg8lmk2k2k2k2ijijgzfgfgfgfgfgfgopdwfgfgfgfg7q7q7q7qfgfgfgfgfgfgfgf9gzfgfgfgfgdwfgdw";

/// Text measurement the way Mermaid's table measurer does it: Arimo's advances in thousandths of
/// an em, summed as integers and scaled once.
struct Tm {
    table: Vec<u16>,
    other: f64,
    /// the font size, the height of a line of text (Arimo at 1.15) and its baseline from the top
    fs: f64,
    lh: f64,
    base: f64,
}

impl Tm {
    fn new(fs: f64) -> Self {
        let b = ARIMO.as_bytes();
        let dg = |c: u8| (c as char).to_digit(36).unwrap_or(0) as u16;
        let table: Vec<u16> = b.chunks(2).map(|p| dg(p[0]) * 36 + dg(p[1])).collect();
        let sum: f64 = (0x61..=0x7a).map(|c| f64::from(table[c - 0x20])).sum();
        Tm { table, other: (sum / 26.0).round(), fs, lh: fs * 1.15, base: fs * 0.905 }
    }

    fn units(&self, c: char) -> f64 {
        let cp = c as u32;
        if (0x20..0x7f).contains(&cp) {
            return f64::from(self.table[(cp - 0x20) as usize]);
        }
        if (0xa0..=0xff).contains(&cp) {
            return f64::from(self.table[(cp - 0xa0) as usize + 0x7f - 0x20]);
        }
        if cp < 0x20 || (0x7f..0xa0).contains(&cp) || matches!(cp, 0x200b..=0x200f | 0xfe0f | 0x300..=0x36f) {
            return 0.0;
        }
        if wide(cp) { 1000.0 } else { self.other }
    }

    fn w(&self, s: &str) -> f64 {
        s.chars().map(|c| self.units(c)).sum::<f64>() * self.fs / 1000.0
    }
}

fn wide(cp: u32) -> bool {
    matches!(cp, 0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe6f | 0xff00..=0xff60 | 0xffe0..=0xffe6 | 0x1f300..=0x1faff | 0x20000..=0x3fffd)
}

/// A label laid out: lines and their widths.
#[derive(Clone, Default)]
struct Label {
    lines: Vec<String>,
    widths: Vec<f64>,
    width: f64,
    height: f64,
}

impl Label {
    fn from_lines(lines: Vec<(String, f64)>, lh: f64) -> Label {
        let width = lines.iter().fold(0.0, |a: f64, l| a.max(l.1));
        let height = lines.len() as f64 * lh;
        let (lines, widths) = lines.into_iter().unzip();
        Label { lines, widths, width, height }
    }
}

/// a label as drawn: `<br>` is a line break, other tags and markdown marks go, character
/// references decode. Mermaid draws `<b>`, `<i>`, `<u>` and markdown emphasis styled; here they
/// are plain.
fn text_of(s: &str, markdown: bool) -> String {
    let s = if markdown && s.len() >= 2 { &s[1..s.len() - 1] } else { s };
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s.as_bytes()[i] == b'<' {
            if let Some(end) = s[i..].find('>') {
                let tag = s[i + 1..i + end].trim().trim_end_matches('/').trim().to_ascii_lowercase();
                if tag == "br" {
                    out.push('\n');
                    i += end + 1;
                    continue;
                }
                if tag.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '/') {
                    i += end + 1;
                    continue;
                }
            }
        }
        let c = s[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    let out = decode_entities(&out).into_owned();
    if markdown { out.replace("**", "").replace("__", "").replace(['*', '`'], "") } else { out }
}

/// `text` as lines: wrapped greedily at `max` (infinity wraps only at explicit breaks), words
/// split between characters when one is wider than a line
fn wrap(tm: &Tm, text: &str, max: f64) -> Label {
    let mut out: Vec<(String, f64)> = Vec::new();
    for raw in text.split('\n') {
        let line = collapse(raw);
        if line.is_empty() {
            out.push((String::new(), 0.0));
            continue;
        }
        let whole = tm.w(&line);
        if whole <= max {
            out.push((line, whole));
            continue;
        }
        wrap_line(tm, &line, max, &mut out);
    }
    Label::from_lines(out, tm.lh)
}

fn collapse(s: &str) -> String {
    let t = s.trim_matches(|c: char| c.is_whitespace());
    let mut out = String::with_capacity(t.len());
    let mut space = false;
    for c in t.chars() {
        if c == ' ' || c == '\t' {
            space = true;
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
    }
    out
}

/// the pieces of a line: each ends at a space (kept) or after a hyphen
fn pieces(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let b = line.as_bytes();
    for i in 0..b.len() {
        let brk = b[i] == b' ' || (b[i] == b'-' && i + 1 < b.len() && b[i + 1] != b' ' && i > start);
        if brk {
            out.push(&line[start..=i]);
            start = i + 1;
        }
    }
    if start < line.len() {
        out.push(&line[start..]);
    }
    out
}

fn wrap_line(tm: &Tm, line: &str, max: f64, out: &mut Vec<(String, f64)>) {
    let mut cur = String::new();
    let mut cur_w = 0.0;
    let flush = |cur: &mut String, out: &mut Vec<(String, f64)>| {
        let t = cur.trim_end_matches(' ').to_string();
        let w = tm.w(&t);
        out.push((t, w));
        cur.clear();
    };
    for piece in pieces(line) {
        let core = piece.trim_end_matches(' ');
        let core_w = tm.w(core);
        if !(cur_w + core_w <= max) && !cur.is_empty() {
            flush(&mut cur, out);
            cur_w = 0.0;
        }
        if cur.is_empty() && core_w > max {
            // a word wider than the line breaks between characters
            let mut chunk = String::new();
            let mut cw = 0.0;
            for ch in core.chars() {
                let w = tm.w(ch.encode_utf8(&mut [0u8; 4]));
                if !chunk.is_empty() && cw + w > max {
                    let t = std::mem::take(&mut chunk);
                    out.push((t, cw));
                    cw = 0.0;
                }
                chunk.push(ch);
                cw += w;
            }
            cur = chunk;
            cur_w = cw;
            if piece.len() > core.len() {
                cur.push(' ');
                cur_w += tm.w(" ");
            }
            continue;
        }
        cur.push_str(piece);
        cur_w += tm.w(piece);
    }
    if !cur.is_empty() {
        flush(&mut cur, out);
    }
}

/// a text icon's text (the lines that fit the square, the last cut with an ellipsis where
/// anything was cut)
fn fit_text_icon(tm: &Tm, text: &str, room: f64) -> Option<Label> {
    if !(room > 0.0) {
        return None;
    }
    let label = wrap(tm, text, room);
    if label.lines.iter().all(|l| l.is_empty()) {
        return None;
    }
    let most = (0..label.lines.len()).take_while(|&i| (i + 1) as f64 * tm.lh <= room).count();
    if most < 1 {
        return None;
    }
    let cut = label.lines.len() > most;
    if !cut && label.width <= room {
        return Some(label);
    }
    let mut lines = Vec::with_capacity(most);
    for i in 0..most {
        let (mut t, mut w) = (label.lines[i].clone(), label.widths[i]);
        if w > room || (cut && i == most - 1) {
            (t, w) = ellipsis(tm, &t, room, cut && i == most - 1);
        }
        lines.push((t, w));
    }
    Some(Label::from_lines(lines, tm.lh))
}

/// `t` cut to fit `room` with a trailing `…` (always, when `force`)
fn ellipsis(tm: &Tm, t: &str, room: f64, force: bool) -> (String, f64) {
    let dots = tm.w("…");
    if !force && tm.w(t) <= room {
        return (t.to_string(), tm.w(t));
    }
    let mut keep = String::new();
    for c in t.chars() {
        let mut next = keep.clone();
        next.push(c);
        if tm.w(&next) + dots > room {
            break;
        }
        keep = next;
    }
    keep.push('…');
    let w = tm.w(&keep);
    (keep, w)
}

fn num(o: &mut String, v: f64) {
    let r = (v * 100.0).round() / 100.0;
    if r == r.trunc() {
        let _ = write!(o, "{}", r as i64);
    } else {
        let _ = write!(o, "{r}");
    }
}

fn esc(s: &str, out: &mut String) {
    let mut done = 0;
    for (i, c) in s.char_indices() {
        let rep = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\0'..='\u{8}' | '\u{b}'..='\u{1f}' => "",
            _ => continue,
        };
        out.push_str(&s[done..i]);
        out.push_str(rep);
        done = i + c.len_utf8();
    }
    out.push_str(&s[done..]);
}

#[derive(Clone, Copy)]
struct Sizes {
    icon: f64,
    padding: f64,
    label_gap: f64,
}

impl Sizes {
    fn arrow(&self) -> f64 {
        self.icon / ARROW_DIV
    }
    fn label_width(&self) -> f64 {
        self.icon * 1.5
    }
}

#[derive(Clone, Copy)]
struct Pt {
    x: f64,
    y: f64,
}

struct Extent {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

struct PlacedLabel {
    label: Label,
    /// the point the label is centred on, before the turn
    at: Pt,
    angle: f64,
    about: Pt,
}

struct EdgeScene {
    points: Vec<Pt>,
    heads: Vec<[f64; 6]>,
    label: Option<PlacedLabel>,
    
}

fn horizontal(side: char) -> bool {
    side == 'L' || side == 'R'
}

/// Mermaid's arrowhead for an end on `side` at `end`, `size` across, its tip `tip` past the end
fn arrowhead(side: char, end: Pt, size: f64, tip: f64) -> [f64; 6] {
    let h = size / 2.0;
    let (x, y, pts): (f64, f64, [f64; 6]) = match side {
        'L' => (end.x - size + tip, end.y - h, [size, h, 0.0, size, 0.0, 0.0]),
        'R' => (end.x - tip, end.y - h, [0.0, h, size, 0.0, size, size]),
        'T' => (end.x - h, end.y - size + tip, [0.0, 0.0, size, 0.0, h, size]),
        _ => (end.x - h, end.y - tip, [h, 0.0, size, size, 0.0, size]),
    };
    let mut out = pts;
    for (i, v) in out.iter_mut().enumerate() {
        *v += if i % 2 == 0 { x } else { y };
    }
    out
}

/// the route without repeated points or points in the middle of a straight run
fn corners(points: &[Pt]) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::with_capacity(points.len());
    for &p in points {
        if let Some(last) = out.last() {
            if last.x == p.x && last.y == p.y {
                continue;
            }
        }
        let n = out.len();
        if n >= 2 {
            let (before, last) = (out[n - 2], out[n - 1]);
            if (before.x == last.x && last.x == p.x) || (before.y == last.y && last.y == p.y) {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

fn turned_extent(at: Pt, width: f64, height: f64, angle: f64) -> Extent {
    let r = angle.to_radians();
    let (c, s) = (r.cos().abs(), r.sin().abs());
    let hw = (width * c + height * s) / 2.0;
    let hh = (width * s + height * c) / 2.0;
    Extent { x0: at.x - hw, y0: at.y - hh, x1: at.x + hw, y1: at.y + hh }
}

/// which way from the corner a bend's label goes, into the corner
fn bend_factors(lhs: char, rhs: char) -> (f64, f64) {
    let has = |c: char| lhs == c || rhs == c;
    if has('L') {
        return if has('T') { (1.0, 1.0) } else { (1.0, -1.0) };
    }
    if has('B') { (-1.0, -1.0) } else { (-1.0, 1.0) }
}

struct EndBox {
    x: f64,
    w: f64,
    y: f64,
    junction: bool,
}

/// `p` run on along its side's axis to where Mermaid ended the edge on `end`
fn end_point(p: Pt, side: char, group: bool, end: &EndBox, sizes: &Sizes) -> Pt {
    if group {
        return p;
    }
    if end.junction {
        return if horizontal(side) { Pt { x: end.x, y: p.y } } else { Pt { x: p.x, y: end.y } };
    }
    if horizontal(side) && end.w > sizes.icon {
        let half = sizes.icon / 2.0;
        return Pt { x: if side == 'L' { end.x - half } else { end.x + half }, y: p.y };
    }
    p
}

fn dist(a: Pt, b: Pt) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

/// each head's size: `arrow`, but no more than keeps its base on its own end segment
fn head_sizes(lhs_into: bool, rhs_into: bool, points: &[Pt], sizes: &Sizes) -> (f64, f64) {
    let n = points.len();
    let first = dist(points[0], points[1]);
    let last = dist(points[n - 2], points[n - 1]);
    let shared = n == 2 && lhs_into && rhs_into;
    let fit = |leg: f64| (sizes.arrow().min((if shared { leg / 2.0 } else { leg }) + ARROW_TIP)).max(0.0);
    (fit(first), fit(last))
}

fn middle_of(points: &[Pt]) -> Pt {
    let total: f64 = points.windows(2).map(|w| dist(w[0], w[1])).sum();
    let half = total / 2.0;
    let mut walked = 0.0;
    for w in points.windows(2) {
        let step = dist(w[0], w[1]);
        if walked + step >= half && step > 0.0 {
            let t = (half - walked) / step;
            return Pt { x: w[0].x + (w[1].x - w[0].x) * t, y: w[0].y + (w[1].y - w[0].y) * t };
        }
        walked += step;
    }
    points[0]
}

struct Item {
    id: String,
    /// the node's layout index
    ix: usize,
    label: Option<Label>,
    kind: ItemKind,
}

enum ItemKind {
    Service { icon: Option<String>, text_icon: Option<Label> },
    Junction,
}

/// the settings Mermaid reads from the config that matter here
struct Config {
    icon_size: f64,
    padding: f64,
    layout: Option<String>,
    font_size: f64,
}

fn config_of(src: &str, theme: &str, notes: &mut Vec<String>) -> Config {
    let mut c = Config { icon_size: 80.0, padding: 40.0, layout: None, font_size: 14.0 };
    let mut name = theme.to_string();
    let mut font_size = None;
    let length = |v: &serde_json::Value| v.as_f64().filter(|n| n.is_finite() && (0.0..=10000.0).contains(n));
    for cfg in crate::flowchart::configs(src) {
        if let Some(a) = cfg.get("architecture") {
            if let Some(v) = a.get("iconSize").and_then(length) {
                c.icon_size = v;
            }
            if let Some(v) = a.get("padding").and_then(length) {
                c.padding = v;
            }
            if let Some(l) = a.get("layout").and_then(|l| l.as_str()) {
                c.layout = Some(l.to_string());
            }
        }
        if let Some(l) = cfg.get("layout").and_then(|l| l.as_str()) {
            c.layout = Some(l.to_string());
        }
        if let Some(t) = cfg.get("theme").and_then(|t| t.as_str()) {
            name = t.to_string();
        }
        if let Some(v) = cfg.get("themeVariables").and_then(|v| v.get("fontSize")) {
            let px = match v {
                serde_json::Value::Number(n) => n.as_f64(),
                serde_json::Value::String(s) => s.trim().trim_end_matches("px").trim().parse::<f64>().ok(),
                _ => None,
            };
            if let Some(px) = px.filter(|p| p.is_finite() && *p > 0.0 && *p <= 200.0) {
                font_size = Some(px);
            }
        }
    }
    // Mermaid's own light themes other than `default` set text at 16 px
    c.font_size = font_size.unwrap_or(if matches!(name.as_str(), "forest" | "neutral" | "base" | "classic" | "classic-dark") { 16.0 } else { 14.0 });
    if let Some(l) = &c.layout {
        if l != "compass" {
            notes.push(format!("layout `{l}` is not supported; the diagram is laid out with `compass`, Mermaid's default for architecture diagrams"));
        }
    }
    c
}

fn level(e: &LEdge) -> bool {
    e.label.is_some() && ((e.sa == RIGHT && e.sb == LEFT) || (e.sa == LEFT && e.sb == RIGHT))
}

/// The graph the engine lays out and its layout. A level edge (`R` to `L`) with a label that runs
/// straight has its label wrapped to the line's length, as Mermaid does, so the engine is not
/// given that label's size and the gap between the two ends stays the default; the graph is laid
/// out without those labels first, and again with the labels of the edges that did not run
/// straight.
fn laid_out(mut graph: LGraph) -> Laid {
    let was_level: Vec<bool> = graph.edges.iter().map(level).collect();
    if !was_level.iter().any(|&l| l) {
        return compass::layout(&graph);
    }
    let labels: Vec<Option<(f64, f64)>> = graph.edges.iter().map(|e| e.label).collect();
    for (e, _) in graph.edges.iter_mut().zip(&was_level).filter(|(_, l)| **l) {
        e.label = None;
    }
    let trial = compass::layout(&graph);
    let straight: Vec<bool> = (0..labels.len())
        .map(|k| {
            let pts = &trial.edges[k].points;
            was_level[k] && pts.len() == 2 && (pts[0].1 - pts[1].1).abs() < 0.5
        })
        .collect();
    if (0..labels.len()).all(|k| !was_level[k] || straight[k]) {
        return trial;
    }
    for (k, e) in graph.edges.iter_mut().enumerate() {
        e.label = if was_level[k] && straight[k] { None } else { labels[k] };
    }
    compass::layout(&graph)
}

/// parse, lay out and draw an architecture diagram. `theme` is a preset name or a theme file (see
/// [`crate::look`]), with the diagram's own `themeVariables` on top. `fast` changes nothing: the
/// layout is one deterministic pass.
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_with(src, &Limits::NONE)?;
    let mut notes = Vec::new();
    let cfg = config_of(src, theme, &mut notes);
    let tm = Tm::new(cfg.font_size);
    let sizes = Sizes { icon: cfg.icon_size, padding: cfg.padding, label_gap: tm.fs - tm.lh / 2.0 };

    // nodes: services, then junctions
    let mut node_ix: HashMap<&str, usize> = HashMap::with_capacity(doc.services.len() + doc.junctions.len());
    let group_ix: HashMap<&str, usize> = doc.groups.iter().enumerate().map(|(i, g)| (g.id.as_str(), i)).collect();
    let parent_of = |p: &Option<String>| p.as_deref().and_then(|p| group_ix.get(p)).map_or(-1, |&i| i as i32);
    let mut items: Vec<Item> = Vec::with_capacity(doc.services.len() + doc.junctions.len());
    let mut nodes: Vec<LNode> = Vec::with_capacity(items.capacity());
    let mut unresolved: Vec<&str> = Vec::new();
    let mut markdown_used = false;
    let label_gap = sizes.label_gap;
    for s in &doc.services {
        let label = label_of(&tm, s.title.as_deref(), s.title_markdown, sizes.label_width(), &mut markdown_used);
        let text_icon = s.icon_text.as_deref().and_then(|t| {
            markdown_used |= s.icon_text_markdown;
            fit_text_icon(&tm, &text_of(t, s.icon_text_markdown), sizes.icon - 2.0 * ICON_TEXT_MARGIN)
        });
        if let Some(i) = &s.icon {
            if !icons::is_builtin(i) {
                unresolved.push(i);
            }
        }
        let w = sizes.icon.max(label.as_ref().map_or(0.0, |l| l.width));
        let h = sizes.icon + label.as_ref().map_or(0.0, |l| label_gap + l.height);
        node_ix.insert(&s.id, items.len());
        nodes.push(LNode { w, h, anchor_y: sizes.icon / 2.0, parent: parent_of(&s.parent) });
        items.push(Item { id: s.id.clone(), ix: items.len(), label, kind: ItemKind::Service { icon: s.icon.clone(), text_icon } });
    }
    for j in &doc.junctions {
        node_ix.insert(&j.id, items.len());
        nodes.push(LNode { w: sizes.icon, h: sizes.icon, anchor_y: sizes.icon / 2.0, parent: parent_of(&j.parent) });
        items.push(Item { id: j.id.clone(), ix: items.len(), label: None, kind: ItemKind::Junction });
    }

    // groups, with their title bands
    let group_icon = sizes.padding * GROUP_ICON_RATIO;
    let mut group_labels: Vec<Option<Label>> = Vec::with_capacity(doc.groups.len());
    let mut groups: Vec<LGroup> = Vec::with_capacity(doc.groups.len());
    for g in &doc.groups {
        let label = label_of(&tm, g.title.as_deref(), g.title_markdown, f64::INFINITY, &mut markdown_used);
        if let Some(i) = &g.icon {
            if !icons::is_builtin(i) {
                unresolved.push(i);
            }
        }
        let title = if g.icon.is_none() && label.is_none() {
            None
        } else {
            let w = if g.icon.is_some() { group_icon } else { 0.0 };
            Some((w + label.as_ref().map_or(0.0, |l| GROUP_LABEL_GAP + l.width), w.max(label.as_ref().map_or(0.0, |l| l.height))))
        };
        groups.push(LGroup { parent: parent_of(&g.parent), pad: sizes.padding, title });
        group_labels.push(label);
    }

    // edges
    let mut edge_labels: Vec<Option<Label>> = Vec::with_capacity(doc.edges.len());
    let mut edges: Vec<LEdge> = Vec::with_capacity(doc.edges.len());
    for e in &doc.edges {
        let label = label_of(&tm, e.title.as_deref(), e.title_markdown, f64::INFINITY, &mut markdown_used);
        edges.push(LEdge {
            a: node_ix[e.lhs_id.as_str()],
            b: node_ix[e.rhs_id.as_str()],
            sa: side_index(e.lhs_dir),
            sb: side_index(e.rhs_dir),
            border: (e.lhs_group, e.rhs_group),
            label: label.as_ref().map(|l| (l.width, l.height)),
        });
        edge_labels.push(label);
    }
    let mut hints: Vec<(bool, usize, usize)> = Vec::new();
    for a in &doc.alignments {
        for w in a.members.windows(2) {
            hints.push((a.direction == "row", node_ix[w[0].as_str()], node_ix[w[1].as_str()]));
        }
    }
    let graph = LGraph { nodes, groups, edges, hints, padding: sizes.padding };
    let t1 = t0.elapsed();
    let laid = laid_out(graph);
    let t2 = t0.elapsed();

    let svg = write_svg(&doc, &items, &group_labels, &edge_labels, &laid, &look, &sizes, &tm);
    let t3 = t0.elapsed();

    if !unresolved.is_empty() {
        unresolved.sort_unstable();
        unresolved.dedup();
        let shown: Vec<_> = unresolved.iter().take(8).map(|n| format!("`{n}`")).collect();
        notes.push(format!("icons {} are not built in (only database, server, disk, internet, cloud, blank and unknown are); they are drawn as Mermaid's `?` square", shown.join(", ")));
    }
    if markdown_used {
        notes.push("markdown strings are drawn as plain text".into());
    }
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    Ok(Rendered { svg, notes, phases: (ms(t1), ms(t2 - t1), ms(t3 - t2)) })
}

fn label_of(tm: &Tm, title: Option<&str>, markdown: bool, wrap_at: f64, used: &mut bool) -> Option<Label> {
    let t = title?;
    if t.trim_matches(|c: char| c.is_whitespace()).is_empty() {
        return None;
    }
    *used |= markdown;
    let l = wrap(tm, &text_of(t, markdown), wrap_at);
    (!l.lines.is_empty()).then_some(l)
}

/// writes a label's lines, centred on (`cx`, `cy`) (or starting at `cx` when `start`)
fn label_text(o: &mut String, tm: &Tm, label: &Label, cx: f64, cy: f64, start: bool, fill: &str, class: Option<&str>) {
    let top = cy - label.height / 2.0;
    o.push_str("<text");
    if let Some(c) = class {
        let _ = write!(o, " class=\"{c}\"");
    }
    let _ = write!(o, " fill=\"{fill}\"");
    let anchor = if start { "start" } else { "middle" };
    if label.lines.len() == 1 {
        o.push_str(" x=\"");
        num(o, cx);
        o.push_str("\" y=\"");
        num(o, top + tm.base);
        let _ = write!(o, "\" text-anchor=\"{anchor}\">");
        esc(&label.lines[0], o);
    } else {
        let _ = write!(o, " text-anchor=\"{anchor}\">");
        for (i, line) in label.lines.iter().enumerate() {
            o.push_str("<tspan x=\"");
            num(o, cx);
            o.push_str("\" y=\"");
            num(o, top + i as f64 * tm.lh + tm.base);
            o.push_str("\">");
            esc(line, o);
            o.push_str("</tspan>");
        }
    }
    o.push_str("</text>");
}

#[allow(clippy::too_many_arguments)]
fn write_svg(doc: &Document, items: &[Item], group_labels: &[Option<Label>], edge_labels: &[Option<Label>], laid: &Laid, look: &Look, sizes: &Sizes, tm: &Tm) -> String {
    // edges first: their scenes decide the bounds
    let node_ix: HashMap<&str, usize> = items.iter().map(|i| (i.id.as_str(), i.ix)).collect();
    let mut scenes: Vec<EdgeScene> = Vec::with_capacity(doc.edges.len());
    let mut shrunk = 0usize;
    for (k, e) in doc.edges.iter().enumerate() {
        let route = &laid.edges[k];
        let raw: Vec<Pt> = route.points.iter().map(|p| Pt { x: p.0, y: p.1 }).collect();
        let end_box = |id: &str| {
            let ix = node_ix[id];
            let (cx, cy) = laid.nodes[ix];
            EndBox { x: cx, w: laid.node_w[ix], y: cy, junction: matches!(items[ix].kind, ItemKind::Junction) }
        };
        let (sb, tb) = (end_box(&e.lhs_id), end_box(&e.rhs_id));
        let start = end_point(raw[0], e.lhs_dir, e.lhs_group, &sb, sizes);
        let end = end_point(raw[raw.len() - 1], e.rhs_dir, e.rhs_group, &tb, sizes);
        let mut pts: Vec<Pt> = Vec::with_capacity(raw.len());
        pts.push(start);
        pts.extend_from_slice(&raw[1..raw.len() - 1]);
        pts.push(end);
        let mut line = corners(&pts);
        if line.len() < 2 {
            line = vec![start, end];
        }
        let (hs, he) = head_sizes(e.lhs_into, e.rhs_into, &line, sizes);
        let mut heads = Vec::new();
        if e.lhs_into {
            heads.push(arrowhead(e.lhs_dir, start, hs, ARROW_TIP));
        }
        if e.rhs_into {
            heads.push(arrowhead(e.rhs_dir, end, he, ARROW_TIP));
        }
        let sh = (e.lhs_into && hs < sizes.arrow()) || (e.rhs_into && he < sizes.arrow());
        shrunk += usize::from(sh);
        let label = edge_labels[k].as_ref().and_then(|l| place_label(tm, e, route.label, &raw, &line, l, sizes));
        scenes.push(EdgeScene { points: line, heads, label, });
    }
    let _ = shrunk;

    // the drawing's bounds: the layout's, and whatever labels and arrowheads reach past them
    let (mut x0, mut y0, mut x1, mut y1) = (0.0f64, 0.0f64, laid.width, laid.height);
    for s in &scenes {
        for h in &s.heads {
            for i in (0..6).step_by(2) {
                x0 = x0.min(h[i]);
                x1 = x1.max(h[i]);
                y0 = y0.min(h[i + 1]);
                y1 = y1.max(h[i + 1]);
            }
        }
        if let Some(l) = &s.label {
            let c = Pt { x: l.at.x, y: l.at.y };
            let ext = if l.angle == 0.0 {
                turned_extent(c, l.label.width, l.label.height, 0.0)
            } else if l.angle == -90.0 {
                // turned about the midpoint: the hang becomes a step to the right of the line
                let drop = l.at.y - l.about.y;
                turned_extent(Pt { x: l.about.x + drop, y: l.about.y }, l.label.width, l.label.height, l.angle)
            } else {
                turned_extent(c, l.label.width, l.label.height, l.angle)
            };
            x0 = x0.min(ext.x0);
            y0 = y0.min(ext.y0);
            x1 = x1.max(ext.x1);
            y1 = y1.max(ext.y1);
        }
    }
    let (bx0, by0, bx1, by1) = (x0.floor(), y0.floor(), x1.ceil(), y1.ceil());
    let (w, h) = ((bx1 - bx0).max(1.0), (by1 - by0).max(1.0));

    let mut o = String::with_capacity(2048 + items.len() * 220 + scenes.len() * 260);
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"");
    for (i, v) in [bx0, by0, w, h].into_iter().enumerate() {
        if i > 0 {
            o.push(' ');
        }
        num(&mut o, v);
    }
    o.push_str("\" width=\"");
    num(&mut o, w);
    o.push_str("\" height=\"");
    num(&mut o, h);
    let _ = write!(o, "\" font-family=\"{}\" font-size=\"{}\" role=\"graphics-document document\" aria-roledescription=\"architecture\">", look.font, tm.fs);
    if !doc.acc_title.is_empty() {
        o.push_str("<title>");
        esc(&doc.acc_title, &mut o);
        o.push_str("</title>");
    }
    if !doc.acc_descr.is_empty() {
        o.push_str("<desc>");
        esc(&doc.acc_descr, &mut o);
        o.push_str("</desc>");
    }
    let _ = write!(o, "<rect x=\"");
    num(&mut o, bx0);
    o.push_str("\" y=\"");
    num(&mut o, by0);
    o.push_str("\" width=\"");
    num(&mut o, w);
    o.push_str("\" height=\"");
    num(&mut o, h);
    let _ = write!(o, "\" fill=\"{}\"/>", look.bg);

    // icon art, once each
    let mut used: Vec<&str> = Vec::new();
    for it in items {
        if let ItemKind::Service { icon, .. } = &it.kind {
            if let Some(i) = icon {
                used.push(icons::art_name(i));
            } else if doc.services[it.ix].icon_text.as_deref().is_some_and(|t| !t.is_empty()) {
                used.push("blank");
            }
        }
    }
    for g in &doc.groups {
        if let Some(i) = &g.icon {
            used.push(icons::art_name(i));
        }
    }
    used.sort_unstable();
    used.dedup();
    if !used.is_empty() {
        o.push_str("<defs>");
        for u in &used {
            icons::define(&mut o, u);
        }
        o.push_str("</defs>");
    }

    // edges
    let line = &look.line;
    o.push_str("<g class=\"architecture-edges\">");
    for (k, (e, s)) in doc.edges.iter().zip(&scenes).enumerate() {
        o.push_str("<g><path class=\"edge\" d=\"");
        for (i, p) in s.points.iter().enumerate() {
            o.push(if i == 0 { 'M' } else { 'L' });
            num(&mut o, p.x);
            o.push(',');
            num(&mut o, p.y);
        }
        let _ = write!(o, "\" fill=\"none\" stroke=\"{line}\" stroke-width=\"{EDGE_W}\"/>");
        for hd in &s.heads {
            o.push_str("<polygon class=\"arrow\" points=\"");
            for (i, v) in hd.iter().enumerate() {
                if i > 0 {
                    o.push(if i % 2 == 0 { ' ' } else { ',' });
                }
                num(&mut o, *v);
            }
            let _ = write!(o, "\" fill=\"{line}\"/>");
        }
        if let Some(l) = &s.label {
            if l.angle != 0.0 {
                let _ = write!(o, "<g transform=\"rotate({} ", l.angle);
                num(&mut o, l.about.x);
                o.push(' ');
                num(&mut o, l.about.y);
                o.push_str(")\">");
            }
            label_text(&mut o, tm, &l.label, l.at.x, l.at.y, false, &look.text, None);
            if l.angle != 0.0 {
                o.push_str("</g>");
            }
        }
        o.push_str("</g>");
        let _ = (k, e);
    }
    o.push_str("</g>");

    // services, then junctions
    o.push_str("<g class=\"architecture-services\">");
    for it in items {
        if let ItemKind::Junction = it.kind {
            continue;
        }
        let ItemKind::Service { icon, text_icon } = &it.kind else { continue };
        let ix = it.ix;
        let (cx, cy) = laid.nodes[ix];
        let nh = laid.node_h[ix];
        o.push_str("<g class=\"architecture-service\" transform=\"translate(");
        num(&mut o, cx - sizes.icon / 2.0);
        o.push(',');
        num(&mut o, cy - nh / 2.0);
        o.push_str(")\">");
        if let Some(l) = &it.label {
            label_text(&mut o, tm, l, sizes.icon / 2.0, sizes.icon + sizes.label_gap + l.height / 2.0, false, &look.text, Some("architecture-service-label"));
        }
        let k = sizes.icon / 80.0;
        let svc = &doc.services[ix];
        if let Some(i) = icon {
            icons::place(&mut o, icons::art_name(i), 0.0, 0.0, k);
        } else if svc.icon_text.as_deref().is_some_and(|t| !t.is_empty()) {
            icons::place(&mut o, "blank", 0.0, 0.0, k);
            if let Some(t) = text_icon {
                label_text(&mut o, tm, t, sizes.icon / 2.0, sizes.icon / 2.0, false, "#fff", Some("node-icon-text"));
            }
        } else {
            // no icon and no text: Mermaid's dashed outline
            let (s, r) = (sizes.icon, SERVICE_CORNER.min(sizes.icon / 2.0));
            let _ = write!(o, "<path class=\"node-bkg\" d=\"M0,{s}L0,{r}Q0,0 {r},0L{},0Q{s},0 {s},{r}L{s},{s}Z\" fill=\"none\" stroke=\"{}\" stroke-width=\"{GROUP_W}\" stroke-dasharray=\"{DASH}\"/>", s - r, look.line);
        }
        o.push_str("</g>");
    }
    // a junction is an invisible square: Mermaid keeps one so the node has an element
    for it in items {
        if let ItemKind::Junction = it.kind {
            let (cx, cy) = laid.nodes[it.ix];
            o.push_str("<g class=\"architecture-junction\" transform=\"translate(");
            num(&mut o, cx - sizes.icon / 2.0);
            o.push(',');
            num(&mut o, cy - sizes.icon / 2.0);
            let _ = write!(o, ")\"><rect width=\"{0}\" height=\"{0}\" fill-opacity=\"0\"/></g>", sizes.icon);
        }
    }
    o.push_str("</g>");

    // groups last, with no fill, so the edges and services show through
    o.push_str("<g class=\"architecture-groups\">");
    let group_icon = sizes.padding * GROUP_ICON_RATIO;
    for (gi, g) in doc.groups.iter().enumerate() {
        let b = &laid.groups[gi];
        o.push_str("<g class=\"architecture-group\"><rect class=\"node-bkg\" x=\"");
        num(&mut o, b.x - b.w / 2.0);
        o.push_str("\" y=\"");
        num(&mut o, b.y - b.h / 2.0);
        o.push_str("\" width=\"");
        num(&mut o, b.w);
        o.push_str("\" height=\"");
        num(&mut o, b.h);
        let _ = write!(o, "\" fill=\"none\" stroke=\"{}\" stroke-width=\"{GROUP_W}\" stroke-dasharray=\"{DASH}\"/>", look.line);
        let label = &group_labels[gi];
        if g.icon.is_some() || label.is_some() {
            let tw = if g.icon.is_some() { group_icon } else { 0.0 } + label.as_ref().map_or(0.0, |l| GROUP_LABEL_GAP + l.width);
            let left = b.title.0 - tw / 2.0;
            let middle = b.title.1;
            let icon_w = if g.icon.is_some() { group_icon } else { 0.0 };
            if let Some(i) = &g.icon {
                icons::place(&mut o, icons::art_name(i), left, middle - group_icon / 2.0, group_icon / 80.0);
            }
            if let Some(l) = label {
                label_text(&mut o, tm, l, left + icon_w + GROUP_LABEL_GAP, middle, true, &look.text, Some("architecture-service-label"));
            }
        }
        o.push_str("</g>");
    }
    o.push_str("</g></svg>");
    o
}

/// An edge's label as Mermaid places it, from the two sides: between left and right sides,
/// wrapped to the line's length and hung 1em under its midpoint; between top and bottom, wrapped
/// to two thirds of it and turned -90 degrees about the midpoint; on a bend, wrapped to half its
/// width, turned 45 degrees and set inside the corner. On a route with more bends the label
/// stays flat and unwrapped where the engine placed it.
fn place_label(tm: &Tm, e: &super::model::Edge, engine: Option<(f64, f64)>, raw: &[Pt], line: &[Pt], measured: &Label, _sizes: &Sizes) -> Option<PlacedLabel> {
    let bends = line.len() - 2;
    let (lhs, rhs) = (e.lhs_dir, e.rhs_dir);
    if bends > 1 {
        let at = engine.map_or_else(|| middle_of(line), |p| Pt { x: p.0, y: p.1 });
        return Some(PlacedLabel { label: measured.clone(), at, angle: 0.0, about: at });
    }
    let (start, end) = (line[0], line[line.len() - 1]);
    let mid = if bends == 1 {
        line[1]
    } else {
        engine.map_or_else(|| Pt { x: (raw[0].x + raw[raw.len() - 1].x) / 2.0, y: (raw[0].y + raw[raw.len() - 1].y) / 2.0 }, |p| Pt { x: p.0, y: p.1 })
    };
    let (dx, dy) = ((start.x - end.x).abs(), (start.y - end.y).abs());
    let axis = if horizontal(lhs) != horizontal(rhs) {
        'B'
    } else if horizontal(lhs) {
        'X'
    } else {
        'Y'
    };
    let wrap_w = match axis {
        'X' => dx,
        'Y' => dy / 1.5,
        _ => dx / 2.0,
    };
    let text = measured.lines.join("\n");
    let label = wrap(tm, &text, if wrap_w > 0.0 { wrap_w } else { f64::INFINITY });
    if label.lines.is_empty() {
        return None;
    }
    if axis == 'B' {
        let (fx, fy) = bend_factors(lhs, rhs);
        let angle = -fx * fy * BEND_TURN;
        let side = (label.width + label.height) / std::f64::consts::SQRT_2;
        let at = Pt { x: mid.x + fx * side / 2.0, y: mid.y + fy * side / 2.0 };
        return Some(PlacedLabel { label, at, angle, about: at });
    }
    let drop = tm.fs + (label.height - tm.lh) / 2.0;
    let at = Pt { x: mid.x, y: mid.y + drop };
    if axis == 'X' {
        return Some(PlacedLabel { label, at, angle: 0.0, about: mid });
    }
    Some(PlacedLabel { label, at, angle: -90.0, about: mid })
}
