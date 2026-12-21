//! Requirement diagrams end to end: Mermaid text -> model -> layered layout -> SVG.
//!
//! Boxes follow what Mermaid 13 draws: `<<Kind>>` and the bold name centred, a divider, then the
//! `Key: value` lines of the body 10 px in from the side, 20 px of padding around the text. A
//! relation is a dashed line with an open chevron at its target (`contains`: a solid line with a
//! circled plus at its source), and its kind, `<<kind>>`, in a small rounded tag at the middle.

use std::borrow::Cow;
use std::fmt::Write;

use super::{Document, Limits, parse_with};
use crate::flow::plain_label;
use crate::flowchart::LabelType;
use crate::layered;
use crate::look::Look;
use crate::text::Metrics;

const FONT: f32 = 16.0;
/// the height of one line of text (Arimo at 16 px)
const LH: f32 = 18.4;
/// space around a box's text, the gap the divider sits in, and the body's inset
const PAD: f32 = 20.0;
const GAP: f32 = 20.0;
const INSET: f32 = 10.0;
/// bold text is this much wider than regular text of the same size
const BOLD: f32 = 1.05;
/// the size of the relation labels' padding around their text
const LABEL_PAD: (f32, f32) = (16.0, 8.0);
const TITLE_SIZE: f32 = 18.0;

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

    fn wide(&self, s: &str) -> f32 {
        s.split('\n').map(|l| self.w(l)).fold(0.0, f32::max)
    }
}

/// a label as drawn: entities decoded, `<br>` a line break; a markdown string loses its marks
fn plain(s: &str, markdown: bool) -> Cow<'_, str> {
    if markdown || s.contains(['<', '&', '\\']) {
        Cow::Owned(plain_label(&s.replace("\\n", "\n"), if markdown { LabelType::Markdown } else { LabelType::Text }))
    } else {
        Cow::Borrowed(s)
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

fn n1(o: &mut String, v: f32) {
    let t = (v * 10.0).round() as i64;
    if t < 0 {
        o.push('-');
    }
    let a = t.unsigned_abs();
    let mut buf = [0u8; 24];
    let mut i = buf.len();
    let mut int = a / 10;
    i -= 1;
    buf[i] = b'0' + (a % 10) as u8;
    i -= 1;
    buf[i] = b'.';
    loop {
        i -= 1;
        buf[i] = b'0' + (int % 10) as u8;
        int /= 10;
        if int == 0 {
            break;
        }
    }
    o.push_str(std::str::from_utf8(&buf[i..]).unwrap_or("0.0"));
}

fn direction(d: &str) -> layered::Direction {
    match d {
        "LR" => layered::Direction::LR,
        "RL" => layered::Direction::RL,
        "BT" => layered::Direction::BT,
        _ => layered::Direction::TB,
    }
}

/// one text line group of a box: the key and value as one label
struct Line {
    text: String,
    /// the lines of the text
    n: usize,
}

struct BoxView {
    name: String,
    kind: String,
    id: String,
    classes: Vec<String>,
    w: f32,
    h: f32,
    /// the name's top and the divider's offset from the box's top
    head_y: f32,
    divider: Option<f32>,
    body: Vec<Line>,
    body_y: f32,
    slot: usize,
    fill: Option<String>,
    stroke: Option<String>,
    stroke_w: Option<String>,
    dash: Option<String>,
    color: Option<String>,
}

fn safe_value(v: &str) -> bool {
    !v.is_empty() && v.len() < 80 && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '#' | '(' | ')' | ',' | '.' | '%' | '-' | ' ' | '_'))
}

struct Style {
    fill: Option<String>,
    stroke: Option<String>,
    stroke_w: Option<String>,
    dash: Option<String>,
    color: Option<String>,
}

fn style_of(styles: &[String], skipped: &mut usize) -> Style {
    let mut st = Style { fill: None, stroke: None, stroke_w: None, dash: None, color: None };
    for decl in styles {
        let Some((k, v)) = decl.split_once(':') else {
            *skipped += 1;
            continue;
        };
        let (k, v) = (k.trim(), v.trim().trim_end_matches("!important").trim());
        let slot = match k {
            "fill" => &mut st.fill,
            "stroke" => &mut st.stroke,
            "stroke-width" => &mut st.stroke_w,
            "stroke-dasharray" => &mut st.dash,
            "color" => &mut st.color,
            _ => {
                *skipped += 1;
                continue;
            }
        };
        if safe_value(v) {
            *slot = Some(v.to_string());
        } else {
            *skipped += 1;
        }
    }
    st
}

fn lines(s: &str) -> usize {
    s.split('\n').count()
}

#[allow(clippy::too_many_arguments)]
fn make_box(name: &str, markdown: &[&str], kind: &str, fields: &[(&str, &str, &str, bool)], classes: &[String], styles: &[String], slot: usize, tm: &Tm, skipped: &mut usize) -> BoxView {
    let title = format!("<<{kind}>>");
    let shown_name = plain(name, markdown.contains(&"name")).into_owned();
    let mut body = Vec::new();
    for &(key, value, _, md) in fields {
        if value.is_empty() {
            continue;
        }
        let text = format!("{key}: {}", plain(value, md));
        body.push(Line { n: lines(&text), text });
    }
    let mut widest = tm.wide(&title).max(tm.wide(&shown_name) * BOLD);
    for l in &body {
        widest = widest.max(tm.wide(&l.text));
    }
    let name_h = LH * lines(&shown_name) as f32;
    let kind_h = LH;
    let top = (PAD - kind_h / 2.0).max(0.0);
    let mut y = top + kind_h + name_h;
    let divider = (!body.is_empty()).then(|| y + GAP - top);
    if !body.is_empty() {
        y += GAP;
    }
    let body_y = y - top;
    for l in &body {
        y += LH * l.n as f32;
    }
    let st = style_of(styles, skipped);
    BoxView {
        name: shown_name,
        kind: title,
        id: name.to_string(),
        classes: classes.to_vec(),
        w: widest + PAD,
        h: y - top + PAD,
        head_y: 0.0,
        divider,
        body,
        body_y,
        slot,
        fill: st.fill,
        stroke: st.stroke,
        stroke_w: st.stroke_w,
        dash: st.dash,
        color: st.color,
    }
}

fn unit(a: (f32, f32), b: (f32, f32)) -> Option<(f32, f32)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx.hypot(dy);
    (l > 1e-3).then(|| (dx / l, dy / l))
}

fn smooth(o: &mut String, pts: &[(f32, f32)], r: f32) {
    o.push('M');
    n1(o, pts[0].0);
    o.push(',');
    n1(o, pts[0].1);
    for i in 1..pts.len() {
        if i + 1 == pts.len() {
            o.push('L');
            n1(o, pts[i].0);
            o.push(',');
            n1(o, pts[i].1);
            break;
        }
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let (l1, l2) = ((b.0 - a.0).hypot(b.1 - a.1), (c.0 - b.0).hypot(c.1 - b.1));
        let k = r.min(l1 / 2.0).min(l2 / 2.0);
        if l1 < 0.01 || l2 < 0.01 || k < 0.5 {
            o.push('L');
            n1(o, b.0);
            o.push(',');
            n1(o, b.1);
            continue;
        }
        let (p, q) = ((b.0 - (b.0 - a.0) / l1 * k, b.1 - (b.1 - a.1) / l1 * k), (b.0 + (c.0 - b.0) / l2 * k, b.1 + (c.1 - b.1) / l2 * k));
        o.push('L');
        n1(o, p.0);
        o.push(',');
        n1(o, p.1);
        o.push('Q');
        n1(o, b.0);
        o.push(',');
        n1(o, b.1);
        o.push(' ');
        n1(o, q.0);
        o.push(',');
        n1(o, q.1);
    }
}

/// Puts the two ends of a route on the faces of their boxes that face along the flow, at the
/// position of the neighbouring point.
fn fix_ends(r: &mut [(f32, f32)], a: (f32, f32, f32, f32), b: (f32, f32, f32, f32), vertical: bool) {
    let n = r.len();
    if n < 2 {
        return;
    }
    let clamp = |v: f32, lo: f32, len: f32| v.clamp(lo + len.min(20.0) / 2.0, lo + len - len.min(20.0) / 2.0);
    if vertical {
        if r[1].1 > r[0].1 + 0.5 {
            r[0] = (clamp(r[1].0, a.0, a.2), a.1 + a.3);
        } else if r[1].1 < r[0].1 - 0.5 {
            r[0] = (clamp(r[1].0, a.0, a.2), a.1);
        }
        if r[n - 2].1 < r[n - 1].1 - 0.5 {
            r[n - 1] = (clamp(r[n - 2].0, b.0, b.2), b.1);
        } else if r[n - 2].1 > r[n - 1].1 + 0.5 {
            r[n - 1] = (clamp(r[n - 2].0, b.0, b.2), b.1 + b.3);
        }
    } else {
        if r[1].0 > r[0].0 + 0.5 {
            r[0] = (a.0 + a.2, clamp(r[1].1, a.1, a.3));
        } else if r[1].0 < r[0].0 - 0.5 {
            r[0] = (a.0, clamp(r[1].1, a.1, a.3));
        }
        if r[n - 2].0 < r[n - 1].0 - 0.5 {
            r[n - 1] = (b.0, clamp(r[n - 2].1, b.1, b.3));
        } else if r[n - 2].0 > r[n - 1].0 + 0.5 {
            r[n - 1] = (b.0 + b.2, clamp(r[n - 2].1, b.1, b.3));
        }
    }
}

/// A route with every slanted segment as two straight runs joined by a step half way between
/// the ranks.
fn orthogonal(route: &[(f32, f32)], vertical: bool) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(route.len() * 2);
    out.push(route[0]);
    for w in route.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
        if dx > 1.0 && dy > 1.0 {
            if vertical {
                let ym = (a.1 + b.1) / 2.0;
                out.push((a.0, ym));
                out.push((b.0, ym));
            } else {
                let xm = (a.0 + b.0) / 2.0;
                out.push((xm, a.1));
                out.push((xm, b.1));
            }
        }
        out.push(b);
    }
    out
}

/// parse, build, lay out and draw a requirement diagram. `theme` is a preset name or a theme file
/// (see [`crate::look`]), with the diagram's own `themeVariables` on top; `fast` trades layout
/// quality for speed on big diagrams.
pub fn render(src: &str, theme: &str, fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_with(src, &Limits::NONE)?;
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics);
    let mut skipped = 0usize;

    let nreq = doc.requirements.len();
    let mut views: Vec<BoxView> = Vec::with_capacity(nreq + doc.elements.len());
    for r in &doc.requirements {
        let fields = [("ID", r.requirement_id.as_str(), "", r.markdown.contains(&"requirementId")), ("Text", r.text.as_str(), "", r.markdown.contains(&"text")), ("Risk", r.risk, "", false), ("Verification", r.verify_method, "", false)];
        views.push(make_box(&r.name, &r.markdown, r.kind, &fields, &r.classes, &r.styles, r.slot, &tm, &mut skipped));
    }
    for e in &doc.elements {
        let fields = [("Type", e.r#type.as_str(), "", e.markdown.contains(&"type")), ("Doc Ref", e.doc_ref.as_str(), "", e.markdown.contains(&"docRef"))];
        views.push(make_box(&e.name, &e.markdown, "Element", &fields, &e.classes, &e.styles, e.slot, &tm, &mut skipped));
    }
    let nodes: Vec<layered::Node> = views.iter().map(|v| layered::Node { w: v.w, h: v.h }).collect();

    // the first requirement of a name, else the first element: where a relation end goes
    let mut by_name: std::collections::HashMap<&str, usize> = std::collections::HashMap::with_capacity(views.len());
    for (i, v) in views.iter().enumerate().rev() {
        by_name.insert(v.id.as_str(), i);
    }
    for (i, v) in views.iter().enumerate().take(nreq) {
        by_name.insert(v.id.as_str(), i);
    }
    let mut edges: Vec<layered::Edge> = Vec::with_capacity(doc.relations.len());
    let mut rels: Vec<usize> = Vec::with_capacity(doc.relations.len());
    let mut labels: Vec<String> = Vec::with_capacity(doc.relations.len());
    let mut left_out = 0;
    for (k, r) in doc.relations.iter().enumerate() {
        let (Some(&a), Some(&b)) = (by_name.get(r.src.as_str()), by_name.get(r.dst.as_str())) else {
            left_out += 1;
            continue;
        };
        let label = format!("<<{}>>", r.kind);
        edges.push(layered::Edge { from: a, to: b, label: Some((tm.w(&label) + LABEL_PAD.0, LH + LABEL_PAD.1)), min_len: 1 });
        rels.push(k);
        labels.push(label);
    }
    let t1 = t0.elapsed();
    let params = layered::Params { direction: direction(doc.direction), node_gap: 50.0, rank_gap: 50.0, fast, ..Default::default() };
    let lay = layered::layout(&nodes, &edges, &[], &params);
    let t2 = t0.elapsed();

    let svg = write_svg(&doc, &views, &nodes, &edges, &rels, &labels, &lay, &look, &tm);
    let t3 = t0.elapsed();

    let mut notes = Vec::new();
    if skipped > 0 {
        notes.push(format!("{skipped} style properties are not drawn (only fill, stroke, stroke-width, stroke-dasharray and color are)"));
    }
    if left_out > 0 {
        notes.push(format!("{left_out} relations name a requirement or element that is not defined; they are left out"));
    }
    let md = doc.requirements.iter().map(|r| r.markdown.len()).chain(doc.elements.iter().map(|e| e.markdown.len())).sum::<usize>();
    if md > 0 {
        notes.push("markdown strings are drawn as plain text".into());
    }
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    Ok(Rendered { svg, notes, phases: (ms(t1), ms(t2 - t1), ms(t3 - t2)) })
}

/// the chevron or circled plus of a relation's end; the line meets the box at `tip`, `d`
/// pointing back along the line
fn marker(o: &mut String, contains: bool, tip: (f32, f32), d: (f32, f32), line: &str) {
    let n = (-d.1, d.0);
    if contains {
        let c = (tip.0 + d.0 * 10.0, tip.1 + d.1 * 10.0);
        o.push_str("<circle cx=\"");
        n1(o, c.0);
        o.push_str("\" cy=\"");
        n1(o, c.1);
        let _ = write!(o, "\" r=\"9\" fill=\"none\" stroke=\"{line}\"/><path d=\"M");
        for (i, p) in [(c.0 - d.0 * 9.0, c.1 - d.1 * 9.0), (c.0 + d.0 * 9.0, c.1 + d.1 * 9.0), (c.0 - n.0 * 9.0, c.1 - n.1 * 9.0), (c.0 + n.0 * 9.0, c.1 + n.1 * 9.0)].into_iter().enumerate() {
            if i == 2 {
                o.push('M');
            } else if i > 0 {
                o.push('L');
            }
            n1(o, p.0);
            o.push(',');
            n1(o, p.1);
        }
        let _ = write!(o, "\" fill=\"none\" stroke=\"{line}\"/>");
        return;
    }
    let b = (tip.0 + d.0 * 20.0, tip.1 + d.1 * 20.0);
    o.push_str("<path d=\"M");
    for (i, p) in [(b.0 + n.0 * 10.0, b.1 + n.1 * 10.0), tip, (b.0 - n.0 * 10.0, b.1 - n.1 * 10.0)].into_iter().enumerate() {
        if i > 0 {
            o.push('L');
        }
        n1(o, p.0);
        o.push(',');
        n1(o, p.1);
    }
    let _ = write!(o, "\" fill=\"none\" stroke=\"{line}\"/>");
}

#[allow(clippy::too_many_arguments)]
fn write_svg(doc: &Document, views: &[BoxView], nodes: &[layered::Node], edges: &[layered::Edge], rels: &[usize], labels: &[String], lay: &layered::Layout, p: &Look, tm: &Tm) -> String {
    let title = doc.title.as_deref().map(|t| plain(t.trim(), false).into_owned()).filter(|t| !t.is_empty());
    let title_h = if title.is_some() { TITLE_SIZE + 25.0 + 10.0 } else { 0.0 };
    let title_w = title.as_ref().map_or(0.0, |t| tm.wide(t) * TITLE_SIZE / FONT);
    let pad = 8.0;
    let mut w = lay.size.0.max(title_w) + 2.0 * pad;
    if !(w.is_finite() && w > 0.0) {
        w = 2.0 * pad;
    }
    let content_h = if lay.size.1.is_finite() { lay.size.1 } else { 0.0 };
    let h = content_h + title_h + 2.0 * pad;
    let x0 = -pad - ((title_w - lay.size.0).max(0.0) / 2.0);
    let y0 = -pad - title_h;
    let mut o = String::with_capacity(2048 + views.len() * 900 + edges.len() * 700);
    let _ = write!(o, "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"");
    n1(&mut o, x0);
    o.push(' ');
    n1(&mut o, y0);
    o.push(' ');
    n1(&mut o, w);
    o.push(' ');
    n1(&mut o, h);
    o.push_str("\" width=\"");
    n1(&mut o, w);
    o.push_str("\" height=\"");
    n1(&mut o, h);
    let _ = write!(o, "\" font-family=\"{}\" font-size=\"{FONT}\" role=\"graphics-document document\" aria-roledescription=\"requirement\">", p.font);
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
    n1(&mut o, x0);
    o.push_str("\" y=\"");
    n1(&mut o, y0);
    o.push_str("\" width=\"");
    n1(&mut o, w);
    o.push_str("\" height=\"");
    n1(&mut o, h);
    let _ = write!(o, "\" fill=\"{}\"/>", p.bg);
    if let Some(t) = &title {
        let _ = write!(o, "<text class=\"requirementDiagramTitleText\" x=\"");
        n1(&mut o, lay.size.0 / 2.0);
        o.push_str("\" y=\"");
        n1(&mut o, -pad - 4.0 - 5.0);
        let _ = write!(o, "\" text-anchor=\"middle\" font-size=\"{TITLE_SIZE}\" fill=\"{}\">", p.text);
        esc(t, &mut o);
        o.push_str("</text>");
    }

    // relations
    let vertical = matches!(doc.direction, "TB" | "BT");
    o.push_str("<g class=\"edgePaths\" fill=\"none\">");
    for (k, e) in edges.iter().enumerate() {
        let r = &doc.relations[rels[k]];
        let Some(route) = lay.routes.get(k).filter(|r| r.len() >= 2) else { continue };
        let mut fixed = route.clone();
        let rect = |i: usize| (lay.pos[i].0, lay.pos[i].1, nodes[i].w, nodes[i].h);
        if e.from != e.to {
            fix_ends(&mut fixed, rect(e.from), rect(e.to), vertical);
        }
        let route = orthogonal(&fixed, vertical);
        let contains = r.kind == "contains";
        o.push_str("<path class=\"relationshipLine\" d=\"");
        smooth(&mut o, &route, 5.0);
        let _ = write!(o, "\" stroke=\"{}\" stroke-width=\"1.3\"", p.line);
        if !contains {
            o.push_str(" stroke-dasharray=\"10,7\"");
        }
        o.push_str("/>");
        let n = route.len();
        if contains {
            if let Some(d) = unit(route[0], route[1]) {
                marker(&mut o, true, route[0], d, &p.line);
            }
        } else if let Some(d) = unit(route[n - 1], route[n - 2]) {
            marker(&mut o, false, route[n - 1], d, &p.line);
        }
    }
    o.push_str("</g><g class=\"edgeLabels\">");
    for (k, e) in edges.iter().enumerate() {
        let Some(Some((lx, ly))) = lay.labels.get(k) else { continue };
        let (lw, lh) = e.label.unwrap_or((0.0, 0.0));
        o.push_str("<rect x=\"");
        n1(&mut o, *lx);
        o.push_str("\" y=\"");
        n1(&mut o, *ly);
        o.push_str("\" width=\"");
        n1(&mut o, lw);
        o.push_str("\" height=\"");
        n1(&mut o, lh);
        let _ = write!(o, "\" rx=\"6\" fill=\"{}\" stroke=\"{}\"/><text x=\"", p.label_bg, p.line);
        n1(&mut o, lx + lw / 2.0);
        o.push_str("\" y=\"");
        n1(&mut o, ly + lh / 2.0 + 5.1);
        let _ = write!(o, "\" text-anchor=\"middle\" fill=\"{}\">", p.text);
        esc(&labels[k], &mut o);
        o.push_str("</text>");
    }
    o.push_str("</g><g class=\"nodes\">");

    // boxes
    for (i, v) in views.iter().enumerate() {
        let (x, y) = lay.pos[i];
        let (nw, nh) = (nodes[i].w, nodes[i].h);
        let tone = p.box_tone(&p.accents, &v.id, v.slot, &p.row_text);
        let fill = v.fill.as_deref().unwrap_or(&tone.fill);
        let stroke = v.stroke.as_deref().unwrap_or(&tone.stroke);
        let sw = v.stroke_w.as_deref().unwrap_or("1.3");
        let ink: Cow<str> = match (&v.color, &v.fill) {
            (Some(c), _) => Cow::Borrowed(c.as_str()),
            (None, Some(f)) => match crate::look::parse_color(f) {
                Some(c) => Cow::Owned(p.on(&c)),
                None => Cow::Borrowed(p.row_text.as_str()),
            },
            (None, None) => Cow::Borrowed(p.row_text.as_str()),
        };
        o.push_str("<g class=\"node");
        for c in &v.classes {
            o.push(' ');
            esc(c, &mut o);
        }
        o.push_str("\" data-id=\"");
        esc(&v.id, &mut o);
        o.push_str("\"><rect x=\"");
        n1(&mut o, x);
        o.push_str("\" y=\"");
        n1(&mut o, y);
        o.push_str("\" width=\"");
        n1(&mut o, nw);
        o.push_str("\" height=\"");
        n1(&mut o, nh);
        let _ = write!(o, "\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{sw}\"");
        if let Some(d) = &v.dash {
            let _ = write!(o, " stroke-dasharray=\"{d}\"");
        }
        o.push_str("/>");
        let top = (PAD - LH / 2.0).max(0.0);
        if let Some(dv) = v.divider {
            o.push_str("<path d=\"M");
            n1(&mut o, x);
            o.push(',');
            n1(&mut o, y + top + dv);
            o.push('h');
            n1(&mut o, nw);
            let _ = write!(o, "\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{sw}\"/>");
        }
        let cx = x + nw / 2.0;
        let base = |ty: f32| ty + LH / 2.0 + 5.1;
        let mut ty = y + top;
        let _ = write!(o, "<text text-anchor=\"middle\" fill=\"{ink}\" x=\"");
        n1(&mut o, cx);
        o.push_str("\" y=\"");
        n1(&mut o, base(ty));
        o.push_str("\">");
        esc(&v.kind, &mut o);
        o.push_str("</text>");
        ty += LH;
        for (li, line) in v.name.split('\n').enumerate() {
            let _ = write!(o, "<text text-anchor=\"middle\" font-weight=\"700\" fill=\"{ink}\" x=\"");
            n1(&mut o, cx);
            o.push_str("\" y=\"");
            n1(&mut o, base(ty + LH * li as f32));
            o.push_str("\">");
            esc(line, &mut o);
            o.push_str("</text>");
        }
        ty = y + top + v.body_y;
        for l in &v.body {
            for (li, line) in l.text.split('\n').enumerate() {
                o.push_str("<text x=\"");
                n1(&mut o, x + INSET);
                o.push_str("\" y=\"");
                n1(&mut o, base(ty + LH * li as f32));
                let _ = write!(o, "\" fill=\"{ink}\">");
                esc(line, &mut o);
                o.push_str("</text>");
            }
            ty += LH * l.n as f32;
        }
        o.push_str("</g>");
        let _ = v.head_y;
    }
    o.push_str("</g></svg>");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_a_requirement_diagram() {
        let r = render("requirementDiagram\n  requirement r {\n    id: 1\n    text: hi\n    risk: high\n    verifymethod: test\n  }\n  element e {\n    type: sim\n  }\n  e - satisfies -> r\n  r - contains -> e\n", "default", false).unwrap();
        assert!(r.svg.starts_with("<svg") && r.svg.ends_with("</svg>"));
        assert_eq!(r.svg.matches("<g class=\"node ").count(), 2);
        assert!(r.svg.contains("&lt;&lt;satisfies&gt;&gt;"));
    }

    #[test]
    fn every_theme_draws() {
        for t in ["default", "forest", "dark", "neutral", "paper", "midnight"] {
            assert!(render("requirementDiagram\n  element a {\n  }\n  a - traces -> a\n", t, true).is_ok());
        }
        assert!(render("requirementDiagram\n  element a {\n  }\n", "nope", true).is_err());
    }

    #[test]
    fn empty_diagram_draws() {
        assert!(render("requirementDiagram\n", "default", false).unwrap().svg.contains("viewBox"));
    }
}
