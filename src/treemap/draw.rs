//! Treemaps end to end: Mermaid text -> model -> d3's squarified layout -> SVG.
//!
//! Follows what Mermaid 13 draws: the canvas is `nodeWidth x 10` by `nodeHeight x 10` px; every
//! row with rows under it is a section (a 25 px header with its name at the left and its value
//! at the right, tinted, with an accent outline), every other row a leaf (its name centred at up
//! to 38 px, shrunk to fit, with its value below at 0.6 of that); past 20 leaves the fonts are
//! smaller. Sections take their accent from the theme's series colours in the order their names
//! first appear and their leaves share it.
//!
//! Not drawn as Mermaid draws it: a label's inline markup (bold, italic, icons) is plain text;
//! a name written as a markdown string loses its backticks and marks.

use std::fmt::Write;

use super::layout::{SECTION_HEADER, SECTION_PAD, Tile, Tiled, js_round, tile_treemap};
use super::{Document, Format, Limits, Node, parse_with};
use crate::flow::plain_label;
use crate::flowchart::LabelType;
use crate::look::{Look, contrast, mix, readable};
use crate::text::Metrics;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

const SECTION_LABEL: f64 = 12.0;
const SECTION_VALUE: f64 = 10.0;
const TITLE_SIZE: f64 = 14.0;
const TITLE_BAND: f64 = 30.0;
/// Arial Bold's advance widths (per 1000 em) for ASCII 32..=126; other characters take the
/// regular width times 1.08
const BOLD_ADV: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667, 611, 778,
    722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611,
    611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];
const LINE: f64 = 1.15;
const STROKE: f64 = 1.5;
/// the tints: a section's fill and a leaf's fill are this much of the accent over the canvas
const SECTION_TINT: f32 = 0.10;
const LEAF_TINT: f32 = 0.26;

struct Fit {
    label_size: f64,
    value_size: f64,
    min_label: f64,
    min_value: f64,
    padding: f64,
    min_box: f64,
    gap: f64,
}
const SIMPLE: Fit = Fit { label_size: 38.0, value_size: 28.0, min_label: 8.0, min_value: 6.0, padding: 4.0, min_box: 10.0, gap: 2.0 };
const COMPLEX: Fit = Fit { label_size: 16.0, value_size: 14.0, min_label: 4.0, min_value: 4.0, padding: 2.0, min_box: 8.0, gap: 1.0 };

struct Config {
    node_width: f64,
    node_height: f64,
    padding: f64,
    diagram_padding: f64,
    show_values: bool,
    value_format: String,
    markdown_always_on: bool,
    title_size: f64,
}

/// the `treemap` section of the front matter's `config` and the `init` directives, each key
/// as Mermaid reads it: a length is a number (or a numeric string) of 0 or more, else the default
fn config(src: &str, notes: &mut Vec<String>) -> Config {
    let mut c = Config { node_width: 100.0, node_height: 40.0, padding: 10.0, diagram_padding: 8.0, show_values: true, value_format: ",".into(), markdown_always_on: false, title_size: TITLE_SIZE };
    if !src.contains("treemap") {
        return c;
    }
    for cfg in crate::flowchart::configs(src) {
        if let Some(v) = cfg.get("markdownAlwaysOn") {
            c.markdown_always_on = !matches!(v, serde_json::Value::Bool(false) | serde_json::Value::Null);
        }
        if let Some(tv) = cfg.get("themeVariables") {
            let v = tv.get("treemap").and_then(|t| t.get("titleFontSize")).or_else(|| tv.get("treemapTitleFontSize"));
            let n = match v {
                Some(serde_json::Value::Number(n)) => n.as_f64(),
                Some(serde_json::Value::String(s)) => s.trim().trim_end_matches("px").trim().parse::<f64>().ok(),
                _ => None,
            };
            if let Some(n) = n.filter(|n| *n > 0.0 && n.is_finite()) {
                c.title_size = n;
            }
        }
        let Some(sec) = cfg.get("treemap").and_then(|v| v.as_object()) else { continue };
        let length = |key: &str, slot: &mut f64, notes: &mut Vec<String>| {
            let Some(v) = sec.get(key) else { return };
            let n = match v {
                serde_json::Value::Number(n) => n.as_f64(),
                serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
                serde_json::Value::Null => return,
                _ => None,
            };
            match n.filter(|n| n.is_finite() && *n >= 0.0) {
                Some(n) => *slot = n,
                None => notes.push(format!("treemap.{key} is {v}, not a number of 0 or more; using the default {slot}")),
            }
        };
        length("nodeWidth", &mut c.node_width, notes);
        length("nodeHeight", &mut c.node_height, notes);
        length("padding", &mut c.padding, notes);
        length("diagramPadding", &mut c.diagram_padding, notes);
        if let Some(v) = sec.get("showValues") {
            c.show_values = v != &serde_json::Value::Bool(false);
        }
        match sec.get("valueFormat") {
            Some(serde_json::Value::String(s)) => c.value_format = if s.is_empty() { ",".into() } else { s.clone() },
            Some(serde_json::Value::Null) | None => {}
            Some(v) => notes.push(format!("treemap.valueFormat is {v}, not a d3-format specifier; using the default ,")),
        }
    }
    c
}

struct Tm<'a> {
    m: &'a Metrics<'a>,
}

impl Tm<'_> {
    /// the width of `s` at `size` px (the font's advances scale linearly)
    fn w(&self, s: &str, size: f64) -> f64 {
        self.m.width(s, size as f32) as f64
    }

    /// the width of `s` set bold
    fn wb(&self, s: &str, size: f64) -> f64 {
        let mut t = 0.0;
        let mut b = [0u8; 4];
        for c in s.chars() {
            t += match c {
                ' '..='~' => BOLD_ADV[c as usize - 32] as f64 * size / 1000.0,
                _ => self.w(c.encode_utf8(&mut b), size) * 1.08,
            };
        }
        t
    }
}

/// a placed text: its lines, point and anchor, and the box it takes
struct Txt {
    lines: Vec<String>,
    x: f64,
    y: f64,
    size: f64,
    /// 0 start, 1 middle, 2 end
    anchor: u8,
    /// vertical alignment: `middle` or `hanging`
    hanging: bool,
    w: f64,
    h: f64,
}

impl Txt {
    fn bx(&self) -> (f64, f64, f64, f64) {
        let shift = [0.0, 0.5, 1.0][self.anchor as usize];
        let top = if self.hanging { self.y } else { self.y - self.h / 2.0 };
        (self.x - shift * self.w, top, self.w, self.h)
    }
}

/// the tags a label may carry; they are read as markup (drawn plain here), every other `<...>`
/// is text, as in Mermaid
const TAGS: [&str; 11] = ["br", "b", "strong", "i", "em", "u", "s", "del", "sub", "sup", "code"];

/// `_x_` at word edges is emphasis, whose marks are not drawn (`snake_case` keeps its marks)
fn unemphasize(s: &str) -> String {
    if !s.contains('_') {
        return s.to_string();
    }
    let ch: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in ch.iter().enumerate() {
        if c == '_' {
            let prev = i.checked_sub(1).map(|j| ch[j].is_alphanumeric()).unwrap_or(false);
            let next = ch.get(i + 1).is_some_and(|c| c.is_alphanumeric());
            if prev != next {
                continue;
            }
        }
        out.push(c);
    }
    out
}

fn lines_of(name: &str, markdown: bool, always: bool) -> Vec<String> {
    let t = if markdown && name.len() >= 2 { &name[1..name.len() - 1] } else { name };
    let md = markdown || always;
    let t = t.replace("\\n", "\n");
    // a `<` that does not open one of the known tags stays text: hide it from `plain_label`
    let mut hidden = String::with_capacity(t.len());
    let mut rest = t.as_str();
    while let Some(i) = rest.find('<') {
        hidden.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let known = tail.find('>').is_some_and(|e| {
            let tag = tail[..e].trim().trim_start_matches('/').trim_end_matches('/').trim();
            let name = tag.split(|c: char| c.is_whitespace()).next().unwrap_or("").to_ascii_lowercase();
            TAGS.contains(&name.as_str())
        });
        hidden.push(if known { '<' } else { '\u{1}' });
        rest = tail;
    }
    hidden.push_str(rest);
    let p = if md { unemphasize(&plain_label(&hidden, LabelType::Markdown)) } else { plain_label(&hidden, LabelType::Text) }.replace('\u{1}', "<");
    let mut lines: Vec<String> = p.split('\n').map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    while lines.first().is_some_and(|l| l.is_empty()) {
        lines.remove(0);
    }
    lines
}

/// the longest start of `text` that fits `space` with `...` after it; else `...`; else nothing
fn truncate(tm: &Tm, text: &str, size: f64, space: f64, bold: bool) -> Option<(String, f64)> {
    let wf = |s: &str| if bold { tm.wb(s, size) } else { tm.w(s, size) };
    let full = wf(text);
    if full <= space {
        return Some((text.to_string(), full));
    }
    let ew = wf("...");
    let mut best = 0usize;
    let mut best_w = 0.0;
    let mut w = 0.0;
    let mut end = 0;
    let n = text.chars().count();
    for (k, (i, ch)) in text.char_indices().enumerate() {
        if k + 1 > n.saturating_sub(1) {
            break;
        }
        let mut b = [0u8; 4];
        w += wf(ch.encode_utf8(&mut b));
        end = i + ch.len_utf8();
        if w + ew <= space {
            best = end;
            best_w = w + ew;
        }
    }
    let _ = end;
    if best > 0 {
        return Some((format!("{}...", &text[..best]), best_w));
    }
    (ew <= space).then(|| ("...".to_string(), ew))
}

#[derive(Default, Clone)]
struct ClassStyle {
    /// attributes for the rect
    shape: Vec<(String, String)>,
    /// attributes for the texts (`fill`, `font-weight`, `font-style`)
    text: Vec<(String, String)>,
    font_size: Option<f64>,
    bold: bool,
}

fn safe_value(v: &str) -> bool {
    !v.is_empty() && v.len() < 200 && v.chars().all(|c| c.is_ascii_alphanumeric() || " #.%,()-/_+".contains(c)) && !v.to_ascii_lowercase().contains("url(")
}

fn class_style(styles: &[String], skipped: &mut usize) -> ClassStyle {
    let mut cs = ClassStyle::default();
    let mut shape: Vec<(String, String)> = vec![];
    let mut text: Vec<(String, String)> = vec![];
    let put = |v: &mut Vec<(String, String)>, k: &str, val: &str| {
        v.retain(|(a, _)| a != k);
        v.push((k.to_string(), val.to_string()));
    };
    for s in styles {
        let Some((k, v)) = s.split_once(':') else {
            if !s.trim().is_empty() {
                *skipped += 1;
            }
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        if !safe_value(v) {
            *skipped += 1;
            continue;
        }
        match k {
            "fill" | "stroke" | "stroke-width" | "stroke-dasharray" | "stroke-opacity" | "fill-opacity" | "opacity" | "rx" | "ry" => put(&mut shape, k, v),
            "color" => put(&mut text, "fill", v),
            "font-weight" => {
                cs.bold = v == "bold" || v.parse::<u32>().is_ok_and(|n| n >= 600);
                put(&mut text, "font-weight", v)
            }
            "font-style" => put(&mut text, "font-style", v),
            "font-size" => match v.trim_end_matches("px").trim().parse::<f64>() {
                Ok(n) if n > 0.0 && n.is_finite() => cs.font_size = Some(n),
                _ => *skipped += 1,
            },
            _ => *skipped += 1,
        }
    }
    cs.shape = shape;
    cs.text = text;
    cs
}

struct Section {
    tile: usize,
    index: usize,
    /// accent slot: 0 none, else 1..=12
    slot: usize,
    bx: (f64, f64, f64, f64),
    label: Option<Txt>,
    value: Option<Txt>,
}

struct Leaf {
    tile: usize,
    index: usize,
    slot: usize,
    bx: (f64, f64, f64, f64),
    label: Option<Txt>,
    value: Option<Txt>,
}

fn inside(a: (f64, f64, f64, f64), o: (f64, f64, f64, f64)) -> bool {
    a.0 >= o.0 && a.1 >= o.1 && a.0 + a.2 <= o.0 + o.2 && a.1 + a.3 <= o.1 + o.3
}

/// d3's `scaleOrdinal` with an implicit domain: a key's slot is its first-lookup index; the
/// first `reserved` keys keep their own slots and the rest cycle through the slots past them
struct Ordinal {
    index: std::collections::HashMap<String, usize>,
    n: usize,
    reserved: usize,
}

impl Ordinal {
    fn slot(&mut self, key: &str) -> usize {
        let len = self.index.len();
        let i = *self.index.entry(key.to_string()).or_insert(len);
        if i < self.reserved { i } else { self.reserved + (i - self.reserved) % (self.n - self.reserved) }
    }
}

struct Ctx<'a> {
    tm: &'a Tm<'a>,
    fmt: &'a Format,
    show_values: bool,
    always: bool,
    band: f64,
    classes: Vec<(&'a str, ClassStyle)>,
}

impl Ctx<'_> {
    fn style(&self, class: Option<&str>) -> Option<&ClassStyle> {
        let c = class?;
        self.classes.iter().find(|(n, _)| *n == c).map(|(_, s)| s)
    }
    fn shows(&self, v: f64) -> bool {
        self.show_values && v != 0.0 && v.is_finite()
    }
}

fn rect_of(t: &Tile, band: f64) -> (f64, f64, f64, f64) {
    (t.x0, t.y0 + band, t.x1 - t.x0, t.y1 - t.y0)
}

fn section_of(cx: &Ctx, tiles: &[Tile], ti: usize, index: usize, slot: usize) -> Section {
    let t = &tiles[ti];
    let node = t.node.unwrap();
    let bx = rect_of(t, cx.band);
    let header_y = bx.1 + SECTION_HEADER / 2.0;
    let st = cx.style(node.class_selector.as_deref());
    let lsize = st.and_then(|s| s.font_size).unwrap_or(SECTION_LABEL);
    let vsize = st.and_then(|s| s.font_size).unwrap_or(SECTION_VALUE);
    let show_value = cx.shows(t.value);
    let space = if show_value { bx.2 - 10.0 - 30.0 - 10.0 - 6.0 } else { bx.2 - 6.0 - 6.0 };
    let space = space.max(15.0);
    let lines = lines_of(&node.name, node.markdown, cx.always);
    let mut label = None;
    if let Some(first) = lines.first() {
        let cut = if lines.len() > 1 { truncate(cx.tm, &format!("{first}..."), lsize, space, true) } else { truncate(cx.tm, first, lsize, space, true) };
        if let Some((text, w)) = cut.filter(|(t, _)| !t.is_empty()) {
            let tx = Txt { lines: vec![text], x: bx.0 + 6.0, y: header_y, size: lsize, anchor: 0, hanging: false, w, h: lsize };
            if inside(tx.bx(), bx) {
                label = Some(tx);
            }
        }
    }
    let mut value = None;
    if show_value {
        let text = cx.fmt.format(t.value);
        let w = cx.tm.w(&text, vsize);
        let tx = Txt { lines: vec![text], x: bx.0 + bx.2 - 10.0, y: header_y, size: vsize, anchor: 2, hanging: false, w, h: vsize };
        if inside(tx.bx(), bx) {
            value = Some(tx);
        }
    }
    Section { tile: ti, index, slot, bx, label, value }
}

fn value_size(size: f64, fit: &Fit) -> f64 {
    fit.min_value.max(fit.value_size.min(js_round(size * 0.6)))
}

fn leaf_of(cx: &Ctx, tiles: &[Tile], ti: usize, index: usize, slot: usize, fit: &Fit) -> Leaf {
    let t = &tiles[ti];
    let node = t.node.unwrap();
    let bx = rect_of(t, cx.band);
    let mut leaf = Leaf { tile: ti, index, slot, bx, label: None, value: None };
    let avail_w = bx.2 - 2.0 * fit.padding;
    let avail_h = bx.3 - 2.0 * fit.padding;
    if avail_w < fit.min_box || avail_h < fit.min_box {
        return leaf;
    }
    let st = cx.style(node.class_selector.as_deref());
    let start = st.and_then(|s| s.font_size).map_or(fit.label_size, |s| s.trunc());
    let mut lines = lines_of(&node.name, node.markdown, cx.always);
    if lines.is_empty() {
        lines.push(String::new());
    }
    if start < fit.min_label {
        return leaf;
    }
    let complex = fit.label_size < 20.0;
    if complex && avail_h < fit.min_label {
        return leaf;
    }
    let n = lines.len() as f64;
    let lh = if lines.len() == 1 { 1.0 } else { LINE };
    // width of the widest line at 1 px: advances scale linearly
    let w1 = lines.iter().map(|l| cx.tm.w(l, 1000.0) / 1000.0).fold(0.0, f64::max);
    let widest = |size: f64| lines.iter().map(|l| cx.tm.w(l, size)).fold(0.0, f64::max);
    let tall = |size: f64| size * lh * n + fit.gap + value_size(size, fit);
    // the largest size in [min, hi] whose width fits, else min
    let fit_width = |hi: f64| -> f64 {
        if widest(hi) <= avail_w || hi <= fit.min_label {
            return hi;
        }
        let mut s = (avail_w / w1).floor().clamp(fit.min_label, hi);
        while s > fit.min_label && widest(s) > avail_w {
            s -= 1.0;
        }
        while s < hi && widest(s + 1.0) <= avail_w {
            s += 1.0;
        }
        s
    };
    let mut size;
    if lines.len() == 1 {
        let mut max_size = fit.min_label.max(start.min((avail_h - fit.gap - fit.min_value).floor()));
        while max_size > fit.min_label && max_size + fit.gap + value_size(max_size, fit) > avail_h {
            max_size -= 1.0;
        }
        size = fit_width(max_size);
    } else {
        size = fit_width(start);
        while size > fit.min_label && tall(size) > avail_h {
            size -= 1.0;
        }
        if size < fit.min_label {
            return leaf;
        }
    }
    let width = widest(size);
    let height = size * lh * n;
    let (cx0, cy0) = (bx.0 + bx.2 / 2.0, bx.1 + bx.3 / 2.0);
    let (mut w_final, mut h_final) = (width, if lines.len() == 1 { size } else { height });
    if width > avail_w {
        if !complex {
            return leaf;
        }
        // the smallest sizes still too wide are cut with `...`
        if lines.len() == 1 {
            match truncate(cx.tm, &lines[0], size, avail_w, false) {
                Some((t, w)) => {
                    lines = vec![t];
                    w_final = w;
                }
                None => return leaf,
            }
        } else {
            let mut cut = vec![];
            for l in &lines {
                match truncate(cx.tm, l, size, avail_w, false) {
                    Some((t, _)) => cut.push(t),
                    None => return leaf,
                }
            }
            lines = cut;
            w_final = avail_w;
        }
    } else if !complex && avail_h < size {
        return leaf;
    }
    if complex && h_final > avail_h {
        return leaf;
    }
    if lines.len() > 1 {
        h_final = height;
    }
    leaf.label = Some(Txt { lines, x: cx0, y: cy0, size, anchor: 1, hanging: false, w: w_final, h: h_final });
    if cx.shows(t.value) {
        let vs = value_size(size, fit);
        let top = bx.3 / 2.0 + h_final / 2.0 + fit.gap;
        if top + vs <= bx.3 - 4.0 && vs >= fit.min_value {
            let text = cx.fmt.format(t.value);
            let w = cx.tm.w(&text, vs);
            if w <= avail_w {
                leaf.value = Some(Txt { lines: vec![text], x: cx0, y: bx.1 + top, size: vs, anchor: 1, hanging: true, w, h: vs });
            }
        }
    }
    leaf
}

/// the fill, stroke and the class's other shape attributes, the class's winning
fn paint_rect(o: &mut String, fill: &str, stroke: &str, shape: &[(String, String)]) {
    let has = |k: &str| shape.iter().any(|(a, _)| a == k);
    if !has("fill") {
        let _ = write!(o, " fill=\"{fill}\"");
    }
    if !has("stroke") {
        let _ = write!(o, " stroke=\"{stroke}\"");
    }
    if !has("stroke-width") {
        let _ = write!(o, " stroke-width=\"{STROKE}\"");
    }
    for (k, v) in shape {
        let _ = write!(o, " {k}=\"{v}\"");
    }
    o.push_str("/>");
}

fn esc(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 32 && c != '\t' => {}
            c => out.push(c),
        }
    }
}

/// a number with up to two decimals and no trailing zeros
fn num(o: &mut String, v: f64) {
    let v = if v.is_finite() { v } else { 0.0 };
    let r = (v * 100.0).round() / 100.0;
    if r == r.trunc() {
        let _ = write!(o, "{}", r as i64);
    } else {
        let s = format!("{r:.2}");
        o.push_str(s.trim_end_matches('0'));
    }
}

fn attr(o: &mut String, k: &str, v: f64) {
    let _ = write!(o, " {k}=\"");
    num(o, v);
    o.push('"');
}

/// the baseline for text anchored at `y`: `dominant-baseline: middle` sits half an x-height
/// above it, `hanging` about a cap height below the top
fn baseline(t: &Txt, line: usize) -> f64 {
    let n = t.lines.len() as f64;
    let lh = if t.lines.len() == 1 { 1.0 } else { LINE };
    if t.hanging {
        t.y + 0.72 * t.size + line as f64 * lh * t.size
    } else {
        t.y + 0.2585 * t.size + (line as f64 - (n - 1.0) / 2.0) * lh * t.size
    }
}

fn text_el(o: &mut String, class: &str, t: &Txt, fill: &str, extra: &[(String, String)], bold: bool, italic: bool) {
    if t.lines.iter().all(|l| l.is_empty()) {
        return;
    }
    let anchor = ["start", "middle", "end"][t.anchor as usize];
    let over = |k: &str| extra.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
    let _ = write!(o, "<text class=\"{class}\" fill=\"{}\" text-anchor=\"{anchor}\"", over("fill").unwrap_or(fill));
    if let Some(w) = over("font-weight").or(bold.then_some("bold")) {
        let _ = write!(o, " font-weight=\"{w}\"");
    }
    if let Some(w) = over("font-style").or(italic.then_some("italic")) {
        let _ = write!(o, " font-style=\"{w}\"");
    }
    attr(o, "font-size", t.size);
    if t.lines.len() == 1 {
        attr(o, "x", t.x);
        attr(o, "y", baseline(t, 0));
        o.push('>');
        esc(&t.lines[0], o);
    } else {
        o.push('>');
        for (i, l) in t.lines.iter().enumerate() {
            o.push_str("<tspan");
            attr(o, "x", t.x);
            attr(o, "y", baseline(t, i));
            o.push('>');
            esc(l, o);
            o.push_str("</tspan>");
        }
    }
    o.push_str("</text>");
}

/// parse, build, lay out and draw a treemap. `theme` is a preset name or a theme file (see
/// [`crate::look`]), with the diagram's own `themeVariables` on top. `fast` is accepted for
/// symmetry with the other diagrams: the layout is linear either way.
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_with(src, &Limits::NONE)?;
    let mut notes = vec![];
    let cfg = config(src, &mut notes);
    let t1 = crate::clock::Instant::now();
    let (svg, skipped) = draw(&doc, &cfg, &look, &mut notes);
    if skipped > 0 {
        notes.push(format!("{skipped} classDef style(s) are not drawn (only fill, stroke, stroke-width, opacity, color, font-size and font-weight are)"));
    }
    let t2 = crate::clock::Instant::now();
    let ms = |a: crate::clock::Instant, b: crate::clock::Instant| (b - a).as_secs_f64() * 1000.0;
    Ok(Rendered { svg, notes, phases: (ms(t0, t1), 0.0, ms(t1, t2)) })
}

fn draw(doc: &Document, cfg: &Config, look: &Look, notes: &mut Vec<String>) -> (String, usize) {
    let _ = notes;
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm { m: &metrics };
    let fmt = Format::value_format(&cfg.value_format);
    let width = if cfg.node_width > 0.0 { cfg.node_width * 10.0 } else { 960.0 };
    let height = if cfg.node_height > 0.0 { cfg.node_height * 10.0 } else { 500.0 };
    let title_lines = doc.title.as_deref().map(|t| lines_of(t, false, cfg.markdown_always_on)).filter(|l| !l.is_empty());
    let band = title_lines.as_ref().map_or(0.0, |l| TITLE_BAND + (l.len() - 1) as f64 * LINE * cfg.title_size);
    let mut skipped = 0;
    let classes: Vec<(&str, ClassStyle)> = doc.classes.iter().map(|c| (c.name.as_str(), class_style(&c.styles, &mut skipped))).collect();
    let cx = Ctx { tm: &tm, fmt: &fmt, show_values: cfg.show_values, always: cfg.markdown_always_on, band, classes };

    let Tiled { tiles, branches, leaves } = tile_treemap(&doc.roots, width, height, cfg.padding);
    let complex = leaves.iter().filter(|&&i| tiles[i].node.is_some()).count() > 20;
    let fit = if complex { &COMPLEX } else { &SIMPLE };

    let mut fills = Ordinal { index: Default::default(), n: 13, reserved: 1 };
    let name_of = |i: usize| tiles[i].node.map_or("", |n| n.name.as_str());
    for &b in &branches {
        fills.slot(name_of(b));
    }
    let mut sections: Vec<Section> = vec![];
    for (index, &b) in branches.iter().enumerate() {
        if tiles[b].node.is_some() {
            let slot = fills.slot(name_of(b));
            sections.push(section_of(&cx, &tiles, b, index, slot));
        }
    }
    let mut lvs: Vec<Leaf> = vec![];
    for (index, &l) in leaves.iter().enumerate() {
        if tiles[l].node.is_some() {
            let slot = fills.slot(name_of(tiles[l].parent));
            lvs.push(leaf_of(&cx, &tiles, l, index, slot, fit));
        }
    }

    // bounds: what is drawn, stroke half-widths included, padded
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut add = |b: (f64, f64, f64, f64), grow: f64| {
        x0 = x0.min(b.0 - grow);
        y0 = y0.min(b.1 - grow);
        x1 = x1.max(b.0 + b.2 + grow);
        y1 = y1.max(b.1 + b.3 + grow);
    };
    for s in &sections {
        add(s.bx, STROKE / 2.0);
        for t in [&s.label, &s.value].into_iter().flatten() {
            add(t.bx(), 0.0);
        }
    }
    for l in &lvs {
        add(l.bx, STROKE / 2.0);
        for t in [&l.label, &l.value].into_iter().flatten() {
            add(t.bx(), 0.0);
        }
    }
    if sections.is_empty() && lvs.is_empty() {
        add((0.0, 0.0, width, height + band), 0.0);
    }
    let title = title_lines.map(|lines| {
        let w = lines.iter().map(|l| tm.w(l, cfg.title_size)).fold(0.0, f64::max);
        let h = if lines.len() == 1 { cfg.title_size } else { lines.len() as f64 * LINE * cfg.title_size };
        Txt { lines, x: width / 2.0, y: band / 2.0, size: cfg.title_size, anchor: 1, hanging: false, w, h }
    });
    if let Some(t) = &title {
        add(t.bx(), 0.0);
    }
    let pad = cfg.diagram_padding;
    let (vx, vy, vw, vh) = (x0 - pad, y0 - pad, (x1 - x0) + 2.0 * pad, (y1 - y0) + 2.0 * pad);

    let mut o = String::with_capacity(1024 + (sections.len() + lvs.len()) * 520);
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"");
    for (i, v) in [vx, vy, vw, vh].into_iter().enumerate() {
        if i > 0 {
            o.push(' ');
        }
        num(&mut o, v);
    }
    o.push_str("\" width=\"");
    num(&mut o, vw);
    o.push_str("\" height=\"");
    num(&mut o, vh);
    let _ = write!(o, "\" font-family=\"{}\" role=\"graphics-document document\" aria-roledescription=\"treemap\">", look.font);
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
    o.push_str("<rect");
    attr(&mut o, "x", vx);
    attr(&mut o, "y", vy);
    attr(&mut o, "width", vw);
    attr(&mut o, "height", vh);
    let _ = write!(o, " fill=\"{}\"/>", look.bg);
    if let Some(t) = &title {
        text_el(&mut o, "treemapTitle", t, &look.text, &[], false, false);
    }

    // colours: an accent per slot, its tints over the canvas and the ink that reads on them
    let accent = |slot: usize| look.series(slot - 1);
    let sec_fill = |slot: usize| if slot == 0 { "none".to_string() } else { mix(&accent(slot), &look.bg, SECTION_TINT) };
    let leaf_fill = |slot: usize| if slot == 0 { "none".to_string() } else { mix(&accent(slot), &look.bg, LEAF_TINT) };
    let ink = |fill: &str| -> String {
        let base = if fill == "none" { look.bg.clone() } else { fill.to_string() };
        if contrast(&look.text, &base) >= 4.5 { look.text.clone() } else { readable(&look.text, &base, 4.5) }
    };

    if !sections.is_empty() || !lvs.is_empty() {
        o.push_str("<g class=\"treemapContainer\">");
    }
    for s in &sections {
        let node = tiles[s.tile].node.unwrap();
        let st = cx.style(node.class_selector.as_deref());
        let fill = sec_fill(s.slot);
        let stroke = if s.slot == 0 { "none".to_string() } else { accent(s.slot) };
        let (shape, tx_attrs): (&[(String, String)], &[(String, String)]) = st.map_or((&[], &[]), |c| (&c.shape, &c.text));
        o.push_str("<g class=\"treemapSection\">");
        let _ = write!(o, "<rect class=\"treemapSection section{}\"", s.index);
        attr(&mut o, "x", s.bx.0);
        attr(&mut o, "y", s.bx.1);
        attr(&mut o, "width", s.bx.2);
        attr(&mut o, "height", s.bx.3);
        paint_rect(&mut o, &fill, &stroke, shape);
        let ink_c = ink(&fill);
        for (t, class, b, i) in [(&s.label, "treemapSectionLabel", true, false), (&s.value, "treemapSectionValue", false, true)] {
            if let Some(t) = t {
                text_el(&mut o, class, t, &ink_c, tx_attrs, b, i);
            }
        }
        o.push_str("</g>");
    }
    for l in &lvs {
        let node = tiles[l.tile].node.unwrap();
        let st = cx.style(node.class_selector.as_deref());
        let fill = leaf_fill(l.slot);
        let stroke = if l.slot == 0 { "none".to_string() } else { accent(l.slot) };
        let (shape, tx_attrs): (&[(String, String)], &[(String, String)]) = st.map_or((&[], &[]), |c| (&c.shape, &c.text));
        let _ = write!(o, "<g class=\"treemapNode treemapLeafGroup leaf{}", l.index);
        if let Some(c) = &node.class_selector {
            let _ = write!(o, " {c}");
        }
        o.push_str("\"><rect class=\"treemapLeaf\"");
        attr(&mut o, "x", l.bx.0);
        attr(&mut o, "y", l.bx.1);
        attr(&mut o, "width", l.bx.2);
        attr(&mut o, "height", l.bx.3);
        paint_rect(&mut o, &fill, &stroke, shape);
        let ink_c = ink(&fill);
        for (t, class) in [(&l.label, "treemapLabel"), (&l.value, "treemapValue")] {
            if let Some(t) = t {
                text_el(&mut o, class, t, &ink_c, tx_attrs, false, false);
            }
        }
        o.push_str("</g>");
    }
    if !sections.is_empty() || !lvs.is_empty() {
        o.push_str("</g>");
    }
    o.push_str("</svg>");
    let _ = (SECTION_PAD, Node::clone);
    (o, skipped)
}
