//! treeView end to end: model -> rows -> SVG. Follows what Mermaid 13 draws (its custom layout:
//! `packages/diagram-treeview/src/layout`): v12's virtual root row `/` first, then every node in
//! preorder, each row `label + 2 x paddingY` high and indented `depth x (rowIndent + paddingX)`;
//! a branch from the parent's stem into each row and a stem down from each parent to its last
//! child; descriptions in a column to the right, `:::highlight` rows on a translucent box.
//!
//! Left out: Mermaid's ASCII output, and icons from icon packs (an `icon(pack:name)` draws
//! Mermaid's blue `?` square, as Mermaid does with no icons extension).

use std::collections::HashMap;
use std::fmt::Write;

use serde_json::Value;

use super::model::{Document, Node};
use crate::look::{Look, mix, readable};
use crate::shared::yaml::{js_number, js_truthy};
use crate::text::Metrics;

const FONT: f32 = 16.0;
/// Arimo's ascent + descent: the height of one line of text
const LINE_H: f32 = FONT * 1.1172;
/// where a baseline sits under the centre of a line (`dominant-baseline: middle`)
const MID: f32 = FONT * 0.26;
const BOLD: f32 = 1.045;
const ICON: f32 = 14.0;
const ICON_GAP: f32 = 4.0;
const DESC_GAP: f32 = 16.0;
const MARGIN: f32 = 8.0;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

/// the `treeView` config section
struct Options {
    row_indent: f32,
    padding_x: f32,
    padding_y: f32,
    line: f32,
    show_icons: bool,
    pack: String,
    filename_icons: HashMap<String, String>,
    extension_icons: HashMap<String, String>,
}

impl Options {
    fn of(src: Option<&str>) -> Options {
        let mut o = Options { row_indent: 10.0, padding_x: 5.0, padding_y: 5.0, line: 1.0, show_icons: false, pack: String::new(), filename_icons: HashMap::new(), extension_icons: HashMap::new() };
        let Some(src) = src else { return o };
        if !src.contains("treeView") && !src.contains("config") {
            return o;
        }
        for c in crate::flowchart::configs(src) {
            let Some(sec) = c.get("treeView").and_then(|s| s.as_object()) else { continue };
            let len = |k: &str, into: &mut f32| {
                if let Some(v) = sec.get(k).and_then(js_number) {
                    if v.is_finite() && v >= 0.0 {
                        // a length beyond what any picture needs would only overflow
                        *into = v.min(10_000.0) as f32;
                    }
                }
            };
            len("rowIndent", &mut o.row_indent);
            len("paddingX", &mut o.padding_x);
            len("paddingY", &mut o.padding_y);
            len("lineThickness", &mut o.line);
            if let Some(v) = sec.get("showIcons") {
                o.show_icons = js_truthy(v);
            }
            if let Some(Value::String(s)) = sec.get("defaultIconPack") {
                o.pack = s.clone();
            }
            for (k, into) in [("filenameIcons", &mut o.filename_icons), ("extensionIcons", &mut o.extension_icons)] {
                if let Some(Value::Object(m)) = sec.get(k) {
                    *into = m.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect();
                }
            }
        }
        o
    }

    /// the icon a node draws (`pack:name`), or None
    fn icon(&self, name: &str, directory: bool, icon: Option<&str>) -> Option<String> {
        let qualify = |i: &str| -> String {
            if i.contains(':') {
                i.to_string()
            } else if i == "file" || i == "folder" || self.pack.is_empty() {
                format!("mermaid-treeview:{i}")
            } else {
                format!("{}:{i}", self.pack)
            }
        };
        match icon {
            Some("none") => return None,
            Some(i) => return Some(qualify(i)),
            None => {}
        }
        if !self.show_icons {
            return None;
        }
        if !directory {
            let by_name = self.filename_icons.get(name).filter(|s| !s.is_empty());
            let found = by_name.cloned().or_else(|| {
                let dot = name.rfind('.').filter(|&d| d > 0)?;
                let ext = name[dot..].to_lowercase();
                self.extension_icons.get(&ext).or_else(|| self.extension_icons.get(&ext[1..])).filter(|s| !s.is_empty()).cloned()
            });
            match found.as_deref() {
                Some("none") => return None,
                Some(i) => return Some(qualify(i)),
                None => {}
            }
        }
        Some(format!("mermaid-treeview:{}", if directory { "folder" } else { "file" }))
    }
}

struct Row<'a> {
    node: Option<&'a Node>,
    depth: usize,
    directory: bool,
    /// the label as drawn, one entry per line
    lines: Vec<String>,
    /// widest line
    lw: f32,
    lh: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    icon: Option<String>,
    parent: usize,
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
            *a = m.width((i as u8 as char).encode_utf8(&mut b), FONT);
        }
        Tm { asc, m }
    }
    fn w(&self, s: &str) -> f32 {
        let mut t = 0.0;
        for c in s.chars() {
            if (c as u32) < 128 {
                t += self.asc[c as usize];
            } else {
                let mut b = [0u8; 4];
                t += self.m.width(c.encode_utf8(&mut b), FONT);
            }
        }
        t
    }
}

/// a name as lines of plain text: tags go, `<br>` breaks a line, entities decode; a markdown
/// string loses its marks
fn label_lines(name: &str, markdown: bool) -> Vec<String> {
    use crate::flowchart::LabelType;
    let simple = !name.contains(['<', '&', '\n', '\\']) && !(markdown && name.contains(['*', '_', '`']));
    let text = if simple {
        name.to_string()
    } else if markdown {
        crate::flow::plain_label(&name[1..name.len() - 1], LabelType::Markdown)
    } else {
        crate::flow::plain_label(name, LabelType::Text)
    };
    text.split('\n').map(|l| l.to_string()).collect()
}

/// Draw a Mermaid `treeView-beta` diagram as SVG. `fast` has no effect: the layout is linear.
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let doc = super::parse_with(src, &super::Limits::NONE)?;
    let t1 = t0.elapsed();
    let mut r = draw(&doc, Some(src), theme)?;
    r.phases.0 = t1.as_secs_f64() * 1000.0;
    Ok(r)
}

/// Draw a parsed [`Document`] with the default `treeView` options.
pub fn render_document(doc: &Document, theme: &str, _fast: bool) -> Result<Rendered, String> {
    draw(doc, None, theme)
}

fn draw(doc: &Document, src: Option<&str>, theme: &str) -> Result<Rendered, String> {
    let t1 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), src, "paper")?;
    let opt = Options::of(src);
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics);
    let mut notes = Vec::new();

    // rows in preorder, the root row `/` first
    let mut rows: Vec<Row> = Vec::new();
    let mut stack: Vec<(Option<&Node>, usize)> = vec![(None, usize::MAX)];
    let mut top = 0.0f32;
    while let Some((node, parent)) = stack.pop() {
        let (lines, directory, depth) = match node {
            None => (vec!["/".to_string()], true, 0),
            Some(n) => (label_lines(&n.name, n.markdown), n.directory, rows[parent].depth + 1),
        };
        let x = depth as f32 * (opt.row_indent + opt.padding_x);
        let icon = match node {
            Some(n) => opt.icon(&n.name, n.directory, n.icon.as_deref()),
            None => opt.icon("/", true, None),
        };
        let slot = if icon.is_some() { ICON + ICON_GAP } else { 0.0 };
        let empty = lines.len() == 1 && lines[0].is_empty();
        let lw = lines.iter().map(|l| tm.w(l)).fold(0.0, f32::max) * if directory { BOLD } else { 1.0 };
        let lh = if empty { 0.0 } else { LINE_H * lines.len() as f32 };
        let h = lh + 2.0 * opt.padding_y;
        let index = rows.len();
        rows.push(Row { node, depth, directory, lines, lw, lh, x, y: top, w: lw + 2.0 * opt.padding_x + slot, h, icon, parent });
        top += h;
        let children = match node {
            Some(n) => &n.children,
            None => &doc.roots,
        };
        for c in children.iter().rev() {
            stack.push((Some(c), index));
        }
    }
    let n = rows.len();
    let mut width = rows.iter().map(|r| r.x + r.w).fold(0.0, f32::max);
    let height = rows[n - 1].y + rows[n - 1].h;

    // description column
    let has_desc = rows.iter().any(|r| r.node.is_some_and(|n| n.description.is_some()));
    let mut desc_x = 0.0;
    if has_desc {
        let right = rows.iter().map(|r| r.label_x(&opt) + r.lw).fold(f32::MIN, f32::max);
        desc_x = right + DESC_GAP;
        for r in &rows {
            if let Some(d) = r.node.and_then(|n| n.description.as_deref()) {
                width = width.max(desc_x + tm.w(&label_lines(d, false).join(" ")) + opt.padding_x);
            }
        }
    }
    // highlight boxes: each ends 8 px past the width so far, which the box then widens
    let mut hl: Vec<(usize, f32)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        if r.node.is_some_and(|n| n.css_class.as_deref() == Some("highlight")) {
            let w = width - r.x + 8.0;
            hl.push((i, w));
            width = width.max(r.x + w + 2.0);
        }
    }
    // connectors
    let mut last_child = vec![usize::MAX; n];
    for (i, r) in rows.iter().enumerate().skip(1) {
        last_child[r.parent] = i;
    }
    let t = opt.line;
    // the extent of everything drawn
    let (mut x0, mut y0, mut x1, mut y1) = (-t / 2.0, 0.0f32, width, height);
    for r in &rows {
        x1 = x1.max(r.label_x(&opt) + r.lw);
        if r.icon.is_some() {
            x1 = x1.max(r.x + opt.padding_x + ICON);
        }
    }
    for &(i, w) in &hl {
        x1 = x1.max(rows[i].x + w + 0.5);
    }
    // the strokes reach half their width past the lines' ends and sides
    x0 = x0.min(0.0 - t / 2.0);
    y0 = y0.min(0.0 - t / 2.0);
    x1 += t / 2.0;
    y1 = y1.max(height) + t / 2.0;
    let (vx, vy, vw, vh) = (x0 - MARGIN, y0 - MARGIN, x1 - x0 + 2.0 * MARGIN, y1 - y0 + 2.0 * MARGIN);
    let phase_layout = t1.elapsed().as_secs_f64() * 1000.0;

    let dir_ink = readable(&look.series(0), &look.bg, 4.5);
    let line_ink = readable(&mix(&look.line, &look.bg, 0.7), &look.bg, 2.2);
    let icon_ink = readable(&mix(&look.text, &look.bg, 0.65), &look.bg, 3.0);
    let desc_ink = readable("#6a9955", &look.bg, 3.2);
    let t2 = crate::clock::Instant::now();
    let mut o = String::with_capacity(512 + n * 220);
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
    let _ = write!(o, "\" font-family=\"{}\" font-size=\"16\">", look.font.replace('"', "'"));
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
    num(&mut o, vx);
    o.push_str("\" y=\"");
    num(&mut o, vy);
    o.push_str("\" width=\"");
    num(&mut o, vw);
    o.push_str("\" height=\"");
    num(&mut o, vh);
    let _ = write!(o, "\" fill=\"{}\"/>", look.bg);
    // highlight boxes
    for &(i, w) in &hl {
        let r = &rows[i];
        o.push_str("<rect x=\"");
        num(&mut o, r.x);
        o.push_str("\" y=\"");
        num(&mut o, r.y + 1.0);
        o.push_str("\" width=\"");
        num(&mut o, w);
        o.push_str("\" height=\"");
        num(&mut o, (r.h - 2.0).max(0.0));
        o.push_str("\" rx=\"3\" fill=\"#ffc107\" fill-opacity=\".15\" stroke=\"#ffc107\" stroke-width=\"1\"/>");
    }
    // connectors: a branch into each row, a stem down from each parent
    let _ = write!(o, "<g stroke=\"{line_ink}\" stroke-width=\"");
    num(&mut o, t);
    o.push_str("\">");
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            let y = r.y + r.h / 2.0;
            line(&mut o, r.x - opt.row_indent, y, r.x, y);
        }
        let lc = last_child[i];
        if lc != usize::MAX {
            let x = r.x + opt.padding_x;
            line(&mut o, x, r.y + r.h, x, rows[lc].y + rows[lc].h / 2.0 + t / 2.0);
        }
    }
    o.push_str("</g>");
    // icons
    let mut unknown = false;
    let mut missing: Vec<&str> = Vec::new();
    for r in &rows {
        let Some(name) = &r.icon else { continue };
        let (gx, gy) = (r.x + opt.padding_x, r.y + opt.padding_y);
        match name.as_str() {
            "mermaid-treeview:folder" => {
                let _ = write!(o, "<path fill=\"{icon_ink}\" transform=\"translate({} {}) scale(.5833)\" d=\"{FOLDER}\"/>", f(gx), f(gy));
            }
            "mermaid-treeview:file" => {
                let _ = write!(o, "<path fill=\"{icon_ink}\" fill-rule=\"evenodd\" transform=\"translate({} {}) scale(.5833)\" d=\"{FILE}\"/>", f(gx), f(gy));
            }
            other => {
                unknown = true;
                if !missing.contains(&other) {
                    missing.push(other);
                }
                let s = ICON / 80.0;
                let _ = write!(o, "<g transform=\"translate({} {}) scale({s:.4})\"><rect width=\"80\" height=\"80\" fill=\"#087ebf\"/><text x=\"21.16\" y=\"64.67\" fill=\"#fff\" font-family=\"Arial, Arimo, sans-serif\" font-size=\"67.75\">?</text></g>", f(gx), f(gy));
            }
        }
    }
    if unknown {
        notes.push(format!("icons not drawn (no icon packs): {}; each shows as a `?` square, as in Mermaid with no icons extension", missing.join(", ")));
    }
    // labels and descriptions
    let _ = write!(o, "<g fill=\"{}\" xml:space=\"preserve\">", look.text);
    for r in &rows {
        let x = r.label_x(&opt);
        let cy = r.y + r.h / 2.0;
        let cls = r.node.and_then(|n| n.css_class.as_deref());
        for (k, l) in r.lines.iter().enumerate() {
            if l.is_empty() {
                continue;
            }
            let y = cy - r.lh / 2.0 + LINE_H * (k as f32 + 0.5) + MID;
            o.push_str("<text x=\"");
            num(&mut o, x);
            o.push_str("\" y=\"");
            num(&mut o, y);
            o.push('"');
            if r.directory {
                let _ = write!(o, " fill=\"{dir_ink}\" font-weight=\"bold\"");
            }
            if let Some(c) = cls.filter(|c| is_class_safe(c)) {
                let _ = write!(o, " class=\"{c}\"");
            }
            o.push('>');
            esc(l, &mut o);
            o.push_str("</text>");
        }
        if let Some(d) = r.node.and_then(|n| n.description.as_deref()) {
            o.push_str("<text x=\"");
            num(&mut o, desc_x);
            o.push_str("\" y=\"");
            num(&mut o, cy + MID);
            let _ = write!(o, "\" fill=\"{desc_ink}\" font-style=\"italic\">");
            esc(&label_lines(d, false).join(" "), &mut o);
            o.push_str("</text>");
        }
    }
    o.push_str("</g></svg>");
    let t3 = t2.elapsed();
    Ok(Rendered { svg: o, notes, phases: (0.0, phase_layout, t3.as_secs_f64() * 1000.0) })
}

impl Row<'_> {
    fn label_x(&self, opt: &Options) -> f32 {
        self.x + opt.padding_x + if self.icon.is_some() { ICON + ICON_GAP } else { 0.0 }
    }
}

fn is_class_safe(c: &str) -> bool {
    !c.is_empty() && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Mermaid's `folder` and `file` glyphs, in their 24 px box
const FOLDER: &str = "M10.59 4.59A2 2 0 0 0 9.17 4H4a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.17z";
const FILE: &str = "M6 2a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8.83a2 2 0 0 0-.59-1.42l-4.82-4.82A2 2 0 0 0 13.17 2H6Zm7.5 1.9l4.6 4.6h-3.6a1 1 0 0 1-1-1V3.9Z";

fn line(o: &mut String, x1: f32, y1: f32, x2: f32, y2: f32) {
    o.push_str("<line x1=\"");
    num(o, x1);
    o.push_str("\" y1=\"");
    num(o, y1);
    o.push_str("\" x2=\"");
    num(o, x2);
    o.push_str("\" y2=\"");
    num(o, y2);
    o.push_str("\"/>");
}

fn f(v: f32) -> String {
    let mut s = String::new();
    num(&mut s, v);
    s
}

/// a number with at most two decimals, no trailing zeros
fn num(o: &mut String, v: f32) {
    let v = if v.is_finite() { v } else { 0.0 };
    let c = (v * 100.0).round() as i64;
    if c < 0 {
        o.push('-');
    }
    let a = c.unsigned_abs();
    let _ = write!(o, "{}", a / 100);
    let frac = a % 100;
    if frac != 0 {
        o.push('.');
        o.push((b'0' + (frac / 10) as u8) as char);
        if frac % 10 != 0 {
            o.push((b'0' + (frac % 10) as u8) as char);
        }
    }
}

fn esc(s: &str, out: &mut String) {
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

#[cfg(test)]
mod tests {
    #[test]
    fn draws_a_tree() {
        let r = super::render("treeView-beta\n  a/\n    b.txt :::highlight ## hi\n", "default", false).unwrap();
        assert!(r.svg.starts_with("<svg") && r.svg.ends_with("</svg>"));
    }
}
