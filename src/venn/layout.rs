//! The venn layout: model in, positioned circles, outlines, labels and text grids out. A port of
//! `packages/diagram-venn/src/layout/layout.ts` (which follows Mermaid 12's `vennRenderer.ts`
//! with its additions): the pairs added for an overlap of three or more sets, the zero-size sets
//! dropped, one solve into `width x (height - title row)`, labels wrapped to at most three
//! lines, and text nodes in v12's grid (moved below labels they would meet).

use std::cell::RefCell;
use std::collections::HashMap;

use super::model::{Document, Properties};
use super::solve::{self, Area, Circle, Pt, SolveBox, key_of};
use crate::flow::plain_label;
use crate::flowchart::LabelType;
use crate::text::Metrics;

/// v12's lengths are given at this width and scaled by `width / 1600`
const REFERENCE_WIDTH: f64 = 1600.0;
const TITLE_HEIGHT: f64 = 48.0;
const TITLE_BASELINE: f64 = 32.0;
const TITLE_FONT: f64 = 32.0;
const LABEL_FONT: f64 = 48.0;
const TEXT_FONT: f64 = 40.0;
const CIRCLE_STROKE: f64 = 5.0;
const MAX_LABEL_LINES: usize = 3;
const LABEL_WIDTH_STEPS: usize = 24;
const TEXT_BOX_MIN_WIDTH: f64 = 80.0;
const TEXT_BOX_MIN_HEIGHT: f64 = 60.0;
const TEXT_BOX_FACTOR: f64 = 1.9;
const INNER_RADIUS_FALLBACK: f64 = 0.6;
const LABEL_OFFSET_MAX: f64 = 32.0;
const LABEL_OFFSET_FACTOR: f64 = 0.25;
const LABEL_TEXT_GAP: f64 = 10.0;
const GRID_PASSES: usize = 8;
const FEW_NODES_OFFSET: f64 = 30.0;
const FEW_NODES: usize = 2;
const CELL_FACTOR: f64 = 0.9;
const DEBUG_CIRCLE_STROKE: f64 = 1.5;
const DEBUG_CELL_STROKE: f64 = 1.0;
/// Arimo: ascent and line height as fractions of the font size
const ASCENT: f64 = 0.905;
const LINE_HEIGHT: f64 = 1.15;

/// the `venn` options of the config
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cfg {
    pub width: f64,
    pub height: f64,
    pub padding: f64,
    pub debug: bool,
}

impl Cfg {
    pub const DEFAULT: Cfg = Cfg { width: 800.0, height: 450.0, padding: 15.0, debug: false };

    /// from the `venn` sections of the diagram's configs (front matter, `%%{init}%%`); a value
    /// that is not a number in range falls back to the default
    pub fn from_configs(configs: &[serde_json::Value]) -> Cfg {
        let mut c = Cfg::DEFAULT;
        for v in configs {
            let Some(s) = v.get("venn").and_then(|s| s.as_object()) else { continue };
            let num = |k: &str, min: f64, d: f64| -> f64 {
                let n = match s.get(k) {
                    Some(serde_json::Value::Number(n)) => n.as_f64(),
                    Some(serde_json::Value::String(t)) => t.trim().parse::<f64>().ok(),
                    _ => None,
                };
                n.filter(|n| n.is_finite() && *n >= min).unwrap_or(d)
            };
            c.width = num("width", 1.0, Cfg::DEFAULT.width);
            c.height = num("height", 1.0, Cfg::DEFAULT.height);
            c.padding = num("padding", 0.0, Cfg::DEFAULT.padding);
            if let Some(b) = s.get("useDebugLayout").and_then(|b| b.as_bool()) {
                c.debug = b;
            }
        }
        c
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// a text laid out: lines, their widths, and the box they make
#[derive(Clone, Debug)]
pub(crate) struct Measured {
    pub lines: Vec<String>,
    pub width: f64,
    pub height: f64,
    pub line_height: f64,
    pub baseline: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct Placed {
    pub r: Rect,
    pub text: Measured,
}

#[derive(Clone, Debug)]
pub(crate) struct ArcSeg {
    pub radius: f64,
    pub large: bool,
    pub sweep: bool,
    pub to: Pt,
}

#[derive(Clone, Debug)]
pub(crate) struct Region {
    pub start: Pt,
    pub arcs: Vec<ArcSeg>,
}

pub(crate) struct AreaL {
    /// `Some((index, slot-less index))` for a set: the order among drawn sets
    pub set_index: Option<usize>,
    pub sets: Vec<String>,
    pub path: Option<Region>,
    pub label: Option<Placed>,
    pub style: Option<Props>,
    pub stroke_width: f64,
}

pub(crate) type Props = Vec<(String, String)>;

pub(crate) struct TextNodeL {
    pub id: String,
    pub cell: Rect,
    pub label: Placed,
    pub style: Option<Props>,
}

pub(crate) struct TextAreaL {
    pub inner: Circle,
    pub nodes: Vec<TextNodeL>,
}

pub(crate) struct Layout {
    pub scale: f64,
    pub offset_y: f64,
    pub areas: Vec<AreaL>,
    pub text_areas: Vec<TextAreaL>,
    pub title: Option<Placed>,
    pub debug: bool,
    pub label_font: f64,
    pub text_font: f64,
    pub title_font: f64,
    pub bounds: Rect,
    pub notes: Vec<String>,
}

struct Measurer<'a> {
    m: &'a Metrics<'a>,
    /// the lines of a label as drawn (entities decoded, tags dropped), by text and markdown flag
    read: RefCell<HashMap<(String, bool), std::rc::Rc<Vec<String>>>>,
}

fn collapse(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut space = true;
    for c in line.chars() {
        if c == ' ' || c == '\t' || c == '\u{a0}' && false {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// the end of the blanks-and-newlines run in `s` that holds exactly the `\n\s*\n` of Mermaid
fn drop_blank_lines(s: &str) -> String {
    // `\n\s*\n` -> `\n`
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\n' {
            // find the end of a whitespace run after this newline that contains another newline
            let mut j = i + 1;
            let mut last_nl = None;
            while j < b.len() && (b[j] == b' ' || b[j] == b'\t' || b[j] == b'\n' || b[j] == b'\r') {
                if b[j] == b'\n' {
                    last_nl = Some(j);
                }
                j += 1;
            }
            out.push('\n');
            i = last_nl.map_or(i + 1, |l| l + 1);
        } else {
            let c = s[i..].chars().next().unwrap();
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

impl Measurer<'_> {
    fn width(&self, s: &str, size: f64) -> f64 {
        f64::from(self.m.width(s, size as f32))
    }

    /// the lines of `text` as v13's label handler reads them: `\n` and `<br>` break lines,
    /// blank lines and the breaks at the end go, entities decode, other tags are dropped
    fn lines(&self, text: &str, markdown: bool) -> std::rc::Rc<Vec<String>> {
        let key = (text.to_string(), markdown);
        if let Some(r) = self.read.borrow().get(&key) {
            return r.clone();
        }
        let src = if markdown && text.len() >= 2 && text.starts_with('`') && text.ends_with('`') { &text[1..text.len() - 1] } else { text };
        let mut s = String::with_capacity(src.len());
        let b = src.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'\\' && matches!(b.get(i + 1), Some(b'n' | b'N')) {
                s.push_str("<br>");
                i += 2;
            } else {
                let c = src[i..].chars().next().unwrap();
                s.push(c);
                i += c.len_utf8();
            }
        }
        let s = drop_blank_lines(&s);
        let plain = plain_label(&read_tags(&s), if markdown { LabelType::Markdown } else { LabelType::Text });
        let plain = plain.replace('\u{e000}', "<");
        let mut lines: Vec<String> = plain.split(['\n', '\r']).map(collapse).collect();
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        while lines.first().is_some_and(|l| l.is_empty()) && lines.len() > 1 {
            // a label that starts with a break keeps it (an empty first line)
            break;
        }
        let r = std::rc::Rc::new(lines);
        self.read.borrow_mut().insert(key, r.clone());
        r
    }

    /// lay `text` out at `size`, wrapped at `max_width` (a word wider than that stays whole)
    fn measure(&self, text: &str, size: f64, max_width: f64, markdown: bool) -> Measured {
        let lh = size * LINE_HEIGHT;
        let read = self.lines(text, markdown);
        let mut lines: Vec<String> = Vec::new();
        if !read.iter().all(|l| l.is_empty()) {
            for line in read.iter() {
                if line.is_empty() {
                    lines.push(String::new());
                    continue;
                }
                if max_width.is_infinite() || self.width(line, size) <= max_width {
                    lines.push(line.clone());
                    continue;
                }
                // greedy wrap: a line is as wide as its words and the spaces between them
                let space = self.width(" ", size);
                let (mut start, mut cur_w, mut end) = (0usize, 0.0f64, 0usize);
                let mut at = 0usize;
                for word in line.split(' ') {
                    let ww = self.width(word, size);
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
        }
        let width = lines.iter().map(|l| self.width(l, size)).fold(0.0, f64::max);
        Measured { height: lines.len() as f64 * lh, lines, width, line_height: lh, baseline: size * ASCENT }
    }
}

/// the tags Mermaid's labels draw (`<br>` breaks the line; the others set the style, which this
/// drawing does not show, so they are dropped); any other `<` is text, hidden from the entity
/// decoder behind U+E000
fn read_tags(s: &str) -> String {
    const KNOWN: [&str; 12] = ["b", "strong", "i", "em", "sub", "sup", "u", "ins", "s", "strike", "del", "br"];
    if !s.contains('<') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let body = after.strip_prefix('/').unwrap_or(after);
        let name_len = body.bytes().take_while(u8::is_ascii_alphabetic).count();
        let name = body[..name_len].to_ascii_lowercase();
        let mut consumed = 0;
        if KNOWN.contains(&name.as_str()) && name_len > 0 {
            // `<name(\s[^<>]*)?/?>`
            let tail = &body[name_len..];
            let (attrs, t2) = match tail.find(['<', '>']) {
                Some(i) if tail.as_bytes()[i] == b'>' => (&tail[..i], i),
                _ => ("", usize::MAX),
            };
            let attrs_ok = attrs.is_empty() || attrs.starts_with(|c: char| c.is_whitespace()) || attrs.trim() == "/";
            if t2 != usize::MAX && attrs_ok {
                consumed = at + 1 + (after.len() - body.len()) + name_len + t2 + 1;
                if name == "br" {
                    out.push('\n');
                }
            }
        }
        if consumed > 0 {
            rest = &rest[consumed..];
        } else {
            out.push('\u{e000}');
            rest = &rest[at + 1..];
        }
    }
    out.push_str(rest);
    out
}

/// `text` split at line breaks as the layout counts them: `\n`, `<br>`, CR, LF
fn split_breaks(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i < b.len() {
        let len = if b[i] == b'\\' && matches!(b.get(i + 1), Some(b'n' | b'N')) {
            2
        } else if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') {
            2
        } else if b[i] == b'\r' || b[i] == b'\n' {
            1
        } else if b[i] == b'<' && text[i..].len() >= 3 && text[i + 1..i + 3].eq_ignore_ascii_case("br") {
            // `<br\s*/?>`
            let mut j = i + 3;
            while j < b.len() && (b[j] as char).is_ascii_whitespace() {
                j += 1;
            }
            if b.get(j) == Some(&b'/') {
                j += 1;
            }
            if b.get(j) == Some(&b'>') { j + 1 - i } else { 0 }
        } else {
            0
        };
        if len > 0 {
            out.push(&text[start..i]);
            i += len;
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(&text[start..]);
    out
}

/// `text` in at most three lines: lines written past the second join into the third; then the
/// label wraps at `max_width`, and when that needs more than three lines, at the narrowest wider
/// width that keeps it to three (found by halving)
fn capped(text: &str, size: f64, max_width: f64, markdown: bool, ms: &Measurer) -> Measured {
    let parts = split_breaks(text);
    let source: String = if parts.len() > MAX_LABEL_LINES { format!("{}<br>{}", parts[..MAX_LABEL_LINES - 1].join("<br>"), parts[MAX_LABEL_LINES - 1..].join(" ")) } else { text.to_string() };
    let first = ms.measure(&source, size, max_width, markdown);
    if first.lines.len() <= MAX_LABEL_LINES {
        return first;
    }
    let natural = ms.measure(&source, size, f64::INFINITY, markdown);
    if natural.lines.len() >= MAX_LABEL_LINES {
        return natural;
    }
    let (mut lo, mut hi) = (max_width, natural.width);
    let mut best = natural;
    for _ in 0..LABEL_WIDTH_STEPS {
        let mid = (lo + hi) / 2.0;
        let at = ms.measure(&source, size, mid, markdown);
        if at.lines.len() <= MAX_LABEL_LINES {
            hi = mid;
            best = at;
        } else {
            lo = mid;
        }
    }
    best
}

fn place_centred(text: Measured, x: f64, y: f64) -> Placed {
    Placed { r: Rect { x: x - text.width / 2.0, y: y - text.height / 2.0, w: text.width, h: text.height }, text }
}

#[derive(Clone)]
struct Datum {
    sets: Vec<String>,
    size: f64,
    label: Option<String>,
    markdown: bool,
}

/// a size as laid out: a negative one, or one whose square is not finite, counts as 0
fn laid_out_size(size: f64) -> f64 {
    if size < 0.0 || !(size * size).is_finite() { 0.0 } else { size }
}

fn drawn_areas(doc: &Document, notes: &mut Vec<String>) -> Vec<Datum> {
    let mut data: Vec<Datum> = doc.subsets.iter().map(|s| Datum { sets: s.sets.clone(), size: laid_out_size(s.size), label: s.label.clone(), markdown: s.markdown }).collect();
    // v12's `ensurePairwiseSubsets`: every pair of sets of an overlap of three or more
    let mut sizes: HashMap<&str, f64> = HashMap::new();
    for s in &doc.subsets {
        if s.sets.len() == 1 {
            sizes.insert(&s.sets[0], laid_out_size(s.size));
        }
    }
    let mut existing: std::collections::HashSet<String> = doc.subsets.iter().map(|s| key_of(&s.sets)).collect();
    let mut added = Vec::new();
    for s in &doc.subsets {
        if s.sets.len() < 3 {
            continue;
        }
        let mut members = s.sets.clone();
        members.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        for i in 0..members.len() - 1 {
            for j in i + 1..members.len() {
                let pair = vec![members[i].clone(), members[j].clone()];
                if existing.insert(key_of(&pair)) {
                    let size = sizes.get(pair[0].as_str()).copied().unwrap_or(0.0).min(sizes.get(pair[1].as_str()).copied().unwrap_or(0.0)) / 4.0;
                    added.push(Datum { sets: pair, size, label: None, markdown: false });
                }
            }
        }
    }
    data.extend(added);
    let mut dropped: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut declared: std::collections::HashSet<String> = std::collections::HashSet::new();
    for d in &data {
        if d.sets.len() == 1 {
            declared.insert(d.sets[0].clone());
            if d.size == 0.0 {
                dropped.insert(d.sets[0].clone());
            }
        }
    }
    let mut zero: Vec<&str> = Vec::new();
    for s in &doc.subsets {
        if s.sets.len() == 1 && s.size == 0.0 && !zero.contains(&s.sets[0].as_str()) {
            zero.push(&s.sets[0]);
        }
    }
    if !zero.is_empty() {
        notes.push(format!("not drawn: set{} {} of size 0, and every overlap with {}", if zero.len() == 1 { "" } else { "s" }, zero.join(", "), if zero.len() == 1 { "it" } else { "them" }));
    }
    for s in &doc.subsets {
        if s.size < 0.0 || !(s.size * s.size).is_finite() {
            notes.push(format!("a negative or too large size ({}) is laid out as 0", s.size));
            break;
        }
    }
    data.retain(|d| d.sets.iter().all(|id| declared.contains(id) && !dropped.contains(id)));
    data
}

fn merged_styles(doc: &Document) -> HashMap<String, Props> {
    let mut map: HashMap<String, Props> = HashMap::new();
    for st in &doc.styles {
        let slot = map.entry(key_of(&st.targets)).or_default();
        let Properties(props) = &st.properties;
        for (k, v) in props {
            match slot.iter_mut().find(|(kk, _)| kk == k) {
                Some(e) => e.1 = v.clone(),
                None => slot.push((k.clone(), v.clone())),
            }
        }
    }
    map
}

pub(crate) fn prop<'a>(p: &'a Option<Props>, key: &str) -> Option<&'a str> {
    p.as_ref()?.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn stroke_of(v: Option<&str>, fallback: f64) -> f64 {
    let n = v.and_then(parse_float);
    n.filter(|n| n.is_finite() && *n >= 0.0).unwrap_or(fallback)
}

/// JS `parseFloat`: the longest numeric prefix
pub(crate) fn parse_float(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let ds = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i > ds;
    if i < b.len() && b[i] == b'.' {
        let f = i + 1;
        let mut j = f;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > f || digits {
            digits = digits || j > f;
            i = j;
        }
    }
    if !digits {
        return None;
    }
    t[..i].parse::<f64>().ok()
}

pub(crate) fn layout(doc: &Document, cfg: &Cfg, ms_metrics: &Metrics) -> Result<Layout, String> {
    let ms = Measurer { m: ms_metrics, read: RefCell::new(HashMap::new()) };
    let mut notes = Vec::new();
    let scale = cfg.width / REFERENCE_WIDTH;
    let label_font = LABEL_FONT * scale;
    let text_font = TEXT_FONT * scale;
    let title_text = doc.title.as_ref().map(|t| ms.measure(t, TITLE_FONT, f64::INFINITY, doc.title_markdown));
    let title_height = if title_text.is_some() { TITLE_HEIGHT * scale } else { 0.0 };
    let chart_height = (cfg.height - title_height).max(0.0);
    let padding = if 2.0 * cfg.padding < cfg.width.min(chart_height) { cfg.padding } else { 0.0 };

    let drawn = drawn_areas(doc, &mut notes);
    let solve_areas: Vec<Area> = drawn.iter().map(|d| Area { sets: d.sets.clone(), size: d.size }).collect();
    let solved = solve::solve_venn(&solve_areas, &SolveBox { width: cfg.width, height: chart_height, padding })?;
    let circle_of = |id: &str| solved.circles[solved.index[id]];
    let visible = |key: &str| solved.centres.get(key).filter(|c| !c.disjoint).map(|c| Pt { x: c.x, y: c.y });

    // each area's label once
    let mut texts: HashMap<String, &Datum> = HashMap::new();
    for d in &drawn {
        if d.label.as_deref().is_some_and(|l| !l.is_empty()) {
            texts.insert(key_of(&d.sets), d);
        }
    }
    let mut labels: HashMap<String, Option<Placed>> = HashMap::new();
    let mut taken: Vec<Rect> = Vec::new();
    for d in &drawn {
        let key = key_of(&d.sets);
        if labels.contains_key(&key) {
            continue;
        }
        let at = visible(&key);
        let labelled = texts.get(&key).copied();
        let text = labelled.and_then(|l| l.label.as_deref()).or(if d.sets.len() == 1 { Some(d.sets[0].as_str()) } else { None });
        let (Some(at), Some(text)) = (at, text.filter(|t| !t.is_empty())) else {
            labels.insert(key, None);
            continue;
        };
        let markdown = labelled.unwrap_or(d).markdown;
        let wrapped = capped(text, label_font, circle_of(&d.sets[0]).radius, markdown, &ms);
        let mut label = place_centred(wrapped, at.x.floor(), at.y.floor());
        // a label that would lie on an earlier one moves down below it
        loop {
            let on: Vec<&Rect> = taken.iter().filter(|t| overlaps(&label.r, t)).collect();
            if on.is_empty() {
                break;
            }
            let y = on.iter().fold(label.r.y, |m, t| m.max(t.y + t.h));
            label.r.y = y;
        }
        taken.push(label.r);
        labels.insert(key, Some(label));
    }

    let styles = merged_styles(doc);
    let mut areas = Vec::with_capacity(drawn.len());
    let mut set_index = 0;
    for d in &drawn {
        let key = key_of(&d.sets);
        let members: Vec<Circle> = d.sets.iter().map(|id| circle_of(id)).collect();
        let path = solve::intersection_area_path(&members).map(|(start, arcs)| Region { start, arcs: arcs.into_iter().map(|(radius, large, sweep, to)| ArcSeg { radius, large, sweep, to }).collect() });
        let style = styles.get(&key).cloned();
        let stroke_width = stroke_of(prop(&style, "stroke-width"), CIRCLE_STROKE * scale);
        let idx = if d.sets.len() == 1 {
            set_index += 1;
            Some(set_index - 1)
        } else {
            None
        };
        areas.push(AreaL { set_index: idx, sets: d.sets.clone(), path, label: labels.get(&key).cloned().flatten(), style, stroke_width });
    }

    // text nodes, on the areas drawn, keyed as v12 (the last copy)
    let mut by_key: HashMap<String, &Datum> = HashMap::new();
    for d in &drawn {
        by_key.insert(key_of(&d.sets), d);
    }
    let mut groups: Vec<(String, Vec<&super::model::TextNode>)> = Vec::new();
    let mut group_ix: HashMap<String, usize> = HashMap::new();
    for node in &doc.text_nodes {
        let key = key_of(&node.sets);
        let i = *group_ix.entry(key.clone()).or_insert_with(|| {
            groups.push((key, Vec::new()));
            groups.len() - 1
        });
        groups[i].1.push(node);
    }
    let mut text_areas = Vec::new();
    for (key, nodes) in &groups {
        let Some(area) = by_key.get(key) else { continue };
        let Some(centre) = visible(key) else { continue };
        let members: Vec<Circle> = area.sets.iter().map(|id| circle_of(id)).collect();
        let min_r = members.iter().map(|c| c.radius).fold(f64::INFINITY, f64::min);
        let inner_raw = members.iter().map(|c| c.radius - (centre.x - c.x).hypot(centre.y - c.y)).fold(f64::INFINITY, f64::min);
        let mut inner_radius = if inner_raw.is_finite() { inner_raw.max(0.0) } else { 0.0 };
        if inner_radius == 0.0 && min_r.is_finite() {
            inner_radius = min_r * INNER_RADIUS_FALLBACK;
        }
        let inner_w = (TEXT_BOX_MIN_WIDTH * scale).max(inner_radius * TEXT_BOX_FACTOR);
        let inner_h = (TEXT_BOX_MIN_HEIGHT * scale).max(inner_radius * TEXT_BOX_FACTOR);
        let has_label = area.label.as_deref().is_some_and(|l| !l.is_empty());
        let label_offset = if has_label { (LABEL_OFFSET_MAX * scale).min(inner_radius * LABEL_OFFSET_FACTOR) } else { 0.0 };
        let few = if nodes.len() <= FEW_NODES { FEW_NODES_OFFSET * scale } else { 0.0 };
        let inner = Circle { x: centre.x, y: centre.y, radius: inner_radius };
        let v12 = Rect { x: centre.x - inner_w / 2.0, y: centre.y - inner_h / 2.0 + label_offset + few, w: inner_w, h: inner_h };
        let cols = ((nodes.len() as f64).sqrt().ceil() as usize).max(1);
        let rows = nodes.len().div_ceil(cols).max(1);
        let cells = GridCells { inner, v12, nodes, cols, rows, own: labels.get(key).and_then(|l| l.as_ref()).map(|l| l.r) };
        let parts = GridParts { scale, labels: &labels, size: text_font, ms: &ms, styles: &styles };
        let v12_nodes = place_nodes(&cells, &v12, &parts);
        let cleared = clear_grid(&cells, &v12_nodes, &parts);
        let (grid_nodes, _grid) = match cleared {
            Some((c, g)) => (place_nodes(&c, &g, &parts), g),
            None => (v12_nodes, v12),
        };
        text_areas.push(TextAreaL { inner, nodes: grid_nodes });
    }

    let title = title_text.map(|t| place_centred(t, cfg.width / 2.0, TITLE_BASELINE * scale));

    // bounds: the canvas grown to cover everything drawn
    let mut b = BoxUnion::new();
    b.add(Rect { x: 0.0, y: 0.0, w: cfg.width, h: cfg.height });
    if let Some(t) = &title {
        b.add(t.r);
    }
    let moved = |r: Rect| Rect { y: r.y + title_height, ..r };
    for a in &areas {
        if a.set_index.is_some() {
            let c = circle_of(&a.sets[0]);
            let r = c.radius + a.stroke_width / 2.0;
            b.add(moved(Rect { x: c.x - r, y: c.y - r, w: 2.0 * r, h: 2.0 * r }));
        }
        if let Some(l) = &a.label {
            b.add(moved(l.r));
        }
    }
    for t in &text_areas {
        for n in &t.nodes {
            b.add(moved(n.label.r));
        }
        if cfg.debug {
            let r = t.inner.radius + DEBUG_CIRCLE_STROKE * scale / 2.0;
            b.add(moved(Rect { x: t.inner.x - r, y: t.inner.y - r, w: 2.0 * r, h: 2.0 * r }));
            for n in &t.nodes {
                let d = DEBUG_CELL_STROKE * scale / 2.0;
                b.add(moved(Rect { x: n.cell.x - d, y: n.cell.y - d, w: n.cell.w + 2.0 * d, h: n.cell.h + 2.0 * d }));
            }
        }
    }
    Ok(Layout {
        scale,
        offset_y: title_height,
        areas,
        text_areas,
        title,
        debug: cfg.debug,
        label_font,
        text_font,
        title_font: TITLE_FONT,
        bounds: b.finish(),
        notes,
    })
}

struct BoxUnion {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl BoxUnion {
    fn new() -> Self {
        BoxUnion { x0: f64::INFINITY, y0: f64::INFINITY, x1: f64::NEG_INFINITY, y1: f64::NEG_INFINITY }
    }
    fn add(&mut self, r: Rect) {
        self.x0 = self.x0.min(r.x);
        self.y0 = self.y0.min(r.y);
        self.x1 = self.x1.max(r.x + r.w);
        self.y1 = self.y1.max(r.y + r.h);
    }
    fn finish(self) -> Rect {
        Rect { x: self.x0, y: self.y0, w: self.x1 - self.x0, h: self.y1 - self.y0 }
    }
}

struct GridCells<'a> {
    inner: Circle,
    v12: Rect,
    nodes: &'a [&'a super::model::TextNode],
    cols: usize,
    rows: usize,
    own: Option<Rect>,
}

impl Clone for GridCells<'_> {
    fn clone(&self) -> Self {
        GridCells { inner: self.inner, v12: self.v12, nodes: self.nodes, cols: self.cols, rows: self.rows, own: self.own }
    }
}

struct GridParts<'a> {
    scale: f64,
    labels: &'a HashMap<String, Option<Placed>>,
    size: f64,
    ms: &'a Measurer<'a>,
    styles: &'a HashMap<String, Props>,
}

fn node_text(n: &super::model::TextNode) -> &str {
    n.label.as_deref().unwrap_or(&n.id)
}

fn place_nodes(cells: &GridCells, grid: &Rect, parts: &GridParts) -> Vec<TextNodeL> {
    let cw = grid.w / cells.cols as f64;
    let ch = grid.h / cells.rows as f64;
    cells
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let (col, row) = (i % cells.cols, i / cells.cols);
            let x = grid.x + cw * (col as f64 + 0.5);
            let y = grid.y + ch * (row as f64 + 0.5);
            let box_w = cw * CELL_FACTOR;
            let text = parts.ms.measure(node_text(node), parts.size, box_w, node.markdown);
            TextNodeL {
                id: node.id.clone(),
                cell: Rect { x: grid.x + cw * col as f64, y: grid.y + ch * row as f64, w: cw, h: ch },
                label: place_centred(text, x, y),
                style: parts.styles.get(&key_of(std::slice::from_ref(&node.id))).cloned(),
            }
        })
        .collect()
}

fn node_boxes(cells: &GridCells, grid: &Rect, parts: &GridParts) -> Vec<Rect> {
    let cw = grid.w / cells.cols as f64;
    let ch = grid.h / cells.rows as f64;
    (0..cells.nodes.len())
        .map(|i| {
            let (col, row) = (i % cells.cols, i / cells.cols);
            let x = grid.x + cw * (col as f64 + 0.5);
            let y = grid.y + ch * (row as f64 + 0.5);
            let _ = parts;
            Rect { x: x - cw * CELL_FACTOR / 2.0, y: y - ch * CELL_FACTOR / 2.0, w: cw * CELL_FACTOR, h: ch * CELL_FACTOR }
        })
        .collect()
}

/// D750: the grid of an area with a placed label, or of one whose nodes in v12's grid meet a
/// label, below those labels and inside the inner circle where its nodes fit
fn clear_grid<'a>(v12_cells: &GridCells<'a>, v12_nodes: &[TextNodeL], parts: &GridParts) -> Option<(GridCells<'a>, Rect)> {
    let gap = LABEL_TEXT_GAP * parts.scale;
    let labels: Vec<Rect> = parts.labels.values().filter_map(|l| l.as_ref().map(|p| p.r)).collect();
    let first: Vec<Rect> = match v12_cells.own {
        Some(o) => vec![o],
        None => labels.iter().filter(|l| v12_nodes.iter().any(|n| overlaps(&n.label.r, l))).copied().collect(),
    };
    if first.is_empty() {
        return None;
    }
    let cells = fewer_columns(v12_cells, parts);
    let below = |met: &[Rect]| met.iter().fold(f64::NEG_INFINITY, |m, l| m.max(l.y + l.h + gap));
    let mut grid = fitted(&cells, v12_cells.v12.y.max(below(&first)), parts);
    // each pass starts the grid below a label a node box met, so it meets that one no more
    for _ in 0..(labels.len() + 2) {
        let boxes = node_boxes(&cells, &grid, parts);
        let met: Vec<Rect> = labels.iter().filter(|l| boxes.iter().any(|b| overlaps(b, l))).copied().collect();
        if met.is_empty() {
            return Some((cells, grid));
        }
        grid = fitted(&cells, below(&met), parts);
    }
    Some((cells, grid))
}

fn boxed(cells: &GridCells, cols: usize, width: f64, parts: &GridParts) -> (Vec<Measured>, bool) {
    let box_w = (width / cols as f64) * CELL_FACTOR;
    let texts: Vec<Measured> = cells.nodes.iter().map(|n| parts.ms.measure(node_text(n), parts.size, box_w, n.markdown)).collect();
    let fits = texts.iter().all(|t| t.width <= box_w);
    (texts, fits)
}

fn chord(inner: &Circle, top: f64, height: f64) -> f64 {
    let r = inner.radius;
    let d0 = top - inner.y;
    let d1 = d0 + height;
    let far = if d1 <= r { d0.abs().max(d1) } else { d0.abs() };
    2.0 * (r * r - far * far).max(0.0).sqrt()
}

fn fitted(cells: &GridCells, top: f64, parts: &GridParts) -> Rect {
    let scale = parts.scale;
    let least_w = TEXT_BOX_MIN_WIDTH * scale;
    let least_h = TEXT_BOX_MIN_HEIGHT * scale;
    let fit = |width: f64| -> (f64, bool) {
        let (texts, fits) = boxed(cells, cells.cols, width, parts);
        let tallest = texts.iter().map(|t| t.height).fold(f64::NEG_INFINITY, f64::max);
        (least_h.max((cells.rows as f64 * tallest) / CELL_FACTOR), fits)
    };
    let mut width = cells.v12.w;
    let (mut height, _) = fit(width);
    for _ in 0..GRID_PASSES {
        let next = least_w.max(width.min(chord(&cells.inner, top, height)));
        if next >= width {
            break;
        }
        let (h, fits) = fit(next);
        if !fits || top + h > cells.inner.y + cells.inner.radius {
            break;
        }
        width = next;
        height = h;
    }
    Rect { x: cells.inner.x - width / 2.0, y: top, w: width, h: height }
}

fn fewer_columns<'a>(cells: &GridCells<'a>, parts: &GridParts) -> GridCells<'a> {
    let word = cells.nodes.iter().map(|n| parts.ms.measure(node_text(n), parts.size, 0.0, n.markdown).width).fold(f64::NEG_INFINITY, f64::max);
    let room = ((cells.v12.w * CELL_FACTOR) / word).floor();
    let cols = if room.is_finite() { (room.max(1.0) as usize).min(cells.cols) } else { cells.cols };
    if cols == cells.cols {
        return cells.clone();
    }
    GridCells { cols, rows: cells.nodes.len().div_ceil(cols), ..cells.clone() }
}
