//! A git graph drawn as SVG, with the lane and commit geometry of Mermaid 13's gitGraph layout
//! (`diagram-gitgraph/src/layout`, itself a port of v12's `gitGraphRenderer`): commits `step` 40
//! apart along the commit axis (LR across, TB down, BT up), lanes 50 apart (90 with rotated
//! labels), 20 px quarter-circle corners on the arrows (10 where an arrow goes round a commit in
//! the way, on a free lane), commit ids under (LR) or left of (TB, BT) their bullet, tags as
//! flags above or beside it. Text is measured with the Arimo advance tables Mermaid's own
//! measurer holds, so lane and label sizes match its output.
//!
//! Two geometries, as Mermaid has two: the default one (what Mermaid 13's `default` and `dark`
//! themes draw: 7 px bullets, 2 px arrows, outlined label boxes) for every theme but Mermaid's
//! classic ones (`forest`, `neutral`, `base`: 10 px bullets, 8 px arrows, filled label boxes).
//! Colours come from the [`Look`]: the first lane takes the line colour, the others its series
//! colours, so every theme reads.
//!
//! The picture is made in one pass over the commits: positions first, then each part is
//! written to a buffer while the bounding box grows, and the SVG root (whose `viewBox` is that
//! box) goes in front.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

use super::arimo;
use super::model::Document;
use super::{Limits, config, parse_with};
use crate::look::{Look, mix, readable};

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

/// one commit to the next along the axis, and the offset added to each
const STEP: f64 = 40.0;
const OFFSET: f64 = 10.0;
/// where TB and BT start
const START: f64 = 30.0;
const LANE_PITCH: f64 = 50.0;
const ROTATED_LANE_PITCH: f64 = 40.0;
const LANE_LIFT: f64 = 2.0;

// commit labels
const CL_BASELINE: f64 = 25.0;
const CL_BOX_TOP: f64 = 13.5;
const CL_PAD: f64 = 2.0;
const CL_SIDE_TEXT: f64 = 16.0;
const CL_SIDE_BOX: f64 = 5.0;
const CL_SIDE_TOP: f64 = 12.0;
const CL_ANGLE: f64 = -45.0;
const CL_SHIFT_X: f64 = -7.5;
const CL_SHIFT_X_PAD: f64 = 10.0;
const CL_SHIFT_UNIT: f64 = 25.0;
const CL_SHIFT_X_RATE: f64 = 9.5;
const CL_SHIFT_Y: f64 = 10.0;
const CL_SHIFT_Y_RATE: f64 = 8.5;

// tags
const TAG_BASELINE: f64 = 16.0;
const TAG_MIDDLE: f64 = 19.2;
const TAG_STEP: f64 = 20.0;
const TAG_PAD_X: f64 = 4.0;
const TAG_PAD_Y: f64 = 2.0;
const TAG_HOLE: f64 = 1.5;
const TAG_ANGLE: f64 = 45.0;
const TAG_SIDE_SHIFT: f64 = 12.0;
const TAG_SIDE_TEXT_SHIFT: f64 = 14.0;
const TAG_SIDE_BODY: f64 = 10.0;
const TAG_SIDE_TEXT_X: f64 = 5.0;
const TAG_SIDE_TEXT_BASELINE: f64 = 3.0;

// branch labels
const BL_BOX_LEFT: f64 = 4.0;
const BL_SHIFT_X: f64 = -19.0;
const BL_EXTRA_X: f64 = 18.0;
const BL_EXTRA_Y: f64 = 4.0;
const BL_ROTATED_SHIFT: f64 = 30.0;
const BL_TEXT_RISE: f64 = 2.0;
const BL_SIDE_BOX: f64 = 10.0;
const BL_SIDE_TEXT: f64 = 5.0;
const BL_GAP: f64 = 10.0;

// arrows
const ARROW_REROUTED_RADIUS: f64 = 10.0;
const ARROW_RADIUS: f64 = 20.0;
const LANE_GAP: f64 = 10.0;
const LANE_TRIES: usize = 5;
const LANE_SHRINK: f64 = 5.0;

const TITLE_SIZE: f64 = 18.0;
const LABEL_SIZE: f64 = 10.0;

/// the lengths that differ between Mermaid's geometries, and the paint rules that go with them
struct Geo {
    /// whether the branches, labels and tags take the node colours (the default theme) or the git
    /// palette (the classic themes)
    node_colors: bool,
    /// whether names and ids are bold (not in the classic themes)
    bold: bool,
    commit_radius: f64,
    /// how far below its lane position a branch's line and commits sit in LR
    lane_offset: f64,
    bl_pad_x: f64,
    bl_pad_y: f64,
    bl_radius: f64,
    bl_offset_x: f64,
    bl_offset_y: f64,
    arrow_w: f64,
    line_w: f64,
    highlight_inner: f64,
    merge_r: f64,
    cross: f64,
    cherry_dot: f64,
    /// the branch names', commit labels' and tags' sizes
    font: f64,
    commit_font: f64,
    tag_font: f64,
}

/// Mermaid 13's `default` and `dark` themes (and its redux ones)
fn default_geo() -> Geo {
    Geo {
        node_colors: true,
        bold: true,
        commit_radius: 7.0,
        lane_offset: 9.0 - LANE_LIFT,
        bl_pad_x: 16.0,
        bl_pad_y: 12.0,
        bl_radius: 0.0,
        bl_offset_x: -11.0,
        bl_offset_y: 22.0,
        arrow_w: 2.0,
        line_w: 2.0,
        highlight_inner: 8.0,
        merge_r: 5.0,
        cross: 4.0,
        cherry_dot: 2.5,
        font: 14.0,
        commit_font: LABEL_SIZE,
        tag_font: LABEL_SIZE,
    }
}

/// Mermaid's classic themes: `classic`, `forest`, `neutral`, `base` (and `neo`'s geometry)
fn classic_geo() -> Geo {
    Geo {
        node_colors: false,
        bold: false,
        commit_radius: 10.0,
        lane_offset: -LANE_LIFT,
        bl_pad_x: 0.0,
        bl_pad_y: 0.0,
        bl_radius: 4.0,
        bl_offset_x: 0.0,
        bl_offset_y: 0.0,
        arrow_w: 8.0,
        line_w: 1.0,
        highlight_inner: 12.0,
        merge_r: 6.0,
        cross: 5.0,
        cherry_dot: 2.75,
        font: 16.0,
        commit_font: LABEL_SIZE,
        tag_font: LABEL_SIZE,
    }
}

/// a theme variable that is a length: `12`, `"12"` or `"12px"`
fn var_length(vars: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<f64> {
    match vars.get(key)? {
        serde_json::Value::Number(v) => v.as_f64(),
        serde_json::Value::String(s) => s.trim().trim_end_matches("px").trim().parse().ok(),
        _ => None,
    }
    .filter(|v: &f64| v.is_finite() && *v >= 0.0)
}

fn var_color(vars: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
    vars.get(key).and_then(|v| v.as_str()).and_then(crate::look::parse_color)
}

impl Geo {
    /// the theme's geometry, then what the diagram's `themeVariables` set
    fn new(theme: &str, vars: &serde_json::Map<String, serde_json::Value>) -> Self {
        let mut g = if matches!(theme, "classic" | "classic-dark" | "forest" | "neutral" | "base" | "neo" | "neo-dark") { classic_geo() } else { default_geo() };
        if matches!(theme, "neo" | "neo-dark") {
            // classic geometry with the node colours, at the default size and stroke
            g.node_colors = true;
            g.font = 14.0;
            g.line_w = 2.0;
        }
        let set = |name: &str, to: &mut f64| {
            if let Some(v) = var_length(vars, name) {
                *to = v;
            }
        };
        set("gitCommitRadius", &mut g.commit_radius);
        set("gitBranchLabelPaddingX", &mut g.bl_pad_x);
        set("gitBranchLabelPaddingY", &mut g.bl_pad_y);
        set("gitBranchLabelRadius", &mut g.bl_radius);
        set("gitBranchLabelOffsetY", &mut g.bl_offset_y);
        set("gitArrowWidth", &mut g.arrow_w);
        set("strokeWidth", &mut g.line_w);
        set("gitHighlightInnerSize", &mut g.highlight_inner);
        set("gitMergeRadius", &mut g.merge_r);
        set("gitReverseCrossSize", &mut g.cross);
        set("gitCherryPickDotRadius", &mut g.cherry_dot);
        set("fontSize", &mut g.font);
        set("commitLabelFontSize", &mut g.commit_font);
        set("tagLabelFontSize", &mut g.tag_font);
        if let Some(v) = var_length(vars, "gitLaneShift") {
            g.lane_offset = v - LANE_LIFT;
        }
        if let Some(v) = var_length(vars, "gitBranchLabelShiftX") {
            g.bl_offset_x = -v;
        }
        if let Some(b) = vars.get("gitNodeColors").and_then(|v| v.as_bool()) {
            g.node_colors = b;
        }
        if g.font <= 0.0 {
            g.font = 14.0;
        }
        g
    }
}

const NAMED: &[(&str, char)] = &[
    ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("nbsp", '\u{a0}'), ("shy", '\u{ad}'), ("copy", '©'), ("reg", '®'), ("deg", '°'), ("plusmn", '±'),
    ("times", '×'), ("divide", '÷'), ("middot", '·'), ("sect", '§'), ("para", '¶'), ("pound", '£'), ("yen", '¥'), ("cent", '¢'), ("laquo", '«'), ("raquo", '»'),
    ("apos", '\''), ("trade", '™'), ("bull", '•'), ("hellip", '…'), ("ndash", '–'), ("mdash", '—'), ("lsquo", '‘'), ("rsquo", '’'), ("ldquo", '“'), ("rdquo", '”'),
    ("euro", '€'), ("larr", '←'), ("rarr", '→'), ("uarr", '↑'), ("darr", '↓'), ("harr", '↔'), ("rArr", '⇒'), ("lArr", '⇐'), ("hArr", '⇔'), ("ne", '≠'),
    ("le", '≤'), ("ge", '≥'), ("infin", '∞'), ("check", '✓'), ("hearts", '♥'), ("colon", ':'), ("semi", ';'), ("vert", '|'), ("verbar", '|'), ("lpar", '('),
    ("rpar", ')'), ("lsqb", '['), ("rsqb", ']'), ("lcub", '{'), ("rcub", '}'), ("num", '#'), ("excl", '!'), ("quest", '?'), ("commat", '@'), ("equals", '='),
    ("plus", '+'), ("comma", ','), ("period", '.'), ("sol", '/'), ("bsol", '\\'), ("grave", '`'), ("lowbar", '_'), ("percnt", '%'), ("dollar", '$'), ("ast", '*'),
];

fn named(name: &str) -> Option<char> {
    NAMED.iter().find(|(n, _)| *n == name).map(|&(_, c)| c)
}

/// the character reference that starts `all` (`&…`), with the length of text it takes
fn entity_at(all: &str) -> Option<(char, usize)> {
    let b = all.as_bytes();
    let numeric = |code: u64| char::from_u32(code as u32).filter(|_| code > 0 && code <= 0x10ffff && !(0xd800..=0xdfff).contains(&code)).unwrap_or('\u{fffd}');
    if b.get(1) == Some(&b'#') {
        let mut j = 2;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > 2 {
            let code = all[2..j].parse::<u64>().unwrap_or(u64::MAX);
            return Some((numeric(code), j + usize::from(b.get(j) == Some(&b';'))));
        }
        if matches!(b.get(2), Some(b'x' | b'X')) {
            let mut j = 3;
            while j < b.len() && b[j].is_ascii_hexdigit() {
                j += 1;
            }
            if j > 3 {
                let code = u64::from_str_radix(&all[3..j], 16).unwrap_or(u64::MAX);
                return Some((numeric(code), j + usize::from(b.get(j) == Some(&b';'))));
            }
        }
        return None;
    }
    if !b.get(1).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let mut j = 2;
    while j < b.len() && b[j].is_ascii_alphanumeric() {
        j += 1;
    }
    let name = &all[1..j];
    let semi = b.get(j) == Some(&b';');
    if semi {
        if let Some(c) = named(name) {
            return Some((c, j + 1));
        }
    }
    for n in (2..=name.len()).rev() {
        if let Some(c) = named(&name[..n]).filter(|_| NAMED[..20].iter().any(|(l, _)| *l == &name[..n])) {
            return Some((c, n + 1));
        }
    }
    None
}

/// `text` with every character reference decoded (Mermaid's `decodeEntities`)
fn decode(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    let mut i = 0;
    while let Some(p) = b[i..].iter().position(|&c| c == b'&') {
        let at = i + p;
        let mut j = at + 1;
        while j < b.len() && (b[j] == b'#' || b[j].is_ascii_alphanumeric() || b[j] == b'_') {
            j += 1;
        }
        if j > at + 1 {
            if b.get(j) == Some(&b';') {
                j += 1;
            }
            let all = &text[at..j];
            if let Some((c, len)) = entity_at(all) {
                out.push_str(&text[done..at]);
                out.push(c);
                out.push_str(&all[len..]);
                done = j;
            }
        }
        i = j.max(at + 1);
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

/// Arimo's advances in thousandths of an em, as Mermaid's table measurer holds them
struct Measure {
    reg: [u16; 191],
    bold: [u16; 191],
    other: [u16; 2],
}

impl Measure {
    fn new() -> Self {
        let unpack = |s: &str| {
            let mut t = [0u16; 191];
            for (i, slot) in t.iter_mut().enumerate() {
                *slot = u16::from_str_radix(&s[i * 2..i * 2 + 2], 36).unwrap_or(0);
            }
            t
        };
        let (reg, bold) = (unpack(arimo::REGULAR), unpack(arimo::BOLD));
        let mean = |t: &[u16; 191]| ((0x61..=0x7a).map(|c| u32::from(t[c - 0x20])).sum::<u32>() as f64 / 26.0).round() as u16;
        Measure { other: [mean(&reg), mean(&bold)], reg, bold }
    }

    fn advance(&self, c: char, bold: bool) -> u32 {
        let t = if bold { &self.bold } else { &self.reg };
        let cp = c as u32;
        match cp {
            0x20..=0x7e => u32::from(t[(cp - 0x20) as usize]),
            0..=0x1f | 0x7f..=0x9f | 0xad | 0x300..=0x36f | 0x200b..=0x200f | 0xfe00..=0xfe0f | 0xfeff | 0xe0000..=0xe0fff => 0,
            0xa0..=0xff => u32::from(t[(cp - 0xa0) as usize + 95]),
            0x10000.. | 0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xff60 | 0xffe0..=0xffe6 => 1000,
            _ => u32::from(self.other[usize::from(bold)]),
        }
    }

    fn width(&self, s: &str, size: f64, bold: bool) -> f64 {
        let units: u32 = if s.is_ascii() {
            let t = if bold { &self.bold } else { &self.reg };
            s.bytes().map(|b| if (0x20..0x7f).contains(&b) { u32::from(t[(b - 0x20) as usize]) } else { 0 }).sum()
        } else {
            s.chars().map(|c| self.advance(c, bold)).sum()
        };
        f64::from(units) * size / 1000.0
    }
}

/// one line of text, as drawn
struct Line<'a> {
    s: Cow<'a, str>,
}

/// the lines of a (branch) name or a single id, tag or title, measured. The usual single line
/// holds no allocation of its own.
struct Txt<'a> {
    first: Line<'a>,
    more: Vec<Line<'a>>,
    w: f64,
    size: f64,
}

impl<'a> Txt<'a> {
    fn new(m: &Measure, written: &[&'a str], size: f64, bold: bool) -> Self {
        let mut w = 0.0f64;
        let mut lines = written.iter().map(|l| {
            let s = decode(l);
            w = w.max(m.width(&s, size, bold));
            Line { s }
        });
        let first = lines.next().unwrap_or(Line { s: Cow::Borrowed("") });
        let more: Vec<Line> = lines.collect();
        Txt { first, more, w, size }
    }

    fn one(m: &Measure, s: &'a str, size: f64, bold: bool) -> Self {
        let s = decode(s);
        let w = m.width(&s, size, bold);
        Txt { first: Line { s }, more: Vec::new(), w, size }
    }

    fn count(&self) -> usize {
        1 + self.more.len()
    }

    fn lines(&self) -> impl Iterator<Item = &Line<'a>> {
        std::iter::once(&self.first).chain(self.more.iter())
    }

    fn line_height(&self) -> f64 {
        1150.0 * self.size / 1000.0
    }

    fn h(&self) -> f64 {
        self.count() as f64 * self.line_height()
    }

    fn ascent(&self) -> f64 {
        905.0 * self.size / 1000.0
    }
}

#[derive(Clone, Copy)]
struct Pt {
    x: f64,
    y: f64,
}

#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// SVG `translate(dx, dy) rotate(angle, cx, cy)`: rotate about (cx, cy), then move
#[derive(Clone, Copy)]
struct Tf {
    dx: f64,
    dy: f64,
    angle: f64,
    cx: f64,
    cy: f64,
}

impl Tf {
    fn apply(&self, p: Pt) -> Pt {
        let a = self.angle.to_radians();
        let (sin, cos) = a.sin_cos();
        let (x, y) = (p.x - self.cx, p.y - self.cy);
        Pt { x: self.cx + x * cos - y * sin + self.dx, y: self.cy + x * sin + y * cos + self.dy }
    }
}

/// a growing bounding box
struct Bounds {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl Bounds {
    fn new() -> Self {
        Bounds { x1: f64::INFINITY, y1: f64::INFINITY, x2: f64::NEG_INFINITY, y2: f64::NEG_INFINITY }
    }

    fn point(&mut self, p: Pt, reach: f64) {
        self.x1 = self.x1.min(p.x - reach);
        self.y1 = self.y1.min(p.y - reach);
        self.x2 = self.x2.max(p.x + reach);
        self.y2 = self.y2.max(p.y + reach);
    }

    fn rect(&mut self, r: Rect, t: Option<&Tf>) {
        for p in [Pt { x: r.x, y: r.y }, Pt { x: r.x + r.w, y: r.y }, Pt { x: r.x + r.w, y: r.y + r.h }, Pt { x: r.x, y: r.y + r.h }] {
            self.point(t.map_or(p, |t| t.apply(p)), 0.0);
        }
    }

    fn empty(&self) -> bool {
        self.x1 > self.x2
    }

    /// the box grown by `pad` on every side; a point at the origin when nothing was added
    fn finish(&self, pad: f64) -> Rect {
        if self.empty() {
            return Rect { x: -pad, y: -pad, w: 2.0 * pad, h: 2.0 * pad };
        }
        Rect { x: self.x1 - pad, y: self.y1 - pad, w: self.x2 - self.x1 + 2.0 * pad, h: self.y2 - self.y1 + 2.0 * pad }
    }
}

/// a number as Mermaid writes it: two decimals at most, no trailing zeros, never `-0`. Built from
/// integers (hundredths), as Mermaid's `num` does, which is faster than formatting a double.
fn n(o: &mut String, v: f64) {
    // JavaScript's rounding: halves go up
    let r = (v * 100.0 + 0.5).floor();
    if r == 0.0 {
        o.push('0');
        return;
    }
    if r.abs() >= 1e11 {
        let _ = write!(o, "{}", r / 100.0);
        return;
    }
    let mut m = r.abs() as u64;
    if r < 0.0 {
        o.push('-');
    }
    let frac = (m % 100) as u8;
    m /= 100;
    let mut buf = [0u8; 12];
    let mut i = buf.len();
    if m == 0 {
        i -= 1;
        buf[i] = b'0';
    }
    while m > 0 {
        i -= 1;
        buf[i] = b'0' + (m % 10) as u8;
        m /= 10;
    }
    // the buffer holds ASCII digits only
    o.push_str(std::str::from_utf8(&buf[i..]).unwrap_or("0"));
    if frac != 0 {
        o.push('.');
        o.push((b'0' + frac / 10) as char);
        if frac % 10 != 0 {
            o.push((b'0' + frac % 10) as char);
        }
    }
}

fn esc(s: &str, o: &mut String) {
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => o.push(c),
        }
    }
}

/// `v` if the config gives a number that is at least 0, else `default`
fn length(conf: &serde_json::Map<String, serde_json::Value>, key: &str, default: f64) -> f64 {
    conf.get(key).and_then(|v| v.as_f64()).filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(default)
}

fn flag(conf: &serde_json::Map<String, serde_json::Value>, key: &str, default: bool) -> bool {
    conf.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

/// the colours of one lane
struct LaneInk {
    ink: String,
    highlight_fill: String,
    highlight_stroke: String,
    box_fill: String,
    box_stroke: Option<String>,
    name: String,
}

struct Paints<'a> {
    look: &'a Look,
    lanes: Vec<LaneInk>,
    /// merge and highlight insides, reverse crosses
    inset: String,
    branch_line: String,
    cherry_fill: String,
    cherry_ink: String,
    tag_fill: String,
    tag_stroke: String,
    tag_text: String,
    label_text: String,
    label_bg: String,
}

/// the hue opposite `c`, for a classic highlight square
fn complement(c: &str, look: &Look) -> String {
    let m = mix(c, &look.bg, 1.0);
    // swap the channels' extremes: a cheap complement that keeps the lightness
    let h = |i: usize| u8::from_str_radix(m.get(1 + 2 * i..3 + 2 * i).unwrap_or("00"), 16).unwrap_or(0);
    let (r, g, b) = (h(0), h(1), h(2));
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let s = u16::from(mx) + u16::from(mn);
    let f = |v: u8| (s as i32 - i32::from(v)).clamp(0, 255) as u8;
    format!("#{:02x}{:02x}{:02x}", f(r), f(g), f(b))
}

impl<'a> Paints<'a> {
    fn new(look: &'a Look, geo: &'a Geo, vars: &'a serde_json::Map<String, serde_json::Value>) -> Self {
        let main_ink = if !geo.node_colors { var_color(vars, "git0").unwrap_or_else(|| look.series(0)) } else { look.line.clone() };
        let (cherry_fill, tag_fill, tag_stroke, tag_text) = if !geo.node_colors {
            (
                look.text.clone(),
                var_color(vars, "tagLabelBackground").unwrap_or_else(|| look.node_fill.clone()),
                var_color(vars, "tagLabelBorder").or_else(|| var_color(vars, "tagBorder")).unwrap_or_else(|| look.node_stroke.clone()),
                var_color(vars, "tagLabelColor").unwrap_or_else(|| look.node_text.clone()),
            )
        } else {
            (main_ink.clone(), look.node_fill.clone(), main_ink.clone(), var_color(vars, "tagLabelColor").unwrap_or_else(|| look.node_text.clone()))
        };
        let cherry_ink = look.on(&cherry_fill);
        Paints {
            look,
            lanes: (0..8).map(|slot| make_lane(look, geo, vars, slot)).collect(),
            inset: look.node_fill.clone(),
            branch_line: if !geo.node_colors { look.line.clone() } else { mix(&look.line, &look.bg, 0.3) },
            cherry_fill,
            cherry_ink,
            tag_fill,
            tag_stroke,
            tag_text,
            label_text: var_color(vars, "commitLabelColor").unwrap_or_else(|| look.text.clone()),
            label_bg: var_color(vars, "commitLabelBackground").unwrap_or_else(|| look.label_bg.clone()),
        }
    }

    /// the palette slot of branch `index`: Mermaid's 8 git colours, cycling
    fn slot(index: usize) -> usize {
        index % 8
    }

    fn lane(&self, slot: usize) -> &LaneInk {
        &self.lanes[slot]
    }
}

/// the colours of the lane in palette slot `slot`
fn make_lane(look: &Look, geo: &Geo, vars: &serde_json::Map<String, serde_json::Value>, slot: usize) -> LaneInk {
    if !geo.node_colors {
        let ink = var_color(vars, &format!("git{slot}")).unwrap_or_else(|| look.series(slot));
        let inv = var_color(vars, &format!("gitInv{slot}")).unwrap_or_else(|| readable(&complement(&ink, look), &look.bg, 1.8));
        let name = var_color(vars, &format!("gitBranchLabel{slot}")).unwrap_or_else(|| look.on(&ink));
        LaneInk { highlight_fill: inv.clone(), highlight_stroke: inv, box_fill: ink.clone(), box_stroke: None, name, ink }
    } else if slot == 0 {
        let ink = look.line.clone();
        LaneInk { highlight_fill: look.node_fill.clone(), highlight_stroke: ink.clone(), box_fill: look.node_fill.clone(), box_stroke: Some(ink.clone()), name: readable(&look.node_text, &look.node_fill, 4.5), ink }
    } else {
        let ink = look.series(slot);
        let fill = if look.dark { look.node_fill.clone() } else { mix(&ink, &look.bg, 0.08) };
        let name = readable(&look.node_text, &fill, 4.5);
        LaneInk { highlight_fill: ink.clone(), highlight_stroke: ink.clone(), box_fill: fill, box_stroke: Some(ink.clone()), name, ink }
    }
}

/// where a commit is: its centre, and `pos`, v12's place along the axis before the offset
struct Placed {
    lanes: Vec<f64>,
    pts: Vec<Pt>,
    raw: Vec<f64>,
    lane_of: Vec<usize>,
    max_pos: f64,
}

/// the parents of commit `i` that were made before it (and are not it), at most two
fn earlier(parents: &[[u32; 2]], count: &[u8], i: usize) -> ([usize; 2], usize) {
    let mut out = [0usize; 2];
    let mut k = 0;
    for p in 0..usize::from(count[i]) {
        let j = parents[i][p] as usize;
        if j < i {
            out[k] = j;
            k += 1;
        }
    }
    (out, k)
}

/// of `js`, the parent with the lowest (`low`) or highest `pos`; ties go to the later one
fn closest(js: &[usize], pos: &[f64], low: bool) -> usize {
    let mut best = js[0];
    for &j in js {
        if if low { pos[j] <= pos[best] } else { pos[j] >= pos[best] } {
            best = j;
        }
    }
    best
}

/// a total order for lane positions
#[derive(Clone, Copy, PartialEq)]
struct F(f64);

impl Eq for F {}

impl PartialOrd for F {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for F {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0)
    }
}

/// parse, lay out and draw a git graph. `theme` is a preset name or a theme file (see
/// [`crate::look`]), with the diagram's own `themeVariables` on top. `fast` changes nothing: the
/// layout is linear already.
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_with(src, &Limits::NONE)?;
    let conf = config(src);
    let name = conf.theme.as_deref().unwrap_or(theme);
    let geo = Geo::new(name, &conf.vars);
    let t1 = t0.elapsed();
    let svg = draw(&doc, &conf, &look, &geo);
    let t2 = t0.elapsed();
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    let notes = vec!["the drop shadow behind branch labels and tags is not drawn".to_string()];
    Ok(Rendered { svg, notes, phases: (ms(t1), 0.0, ms(t2 - t1)) })
}

fn draw(doc: &Document, cfg: &super::Config, look: &Look, geo: &Geo) -> String {
    let conf = &cfg.git;
    let show_commit_label = flag(conf, "showCommitLabel", true);
    let show_branches = flag(conf, "showBranches", true);
    let rotate = flag(conf, "rotateCommitLabel", true);
    let parallel = conf.get("parallelCommits").and_then(|v| v.as_bool()) == Some(true);
    let title_top = length(conf, "titleTopMargin", 25.0);
    let padding = length(conf, "diagramPadding", 8.0);
    let dir = doc.direction;
    let vertical = dir != "LR";
    let m = Measure::new();
    let commits = &doc.commits;
    let nc = commits.len();

    // branch names, measured as the label draws them (bold), each line trimmed
    let trimmed: Vec<Vec<&str>> = doc.branches.iter().map(|b| b.name.split('\n').map(|l| l.trim_matches(crate::shared::yaml::is_js_space)).collect()).collect();
    let names: Vec<Txt> = trimmed.iter().map(|ls| Txt::new(&m, ls, geo.font, geo.bold)).collect();

    // the span a label box takes across the lanes: its start from the lane position, and its size
    let label_span = |t: &Txt| -> (f64, f64) {
        if dir == "LR" {
            let size = t.h() + BL_EXTRA_Y + geo.bl_pad_y;
            (geo.lane_offset - size / 2.0, size)
        } else {
            (-t.w / 2.0 - BL_SIDE_BOX + geo.bl_offset_x, t.w + BL_EXTRA_X + geo.bl_pad_x)
        }
    };

    // lanes
    let mut lanes: Vec<f64> = Vec::with_capacity(names.len());
    let mut at = 0.0;
    let mut label_end = f64::NEG_INFINITY;
    for t in &names {
        if show_branches {
            let (start, size) = label_span(t);
            if at + start < label_end {
                at = label_end + BL_GAP - start;
            }
            label_end = at + start + size;
        }
        lanes.push(at);
        at += LANE_PITCH + if rotate { ROTATED_LANE_PITCH } else { 0.0 } + if vertical { t.w / 2.0 } else { 0.0 };
    }

    // commits: lane of each, and the parents that are drawn
    let lane_ix: HashMap<&str, usize> = doc.branches.iter().enumerate().map(|(i, b)| (b.name.as_str(), i)).collect();
    let lane_of: Vec<usize> = commits.iter().map(|c| lane_ix.get(c.branch.as_str()).copied().unwrap_or(0)).collect();
    let index: HashMap<&str, usize> = commits.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect();
    // parent indexes by commit (`u32::MAX` for none); only commits made before count as placed
    let mut parents: Vec<[u32; 2]> = Vec::with_capacity(nc);
    let mut pcount: Vec<u8> = Vec::with_capacity(nc);
    for c in commits {
        let mut p = [u32::MAX; 2];
        let mut k = 0;
        for id in c.parents.iter().take(2) {
            if let Some(&j) = index.get(id.as_str()) {
                p[k] = j as u32;
                k += 1;
            } else {
                // keep slot order for the merge test below: an unknown parent is skipped
            }
        }
        parents.push(p);
        pcount.push(k as u8);
    }

    // positions along the commit axis
    let mut along = vec![0.0f64; nc];
    let mut raw = vec![0.0f64; nc];
    let mut max_pos = 0.0f64;
    if dir == "BT" && parallel {
        // setParallelBTPos: a first pass for the roots' depth, then each commit one step above its
        // closest (highest) parent; every commit is then lifted one more step
        let mut first = vec![0.0f64; nc];
        let mut root = vec![false; nc];
        let mut cur = START;
        let mut deepest = START;
        for i in 0..nc {
            let (ps, k) = earlier(&parents, &pcount, i);
            if k > 0 {
                cur = first[closest(&ps[..k], &first, true)] + STEP;
                deepest = deepest.max(cur);
            } else {
                root[i] = true;
            }
            first[i] = cur + OFFSET;
        }
        let mut second = vec![0.0f64; nc];
        for i in 0..nc {
            if root[i] {
                second[i] = deepest + START;
            }
        }
        for i in 0..nc {
            if root[i] {
                continue;
            }
            let (ps, k) = earlier(&parents, &pcount, i);
            second[i] = second[closest(&ps[..k], &second, true)] - STEP - OFFSET;
        }
        for i in (0..nc).rev() {
            let pos = second[i] - STEP;
            raw[i] = pos;
            along[i] = pos;
            max_pos = max_pos.max(pos + STEP);
        }
    } else {
        let mut pos = if vertical { START } else { 0.0 };
        let step_at = |i: usize, pos: &mut f64, along: &mut [f64], raw: &mut [f64], max_pos: &mut f64| {
            if parallel {
                let (ps, k) = earlier(&parents, &pcount, i);
                *pos = if k > 0 { along[closest(&ps[..k], along, false)] + STEP } else if vertical { START } else { 0.0 };
            }
            raw[i] = *pos;
            along[i] = *pos + OFFSET;
            *pos += STEP + OFFSET;
            *max_pos = max_pos.max(*pos);
        };
        if dir == "BT" {
            for i in (0..nc).rev() {
                step_at(i, &mut pos, &mut along, &mut raw, &mut max_pos);
            }
        } else {
            for i in 0..nc {
                step_at(i, &mut pos, &mut along, &mut raw, &mut max_pos);
            }
        }
    }
    let pts: Vec<Pt> = (0..nc)
        .map(|i| {
            let lane = lanes.get(lane_of[i]).copied().unwrap_or(0.0);
            if vertical { Pt { x: lane, y: along[i] } } else { Pt { x: along[i], y: lane + geo.lane_offset } }
        })
        .collect();
    let placed = Placed { lanes, pts, raw, lane_of, max_pos };

    let paints = Paints::new(look, geo, &cfg.vars);
    let mut bounds = Bounds::new();
    let mut body = String::with_capacity(512 + nc * 420 + doc.branches.len() * 400);

    draw_lanes(&mut body, &mut bounds, doc, &names, &placed, &paints, geo, dir, show_branches, rotate, &label_span);
    draw_arrows(&mut body, &mut bounds, doc, &placed, &parents, &pcount, &paints, geo, dir, show_branches);
    draw_bullets(&mut body, &placed, doc, &mut bounds, &paints, geo);
    draw_labels(&mut body, &mut bounds, doc, &m, &placed, &paints, geo, dir, show_commit_label, rotate);

    // the title, centred over the drawing, its baseline `titleTopMargin` above 0
    if let Some(title) = doc.title.as_deref().filter(|t| !t.trim().is_empty()) {
        let t = Txt::one(&m, title, TITLE_SIZE, false);
        let b = bounds.finish(0.0);
        let x = b.x + b.w / 2.0 - t.w / 2.0;
        let base = -title_top;
        bounds.rect(Rect { x, y: base - t.ascent(), w: t.w, h: t.h() }, None);
        write_text(&mut body, x, base, &t, &paints.look.text, "gitTitleText", Some(TITLE_SIZE), false, "");
    }

    let vb = bounds.finish(padding);
    let mut o = String::with_capacity(body.len() + 600);
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"");
    // Mermaid rounds the size up to whole pixels
    let (vw, vh) = (vb.w.ceil().max(1.0), vb.h.ceil().max(1.0));
    for (i, v) in [vb.x, vb.y, vw, vh].into_iter().enumerate() {
        if i > 0 {
            o.push(' ');
        }
        n(&mut o, v);
    }
    o.push_str("\" width=\"");
    n(&mut o, vw);
    o.push_str("\" height=\"");
    n(&mut o, vh);
    let _ = write!(o, "\" font-family=\"{}\" font-size=\"{}\">", look.font, geo.font);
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
    o.push_str("<rect x=\"");
    n(&mut o, vb.x);
    o.push_str("\" y=\"");
    n(&mut o, vb.y);
    o.push_str("\" width=\"");
    n(&mut o, vw);
    o.push_str("\" height=\"");
    n(&mut o, vh);
    let _ = write!(o, "\" fill=\"{}\"/>", look.bg);
    o.push_str(&body);
    o.push_str("</svg>");
    o
}

/// the text of `t` (all its lines), the first baseline at `base`, its left edge at `x`
#[allow(clippy::too_many_arguments)]
fn write_text(o: &mut String, x: f64, base: f64, t: &Txt, fill: &str, class: &str, size: Option<f64>, bold: bool, extra: &str) {
    let _ = write!(o, "<text class=\"{class}\" fill=\"{fill}\"");
    if let Some(s) = size {
        let _ = write!(o, " font-size=\"{s}\"");
    }
    if bold {
        o.push_str(" font-weight=\"700\"");
    }
    let many = t.count() > 1;
    // Mermaid's writer takes the text's centre, then steps back to its left edge and top: the
    // same numbers up to the last bit, which the rounding to two decimals can show
    let cx = x + t.w / 2.0;
    let cy = (base - t.ascent()) + t.h() / 2.0;
    let left = cx - t.w / 2.0;
    let top = cy - t.h() / 2.0;
    if many {
        o.push_str(" xml:space=\"preserve\"");
    } else {
        o.push_str(" x=\"");
        n(o, left);
        o.push_str("\" y=\"");
        n(o, top + t.ascent());
        o.push('"');
    }
    o.push_str(extra);
    o.push('>');
    for (k, l) in t.lines().enumerate() {
        if many {
            o.push_str("<tspan x=\"");
            n(o, left);
            o.push_str("\" y=\"");
            n(o, top + k as f64 * t.line_height() + t.ascent());
            o.push_str("\">");
        }
        esc(&l.s, o);
        if many {
            o.push_str("</tspan>");
        }
    }
    o.push_str("</text>");
}

fn transform_attr(o: &mut String, t: &Tf) {
    o.push_str(" transform=\"");
    if t.dx != 0.0 || t.dy != 0.0 {
        o.push_str("translate(");
        n(o, t.dx);
        o.push(',');
        n(o, t.dy);
        o.push_str(") ");
    }
    o.push_str("rotate(");
    n(o, t.angle);
    o.push(',');
    n(o, t.cx);
    o.push(',');
    n(o, t.cy);
    o.push_str(")\"");
}

#[allow(clippy::too_many_arguments)]
fn draw_lanes(
    o: &mut String,
    b: &mut Bounds,
    doc: &Document,
    names: &[Txt],
    p: &Placed,
    paints: &Paints,
    geo: &Geo,
    dir: &str,
    show_branches: bool,
    rotate: bool,
    label_span: &dyn Fn(&Txt) -> (f64, f64),
) {
    o.push_str("<g class=\"branches\">");
    if show_branches {
        for (i, br) in doc.branches.iter().enumerate() {
            let slot = Paints::slot(i);
            let pos = p.lanes[i];
            let name = &names[i];
            let spine = if dir == "LR" { pos + geo.lane_offset } else { pos };
            let width = name.w + BL_EXTRA_X + geo.bl_pad_x;
            let height = name.h() + BL_EXTRA_Y + geo.bl_pad_y;
            let (start, _) = label_span(name);
            let (bx, by, text_x);
            if dir == "LR" {
                bx = -name.w - BL_BOX_LEFT - if rotate { BL_ROTATED_SHIFT } else { 0.0 } + BL_SHIFT_X;
                by = pos + start;
                text_x = bx + (width - name.w) / 2.0;
            } else {
                bx = pos + start;
                by = if dir == "TB" { 0.0 - geo.bl_offset_y } else { p.max_pos + geo.bl_offset_y };
                text_x = pos - name.w / 2.0 - BL_SIDE_TEXT;
            }
            let top = by + (height - name.h()) / 2.0 - BL_TEXT_RISE;
            let base = top + name.size;
            // the dashed branch line, from the start to the last commit's place
            let (from, to) = if dir == "BT" { (p.max_pos, START) } else { (START, p.max_pos) };
            let (x1, y1, x2, y2) = if dir == "LR" { (0.0, spine, p.max_pos, spine) } else { (pos, from, pos, to) };
            let half = geo.line_w / 2.0;
            b.point(Pt { x: x1, y: y1 }, half);
            b.point(Pt { x: x2, y: y2 }, half);
            b.rect(Rect { x: bx, y: by, w: width, h: height }, None);
            b.rect(Rect { x: text_x, y: base - name.ascent(), w: name.w, h: name.h() }, None);
            o.push_str("<g class=\"branch-lane\" data-id=\"");
            esc(&br.name, o);
            o.push_str("\"><line class=\"branch branch");
            let _ = write!(o, "{slot}\" x1=\"");
            n(o, x1);
            o.push_str("\" y1=\"");
            n(o, y1);
            o.push_str("\" x2=\"");
            n(o, x2);
            o.push_str("\" y2=\"");
            n(o, y2);
            let _ = write!(o, "\" stroke=\"{}\" stroke-width=\"{}\" stroke-dasharray=\"{}\"/>", paints.branch_line, geo.line_w, if !geo.node_colors { "2" } else { "4 2" });
            let lane = paints.lane(slot);
            let _ = write!(o, "<rect class=\"branchLabelBkg label{slot}\" x=\"");
            n(o, bx);
            o.push_str("\" y=\"");
            n(o, by);
            o.push_str("\" width=\"");
            n(o, width);
            o.push_str("\" height=\"");
            n(o, height);
            o.push('"');
            if geo.bl_radius > 0.0 {
                let _ = write!(o, " rx=\"{0}\" ry=\"{0}\"", geo.bl_radius);
            }
            let _ = write!(o, " fill=\"{}\"", lane.box_fill);
            if let Some(s) = &lane.box_stroke {
                let _ = write!(o, " stroke=\"{s}\" stroke-width=\"{}\"", geo.line_w);
            }
            o.push_str("/>");
            let name_fill = lane.name.clone();
            write_text(o, text_x, base, name, &name_fill, &format!("label branch-label{slot}"), None, geo.bold, "");
            o.push_str("</g>");
        }
    }
    o.push_str("</g>");
}

#[allow(clippy::too_many_arguments)]
fn draw_arrows(
    o: &mut String,
    b: &mut Bounds,
    doc: &Document,
    p: &Placed,
    parents: &[[u32; 2]],
    pcount: &[u8],
    paints: &Paints,
    geo: &Geo,
    dir: &str,
    show_branches: bool,
) {
    let commits = &doc.commits;
    // the lanes taken: the branch lines (only when drawn), then each free lane a rerouted arrow takes
    let mut taken: BTreeSet<F> = BTreeSet::new();
    if show_branches {
        for &pos in &p.lanes {
            taken.insert(F(if dir == "LR" { pos + geo.lane_offset } else { pos }));
        }
    }
    let find_lane = |taken: &mut BTreeSet<F>, lo: f64, hi: f64| -> f64 {
        let mut far = hi;
        let mut depth = 0;
        loop {
            let candidate = lo + (lo - far).abs() / 2.0;
            if depth > LANE_TRIES {
                return candidate;
            }
            let c = F(candidate);
            let below = taken.range(..=c).next_back().is_none_or(|l| (l.0 - candidate).abs() >= LANE_GAP);
            let above = taken.range(c..).next().is_none_or(|l| (l.0 - candidate).abs() >= LANE_GAP);
            if below && above {
                taken.insert(c);
                return candidate;
            }
            far -= (lo - far).abs() / LANE_SHRINK;
            depth += 1;
        }
    };
    // per branch, the indexes of its commits, to ask whether one lies between two commits
    let mut by_branch: HashMap<usize, Vec<u32>> = HashMap::new();
    for (i, &l) in p.lane_of.iter().enumerate() {
        by_branch.entry(l).or_default().push(i as u32);
    }
    let lane_ix = &p.lane_of;

    o.push_str("<g class=\"commit-arrows\">");
    let r_rerouted = ARROW_REROUTED_RADIUS;
    let mut d = String::with_capacity(160);
    for bi in 0..commits.len() {
        let c = &commits[bi];
        for k in 0..usize::from(pcount[bi]) {
            let ai = parents[bi][k] as usize;
            // a self-parent draws nothing; a repeated parent one arrow
            if ai == bi || (k == 1 && parents[bi][0] as usize == ai) {
                continue;
            }
            let a = &commits[ai];
            let (p1, p2) = (p.pts[ai], p.pts[bi]);
            let second = c.r#type == "MERGE" && Some(&a.id) != c.parents.first();
            let mut lane = if second { lane_ix[ai] } else { lane_ix[bi] };
            // goes round a commit in the way: one of the branch it runs along, between the two
            let b_furthest = if dir == "LR" { p1.y < p2.y } else { p1.x < p2.x };
            let branch_lane = if b_furthest { lane_ix[bi] } else { lane_ix[ai] };
            let rerouted = by_branch.get(&branch_lane).is_some_and(|v| {
                let first_after = v.partition_point(|&x| (x as usize) <= ai);
                v.get(first_after).is_some_and(|&x| (x as usize) < bi)
            });
            d.clear();
            let mut pts_for_bounds: [Pt; 6] = [p1; 6];
            let mut npts = 0;
            let mut push = |d: &mut String, cmd: char, x: f64, y: f64, arc: Option<(f64, u8)>| {
                d.push(cmd);
                if let Some((r, sweep)) = arc {
                    let _ = write!(d, "{r},{r} 0 0,{sweep} ");
                }
                n(d, x);
                d.push(',');
                n(d, y);
                if npts < 6 {
                    pts_for_bounds[npts] = Pt { x, y };
                    npts += 1;
                }
            };
            if rerouted {
                let r = r_rerouted;
                let line_y = if p1.y < p2.y { find_lane(&mut taken, p1.y, p2.y) } else { find_lane(&mut taken, p2.y, p1.y) };
                let line_x = if p1.x < p2.x { find_lane(&mut taken, p1.x, p2.x) } else { find_lane(&mut taken, p2.x, p1.x) };
                if dir != "LR" {
                    let s = if dir == "TB" { 1.0 } else { -1.0 };
                    let (s1, s2) = if dir == "TB" { (1, 0) } else { (0, 1) };
                    if p1.x < p2.x {
                        push(&mut d, 'M', p1.x, p1.y, None);
                        push(&mut d, 'L', line_x - r, p1.y, None);
                        push(&mut d, 'A', line_x, p1.y + s * r, Some((r, s1)));
                        push(&mut d, 'L', line_x, p2.y - s * r, None);
                        push(&mut d, 'A', line_x + r, p2.y, Some((r, s2)));
                        push(&mut d, 'L', p2.x, p2.y, None);
                    } else {
                        lane = lane_ix[ai];
                        push(&mut d, 'M', p1.x, p1.y, None);
                        push(&mut d, 'L', line_x + r, p1.y, None);
                        push(&mut d, 'A', line_x, p1.y + s * r, Some((r, s2)));
                        push(&mut d, 'L', line_x, p2.y - s * r, None);
                        push(&mut d, 'A', line_x - r, p2.y, Some((r, s1)));
                        push(&mut d, 'L', p2.x, p2.y, None);
                    }
                } else if p1.y < p2.y {
                    push(&mut d, 'M', p1.x, p1.y, None);
                    push(&mut d, 'L', p1.x, line_y - r, None);
                    push(&mut d, 'A', p1.x + r, line_y, Some((r, 0)));
                    push(&mut d, 'L', p2.x - r, line_y, None);
                    push(&mut d, 'A', p2.x, line_y + r, Some((r, 1)));
                    push(&mut d, 'L', p2.x, p2.y, None);
                } else {
                    lane = lane_ix[ai];
                    push(&mut d, 'M', p1.x, p1.y, None);
                    push(&mut d, 'L', p1.x, line_y + r, None);
                    push(&mut d, 'A', p1.x + r, line_y, Some((r, 1)));
                    push(&mut d, 'L', p2.x - r, line_y, None);
                    push(&mut d, 'A', p2.x, line_y - r, Some((r, 0)));
                    push(&mut d, 'L', p2.x, p2.y, None);
                }
            } else {
                let r = ARROW_RADIUS;
                push(&mut d, 'M', p1.x, p1.y, None);
                if dir == "LR" {
                    if p1.y == p2.y {
                        push(&mut d, 'L', p2.x, p2.y, None);
                    } else {
                        let s = if p1.y < p2.y { 1.0 } else { -1.0 };
                        if second {
                            push(&mut d, 'L', p2.x - r, p1.y, None);
                            push(&mut d, 'A', p2.x, p1.y + s * r, Some((r, u8::from(s > 0.0))));
                        } else {
                            push(&mut d, 'L', p1.x, p2.y - s * r, None);
                            push(&mut d, 'A', p1.x + r, p2.y, Some((r, u8::from(s <= 0.0))));
                        }
                        push(&mut d, 'L', p2.x, p2.y, None);
                    }
                } else if p1.x == p2.x {
                    push(&mut d, 'L', p2.x, p2.y, None);
                } else {
                    let s = if dir == "TB" { 1.0 } else { -1.0 };
                    let right = p1.x < p2.x;
                    let h = if right { 1.0 } else { -1.0 };
                    let across = u8::from(right == (dir == "TB"));
                    let into = 1 - across;
                    if second {
                        push(&mut d, 'L', p1.x, p2.y - s * r, None);
                        push(&mut d, 'A', p1.x + h * r, p2.y, Some((r, into)));
                    } else {
                        push(&mut d, 'L', p2.x - h * r, p1.y, None);
                        push(&mut d, 'A', p2.x, p1.y + s * r, Some((r, across)));
                    }
                    push(&mut d, 'L', p2.x, p2.y, None);
                }
            }
            let half = geo.arrow_w / 2.0;
            for q in &pts_for_bounds[..npts] {
                b.point(*q, half);
            }
            let slot = Paints::slot(lane);
            let ink = &paints.lane(slot).ink;
            let _ = write!(o, "<path class=\"arrow arrow{slot}\" data-id=\"");
            esc(&a.id, o);
            o.push_str("&gt;");
            esc(&c.id, o);
            let _ = write!(o, "\" d=\"{d}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"{}\" stroke-linecap=\"round\"/>", geo.arrow_w);
        }
    }
    o.push_str("</g>");
}

fn draw_bullets(o: &mut String, p: &Placed, doc: &Document, b: &mut Bounds, paints: &Paints, geo: &Geo) {
    o.push_str("<g class=\"commit-bullets\">");
    let r = geo.commit_radius;
    for (i, c) in doc.commits.iter().enumerate() {
        let pt = p.pts[i];
        b.point(pt, r);
        let slot = Paints::slot(p.lane_of[i]);
        let symbol = c.custom_type.unwrap_or(c.r#type);
        let (x, y) = (pt.x, pt.y);
        let class = match symbol {
            "REVERSE" => "commit-reverse",
            "HIGHLIGHT" => "commit-highlight",
            "MERGE" => "commit-merge",
            "CHERRY_PICK" => "commit-cherry-pick",
            _ => "commit-normal",
        };
        o.push_str("<g class=\"commit-bullet ");
        o.push_str(class);
        o.push_str("\" data-id=\"");
        esc(&c.id, o);
        o.push_str("\">");
        let inset = &paints.inset;
        let lane = paints.lane(slot);
        if symbol == "HIGHLIGHT" {
            let _ = write!(o, "<rect class=\"commit commit-highlight{slot} {class}-outer\" x=\"");
            n(o, x - r);
            o.push_str("\" y=\"");
            n(o, y - r);
            let _ = write!(o, "\" width=\"{0}\" height=\"{0}\" fill=\"{1}\" stroke=\"{2}\"/>", 2.0 * r, lane.highlight_fill, lane.highlight_stroke);
            let s = geo.highlight_inner;
            let _ = write!(o, "<rect class=\"commit commit{slot} {class}-inner\" x=\"");
            n(o, x - s / 2.0);
            o.push_str("\" y=\"");
            n(o, y - s / 2.0);
            let _ = write!(o, "\" width=\"{s}\" height=\"{s}\" fill=\"{inset}\" stroke=\"{inset}\"/>");
        } else if symbol == "CHERRY_PICK" {
            let (fill, ink) = (&paints.cherry_fill, &paints.cherry_ink);
            let _ = write!(o, "<circle class=\"commit {class}\" cx=\"");
            n(o, x);
            o.push_str("\" cy=\"");
            n(o, y);
            let _ = write!(o, "\" r=\"{r}\" fill=\"{fill}\"/>");
            for side in [-1.0, 1.0] {
                let _ = write!(o, "<circle class=\"commit {class}\" cx=\"");
                n(o, x + side * 3.0);
                o.push_str("\" cy=\"");
                n(o, y + 2.0);
                let _ = write!(o, "\" r=\"{}\" fill=\"{ink}\"/>", geo.cherry_dot);
            }
            for side in [1.0, -1.0] {
                let _ = write!(o, "<line class=\"commit {class}\" x1=\"");
                n(o, x + side * 3.0);
                o.push_str("\" y1=\"");
                n(o, y + 1.0);
                o.push_str("\" x2=\"");
                n(o, x);
                o.push_str("\" y2=\"");
                n(o, y - 5.0);
                let _ = write!(o, "\" stroke=\"{ink}\"/>");
            }
        } else {
            let _ = write!(o, "<circle class=\"commit commit{slot}\" cx=\"");
            n(o, x);
            o.push_str("\" cy=\"");
            n(o, y);
            let _ = write!(o, "\" r=\"{r}\" fill=\"{0}\" stroke=\"{0}\"/>", lane.ink);
            if symbol == "MERGE" {
                let _ = write!(o, "<circle class=\"commit {class} commit{slot}\" cx=\"");
                n(o, x);
                o.push_str("\" cy=\"");
                n(o, y);
                let _ = write!(o, "\" r=\"{0}\" fill=\"{1}\" stroke=\"{1}\"/>", geo.merge_r, inset);
            } else if symbol == "REVERSE" {
                let k = geo.cross;
                let _ = write!(o, "<path class=\"commit {class} commit{slot}\" d=\"M");
                n(o, x - k);
                o.push(',');
                n(o, y - k);
                o.push('L');
                n(o, x + k);
                o.push(',');
                n(o, y + k);
                o.push('M');
                n(o, x - k);
                o.push(',');
                n(o, y + k);
                o.push('L');
                n(o, x + k);
                o.push(',');
                n(o, y - k);
                let w = if !geo.node_colors { 3.0 } else { geo.line_w };
                let _ = write!(o, "\" fill=\"none\" stroke=\"{inset}\" stroke-width=\"{w}\"/>");
            }
        }
        o.push_str("</g>");
    }
    o.push_str("</g>");
}

#[allow(clippy::too_many_arguments)]
fn draw_labels(o: &mut String, b: &mut Bounds, doc: &Document, m: &Measure, p: &Placed, paints: &Paints, geo: &Geo, dir: &str, show_commit_label: bool, rotate: bool) {
    o.push_str("<g class=\"commit-labels\">");
    for (i, c) in doc.commits.iter().enumerate() {
        let at = p.pts[i];
        let raw = p.raw[i];
        // v12 draws the id never on a cherry-pick, on a merge only when `id:` gave it
        let labelled = c.r#type != "CHERRY_PICK" && (c.r#type != "MERGE" || c.custom_id);
        if show_commit_label && labelled {
            let t = Txt::one(m, &c.id, geo.commit_font, geo.bold);
            let (w, h) = (t.w, t.h());
            let (bw, bh) = (w + 2.0 * CL_PAD, h + 2.0 * CL_PAD);
            let (bx, by, tx, base, tf);
            if dir == "LR" {
                bx = at.x - w / 2.0 - CL_PAD;
                by = at.y + CL_BOX_TOP;
                tx = at.x - w / 2.0;
                base = at.y + CL_BASELINE;
                tf = rotate.then(|| Tf { dx: CL_SHIFT_X - ((w + CL_SHIFT_X_PAD) / CL_SHIFT_UNIT) * CL_SHIFT_X_RATE, dy: CL_SHIFT_Y + (w / CL_SHIFT_UNIT) * CL_SHIFT_Y_RATE, angle: CL_ANGLE, cx: raw, cy: at.y });
            } else {
                bx = at.x - (w + CL_SIDE_TEXT + CL_SIDE_BOX);
                by = at.y - CL_SIDE_TOP;
                tx = at.x - (w + CL_SIDE_TEXT);
                base = at.y + h - CL_SIDE_TOP;
                tf = rotate.then(|| Tf { dx: 0.0, dy: 0.0, angle: CL_ANGLE, cx: at.x, cy: at.y });
            }
            let rect = Rect { x: bx, y: by, w: bw, h: bh };
            b.rect(rect, tf.as_ref());
            b.rect(Rect { x: tx, y: base - t.ascent(), w, h }, tf.as_ref());
            o.push_str("<g data-id=\"");
            esc(&c.id, o);
            o.push('"');
            if let Some(tf) = &tf {
                transform_attr(o, tf);
            }
            o.push_str("><rect class=\"commit-label-bkg\" x=\"");
            n(o, bx);
            o.push_str("\" y=\"");
            n(o, by);
            o.push_str("\" width=\"");
            n(o, bw);
            o.push_str("\" height=\"");
            n(o, bh);
            if !geo.node_colors {
                let _ = write!(o, "\" fill=\"{}\" opacity=\"0.5\"/>", paints.label_bg);
            } else {
                o.push_str("\" fill=\"none\"/>");
            }
            write_text(o, tx, base, &t, &paints.label_text, "commit-label", Some(geo.commit_font), geo.bold, "");
            o.push_str("</g>");
        }
        if !c.tags.is_empty() {
            draw_tags(o, b, m, c, at, raw, paints, geo, dir);
        }
    }
    o.push_str("</g>");
}

#[allow(clippy::too_many_arguments)]
fn draw_tags(o: &mut String, b: &mut Bounds, m: &Measure, c: &super::model::Commit, at: Pt, raw: f64, paints: &Paints, geo: &Geo, dir: &str) {
    let texts: Vec<Txt> = c.tags.iter().map(|t| Txt::one(m, t, geo.tag_font, false)).collect();
    let max_w = texts.iter().fold(0.0f64, |a, t| a.max(t.w));
    let max_h = texts.iter().fold(0.0f64, |a, t| a.max(t.h()));
    let h2 = max_h / 2.0;
    let count = texts.len();
    for (i, t) in texts.iter().enumerate() {
        let y_offset = (count - 1 - i) as f64 * TAG_STEP;
        let (pts, hole, tx, base, tf, ttf);
        if dir == "LR" {
            let ly = at.y - TAG_MIDDLE - y_offset;
            let left = at.x - max_w / 2.0 - TAG_PAD_X;
            let right = at.x + max_w / 2.0 + TAG_PAD_X;
            let tail = raw - max_w / 2.0 - TAG_PAD_X / 2.0;
            pts = [
                Pt { x: tail, y: ly + TAG_PAD_Y },
                Pt { x: tail, y: ly - TAG_PAD_Y },
                Pt { x: left, y: ly - h2 - TAG_PAD_Y },
                Pt { x: right, y: ly - h2 - TAG_PAD_Y },
                Pt { x: right, y: ly + h2 + TAG_PAD_Y },
                Pt { x: left, y: ly + h2 + TAG_PAD_Y },
            ];
            hole = Pt { x: raw - max_w / 2.0 + TAG_PAD_X / 2.0, y: ly };
            tx = at.x - t.w / 2.0;
            base = at.y - TAG_BASELINE - y_offset;
            tf = None;
            ttf = None;
        } else {
            let yo = raw + y_offset;
            let body = at.x + TAG_SIDE_BODY;
            let end = body + max_w + TAG_PAD_X;
            pts = [
                Pt { x: at.x, y: yo + TAG_PAD_Y },
                Pt { x: at.x, y: yo - TAG_PAD_Y },
                Pt { x: body, y: yo - h2 - TAG_PAD_Y },
                Pt { x: end, y: yo - h2 - TAG_PAD_Y },
                Pt { x: end, y: yo + h2 + TAG_PAD_Y },
                Pt { x: body, y: yo + h2 + TAG_PAD_Y },
            ];
            hole = Pt { x: at.x + TAG_PAD_X / 2.0, y: yo };
            tx = at.x + TAG_SIDE_TEXT_X;
            base = yo + TAG_SIDE_TEXT_BASELINE;
            tf = Some(Tf { dx: TAG_SIDE_SHIFT, dy: TAG_SIDE_SHIFT, angle: TAG_ANGLE, cx: at.x, cy: raw });
            ttf = Some(Tf { dx: TAG_SIDE_TEXT_SHIFT, dy: TAG_SIDE_TEXT_SHIFT, angle: TAG_ANGLE, cx: at.x, cy: raw });
        }
        for q in &pts {
            b.rect(Rect { x: q.x, y: q.y, w: 0.0, h: 0.0 }, tf.as_ref());
        }
        b.point(tf.as_ref().map_or(hole, |t| t.apply(hole)), TAG_HOLE);
        b.rect(Rect { x: tx, y: base - t.ascent(), w: t.w, h: t.h() }, ttf.as_ref());

        o.push_str("<polygon class=\"tag-label-bkg\" data-id=\"");
        esc(&c.id, o);
        o.push_str("\" points=\"");
        for (k, q) in pts.iter().enumerate() {
            if k > 0 {
                o.push(' ');
            }
            n(o, q.x);
            o.push(',');
            n(o, q.y);
        }
        let _ = write!(o, "\" fill=\"{}\" stroke=\"{}\"", paints.tag_fill, paints.tag_stroke);
        if let Some(tf) = &tf {
            transform_attr(o, tf);
        }
        o.push_str("/><circle class=\"tag-hole\" data-id=\"");
        esc(&c.id, o);
        o.push_str("\" cx=\"");
        n(o, hole.x);
        o.push_str("\" cy=\"");
        n(o, hole.y);
        let _ = write!(o, "\" r=\"{TAG_HOLE}\" fill=\"{}\"", paints.look.text);
        if let Some(tf) = &tf {
            transform_attr(o, tf);
        }
        o.push_str("/>");
        let mut extra = String::new();
        let _ = write!(extra, " data-id=\"");
        esc(&c.id, &mut extra);
        extra.push('"');
        if let Some(t) = &ttf {
            transform_attr(&mut extra, t);
        }
        write_text(o, tx, base, t, &paints.tag_text, "tag-label", Some(geo.tag_font), false, &extra);
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{PRESETS, contrast};

    /// every colour that carries a mark or text reads on what it sits on, in every preset
    #[test]
    fn colours_read_in_every_theme() {
        let none = serde_json::Map::new();
        let mut bad = vec![];
        for name in PRESETS {
            let look = Look::preset(name).unwrap();
            for geo in [default_geo(), classic_geo()] {
                let p = Paints::new(&look, &geo, &none);
                let kind = if geo.node_colors { "default geometry" } else { "classic geometry" };
                let mut check = |what: &str, a: &str, b: &str, min: f32| {
                    let c = contrast(a, b);
                    if c < min {
                        bad.push(format!("{name} ({kind}): {what} {a} on {b} has contrast {c:.2}, under {min}"));
                    }
                };
                check("commit label text", &p.label_text, &look.bg, 4.5);
                check("tag text", &p.tag_text, &p.tag_fill, 4.5);
                check("tag outline", &p.tag_stroke, &look.bg, 1.5);
                check("cherry-pick mark", &p.cherry_ink, &p.cherry_fill, 3.0);
                check("cherry-pick body", &p.cherry_fill, &look.bg, 3.0);
                check("branch line", &p.branch_line, &look.bg, 1.3);
                let inset = p.inset.clone();
                for slot in 0..8 {
                    let (ink, name_c, fill, hl) = {
                        let l = p.lane(slot);
                        (l.ink.clone(), l.name.clone(), l.box_fill.clone(), l.highlight_stroke.clone())
                    };
                    // the series colours are fixed, so a mid-tone box can only reach 4:1
                    check(&format!("lane {slot} ink"), &ink, &look.bg, 1.7);
                    check(&format!("lane {slot} name"), &name_c, &fill, 4.0);
                    check(&format!("lane {slot} merge inset"), &inset, &ink, 1.5);
                    check(&format!("lane {slot} highlight outline"), &hl, &look.bg, 1.7);
                }
            }
        }
        assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn entities_decode_like_mermaid() {
        assert_eq!(decode("a &amp; b &lt;i&gt; &#65; &#x42; &copy &nope; &amp_x"), "a & b <i> A B © &nope; &_x");
        assert_eq!(decode("plain"), "plain");
    }

    #[test]
    fn widths_match_mermaids_table() {
        let m = Measure::new();
        // 14 px bold "main", as in Mermaid's own output (66.68 = text + 18 + 16)
        assert!((m.width("main", 14.0, true) - 32.68).abs() < 0.01);
        assert!((m.width("A", 10.0, true) - 7.22).abs() < 0.01);
    }
}
