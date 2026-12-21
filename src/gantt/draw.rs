//! Gantt charts end to end: Mermaid text -> model -> schedule -> layout -> SVG.
//!
//! The layout is Mermaid 13's own (`diagram-gantt`'s `layout/`): a row per task (or, with
//! `displayMode: compact`, per lane of a section), `topPadding` above and below, the time axis
//! `topPadding` above the bottom, bars `barHeight` high with their label inside, or outside when
//! it does not fit, section titles at the left, `vert` markers over every row, milestones as
//! rotated squares, excluded days as shaded runs and the today line. Colours come from the
//! theme's [`Look`] (Mermaid's gantt colours are derived from its theme variables; here every
//! element is derived from the look so each preset, light and dark, reads).
//!
//! Dates are read as Mermaid reads them (dayjs formats, see `dates.rs`) and drawn in UTC.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use serde_json::Value;

use super::axis::{self, TickUnit};
use super::dates::{self, Ms, Unit, add, start_of_day};
use super::model::{Document, Task};
use super::sched::{self, Schedule, Steps, is_vert};
use super::{Limits, parse_with};
use crate::flow::plain_label;
use crate::flowchart::LabelType;
use crate::look::{Look, contrast, mix, readable};
use crate::text::Metrics;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out or changes
    pub notes: Vec<String>,
    /// milliseconds spent parsing and scheduling, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

const TICK_FONT: f64 = 10.0;
const TITLE_FONT: f64 = 18.0;
const VERT_FONT: f64 = 15.0;
const BAND_OFFSET: f64 = 2.0;
const BAND_RIGHT_TRIM: f64 = 0.5;
const MILESTONE_SCALE: f64 = 0.8;
const MILESTONE_ROTATION: f64 = 45.0;
const VERT_WIDTH: f64 = 0.08;
const VERT_OVERHANG: f64 = 2.0;
const VERT_LABEL_GAP: f64 = 60.0;
const LABEL_BASELINE_LIFT: f64 = 2.0;
const LABEL_GAP: f64 = 5.0;
const LABEL_RIGHT_ROOM: f64 = 1.5;
const SECTION_X: f64 = 10.0;
const AXIS_BOTTOM_GAP: f64 = 50.0;
const TICK_PADDING: f64 = 3.0;
const TICK_COUNT: usize = 10;
const MAX_TICKS: f64 = 10_000.0;
const EXCLUDE_SPAN_MONTHS: f64 = 72.0;
/// Arimo's vertical metrics, in em (hhea ascent, and ascent + descent + line gap)
const ASCENT: f64 = 0.905;
const LINE_HEIGHT: f64 = 1.15;

// configuration: `gantt.*` of the front matter's `config` and `%%{init}%%`

struct Cfg {
    title_top_margin: f64,
    bar_height: f64,
    bar_gap: f64,
    top_padding: f64,
    right_padding: f64,
    left_padding: f64,
    grid_line_start_padding: f64,
    font_size: f64,
    section_font_size: f64,
    number_section_styles: usize,
    axis_format: Option<String>,
    tick_interval: Option<String>,
    weekday: Option<String>,
    top_axis: bool,
    compact: bool,
    width: f64,
    markdown: bool,
}

fn length(v: Option<&Value>, default: f64, name: &str, notes: &mut Vec<String>) -> f64 {
    let Some(v) = v else { return default };
    let n = match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().trim_end_matches("px").trim().parse::<f64>().ok(),
        _ => None,
    };
    match n {
        Some(n) if n.is_finite() => n,
        _ => {
            notes.push(format!("Ignored gantt.{name}: it is not a length; using {default}"));
            default
        }
    }
}

fn config(src: &str, notes: &mut Vec<String>) -> Cfg {
    let mut conf: serde_json::Map<String, Value> = serde_json::Map::new();
    if src.contains("gantt") || src.contains("config") || src.contains("displayMode") {
        let configs = crate::flowchart::configs(src);
        let fm = super::prep::front_matter_value(src);
        let fm_config = fm.as_ref().and_then(|v| v.get("config")).is_some();
        let merge = |conf: &mut serde_json::Map<String, Value>, c: &Value| {
            if let Some(g) = c.get("gantt").and_then(Value::as_object) {
                for (k, v) in g {
                    conf.insert(k.clone(), v.clone());
                }
            }
        };
        let (first, directives) = if fm_config { configs.split_at(1.min(configs.len())) } else { configs.split_at(0) };
        for c in first {
            merge(&mut conf, c);
        }
        // the legacy top-level `displayMode` of the front matter is `gantt.displayMode`, over `config`
        if let Some(d) = fm.as_ref().and_then(|v| v.get("displayMode")).filter(|v| crate::shared::yaml::js_truthy(v)) {
            conf.insert("displayMode".into(), Value::String(crate::shared::yaml::js_string(d)));
        }
        for c in directives {
            merge(&mut conf, c);
        }
    }
    let text = |k: &str| conf.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let size = |k: &str, d: f64, notes: &mut Vec<String>| {
        let v = length(conf.get(k), d, k, notes);
        if v > 0.0 { v } else { d }
    };
    Cfg {
        title_top_margin: length(conf.get("titleTopMargin"), 25.0, "titleTopMargin", notes),
        bar_height: length(conf.get("barHeight"), 20.0, "barHeight", notes),
        bar_gap: length(conf.get("barGap"), 4.0, "barGap", notes),
        top_padding: length(conf.get("topPadding"), 50.0, "topPadding", notes),
        right_padding: length(conf.get("rightPadding"), 75.0, "rightPadding", notes),
        left_padding: length(conf.get("leftPadding"), 75.0, "leftPadding", notes),
        grid_line_start_padding: length(conf.get("gridLineStartPadding"), 35.0, "gridLineStartPadding", notes),
        font_size: size("fontSize", 11.0, notes),
        section_font_size: size("sectionFontSize", 11.0, notes),
        number_section_styles: length(conf.get("numberSectionStyles"), 4.0, "numberSectionStyles", notes).floor().max(1.0) as usize,
        axis_format: text("axisFormat"),
        tick_interval: text("tickInterval"),
        weekday: text("weekday"),
        top_axis: conf.get("topAxis") == Some(&Value::Bool(true)),
        markdown: crate::flowchart::configs(src).iter().any(|c| c.get("markdownAlwaysOn") == Some(&Value::Bool(true))),
        compact: conf.get("displayMode").and_then(Value::as_str) == Some("compact"),
        width: {
            let w = length(conf.get("useWidth"), 1200.0, "useWidth", notes);
            if w > 0.0 { w } else { 1200.0 }
        },
    }
}

/// Mermaid's font tables for Arimo (thousandths of an em, two base-36 digits each) for U+0020 to
/// U+007E and U+00A0 to U+00FF: regular, then bold
const REGULAR: &str = "7q7q9vfgfgopij5b9999atg87q997q7qfgfgfgfgfgfgfgfgfgfg7q7qg8g8g8fgs7ijijk2k2ijgzlmk27qdwijfgn5k2lmijlmk2ijgzk2ijq8ijijgz7q7q7qd1fg99fgfgdwfgfg7qfgfg6666dw66n5fgfgfgfg99dw7qfgdwk2dwdwdw9a789ag87q99fgfgfgfg78fg99khaafgg800khfcb4f9999999g0ex999999a5fgn6n6n6gzijijijijijijrsk2ijijijij7q7q7q7qk2k2lmlmlmlmlmg8lmk2k2k2k2ijijgzfgfgfgfgfgfgopdwfgfgfgfg7q7q7q7qfgfgfgfgfgfgfgf9gzfgfgfgfgdwfgdw";
const BOLD: &str = "7q99d6fgfgopk26m9999atg87q997q7qfgfgfgfgfgfgfgfgfgfg9999g8g8g8gzr3k2k2k2k2ijgzlmk27qfgk2gzn5k2lmijlmk2ijgzk2ijq8ijijgz997q99g8fg99fggzfggzfg99gzgz7q7qfg7qopgzgzgzgzatfg99gzfglmfgfgdwat7satg87q99fgfgfgfg7sfg99khaafgg800khfcb4f9999999gofg999999a5fgn6n6n6gzk2k2k2k2k2k2rsk2ijijijij7q7q7q7qk2k2lmlmlmlmlmg8lmk2k2k2k2ijijgzfgfgfgfgfgfgopfgfgfgfgfg7q7q7q7qgzgzgzgzgzgzgzf9gzgzgzgzgzfggzfg";

struct Tm<'a> {
    m: &'a Metrics<'a>,
    regular: Vec<f32>,
    bold: Vec<f32>,
}

fn table(s: &str) -> Vec<f32> {
    s.as_bytes().chunks(2).map(|c| u32::from_str_radix(std::str::from_utf8(c).unwrap_or("0"), 36).unwrap_or(0) as f32 / 1000.0).collect()
}

impl<'a> Tm<'a> {
    fn new(m: &'a Metrics<'a>) -> Self {
        Tm { m, regular: table(REGULAR), bold: table(BOLD) }
    }

    fn char_width(&self, c: char, bold: bool) -> f64 {
        let i = match c as u32 {
            0x20..=0x7e => Some(c as usize - 0x20),
            0xa0..=0xff => Some(c as usize - 0xa0 + 95),
            _ => None,
        };
        let t = if bold { &self.bold } else { &self.regular };
        match i.and_then(|i| t.get(i)) {
            Some(w) => *w as f64,
            None => {
                let mut b = [0u8; 4];
                self.m.width(c.encode_utf8(&mut b), 1.0) as f64 * if bold { 1.05 } else { 1.0 }
            }
        }
    }

    fn width(&self, s: &str, size: f64, bold: bool) -> f64 {
        s.chars().map(|c| self.char_width(c, bold)).sum::<f64>() * size
    }
}

/// a run of text in one style: `Style` bits (1 bold, 2 italic, 8 sub, 16 sup, 32 underline, 64 strike)
struct Run {
    text: String,
    style: u8,
}

const BOLD_BIT: u8 = 1;
const ITALIC_BIT: u8 = 2;
const SUB_BIT: u8 = 8;
const SUP_BIT: u8 = 16;
const UNDER_BIT: u8 = 32;
const STRIKE_BIT: u8 = 64;
/// sub- and superscript text is this much smaller (CSS `smaller`)
const SMALLER: f64 = 1.2;

/// a measured label: its lines of runs, the width of the widest, and the vertical metrics
struct Label {
    lines: Vec<Vec<Run>>,
    width: f64,
    line_height: f64,
    height: f64,
    baseline: f64,
}

/// the style bit a drawn tag sets (`<b>`, `<i>`, `<u>`, `<s>`, `<sub>`, `<sup>` and aliases)
fn tag_style(name: &str) -> Option<u8> {
    Some(match name {
        "b" | "strong" => BOLD_BIT,
        "i" | "em" => ITALIC_BIT,
        "sub" => SUB_BIT,
        "sup" => SUP_BIT,
        "u" | "ins" => UNDER_BIT,
        "s" | "strike" | "del" => STRIKE_BIT,
        _ => return None,
    })
}

/// the drawn tag (or `br`) at the start of `s`: its length, name (lower case) and whether it closes
fn tag_at(s: &str) -> Option<(usize, String, bool)> {
    let b = s.as_bytes();
    if b.first() != Some(&b'<') {
        return None;
    }
    let mut i = 1;
    let closing = b.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let ns = i;
    while i < b.len() && b[i].is_ascii_alphabetic() {
        i += 1;
    }
    let name = s[ns..i].to_ascii_lowercase();
    if name != "br" && name != "a" && tag_style(&name).is_none() {
        return None;
    }
    // `(?:\s[^<>]*)?\/?>`
    if b.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
        while i < b.len() && b[i] != b'<' && b[i] != b'>' {
            i += 1;
        }
        if b.get(i) == Some(&b'>') && b[i - 1] == b'/' {
            return Some((i + 1, name, closing));
        }
    } else if b.get(i) == Some(&b'/') {
        i += 1;
    }
    (b.get(i) == Some(&b'>')).then_some((i + 1, name, closing))
}

/// the text between tags as drawn: entities decode
fn plain_text(raw: &str) -> String {
    if raw.contains(['<', '&']) { plain_label(&raw.replace('<', "&lt;"), LabelType::Text) } else { raw.to_string() }
}

/// the length (1, or 2 for bold) of the emphasis mark `ch` at byte `i` of `source` when it opens
/// or closes emphasis, given the bits `marked` already open; 0 when it is plain text
fn emphasis_at(source: &str, i: usize, ch: char, marked: u8) -> usize {
    let b = source.as_bytes();
    let double = b.get(i + 1) == Some(&(ch as u8));
    let len = if double { 2 } else { 1 };
    let prev = source[..i].chars().next_back().unwrap_or(' ');
    let next = source[i + len..].chars().next().unwrap_or(' ');
    let opening = marked & if double { BOLD_BIT } else { ITALIC_BIT } == 0;
    let can = if opening {
        let mark = if double { format!("{ch}{ch}") } else { ch.to_string() };
        !next.is_whitespace() && source[i + len + 1..].contains(&mark)
    } else {
        !prev.is_whitespace()
    };
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let intra_word = ch == '_' && word(prev) && word(next);
    if can && !intra_word { len } else { 0 }
}

/// `a\nb` and `<br>` break lines; blank lines between written lines and the breaks at the end go
fn label_source_lines(text: &str) -> Vec<String> {
    // a written `\n` (either case) breaks the line, except inside `$$…$$` math
    let mut t = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if rest.starts_with("$$") {
            if let Some(e) = rest[2..].find("$$") {
                t.push_str(&rest[..e + 4]);
                rest = &rest[e + 4..];
                continue;
            }
        }
        if rest.len() >= 2 && rest.as_bytes()[0] == b'\\' && (rest.as_bytes()[1] | 0x20) == b'n' {
            t.push('\n');
            rest = &rest[2..];
            continue;
        }
        let c = rest.chars().next().unwrap();
        t.push(c);
        rest = &rest[c.len_utf8()..];
    }
    // `\n\s*\n` is one break
    let mut collapsed = String::with_capacity(t.len());
    let mut i = 0;
    while i < t.len() {
        if t.as_bytes()[i] == b'\n' {
            let mut j = i + 1;
            while j < t.len() {
                let c = t[j..].chars().next().unwrap();
                if !crate::shared::yaml::is_js_space(c) {
                    break;
                }
                j += c.len_utf8();
            }
            // the last `\n` of the blank run, if any
            if let Some(last) = t[i + 1..j].rfind('\n') {
                collapsed.push('\n');
                i = i + 1 + last + 1;
                continue;
            }
        }
        let c = t[i..].chars().next().unwrap();
        collapsed.push(c);
        i += c.len_utf8();
    }
    // the breaks at the end
    let mut end = collapsed.trim_end_matches(|c: char| c <= ' ').to_string();
    loop {
        let lower = end.to_ascii_lowercase();
        let Some(open) = lower.rfind('<') else { break };
        let tail = lower[open..].trim_end();
        let inner = tail.strip_prefix("<br").and_then(|r| r.strip_suffix('>')).map(|r| r.trim().trim_start_matches('/').trim());
        if inner == Some("") {
            end.truncate(open);
            end = end.trim_end_matches(|c: char| c <= ' ').to_string();
        } else {
            break;
        }
    }
    // `<br\s*/?>` and line ends split the line
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut rest = end.as_str();
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            let b = rest.as_bytes();
            if b.len() > 2 && b[1].eq_ignore_ascii_case(&b'b') && b[2].eq_ignore_ascii_case(&b'r') {
                let mut j = 3;
                while j < b.len() && (b[j] as char).is_ascii_whitespace() {
                    j += 1;
                }
                if b.get(j) == Some(&b'/') {
                    j += 1;
                }
                if b.get(j) == Some(&b'>') {
                    lines.push(std::mem::take(&mut cur));
                    rest = &rest[j + 1..];
                    continue;
                }
            }
        }
        if c == '\n' || c == '\r' {
            lines.push(std::mem::take(&mut cur));
            rest = &rest[1..];
            if c == '\r' && rest.starts_with('\n') {
                rest = &rest[1..];
            }
            continue;
        }
        cur.push(c);
        rest = &rest[c.len_utf8()..];
    }
    lines.push(cur);
    lines
}

const MONO_BIT: u8 = 4;

/// a label's lines of runs: `<br>` (and a written `\n`) break the line, the drawn tags set a
/// style, any other `<` is text, entities decode and runs of blanks collapse; a quoted markdown
/// string (`"`…`"`), or any label with `markdown_on`, also reads `**bold**`, `_italic_` and code
fn label_runs(raw: &str, section: bool, markdown_on: bool) -> Vec<Vec<Run>> {
    let raw = if section && raw.contains("</") { replace_close_br(raw) } else { raw.to_string() };
    let text = raw.trim_matches(crate::shared::yaml::is_js_space);
    if text.is_empty() {
        return Vec::new();
    }
    // a markdown string: `"`…`"` with no backtick inside
    let quoted = text.strip_prefix("\"`").and_then(|t| t.strip_suffix("`\"")).filter(|t| !t.contains('`'));
    let markdown = quoted.is_some() || markdown_on;
    let source = quoted.unwrap_or(text);
    let mut out: Vec<Vec<Run>> = Vec::new();
    let mut counts = [0i32; 6];
    if label_source_lines(source).iter().all(|l| l.trim().is_empty()) {
        return out;
    }
    let bits = [BOLD_BIT, ITALIC_BIT, SUB_BIT, SUP_BIT, UNDER_BIT, STRIKE_BIT];
    for line in label_source_lines(source) {
        let mut runs: Vec<Run> = Vec::new();
        let mut marked = 0u8;
        let style = |counts: &[i32; 6], marked: u8| -> u8 { bits.iter().enumerate().filter(|(i, _)| counts[*i] > 0).fold(marked, |a, (_, b)| a | b) };
        let mut pending = String::new();
        let mut cur = 0u8;
        let flush = |pending: &mut String, runs: &mut Vec<Run>, st: u8| {
            if !pending.is_empty() {
                let t = plain_text(pending);
                if !t.is_empty() {
                    runs.push(Run { text: t, style: st });
                }
                pending.clear();
            }
        };
        let mut i = 0;
        while i < line.len() {
            let rest = &line[i..];
            let c = rest.chars().next().unwrap();
            if c == '<' {
                if let Some((len, name, closing)) = tag_at(rest) {
                    flush(&mut pending, &mut runs, cur);
                    if let Some(bit) = tag_style(&name) {
                        let k = bits.iter().position(|b| *b == bit).unwrap();
                        counts[k] = (counts[k] + if closing { -1 } else { 1 }).max(0);
                    }
                    cur = style(&counts, marked);
                    i += len;
                    continue;
                }
            }
            if markdown && c == '`' {
                if let Some(e) = line[i + 1..].find('`').filter(|&e| e > 0) {
                    flush(&mut pending, &mut runs, cur);
                    runs.push(Run { text: line[i + 1..i + 1 + e].to_string(), style: cur | MONO_BIT });
                    i += e + 2;
                    continue;
                }
            }
            if markdown && c == '\\' && rest[1..].chars().next().is_some_and(|n| "\\`*_{}[]()#+-.!|~<>&\"'".contains(n)) {
                let n = rest[1..].chars().next().unwrap();
                flush(&mut pending, &mut runs, cur);
                runs.push(Run { text: n.to_string(), style: cur });
                i += 1 + n.len_utf8();
                continue;
            }
            if markdown && (c == '*' || c == '_') {
                let len = emphasis_at(&line, i, c, marked);
                if len > 0 {
                    flush(&mut pending, &mut runs, cur);
                    marked ^= if len == 2 { BOLD_BIT } else { ITALIC_BIT };
                    cur = style(&counts, marked);
                    i += len;
                    continue;
                }
            }
            pending.push(c);
            i += c.len_utf8();
        }
        flush(&mut pending, &mut runs, cur);
        // blanks collapse across runs, and the line is trimmed
        let mut space = true;
        let mut tidy: Vec<Run> = Vec::with_capacity(runs.len());
        for r in runs {
            let mut t = String::with_capacity(r.text.len());
            let mut blank = false;
            for ch in r.text.chars() {
                if ch == ' ' || ch == '\t' {
                    if !blank && !space {
                        t.push(' ');
                    }
                    blank = true;
                    space = true;
                } else {
                    t.push(ch);
                    blank = false;
                    space = false;
                }
            }
            if t.is_empty() {
                continue;
            }
            space = t.ends_with(' ');
            tidy.push(Run { text: t, style: r.style });
        }
        if let Some(l) = tidy.last_mut() {
            if l.text.ends_with(' ') {
                l.text.pop();
            }
        }
        tidy.retain(|r| !r.text.is_empty());
        out.push(tidy);
    }
    out
}

/// v12 broke a section name on `common.lineBreakRegex`, which takes `</br>` too
fn replace_close_br(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find("</") {
        out.push_str(&rest[..p]);
        let after = &rest[p + 2..];
        let lower = after.get(..2).map(str::to_ascii_lowercase);
        if lower.as_deref() == Some("br") {
            let tail = after[2..].trim_start();
            let tail = tail.strip_prefix('/').map(str::trim_start).unwrap_or(tail);
            if let Some(t) = tail.strip_prefix('>') {
                out.push_str("<br>");
                rest = t;
                continue;
            }
        }
        out.push_str("</");
        rest = after;
    }
    out.push_str(rest);
    out
}

fn run_width(tm: &Tm, r: &Run, size: f64, base_bold: bool) -> f64 {
    let sz = if r.style & (SUB_BIT | SUP_BIT) != 0 { size / SMALLER } else { size };
    if r.style & MONO_BIT != 0 {
        // inline code is drawn in the generic monospace family, which is measured at 0.6 em
        return r.text.chars().count() as f64 * 0.6 * sz;
    }
    tm.width(&r.text, sz, base_bold || r.style & BOLD_BIT != 0)
}

fn measure(tm: &Tm, raw: &str, size: f64, bold: bool, section: bool, md: bool) -> Label {
    let lines = label_runs(raw, section, md);
    let width = lines.iter().map(|l| l.iter().map(|r| run_width(tm, r, size, bold)).sum::<f64>()).fold(0.0, f64::max);
    let line_height = LINE_HEIGHT * size;
    // a line with no text still takes its row
    Label { height: lines.len() as f64 * line_height, lines, width, line_height, baseline: ASCENT * size }
}

#[derive(Default)]
struct Bounds {
    min: (f64, f64),
    max: (f64, f64),
    any: bool,
}

impl Bounds {
    fn point(&mut self, x: f64, y: f64) {
        if !(x.is_finite() && y.is_finite()) {
            return;
        }
        if !self.any {
            self.min = (x, y);
            self.max = (x, y);
            self.any = true;
        } else {
            self.min = (self.min.0.min(x), self.min.1.min(y));
            self.max = (self.max.0.max(x), self.max.1.max(y));
        }
    }

    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.point(x, y);
        self.point(x + w, y + h);
    }

    /// a label's box from its anchor and first baseline
    fn text(&mut self, x: f64, y: f64, anchor: Anchor, l: &Label) {
        let shift = match anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => l.width / 2.0,
            Anchor::End => l.width,
        };
        self.rect(x - shift, y - l.baseline, l.width, l.height);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Anchor {
    Start,
    Middle,
    End,
}

impl Anchor {
    fn name(self) -> &'static str {
        match self {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Inside,
    Right,
    Left,
}

#[derive(Clone, Copy, PartialEq)]
enum BarKind {
    Bar,
    Milestone,
    Vert,
}

struct Bar {
    task: usize,
    kind: BarKind,
    milestone: bool,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    active: bool,
    done: bool,
    crit: bool,
    clickable: bool,
    href: Option<String>,
    slot: usize,
    pivot: Option<(f64, f64)>,
    label: Label,
    lx: f64,
    ly: f64,
    side: Side,
    anchor: Anchor,
}

struct Band {
    y: f64,
    w: f64,
    slot: usize,
}

struct SectionTitle {
    slot: usize,
    y: f64,
    label: Label,
    line_height: f64,
}

struct Tick {
    x: f64,
    label: String,
}

struct Axis {
    y1: f64,
    y2: f64,
    label_y: f64,
}

struct Chart {
    bounds: Bounds,
    excludes: Vec<(f64, f64, f64, f64)>,
    ticks: Vec<Tick>,
    bottom: Axis,
    top: Option<Axis>,
    bands: Vec<Band>,
    bars: Vec<Bar>,
    sections: Vec<SectionTitle>,
    today: Option<(f64, f64, f64, String)>,
    title: Option<(f64, f64, Label)>,
    plot_left: f64,
}

/// the keys of a JS object filled in `keys` order: integer-like names first, ascending
fn object_key_order(keys: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let keys: Vec<String> = keys.into_iter().filter(|k| seen.insert(k.clone())).collect();
    let is_index = |k: &str| (k == "0" || (!k.starts_with('0') && !k.is_empty())) && k.bytes().all(|b| b.is_ascii_digit()) && k.parse::<u64>().is_ok_and(|n| n <= 4_294_967_294);
    let mut idx: Vec<&String> = keys.iter().filter(|k| is_index(k)).collect();
    idx.sort_by_key(|k| k.parse::<u64>().unwrap_or(0));
    idx.into_iter().cloned().chain(keys.iter().filter(|k| !is_index(k)).cloned()).collect()
}

fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn has(t: &Task, tag: &str) -> bool {
    t.tags.iter().any(|x| x == tag)
}

fn layout(doc: &Document, plan: &Schedule, cfg: &Cfg, tm: &Tm, steps: &mut Steps, now: Ms, notes: &mut Vec<String>) -> Result<Chart, String> {
    let lp = cfg.left_padding;
    let names: Vec<&str> = doc.tasks.iter().map(|t| t.section.map_or("", |s| doc.sections[s].text.as_str())).collect();
    let resolved = |i: usize| plan.tasks[i].start.is_some() && plan.tasks[i].end.is_some();
    // the tasks that take a row (not `vert`), in source order
    let plain: Vec<usize> = (0..doc.tasks.len()).filter(|&i| !is_vert(&doc.tasks[i])).collect();

    // rows
    let mut row_of: HashMap<usize, usize> = HashMap::new();
    let mut section_rows: Vec<(String, usize)> = Vec::new();
    let row_count;
    if !cfg.compact {
        for &i in &plain {
            row_of.insert(i, plan.tasks[i].order as usize);
        }
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        for &i in &plain {
            let e = counts.entry(names[i]).or_insert(0);
            if *e == 0 {
                order.push(names[i].to_string());
            }
            *e += 1;
        }
        for k in object_key_order(order) {
            let n = counts[k.as_str()];
            section_rows.push((k, n));
        }
        row_count = plain.len();
    } else {
        let mut groups: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        for &i in &plain {
            let g = groups.entry(names[i]).or_default();
            if g.is_empty() && !order.iter().any(|o| o == names[i]) {
                order.push(names[i].to_string());
            }
            if resolved(i) {
                g.push(i);
            }
        }
        let mut offset = 0;
        for name in object_key_order(order) {
            let tasks = &groups[name.as_str()];
            let mut sorted = tasks.clone();
            sorted.sort_by(|&a, &b| plan.tasks[a].start.cmp(&plan.tasks[b].start).then(plan.tasks[a].order.cmp(&plan.tasks[b].order)));
            let mut lanes: Vec<Ms> = Vec::new();
            let mut max = 0;
            for &t in &sorted {
                let st = plan.tasks[t].start.unwrap();
                let lane = lanes.iter().position(|&e| st >= e).unwrap_or(lanes.len());
                if lane == lanes.len() {
                    lanes.push(0);
                }
                lanes[lane] = plan.tasks[t].end.unwrap();
                row_of.insert(t, lane + offset);
                max = max.max(lane);
            }
            let n = max + 1;
            section_rows.push((name, n));
            offset += n;
        }
        row_count = offset;
    }

    let gap = cfg.bar_height + cfg.bar_gap;
    let w = cfg.width;
    let h = 2.0 * cfg.top_padding + row_count as f64 * gap;
    let plot_w = w - lp - cfg.right_padding;

    // section colour slots: the unique sections of the tasks with rows, in order
    let mut categories: HashMap<&str, usize> = HashMap::new();
    for &i in &plain {
        let n = categories.len();
        categories.entry(names[i]).or_insert(n);
    }
    let slot = |s: &str| categories.get(s).map_or(0, |i| i % cfg.number_section_styles);

    // the time domain over every task (`vert` included); none when no task with a row resolved
    let any_resolved = plain.iter().any(|&i| resolved(i));
    let domain: Option<(Ms, Ms)> = any_resolved.then(|| {
        let mut s = i64::MAX;
        let mut e = i64::MIN;
        for t in &plan.tasks {
            if let Some(a) = t.start {
                s = s.min(a);
            }
            if let Some(b) = t.end {
                e = e.max(b);
            }
        }
        (s, e)
    });
    let scale = |t: Ms| -> f64 {
        match domain {
            Some((a, b)) if b != a => js_round(plot_w * ((t - a) as f64 / (b - a) as f64)),
            _ => js_round(plot_w / 2.0),
        }
    };

    let mut bounds = Bounds::default();
    bounds.point(0.0, 0.0);
    bounds.point(w, h);

    // section titles
    let mut sections = Vec::new();
    let mut before = 0usize;
    for (name, n) in &section_rows {
        let y = (*n as f64 * gap) / 2.0 + before as f64 * gap + cfg.top_padding;
        before += n;
        let label = measure(tm, name, cfg.section_font_size, false, true, cfg.markdown);
        let line_height = cfg.section_font_size;
        let pitch = (label.lines.len().max(1) as f64 - 1.0) * line_height;
        let top = y - pitch / 2.0 - label.line_height / 2.0;
        bounds.rect(SECTION_X, top, label.width, pitch + label.line_height);
        sections.push(SectionTitle { slot: slot(name), y, label, line_height });
    }

    // row bands: one per row, coloured by the first task (by start) in it
    let mut by_start: Vec<usize> = (0..doc.tasks.len()).collect();
    by_start.sort_by(|&a, &b| match (plan.tasks[a].start, plan.tasks[b].start) {
        (Some(x), Some(y)) => x.cmp(&y),
        _ => std::cmp::Ordering::Equal,
    });
    let mut seen_rows = HashSet::new();
    let mut bands = Vec::new();
    for &t in &by_start {
        if is_vert(&doc.tasks[t]) {
            continue;
        }
        let Some(&row) = row_of.get(&t) else { continue };
        if !seen_rows.insert(row) {
            continue;
        }
        let y = row as f64 * gap + cfg.top_padding - BAND_OFFSET;
        let bw = w - cfg.right_padding * BAND_RIGHT_TRIM;
        bounds.point(0.0, y);
        bounds.point(bw, y + gap);
        bands.push(Band { y, w: bw, slot: slot(names[t]) });
    }

    // excluded days
    let excludes = match domain {
        Some(_) => exclude_ranges(doc, plan, cfg, &scale, h, plot_w, &mut bounds, steps, notes)?,
        None => Vec::new(),
    };

    // bars and labels
    let bars = if domain.is_some() { bars_of(doc, plan, cfg, tm, &by_start, &row_of, &names, &scale, w, h, gap, plain.len(), &slot, &mut bounds) } else { Vec::new() };

    // axes
    let (ticks, bottom, top) = match domain {
        Some((a, b)) => axes(doc, cfg, tm, a, b, &scale, h, &mut bounds, notes),
        None => (Vec::new(), Axis { y1: h - AXIS_BOTTOM_GAP, y2: h - AXIS_BOTTOM_GAP, label_y: h - AXIS_BOTTOM_GAP + TICK_PADDING + TICK_FONT }, None),
    };

    // today
    let marker = doc.today_marker.as_str();
    let mut today = None;
    if let Some((a, b)) = domain {
        if marker != "off" && now >= a.min(b) && now <= a.max(b) {
            let x = scale(now) + lp;
            let (y1, y2) = (cfg.title_top_margin, h - cfg.title_top_margin);
            bounds.point(x, y1);
            bounds.point(x, y2);
            today = Some((x, y1, y2, marker.to_string()));
        }
    }

    // the title
    let mut title = None;
    if let Some(raw) = &doc.title {
        if !raw.trim().is_empty() {
            let label = measure(tm, raw, TITLE_FONT, false, false, cfg.markdown);
            let y = cfg.title_top_margin - (label.lines.len().max(1) as f64 - 1.0) * label.line_height;
            bounds.text(w / 2.0, y, Anchor::Middle, &label);
            title = Some((w / 2.0, y, label));
        }
    }
    Ok(Chart { bounds, excludes, ticks, bottom, top, bands, bars, sections, today, title, plot_left: lp })
}

#[allow(clippy::too_many_arguments)]
fn exclude_ranges(doc: &Document, plan: &Schedule, cfg: &Cfg, scale: &dyn Fn(Ms) -> f64, h: f64, plot_w: f64, bounds: &mut Bounds, steps: &mut Steps, notes: &mut Vec<String>) -> Result<Vec<(f64, f64, f64, f64)>, String> {
    if doc.excludes.is_empty() && doc.includes.is_empty() {
        return Ok(Vec::new());
    }
    let (mut start, mut end): (Option<Ms>, Option<Ms>) = (None, None);
    for t in &plan.tasks {
        if let Some(a) = t.start {
            start = Some(start.map_or(a, |s| s.min(a)));
        }
        if let Some(b) = t.end {
            end = Some(end.map_or(b, |e| e.max(b)));
        }
    }
    let (Some(start), Some(end)) = (start, end) else { return Ok(Vec::new()) };
    if add(start, EXCLUDE_SPAN_MONTHS, Unit::Month).is_some_and(|x| x <= end) {
        notes.push("The chart spans more than 5 years, so excluded days are not drawn (they still push task ends out).".into());
        return Ok(Vec::new());
    }
    let includes: HashSet<&str> = doc.includes.iter().map(String::as_str).collect();
    let excludes: HashSet<&str> = doc.excludes.iter().map(String::as_str).collect();
    let date_rules = !includes.is_empty() || excludes.iter().any(|e| *e != "weekends" && !["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"].contains(e));
    let weekend = if doc.weekend == "friday" { 5 } else { 6 };
    let format = doc.date_format.trim_matches(crate::shared::yaml::is_js_space);
    let cost = sched::day_cost(&doc.date_format);
    let x = |t: Ms| scale(t) + cfg.left_padding;
    let y = cfg.grid_line_start_padding;
    let height = h - cfg.top_padding - cfg.grid_line_start_padding;
    let (plot_left, plot_right) = (cfg.left_padding, cfg.left_padding + plot_w);
    let mut out = Vec::new();
    let mut run: Option<(Ms, Ms)> = None;
    let mut d = start;
    while d <= end {
        steps.take(cost)?;
        if sched::is_excluded(d, format, &includes, &excludes, weekend, date_rules) {
            run = Some((run.map_or(d, |r| r.0), d));
        } else if let Some((a, b)) = run.take() {
            // v12 pushes a run only when a day after it is not excluded: a run open at the end is dropped
            let from = start_of_day(a);
            let to = start_of_day(b) + dates::DAY - 1;
            // clamped to the plot: v12 draws a run that starts before the first task outside its
            // viewBox, where it is clipped
            let left = x(from).max(plot_left);
            let right = x(to).min(plot_right);
            if right > left {
                bounds.rect(left, y, right - left, height);
                out.push((left, y, right - left, height));
            }
        }
        d = match dates::add_days(d, 1) {
            Some(n) => n,
            None => break,
        };
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn bars_of(doc: &Document, plan: &Schedule, cfg: &Cfg, tm: &Tm, by_start: &[usize], row_of: &HashMap<usize, usize>, names: &[&str], scale: &dyn Fn(Ms) -> f64, w: f64, _h: f64, gap: f64, plain_count: usize, slot: &dyn Fn(&str) -> usize, bounds: &mut Bounds) -> Vec<Bar> {
    let lp = cfg.left_padding;
    // clickable tasks: the latest task with each id written before the click
    let mut clickable: HashSet<usize> = HashSet::new();
    let mut links: HashMap<&str, &str> = HashMap::new();
    {
        // clicks and tasks are in source order, but the model keeps no offsets: a click names the
        // tasks written before it, which the parser recorded as the count of tasks at that point
        for (ci, click) in doc.clicks.iter().enumerate() {
            let upto = click_tasks(doc, ci);
            for id in &click.ids {
                let at = (0..upto).rev().find(|&t| doc.tasks[t].id == *id && doc.tasks[t].id != "__proto__");
                if let Some(at) = at {
                    clickable.insert(at);
                    if let Some(h) = &click.href {
                        links.insert(id.as_str(), h.as_str());
                    }
                }
            }
        }
    }
    let ordered: Vec<usize> = by_start.iter().copied().filter(|&i| plan.tasks[i].start.is_some() && plan.tasks[i].end.is_some()).collect();
    let mut out = Vec::new();
    for pass in 0..2 {
        for &t in &ordered {
            let vert = is_vert(&doc.tasks[t]);
            if vert != (pass == 1) {
                continue;
            }
            let task = &doc.tasks[t];
            let kind = if vert {
                BarKind::Vert
            } else if has(task, "milestone") {
                BarKind::Milestone
            } else {
                BarKind::Bar
            };
            let row = row_of.get(&t).copied();
            if kind != BarKind::Vert && row.is_none() {
                continue;
            }
            let row = row.unwrap_or(0) as f64;
            let st = &plan.tasks[t];
            let (start, end) = (scale(st.start.unwrap()), scale(st.end.unwrap()));
            let render_end = scale(st.render_end.or(st.end).unwrap());
            let milestone = has(task, "milestone");
            let is_click = clickable.contains(&t);
            // the rectangle
            let shift = 0.5 * (end - start) - 0.5 * cfg.bar_height;
            let x = if milestone { start + lp + shift } else { start + lp };
            let (rx, ry, rw, rh) = if kind == BarKind::Vert {
                (x, cfg.grid_line_start_padding, if milestone { cfg.bar_height } else { VERT_WIDTH * cfg.bar_height }, plain_count as f64 * gap + VERT_OVERHANG * cfg.bar_height)
            } else {
                let y = row * gap + cfg.top_padding;
                if milestone { (x, y, cfg.bar_height, cfg.bar_height) } else { (start + lp, y, (render_end - start).max(0.0), cfg.bar_height) }
            };
            // the label
            let font = if kind == BarKind::Vert { VERT_FONT } else { cfg.font_size };
            let label = measure(tm, &task.text, font, is_click, false, cfg.markdown);
            let tw = label.width;
            let outside = |end_x: f64| if end_x + tw + LABEL_RIGHT_ROOM * lp > w { Side::Left } else { Side::Right };
            let class_end = if milestone {
                start + cfg.bar_height
            } else if kind == BarKind::Vert {
                end
            } else {
                render_end
            };
            let side = if tw > class_end - start { outside(class_end) } else { Side::Inside };
            let (lx, ly, anchor);
            if kind == BarKind::Vert {
                lx = start + lp;
                ly = cfg.grid_line_start_padding + plain_count as f64 * gap + VERT_LABEL_GAP;
                anchor = Anchor::Middle;
            } else {
                let (mut sx, mut ex) = (start, render_end);
                if milestone {
                    sx += 0.5 * (end - start) - 0.5 * cfg.bar_height;
                    ex = sx + cfg.bar_height;
                }
                let mut px = (ex - sx) / 2.0 + sx + lp;
                if tw > ex - sx {
                    px = if outside(ex) == Side::Left { sx + lp - LABEL_GAP } else { ex + lp + LABEL_GAP };
                }
                let lift = (label.lines.len().max(1) as f64 - 1.0) * label.line_height / 2.0;
                ly = row * gap + cfg.bar_height / 2.0 + (cfg.font_size / 2.0 - LABEL_BASELINE_LIFT) + cfg.top_padding - lift;
                lx = px;
                anchor = match side {
                    Side::Inside => Anchor::Middle,
                    Side::Right => Anchor::Start,
                    Side::Left => Anchor::End,
                };
            }
            // bounds: the rectangle as written, and (a milestone) as the CSS turns it
            bounds.rect(rx, ry, rw, rh);
            let mut pivot = None;
            if milestone {
                let prow = if kind == BarKind::Vert { -1.0 } else { row };
                let o = (start + lp + 0.5 * (end - start), prow * gap + cfg.top_padding + cfg.bar_height / 2.0);
                pivot = Some(o);
                let a = (MILESTONE_ROTATION / 180.0) * std::f64::consts::PI;
                for (px, py) in [(rx, ry), (rx + rw, ry), (rx, ry + rh), (rx + rw, ry + rh)] {
                    let (dx, dy) = (px - o.0, py - o.1);
                    bounds.point(o.0 + MILESTONE_SCALE * (dx * a.cos() - dy * a.sin()), o.1 + MILESTONE_SCALE * (dx * a.sin() + dy * a.cos()));
                }
            }
            bounds.text(lx, ly, anchor, &label);
            let href = if is_click { links.get(task.id.as_str()).map(|s| s.to_string()) } else { None };
            out.push(Bar {
                task: t,
                kind,
                milestone,
                x: rx,
                y: ry,
                w: rw,
                h: rh,
                active: has(task, "active"),
                done: has(task, "done"),
                crit: has(task, "crit"),
                clickable: is_click,
                href,
                slot: slot(names[t]),
                pivot,
                label,
                lx,
                ly,
                side,
                anchor,
            });
        }
    }
    out
}

/// the number of tasks written before click `ci`: set by the parser through `Document::clicks`
fn click_tasks(doc: &Document, ci: usize) -> usize {
    doc.clicks[ci].after_tasks
}

#[allow(clippy::too_many_arguments)]
fn axes(doc: &Document, cfg: &Cfg, tm: &Tm, start: Ms, end: Ms, scale: &dyn Fn(Ms) -> f64, h: f64, bounds: &mut Bounds, notes: &mut Vec<String>) -> (Vec<Tick>, Axis, Option<Axis>) {
    let weekday = doc.weekday.clone().or_else(|| cfg.weekday.clone()).unwrap_or_else(|| "sunday".into());
    let interval = doc.tick_interval.as_deref().filter(|s| !s.is_empty()).or(cfg.tick_interval.as_deref());
    let auto = || -> Vec<Ms> {
        if start > end { let mut v = axis::auto_ticks(end, start, TICK_COUNT); v.reverse(); v } else { axis::auto_ticks(start, end, TICK_COUNT) }
    };
    let mut times: Option<Vec<Ms>> = None;
    if let Some(iv) = interval {
        if let Some((every, unit)) = parse_interval(iv) {
            let estimate = if start > end { f64::INFINITY } else { ((end - start) as f64 / (axis::unit_ms(unit) * every as f64)).ceil() };
            if estimate <= MAX_TICKS {
                times = axis::interval_ticks(every, unit, &weekday, start, end, MAX_TICKS as usize);
            }
            if times.is_none() {
                if estimate.is_finite() {
                    notes.push(format!("tickInterval {every}{} would draw more than {MAX_TICKS} ticks (about {estimate}), so automatic ticks are drawn instead.", unit_name(unit)));
                } else {
                    notes.push(format!("tickInterval {every}{} is not used: the chart starts after it ends, so automatic ticks are drawn instead.", unit_name(unit)));
                }
            }
        }
    }
    let times = times.unwrap_or_else(auto);
    let format: String = if !doc.axis_format.is_empty() {
        doc.axis_format.clone()
    } else if doc.date_format == "D" {
        "%d".into()
    } else {
        cfg.axis_format.clone().unwrap_or_else(|| "%Y-%m-%d".into())
    };
    let mut ticks = Vec::with_capacity(times.len());
    for t in times {
        let label = axis::time_format(&format, t);
        ticks.push(Tick { x: scale(t) + cfg.left_padding, label });
    }
    let (ascent, lh) = (ASCENT * TICK_FONT, LINE_HEIGHT * TICK_FONT);
    let y = h - AXIS_BOTTOM_GAP;
    let grid = h - cfg.top_padding - cfg.grid_line_start_padding;
    let bottom = Axis { y1: y, y2: if ticks.is_empty() { y } else { y - grid }, label_y: y + TICK_PADDING + TICK_FONT };
    let mut top = None;
    if cfg.top_axis || doc.top_axis {
        let ty = cfg.top_padding;
        top = Some(Axis { y1: ty, y2: if ticks.is_empty() { ty } else { ty + grid }, label_y: ty - TICK_PADDING });
    }
    for ax in std::iter::once(&bottom).chain(top.iter()) {
        for t in &ticks {
            bounds.point(t.x, ax.y1);
            bounds.point(t.x, ax.y2);
            // the label layout trims the text and collapses its blanks before it measures
            let shown = t.label.trim_matches(crate::shared::yaml::is_js_space).split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
            let tw = tm.width(&shown, TICK_FONT, false);
            bounds.rect(t.x - tw / 2.0, ax.label_y - ascent, tw, lh);
        }
    }
    (ticks, bottom, top)
}

fn parse_interval(s: &str) -> Option<(i64, TickUnit)> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || s.as_bytes()[0] == b'0' {
        return None;
    }
    let n: i64 = s[..digits].parse().ok()?;
    Some((n, TickUnit::parse(&s[digits..])?))
}

fn unit_name(u: TickUnit) -> &'static str {
    match u {
        TickUnit::Millisecond => "millisecond",
        TickUnit::Second => "second",
        TickUnit::Minute => "minute",
        TickUnit::Hour => "hour",
        TickUnit::Day => "day",
        TickUnit::Week => "week",
        TickUnit::Month => "month",
        TickUnit::Year => "year",
    }
}

struct Paint {
    bg: String,
    text: String,
    grid: String,
    exclude: String,
    band: [String; 2],
    task: (String, String),
    active: (String, String),
    done: (String, String),
    crit: (String, String),
    vert: String,
    today: String,
}

fn paint(look: &Look) -> Paint {
    let (bg, text) = (look.bg.clone(), look.text.clone());
    let lighter = if look.dark { mix(&look.node_fill, &text, 0.6) } else { mix(&look.node_fill, "#ffffff", 0.45) };
    let outline = readable(&look.node_stroke, &bg, 3.0);
    let done_fill = mix(&text, &bg, 0.22);
    let done_stroke = mix(&text, &bg, 0.5);
    let (crit_fill, crit_stroke) = if look.dark { ("#b42318", "#ff8f87") } else { ("#d92d20", "#ff8888") };
    Paint {
        grid: mix(&text, &bg, 0.2),
        exclude: mix(&text, &bg, 0.07),
        band: [mix(&look.node_stroke, &bg, 0.5), bg.clone()],
        task: (look.node_fill.clone(), outline.clone()),
        active: (lighter, outline),
        done: (done_fill, done_stroke),
        crit: (crit_fill.into(), crit_stroke.into()),
        vert: readable(&look.node_stroke, &bg, 4.5),
        today: readable("#e5484d", &bg, 3.0),
        bg,
        text,
    }
}

impl Paint {
    /// the fill and stroke of a bar by v12's precedence: `active` before `done`, either with `crit`
    fn bar(&self, b: &Bar) -> (&str, &str) {
        let (fill, stroke) = if b.active {
            (&self.active.0, if b.crit { &self.crit.1 } else { &self.active.1 })
        } else if b.done {
            (&self.done.0, if b.crit { &self.crit.1 } else { &self.done.1 })
        } else if b.crit {
            (&self.crit.0, &self.crit.1)
        } else {
            (&self.task.0, &self.task.1)
        };
        (fill, stroke)
    }
}

fn num(o: &mut String, v: f64) {
    if !v.is_finite() {
        o.push('0');
        return;
    }
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() && r.abs() < 1e15 {
        let _ = write!(o, "{}", r as i64);
    } else {
        let s = format!("{r:.3}");
        o.push_str(s.trim_end_matches('0').trim_end_matches('.'));
    }
}

fn esc(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 32 && c != '\t' && c != '\n' => {}
            c => out.push(c),
        }
    }
}

fn attr(o: &mut String, name: &str, v: f64) {
    let _ = write!(o, " {name}=\"");
    num(o, v);
    o.push('"');
}

/// a label's lines drawn as one `<text>`: a single run of one line is its text, anything else
/// `<tspan>`s (the first run of each line at `x` and its baseline, the lines `dy` apart)
fn text_el(o: &mut String, lines: &[Vec<Run>], x: f64, y: f64, dy: f64, size: f64, extra: &str) {
    o.push_str("<text");
    let simple = lines.len() == 1 && lines[0].len() == 1 && lines[0][0].style == 0;
    if simple {
        attr(o, "x", x);
        attr(o, "y", y);
    }
    o.push_str(extra);
    if !simple {
        o.push_str(" xml:space=\"preserve\"");
    }
    o.push('>');
    if simple {
        esc(&lines[0][0].text, o);
    } else {
        for (li, line) in lines.iter().enumerate() {
            let mut shift = 0.0;
            if line.is_empty() {
                o.push_str("<tspan");
                attr(o, "x", x);
                attr(o, "y", y + li as f64 * dy);
                o.push_str("> </tspan>");
            }
            for (ri, r) in line.iter().enumerate() {
                o.push_str("<tspan");
                if ri == 0 {
                    attr(o, "x", x);
                    attr(o, "y", y + li as f64 * dy);
                }
                let want = if r.style & SUP_BIT != 0 {
                    -0.4
                } else if r.style & SUB_BIT != 0 {
                    0.3
                } else {
                    0.0
                };
                if want != shift && ri > 0 {
                    attr(o, "dy", (want - shift) * size);
                }
                shift = want;
                if r.style & (SUB_BIT | SUP_BIT) != 0 {
                    attr(o, "font-size", size / SMALLER);
                }
                if r.style & BOLD_BIT != 0 {
                    o.push_str(" font-weight=\"bold\"");
                }
                if r.style & ITALIC_BIT != 0 {
                    o.push_str(" font-style=\"italic\"");
                }
                match (r.style & UNDER_BIT != 0, r.style & STRIKE_BIT != 0) {
                    (true, true) => o.push_str(" text-decoration=\"underline line-through\""),
                    (true, false) => o.push_str(" text-decoration=\"underline\""),
                    (false, true) => o.push_str(" text-decoration=\"line-through\""),
                    _ => {}
                }
                o.push('>');
                esc(&r.text, o);
                o.push_str("</tspan>");
            }
        }
    }
    o.push_str("</text>");
}

fn is_ctrl(c: char) -> bool {
    matches!(c as u32, 0..=0x1f | 0x7f..=0x9f | 0x2000..=0x200d | 0xfeff | 0xfffe | 0xffff)
}

/// one round of what could hide a scheme: numeric and a few named character references (and with
/// `mermaid` the `#colon;` / `#58;` forms), control characters, written `\n`, `\t`, `\r`
fn decode_once(text: &str, mermaid: bool) -> String {
    let named = |n: &str| -> Option<&'static str> {
        Some(match n {
            "colon" => ":",
            "Tab" => "\t",
            "NewLine" => "\n",
            "sol" => "/",
            "bsol" => "\\",
            "period" => ".",
            "num" => "#",
            "quest" => "?",
            "percnt" => "%",
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" => "'",
            "nbsp" => " ",
            _ => return None,
        })
    };
    let mut out = String::with_capacity(text.len());
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = text[i..].chars().next().unwrap();
        let amp = c == '&';
        if amp || (mermaid && c == '#') {
            let rest = &text[i + 1..];
            let (numeric, body) = if amp {
                match rest.strip_prefix('#') {
                    Some(r) => (true, r),
                    None => (false, rest),
                }
            } else {
                (rest.starts_with(|d: char| d.is_ascii_digit()), rest)
            };
            if numeric {
                let (radix, digits) = match body.strip_prefix(['x', 'X']).filter(|_| amp) {
                    Some(h) => (16, h),
                    None => (10, body),
                };
                let n = digits.chars().take_while(|d| d.is_digit(radix)).count().min(if radix == 16 { 8 } else { 10 });
                if n > 0 {
                    let v = u32::from_str_radix(&digits[..n], radix).unwrap_or(0);
                    let used = (rest.len() - digits.len()) + n + usize::from(digits[n..].starts_with(';') && (amp || true));
                    if (amp || digits[n..].starts_with(';')) && (amp || used > 0) {
                        if let Some(ch) = char::from_u32(v).filter(|_| v > 0) {
                            out.push(ch);
                        }
                        i += 1 + used;
                        continue;
                    }
                }
            } else {
                let n = body.chars().take_while(char::is_ascii_alphabetic).count();
                if (2..=8).contains(&n) && body[n..].starts_with(';') {
                    if let Some(r) = named(&body[..n]) {
                        out.push_str(r);
                        i += 1 + n + 1;
                        continue;
                    }
                }
            }
        }
        out.push(c);
        i += c.len_utf8();
    }
    let out: String = out.chars().filter(|c| !is_ctrl(*c)).collect();
    out.replace("\\n", "").replace("\\t", "").replace("\\r", "").replace("%5c", "").replace("%5C", "")
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn unwrap_url(url: &str, deep: bool) -> Option<String> {
    let first = if deep { percent_decode(url) } else { url.to_string() };
    let mut out: String = first.chars().filter(|c| !is_ctrl(*c)).collect::<String>().trim().to_string();
    for _ in 0..32 {
        let mut next = decode_once(&out, deep).trim().to_string();
        if deep {
            next = percent_decode(&next);
        }
        if next == out {
            return Some(out);
        }
        out = next;
    }
    None
}

fn url_allowed(url: &str) -> bool {
    let b = url.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'\\' | b'/') && matches!(b[1], b'\\' | b'/') || url.contains(['<', '>']) {
        return false;
    }
    let n = url.bytes().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'.' | b'-')).count();
    if n == 0 || !url.as_bytes()[0].is_ascii_alphabetic() || url.as_bytes().get(n) != Some(&b':') {
        return true;
    }
    matches!(url[..n].to_ascii_lowercase().as_str(), "http" | "https" | "mailto")
}

/// whether Mermaid's strict security level (`checkUrl`) lets a link through: `http`, `https`,
/// `mailto` or a relative one, whatever hides the scheme (entities, controls, percent escapes)
fn safe_url(u: &str) -> bool {
    match (unwrap_url(u, false), unwrap_url(u, true)) {
        (Some(kept), Some(decoded)) => !kept.is_empty() && url_allowed(&kept) && url_allowed(&decoded),
        _ => false,
    }
}

/// the style a `todayMarker` gives the line: `prop:value` pairs split on `,`
fn today_style(marker: &str, notes: &mut Vec<String>) -> String {
    let mut out = String::new();
    for pair in marker.split(',') {
        let Some((k, v)) = pair.split_once(':') else {
            if !pair.trim().is_empty() {
                notes.push(format!("todayMarker `{}` is not a `property:value` pair, so it is ignored", pair.trim()));
            }
            continue;
        };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        let ok_prop = matches!(k.as_str(), "stroke" | "stroke-width" | "stroke-dasharray" | "stroke-opacity" | "opacity" | "stroke-linecap");
        let ok_value = !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '#' | '.' | ' ' | '%' | '(' | ')' | '-'));
        if ok_prop && ok_value {
            let _ = write!(out, " {k}=\"{v}\"");
        } else {
            notes.push(format!("todayMarker `{}` is not a style eel draws, so it is ignored", pair.trim()));
        }
    }
    out
}

fn write_svg(doc: &Document, c: &Chart, look: &Look, p: &Paint, cfg: &Cfg, notes: &mut Vec<String>) -> String {
    let (bx, by) = c.bounds.min;
    // the viewBox's width and height are rounded up to whole pixels, at least 1
    let (bw, bh) = ((c.bounds.max.0 - bx).ceil().max(1.0), (c.bounds.max.1 - by).ceil().max(1.0));
    let mut o = String::with_capacity(2048 + c.bars.len() * 520 + c.ticks.len() * 220 + c.bands.len() * 140);
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"");
    num(&mut o, bx);
    o.push(' ');
    num(&mut o, by);
    o.push(' ');
    num(&mut o, bw);
    o.push(' ');
    num(&mut o, bh);
    o.push('"');
    attr(&mut o, "width", bw);
    attr(&mut o, "height", bh);
    let _ = write!(o, " font-family=\"{}\" font-size=\"14\" role=\"img\" aria-roledescription=\"gantt\">", look.font);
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
    attr(&mut o, "x", bx);
    attr(&mut o, "y", by);
    attr(&mut o, "width", bw);
    attr(&mut o, "height", bh);
    let _ = write!(o, " fill=\"{}\"/>", p.bg);

    // excluded days
    if !c.excludes.is_empty() {
        o.push_str("<g>");
        for &(x, y, w, h) in &c.excludes {
            o.push_str("<rect class=\"exclude-range\"");
            attr(&mut o, "x", x);
            attr(&mut o, "y", y);
            attr(&mut o, "width", w);
            attr(&mut o, "height", h);
            let _ = write!(o, " fill=\"{}\"/>", p.exclude);
        }
        o.push_str("</g>");
    }

    // axes
    let axis = |o: &mut String, ax: &Axis| {
        if c.ticks.is_empty() {
            return;
        }
        o.push_str("<g class=\"grid\">");
        for t in &c.ticks {
            o.push_str("<g class=\"tick\" opacity=\"0.8\"><line");
            attr(o, "x1", t.x);
            attr(o, "y1", ax.y1);
            attr(o, "x2", t.x);
            attr(o, "y2", ax.y2);
            let _ = write!(o, " stroke=\"{}\"/><text", p.grid);
            attr(o, "x", t.x);
            attr(o, "y", ax.label_y);
            let _ = write!(o, " fill=\"{}\" font-size=\"10\" text-anchor=\"middle\">", p.text);
            esc(&t.label, o);
            o.push_str("</text></g>");
        }
        o.push_str("</g>");
    };
    axis(&mut o, &c.bottom);
    if let Some(t) = &c.top {
        axis(&mut o, t);
    }

    // row bands
    if !c.bands.is_empty() {
        o.push_str("<g>");
        for b in &c.bands {
            let _ = write!(o, "<rect class=\"section section{}\" x=\"0\"", b.slot);
            attr(&mut o, "y", b.y);
            attr(&mut o, "width", b.w);
            attr(&mut o, "height", cfg.bar_height + cfg.bar_gap);
            let _ = write!(o, " fill=\"{}\" stroke=\"none\" opacity=\"0.2\"/>", p.band[b.slot % 2]);
        }
        o.push_str("</g>");
    }

    // bars and labels; a linked task's pair in an <a>
    if !c.bars.is_empty() {
        o.push_str("<g>");
        let linked = |b: &Bar| b.href.as_deref().is_some_and(safe_url);
        for (pass, want) in [(0, false), (1, false), (2, true)] {
            for b in c.bars.iter().filter(|b| linked(b) == want) {
                if want {
                    o.push_str("<a href=\"");
                    esc(&unwrap_url(b.href.as_deref().unwrap_or(""), false).unwrap_or_default(), &mut o);
                    o.push_str("\">");
                }
                if pass != 1 {
                    bar_rect(&mut o, doc, b, p, look);
                }
                if pass != 0 {
                    bar_label(&mut o, doc, b, p, look, cfg);
                }
                if want {
                    o.push_str("</a>");
                }
            }
        }
        o.push_str("</g>");
    }

    // section titles
    if !c.sections.is_empty() {
        o.push_str("<g>");
        for s in &c.sections {
            if s.label.lines.is_empty() {
                continue;
            }
            let n = s.label.lines.len() as f64;
            // each line centred on its own baseline, a line height apart
            let pitch = s.line_height;
            let y = s.y - (n * pitch) / 2.0 + (pitch / 2.0 + s.label.baseline - s.label.line_height / 2.0);
            let extra = format!(" class=\"sectionTitle sectionTitle{}\" fill=\"{}\" font-size=\"{}\" text-anchor=\"start\"", s.slot, p.text, num_s(cfg.section_font_size));
            text_el(&mut o, &s.label.lines, SECTION_X, y, pitch, cfg.section_font_size, &extra);
        }
        o.push_str("</g>");
    }

    // today
    if let Some((x, y1, y2, marker)) = &c.today {
        let style = if marker.is_empty() { String::new() } else { today_style(marker, notes) };
        o.push_str("<g class=\"today\"><line class=\"today\"");
        attr(&mut o, "x1", *x);
        attr(&mut o, "y1", *y1);
        attr(&mut o, "x2", *x);
        attr(&mut o, "y2", *y2);
        let has = |k: &str| style.contains(&format!(" {k}=\""));
        let _ = write!(o, " fill=\"none\"");
        if !has("stroke") {
            let _ = write!(o, " stroke=\"{}\"", p.today);
        }
        if !has("stroke-width") {
            o.push_str(" stroke-width=\"2\"");
        }
        o.push_str(&style);
        o.push_str("/></g>");
    }

    // title
    if let Some((x, y, l)) = &c.title {
        let extra = format!(" class=\"titleText\" fill=\"{}\" font-size=\"18\" text-anchor=\"middle\"", p.text);
        // a title of several lines grows upward, its last line where a one-line title sits
        text_el(&mut o, &l.lines, *x, *y, l.line_height, TITLE_FONT, &extra);
    }
    o.push_str("</svg>");
    let _ = c.plot_left;
    o
}

fn num_s(v: f64) -> String {
    let mut s = String::new();
    num(&mut s, v);
    s
}

fn bar_rect(o: &mut String, doc: &Document, b: &Bar, p: &Paint, _look: &Look) {
    let (fill, stroke) = if b.kind == BarKind::Vert { (p.vert.as_str(), p.vert.as_str()) } else { p.bar(b) };
    let state = if b.active {
        if b.crit { "activeCrit" } else { "active" }
    } else if b.done {
        if b.crit { "doneCrit" } else { "done" }
    } else if b.crit {
        "crit"
    } else {
        "task"
    };
    let _ = write!(
        o,
        "<rect class=\"task{}{} {state}{}{}\" data-id=\"",
        if b.kind == BarKind::Vert { " vert" } else { "" },
        if b.milestone { " milestone" } else { "" },
        b.slot,
        if b.clickable { " clickable" } else { "" }
    );
    esc(&doc.tasks[b.task].id, o);
    o.push('"');
    attr(o, "x", b.x);
    attr(o, "y", b.y);
    attr(o, "width", b.w);
    attr(o, "height", b.h);
    let _ = write!(o, " rx=\"3\" ry=\"3\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"2\"");
    if let Some((px, py)) = b.pivot {
        let _ = write!(o, " transform=\"rotate({MILESTONE_ROTATION},");
        num(o, px);
        o.push(',');
        num(o, py);
        o.push_str(") translate(");
        num(o, px);
        o.push(',');
        num(o, py);
        let _ = write!(o, ") scale({MILESTONE_SCALE},{MILESTONE_SCALE}) translate(");
        num(o, -px);
        o.push(',');
        num(o, -py);
        o.push_str(")\"");
    }
    if b.clickable {
        o.push_str(" cursor=\"pointer\"");
    }
    o.push_str("/>");
}

fn bar_label(o: &mut String, doc: &Document, b: &Bar, p: &Paint, look: &Look, cfg: &Cfg) {
    if b.label.lines.is_empty() {
        return;
    }
    let (fill, _) = p.bar(b);
    let colour = if b.kind == BarKind::Vert {
        p.vert.clone()
    } else if b.side != Side::Inside {
        look.text.clone()
    } else {
        let want = if b.crit || b.active || b.done || b.milestone { look.on(fill) } else { look.node_text.clone() };
        if contrast(&want, fill) >= 4.5 { want } else { look.on(fill) }
    };
    let size = if b.kind == BarKind::Vert { VERT_FONT } else { cfg.font_size };
    let side = match b.side {
        Side::Inside => "taskText",
        Side::Right => "taskTextOutsideRight taskText",
        Side::Left => "taskTextOutsideLeft taskText",
    };
    let side = side.split(' ').rev().collect::<Vec<_>>().join(" ");
    let class = if b.kind == BarKind::Vert { format!("{side} vertText") } else { side };
    let mut id = String::new();
    esc(&doc.tasks[b.task].id, &mut id);
    let mut extra = format!(" class=\"{class}\" data-id=\"{id}\" fill=\"{colour}\" font-size=\"{}\" text-anchor=\"{}\"", num_s(size), b.anchor.name());
    if b.clickable {
        extra.push_str(" font-weight=\"bold\" cursor=\"pointer\"");
    }
    if b.milestone {
        extra.push_str(" font-style=\"italic\"");
    }
    // a label of runs or lines is a left-aligned block: text-anchor start, its end at `lx` when it goes left
    let simple = b.label.lines.len() == 1 && b.label.lines[0].len() == 1 && b.label.lines[0][0].style == 0;
    let (mut lx, mut extra) = (b.lx, extra);
    if !simple && b.anchor == Anchor::End {
        lx -= b.label.width;
        extra = extra.replace("text-anchor=\"end\"", "text-anchor=\"start\"");
    }
    text_el(o, &b.label.lines, lx, b.ly, b.label.line_height, size, &extra);
}

fn now_ms() -> Ms {
    crate::clock::unix_millis()
}

/// Draw a gantt chart as SVG, with the clock for `now` (the today line, and dates the text gives
/// without a year).
pub fn render(src: &str, theme: &str, fast: bool) -> Result<Rendered, String> {
    render_at(src, theme, fast, now_ms())
}

/// [`render`] at a fixed instant, in milliseconds since the epoch.
pub fn render_at(src: &str, theme: &str, _fast: bool, now: Ms) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let mut notes = Vec::new();
    let look = match Look::resolve(Some(theme), Some(src), "paper") {
        Ok(l) => l,
        Err(e) if e.contains("themeVariables") => {
            notes.push(format!("{e}; the theme's own colours are used"));
            Look::resolve(Some(theme), None, "paper")?
        }
        Err(e) => return Err(e),
    };
    let doc = parse_with(src, &Limits::NONE)?;
    let cfg = config(src, &mut notes);
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics);
    let mut steps = Steps::new();
    let plan = sched::schedule(&doc, now, &mut steps)?;
    warnings(&doc, &plan, &mut notes);
    for c in &doc.clicks {
        if c.call.is_some() {
            notes.push("`click … call` is ignored: eel draws a static chart.".into());
            break;
        }
    }
    let t1 = t0.elapsed();
    let chart = layout(&doc, &plan, &cfg, &tm, &mut steps, now, &mut notes)?;
    let t2 = t0.elapsed();
    let p = paint(&look);
    let svg = write_svg(&doc, &chart, &look, &p, &cfg, &mut notes);
    let t3 = t0.elapsed();
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    Ok(Rendered { svg, notes, phases: (ms(t1), ms(t2 - t1), ms(t3 - t2)) })
}

fn warnings(doc: &Document, plan: &Schedule, notes: &mut Vec<String>) {
    let quoted = |l: &[String]| l.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(", ");
    let unknown: Vec<String> = plan.unknown_ids.iter().filter(|i| i.as_str() != "__proto__").cloned().collect();
    if !unknown.is_empty() {
        notes.push(format!("No task has the id {} (named by \"after\" or \"until\"): the task starts or ends at midnight today.", quoted(&unknown)));
    }
    // a click names the latest task with the id written before it
    let mut missing: Vec<String> = Vec::new();
    for (ci, click) in doc.clicks.iter().enumerate() {
        let upto = doc.clicks[ci].after_tasks;
        for id in &click.ids {
            if !(0..upto).any(|t| doc.tasks[t].id == *id) && !missing.contains(id) {
                missing.push(id.clone());
            }
        }
    }
    if !missing.is_empty() {
        notes.push(format!("No task written before the click has the id {}: the click does nothing.", quoted(&missing)));
    }
    if !plan.bad_durations.is_empty() {
        notes.push(format!("{}: neither a date in the dateFormat nor a duration such as \"3d\", so the task gets no duration.", quoted(&plan.bad_durations)));
    }
    if !plan.unresolved_ids.is_empty() {
        notes.push(format!("No dates could be worked out for task(s) {}: check their \"after\" and \"until\" ids for tasks that wait for each other.", quoted(&plan.unresolved_ids)));
    }
}
