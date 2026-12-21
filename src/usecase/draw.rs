//! Use case diagrams end to end: Mermaid text -> model -> layered layout -> SVG.
//!
//! What Mermaid 13 draws: actors are a glyph (stick figure, hollow, awesome or an icon frame)
//! with the stereotype and name under it; use cases are ovals (or `[rect]` boxes) round their
//! label; system boundaries are frames (a `package` boundary with a tab); relationships are
//! curves with Mermaid's end markers and small tags for labels; notes and JSON tables are boxes.
//! Colours come from the [`Look`], so every theme reads.

use std::collections::HashMap;
use std::fmt::Write;

use super::model::{Actor, Document, UseCase};
use super::{Limits, parse_with};
use crate::flow::plain_label;
use crate::flowchart::LabelType;
use crate::flowdraw::Style;
use crate::layered;
use crate::look::Look;
use crate::text::Metrics;

/// what [`render`] gives back
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

const LH: f32 = 1.15;
const PAD: f32 = 20.0;
const ACTOR_FONT: f32 = 14.0;
const UC_FONT: f32 = 12.0;
const BASE_FONT: f32 = 16.0;
const EDGE_FONT: f32 = 10.0;
const WRAP: f32 = 120.0;
const MIN_W: f32 = 120.0;
const GLYPH_W: f32 = 56.0;
const GLYPH_H: f32 = 72.0;

struct Tm<'a> {
    m: &'a Metrics<'a>,
}

impl Tm<'_> {
    fn w(&self, s: &str, size: f32) -> f32 {
        self.m.width(s, size)
    }

    /// `text` broken into lines of at most `max` (a word is never split)
    fn wrap(&self, text: &str, size: f32, max: f32) -> Vec<String> {
        let mut out = Vec::new();
        for para in text.split('\n') {
            if max.is_infinite() || self.w(para, size) <= max {
                out.push(para.to_string());
                continue;
            }
            let mut line = String::new();
            for word in para.split(' ') {
                if line.is_empty() {
                    line.push_str(word);
                } else if self.w(&format!("{line} {word}"), size) <= max {
                    line.push(' ');
                    line.push_str(word);
                } else {
                    out.push(std::mem::take(&mut line));
                    line.push_str(word);
                }
            }
            out.push(line);
        }
        out
    }
}

/// text as drawn: tags stripped, `<br>` as a line break
fn plain(s: &str, markdown: bool) -> String {
    let t = if s.contains(['<', '&', '\\']) || markdown { plain_label(&s.replace("\\n", "\n"), if markdown { LabelType::Markdown } else { LabelType::Text }) } else { s.to_string() };
    t
}

struct Lab {
    lines: Vec<String>,
    w: f32,
    h: f32,
    size: f32,
}

fn label(tm: &Tm, text: &str, markdown: bool, size: f32, max: f32) -> Lab {
    let lines = tm.wrap(&plain(text, markdown), size, max);
    let w = lines.iter().map(|l| tm.w(l, size)).fold(0.0, f32::max);
    Lab { h: lines.len() as f32 * size * LH, lines, w, size }
}

enum Kind {
    Actor { a: usize, label: Lab, stereo: Option<Lab>, label_top: f32, stereo_top: f32 },
    UseCase { u: usize, label: Lab, stereo: Option<Lab>, gap: f32, block: (f32, f32) },
    Note { label: Lab },
    Json { t: usize, title: Lab, key_w: f32, value_w: f32, title_h: f32, rows: Vec<(Lab, Lab, f32, f32)> },
}

struct NodeView {
    kind: Kind,
    style: Style,
}

fn direction(d: &str) -> layered::Direction {
    match d {
        "LR" => layered::Direction::LR,
        "RL" => layered::Direction::RL,
        "BT" => layered::Direction::BT,
        _ => layered::Direction::TB,
    }
}

fn style_of(doc: &Document, classes: &[String], own: &[String], skipped: &mut usize) -> Style {
    let mut s = Style::default();
    let mut apply = |lines: &[String]| *skipped += s.apply(lines);
    if let Some(d) = doc.class_defs.iter().find(|c| c.id == "default") {
        apply(&d.styles);
    }
    for c in classes {
        if let Some(d) = doc.class_defs.iter().find(|d| &d.id == c) {
            apply(&d.styles);
        }
    }
    apply(own);
    s
}

/// parse, build, lay out and draw a use case diagram. `theme` is a preset name or a theme file
/// (see [`crate::look`]), with the diagram's own `themeVariables` on top; `fast` trades layout
/// quality for speed on big diagrams.
pub fn render(src: &str, theme: &str, fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_with(src, &Limits::NONE)?;
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm { m: &metrics };
    let mut skipped = 0usize;

    // nodes: actors, use cases, notes, JSON tables
    let mut ix: HashMap<&str, usize> = HashMap::with_capacity(doc.actors.len() + doc.use_cases.len() + doc.json_tables.len());
    let mut views: Vec<NodeView> = Vec::new();
    let mut nodes: Vec<layered::Node> = Vec::new();
    let mut parent_of: Vec<Option<&str>> = Vec::new();
    for (a, actor) in doc.actors.iter().enumerate() {
        let style = style_of(&doc, &actor.classes, &actor.styles, &mut skipped);
        let lab = label(&tm, &actor.label, actor.label_type == "markdown", ACTOR_FONT, WRAP);
        let stereo = actor.stereotype.as_deref().map(|s| label(&tm, &format!("«{s}»"), false, ACTOR_FONT, WRAP));
        let stereo_top = 10.0 + GLYPH_H + 8.0;
        let label_top = stereo_top + stereo.as_ref().map_or(0.0, |s| s.h + 2.0);
        let w = GLYPH_W.max(lab.w).max(stereo.as_ref().map_or(0.0, |s| s.w)) + 20.0;
        let h = label_top + lab.h + 10.0;
        ix.insert(&actor.id, views.len());
        nodes.push(layered::Node { w, h });
        parent_of.push(actor.parent_id.as_deref());
        views.push(NodeView { kind: Kind::Actor { a, label: lab, stereo, label_top, stereo_top }, style });
    }
    for (u, uc) in doc.use_cases.iter().enumerate() {
        let style = style_of(&doc, &uc.classes, &uc.styles, &mut skipped);
        let lab = label(&tm, &uc.label, uc.label_type == "markdown", UC_FONT, WRAP);
        let stereo = uc.stereotype.as_deref().map(|s| label(&tm, &format!("«{s}»"), false, UC_FONT, WRAP));
        let business = uc.shape == "ellipse" && uc.business;
        let gap = if stereo.is_some() && business { 2.0 } else { 0.0 };
        let bh = lab.h + stereo.as_ref().map_or(0.0, |s| s.h + gap);
        let bw = lab.w.max(stereo.as_ref().map_or(0.0, |s| s.w)).max(MIN_W);
        let (w, h) = if uc.shape == "ellipse" { (bw + 40.0, bh + 40.0) } else { (bw + 32.0, bh + 24.0) };
        ix.insert(&uc.id, views.len());
        nodes.push(layered::Node { w, h });
        parent_of.push(uc.parent_id.as_deref());
        views.push(NodeView { kind: Kind::UseCase { u, label: lab, stereo, gap, block: (bw, bh) }, style });
    }
    let mut note_edges: Vec<(usize, usize)> = Vec::new(); // (node, target node)
    for n in &doc.notes {
        let Some(&target) = ix.get(n.target.as_str()) else { continue };
        let lab = label(&tm, &n.label, n.label_type == "markdown", BASE_FONT, WRAP);
        let (w, h) = (lab.w.max(MIN_W) + 20.0, lab.h + 20.0);
        note_edges.push((views.len(), target));
        nodes.push(layered::Node { w, h });
        parent_of.push(None);
        views.push(NodeView { kind: Kind::Note { label: lab }, style: Style::default() });
    }
    for (t, jt) in doc.json_tables.iter().enumerate() {
        let style = style_of(&doc, &jt.classes, &jt.styles, &mut skipped);
        let title = label(&tm, &jt.id, false, BASE_FONT, f32::INFINITY);
        let cells: Vec<(Lab, Lab)> = jt.rows.iter().map(|r| (label(&tm, &r.key, false, BASE_FONT, 200.0), label(&tm, &r.value, false, BASE_FONT, 200.0))).collect();
        let (mut keys, mut values) = (0.0f32, 0.0f32);
        for (k, v) in &cells {
            keys = keys.max(k.w);
            values = values.max(v.w);
        }
        let key_w = keys + 16.0;
        let title_w = title.w.max(MIN_W) + 16.0;
        let inner = title_w.max(key_w + values + 16.0);
        let title_h = title.h + 8.0;
        let mut top = 1.0 + title_h;
        let mut rows = Vec::with_capacity(cells.len());
        for (k, v) in cells {
            let h = k.h.max(v.h) + 8.0;
            rows.push((k, v, top, h));
            top += h;
        }
        ix.insert(&jt.id, views.len());
        nodes.push(layered::Node { w: inner + 2.0, h: top + 1.0 });
        parent_of.push(None);
        views.push(NodeView { kind: Kind::Json { t, title, key_w, value_w: inner - key_w, title_h, rows }, style });
    }

    // edges: relationships, then the dotted line of each note
    struct Rel {
        label: Option<Lab>,
        start: &'static str,
        end: &'static str,
        dotted: bool,
        style: Style,
    }
    let mut edges: Vec<layered::Edge> = Vec::with_capacity(doc.relationships.len() + note_edges.len());
    let mut rels: Vec<Rel> = Vec::with_capacity(doc.relationships.len());
    for r in &doc.relationships {
        let style = style_of(&doc, &r.classes, &r.styles, &mut skipped);
        let text = match r.r#type {
            "include" | "extend" => Some(format!("«{}»", r.r#type)),
            "association" => r.label.clone(),
            _ => None,
        };
        let lab = text.map(|t| label(&tm, &t, r.label_type == Some("markdown") && r.r#type == "association", EDGE_FONT, 200.0)).filter(|l| l.lines.iter().any(|x| !x.trim().is_empty()));
        let (start, end) = match (r.r#type, r.arrow_type) {
            ("generalization", _) => ("none", "extension"),
            ("association", "point") | ("association", "circle") | ("association", "cross") => ("none", r.arrow_type),
            ("association", "reversedPoint") => ("point", "none"),
            ("association", "reversedCircle") => ("circle", "none"),
            ("association", "reversedCross") => ("cross", "none"),
            ("association", _) => ("none", "none"),
            _ => ("none", "point"),
        };
        let a = ix[r.source.as_str()];
        let b = ix[r.target.as_str()];
        edges.push(layered::Edge { from: a, to: b, label: lab.as_ref().map(|l| (l.w + 16.0, l.h + 8.0)), min_len: r.minlen as u32 });
        rels.push(Rel { label: lab, start, end, dotted: matches!(r.r#type, "include" | "extend"), style });
    }
    let first_note_edge = edges.len();
    for &(n, t) in &note_edges {
        edges.push(layered::Edge { from: n, to: t, label: None, min_len: 1 });
    }

    // boundaries
    let mut clusters: Vec<layered::Cluster> = Vec::with_capacity(doc.boundaries.len());
    struct Frame {
        lab: Lab,
        tab: Option<(f32, f32)>,
        style: Style,
    }
    let mut frames: Vec<Frame> = Vec::with_capacity(doc.boundaries.len());
    for b in &doc.boundaries {
        let style = style_of(&doc, &b.classes, &b.styles, &mut skipped);
        let lab = label(&tm, &b.label, b.label_type == "markdown", BASE_FONT, 200.0);
        let tab = (b.r#type == "package").then(|| ((lab.w + 20.0).max(80.0), lab.h + 10.0));
        let members: Vec<usize> = (0..nodes.len()).filter(|&i| parent_of[i] == Some(b.id.as_str())).collect();
        clusters.push(layered::Cluster { nodes: members, children: vec![], pad: PAD, title: tab.unwrap_or((lab.w, lab.h)) });
        frames.push(Frame { lab, tab, style });
    }

    let t1 = t0.elapsed();
    // parallel relations fan out; keep the fan inside the nodes it joins
    let mut parallel: HashMap<(usize, usize), usize> = HashMap::new();
    let mut widest = 1usize;
    for e in &edges {
        let c = parallel.entry((e.from.min(e.to), e.from.max(e.to))).or_insert(0);
        *c += 1;
        widest = widest.max(*c);
    }
    let fan = if widest > 1 { (30.0 / (widest - 1) as f32).min(10.0) } else { 10.0 };
    let params = layered::Params { direction: direction(doc.direction), fast, fan, ..Default::default() };
    let lay = if nodes.is_empty() { layered::Layout::default() } else { layered::layout(&nodes, &edges, &clusters, &params) };
    let t2 = t0.elapsed();

    let vertical = matches!(doc.direction, "TB" | "BT");
    let mut o = String::with_capacity(2048 + views.len() * 600 + edges.len() * 400);
    let title = doc.title.as_deref().map(|t| plain(t.trim(), false)).filter(|t| !t.is_empty());
    let top_pad = if title.is_some() { 34.0 } else { 0.0 };
    let (w, h) = (lay.size.0 + 2.0 * PAD, lay.size.1 + 2.0 * PAD + top_pad);
    let (w, h) = (w.max(1.0), h.max(1.0));
    let _ = write!(o, "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{:.1} {:.1} {w:.1} {h:.1}\" width=\"{w:.0}\" height=\"{h:.0}\" font-family=\"{}\" font-size=\"{BASE_FONT}\" role=\"img\" aria-roledescription=\"usecase\">", -PAD, -PAD - top_pad, look.font);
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
    let _ = write!(o, "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" fill=\"{}\"/>", -PAD, -PAD - top_pad, look.bg);
    if let Some(t) = &title {
        let _ = write!(o, "<text class=\"usecase-title\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"{}\">", lay.size.0 / 2.0, -PAD - top_pad + 28.0, look.text);
        esc(t, &mut o);
        o.push_str("</text>");
    }

    // boundaries
    for (i, f) in frames.iter().enumerate() {
        let Some(&(x, y, cw, ch)) = lay.clusters.get(i) else { continue };
        let b = &doc.boundaries[i];
        let fill = f.style.fill.as_deref().unwrap_or(&look.cluster_fill);
        let stroke = f.style.stroke.as_deref().unwrap_or(&look.cluster_stroke);
        let sw = f.style.stroke_width.as_deref().unwrap_or("1");
        let dash = f.style.dash.as_deref().map(|d| format!(" stroke-dasharray=\"{d}\"")).unwrap_or_default();
        let tcol = f.style.color.as_deref().unwrap_or(&look.cluster_text);
        let top = f.tab.map_or(0.0, |t| t.1);
        o.push_str("<g class=\"cluster usecase-system-boundary\" data-id=\"");
        esc(&b.id, &mut o);
        let _ = write!(o, "\"><rect x=\"{x:.1}\" y=\"{:.1}\" width=\"{cw:.1}\" height=\"{:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{sw}\"{dash}/>", y + top, (ch - top).max(0.0));
        let (tx, ty) = if let Some((tw, th)) = f.tab {
            let tw = tw.min(cw);
            let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{tw:.1}\" height=\"{th:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{sw}\"{dash}/>");
            (x + tw / 2.0, y + th / 2.0 - f.lab.h / 2.0 + 5.0 * 0.0)
        } else {
            (x + cw / 2.0, y + PAD / 2.0)
        };
        lines(&mut o, &f.lab, tx, ty + if f.tab.is_some() { 0.0 } else { 0.0 }, "middle", tcol, "");
        o.push_str("</g>");
    }

    // relationship lines
    let rect_of = |i: usize| (lay.pos[i].0, lay.pos[i].1, nodes[i].w, nodes[i].h);
    let is_oval = |i: usize| matches!(&views[i].kind, Kind::UseCase { u, .. } if doc.use_cases[*u].shape == "ellipse");
    let mut drawn_routes: Vec<Option<Vec<(f32, f32)>>> = Vec::with_capacity(edges.len());
    let mut label_marks: Vec<(usize, &str)> = Vec::new();
    let _ = &mut label_marks;
    o.push_str("<g class=\"edgePaths\" fill=\"none\">");
    for (k, e) in edges.iter().enumerate() {
        let Some(route) = lay.routes.get(k).filter(|r| r.len() >= 2) else {
            drawn_routes.push(None);
            continue;
        };
        let mut r = route.clone();
        if e.from != e.to {
            attach(&mut r, rect_of(e.from), is_oval(e.from), rect_of(e.to), is_oval(e.to), vertical);
        }
        let (rel, colour) = if k < first_note_edge {
            let rel = &rels[k];
            let c = rel.style.stroke.clone().unwrap_or_else(|| match doc.relationships[k].r#type {
                "include" => look.series(3),
                "extend" => look.series(2),
                _ => look.line.clone(),
            });
            (Some(rel), c)
        } else {
            (None, look.line.clone())
        };
        let (start, end) = rel.map_or(("none", "none"), |r| (r.start, r.end));
        let dotted = rel.is_none_or(|r| r.dotted);
        let relationship = rel.map(|_| &doc.relationships[k]);
        let animated = relationship.is_some_and(|r| r.animate);
        let sw = rel.and_then(|r| r.style.stroke_width.as_deref()).unwrap_or("1");
        o.push_str("<g class=\"relationship");
        if let Some(rl) = relationship {
            o.push_str(" relationship-");
            o.push_str(rl.r#type);
            o.push_str("\" data-id=\"");
            esc(&rl.id, &mut o);
        } else {
            o.push_str(" relationship-note");
        }
        o.push_str("\">");
        let geo = Geo::new(&r, vertical, trim_of(start), trim_of(end));
        let _ = write!(o, "<path d=\"");
        geo.path(&mut o);
        let _ = write!(o, "\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"{sw}\"");
        if animated {
            let slow = relationship.is_some_and(|r| r.animation == Some("slow"));
            let _ = write!(o, " stroke-dasharray=\"9,5\" stroke-linecap=\"round\"><animate attributeName=\"stroke-dashoffset\" from=\"900\" to=\"0\" dur=\"{}\" repeatCount=\"indefinite\"/></path>", if slow { 50 } else { 20 });
        } else if dotted {
            o.push_str(" stroke-dasharray=\"3\"/>");
        } else if let Some(d) = rel.and_then(|r| r.style.dash.as_deref()) {
            let _ = write!(o, " stroke-dasharray=\"{d}\"/>");
        } else {
            o.push_str("/>");
        }
        marker(&mut o, start, geo.start(), &colour, &look.bg);
        marker(&mut o, end, geo.end(), &colour, &look.bg);
        o.push_str("</g>");
        drawn_routes.push(Some(r));
    }
    o.push_str("</g>");

    // labels
    o.push_str("<g class=\"edgeLabels\">");
    for (k, rel) in rels.iter().enumerate() {
        let (Some(lab), Some(Some((lx, ly)))) = (&rel.label, lay.labels.get(k)) else { continue };
        let (lw, lh) = (lab.w + 16.0, lab.h + 8.0);
        let c = rel.style.stroke.clone().unwrap_or_else(|| match doc.relationships[k].r#type {
            "include" => look.series(3),
            "extend" => look.series(2),
            _ => look.line.clone(),
        });
        let _ = write!(o, "<g class=\"edgeLabel\"><rect x=\"{lx:.1}\" y=\"{ly:.1}\" width=\"{lw:.1}\" height=\"{lh:.1}\" rx=\"6\" fill=\"{}\" stroke=\"{c}\" stroke-width=\"1\"/>", look.label_bg);
        lines(&mut o, lab, lx + lw / 2.0, ly + 4.0, "middle", &look.text, "relationship-label");
        o.push_str("</g>");
    }
    o.push_str("</g>");

    // nodes
    o.push_str("<g class=\"nodes\">");
    let mut icons: Vec<&str> = Vec::new();
    for (i, v) in views.iter().enumerate() {
        let (x, y) = lay.pos[i];
        let (nw, nh) = (nodes[i].w, nodes[i].h);
        let (cx, cy) = (x + nw / 2.0, y + nh / 2.0);
        let st = &v.style;
        let sw = st.stroke_width.as_deref().unwrap_or("2");
        let dash = st.dash.as_deref().map(|d| format!(" stroke-dasharray=\"{d}\"")).unwrap_or_default();
        match &v.kind {
            Kind::Actor { a, label: lab, stereo, label_top, stereo_top } => {
                let actor = &doc.actors[*a];
                let fill = st.fill.as_deref().unwrap_or(&look.node_fill);
                let stroke = st.stroke.clone().unwrap_or_else(|| look.series(0));
                let ink = st.color.as_deref().unwrap_or(&look.text);
                o.push_str("<g class=\"node usecase-actor usecase-actor-");
                o.push_str(actor.r#type);
                o.push_str("\" data-id=\"");
                esc(&actor.id, &mut o);
                let gy = y + 10.0 + GLYPH_H / 2.0;
                let _ = write!(o, "\"><g transform=\"translate({cx:.1},{gy:.1})\">");
                if glyph(&mut o, actor, fill, &stroke, sw, &dash, &look) {
                    icons.push(actor.icon.as_deref().unwrap_or(""));
                }
                o.push_str("</g>");
                if let Some(s) = stereo {
                    lines(&mut o, s, cx, y + stereo_top, "middle", ink, "usecase-stereotype");
                }
                lines(&mut o, lab, cx, y + label_top, "middle", ink, "usecase-actor-label");
                o.push_str("</g>");
            }
            Kind::UseCase { u, label: lab, stereo, gap, block } => {
                let uc: &UseCase = &doc.use_cases[*u];
                let fill = st.fill.as_deref().unwrap_or(&look.node_fill);
                let stroke = st.stroke.as_deref().unwrap_or(&look.node_stroke);
                let ink = st.color.as_deref().unwrap_or(&look.node_text);
                o.push_str("<g class=\"node usecase-element usecase-");
                o.push_str(uc.shape);
                o.push_str("\" data-id=\"");
                esc(&uc.id, &mut o);
                o.push_str("\">");
                let (rx, ry) = (nw / 2.0, nh / 2.0);
                if uc.shape == "ellipse" {
                    let _ = write!(o, "<ellipse cx=\"{cx:.1}\" cy=\"{cy:.1}\" rx=\"{rx:.1}\" ry=\"{ry:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{sw}\"{dash}/>");
                    if uc.business {
                        let sx = block.0 / 2.0 + 2.0;
                        let ex = rx - 2.0;
                        let on = |x: f32| ry * (1.0 - (x / rx).powi(2)).max(0.0).sqrt();
                        let _ = write!(o, "<path d=\"M{:.1},{:.1}L{:.1},{:.1}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"1\"/>", cx + sx, cy + on(sx), cx + ex, cy - on(ex));
                    }
                } else {
                    let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{nw:.1}\" height=\"{nh:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{sw}\"{dash}/>");
                }
                let top = cy - block.1 / 2.0;
                let mut ty = top;
                if let Some(s) = stereo {
                    lines(&mut o, s, cx, top, "middle", ink, "usecase-stereotype");
                    ty += s.h + gap;
                }
                lines(&mut o, lab, cx, ty, "middle", ink, "usecase-label");
                o.push_str("</g>");
            }
            Kind::Note { label: lab } => {
                let _ = write!(o, "<g class=\"node usecase-note\"><rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{nw:.1}\" height=\"{nh:.1}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1.3\"/>", look.note_fill, look.note_stroke);
                lines(&mut o, lab, cx, y + 10.0, "middle", &look.note_text, "noteLabel");
                o.push_str("</g>");
            }
            Kind::Json { t, title, key_w, value_w, title_h, rows } => {
                let jt = &doc.json_tables[*t];
                let fill = st.fill.as_deref().unwrap_or(&look.node_fill);
                let stroke = st.stroke.as_deref().unwrap_or(&look.node_stroke);
                let ink = st.color.as_deref().unwrap_or(&look.node_text);
                o.push_str("<g class=\"node usecase-json-table\" data-id=\"");
                esc(&jt.id, &mut o);
                let _ = write!(o, "\"><rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{nw:.1}\" height=\"{nh:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1\"/>");
                let inner = nw - 2.0;
                let _ = write!(o, "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{inner:.1}\" height=\"{title_h:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1\"/>", x + 1.0, y + 1.0);
                lines(&mut o, title, cx, y + 1.0 + 4.0, "middle", ink, "usecase-json-title");
                for (k, v, top, rh) in rows {
                    let ry = y + top;
                    let _ = write!(o, "<rect x=\"{:.1}\" y=\"{ry:.1}\" width=\"{key_w:.1}\" height=\"{rh:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1\"/><rect x=\"{:.1}\" y=\"{ry:.1}\" width=\"{value_w:.1}\" height=\"{rh:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1\"/>", x + 1.0, x + 1.0 + key_w);
                    lines(&mut o, k, x + 1.0 + key_w / 2.0, ry + (rh - k.h) / 2.0, "middle", ink, "usecase-json-key");
                    lines(&mut o, v, x + 1.0 + key_w + value_w / 2.0, ry + (rh - v.h) / 2.0, "middle", ink, "usecase-json-value");
                }
                o.push_str("</g>");
            }
        }
    }
    o.push_str("</g></svg>");
    let t3 = t0.elapsed();

    let mut notes = Vec::new();
    if skipped > 0 {
        notes.push(format!("{skipped} style properties are not drawn (only fill, stroke, stroke-width, stroke-dasharray and color are)"));
    }
    if !icons.is_empty() {
        notes.push(format!("icon actors are drawn as their frame alone (no icon set): {}", icons.join(", ")));
    }
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    Ok(Rendered { svg: o, notes, phases: (ms(t1), ms(t2 - t1), ms(t3 - t2)) })
}

/// the glyph of an actor around (0, 0); true when it is an icon frame whose icon is not drawn
fn glyph(o: &mut String, a: &Actor, fill: &str, stroke: &str, sw: &str, dash: &str, look: &Look) -> bool {
    let paint = format!("fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{sw}\"{dash}");
    let hollow = format!("fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{sw}\"{dash}");
    let _ = look;
    let mut icon = false;
    match a.r#type {
        "normal" => {
            let _ = write!(o, "<path d=\"M0,-12C6.63,-12 12,-17.37 12,-24C12,-30.63 6.63,-36 0,-36C-6.63,-36 -12,-30.63 -12,-24C-12,-17.37 -6.63,-12 0,-12ZM0,-12L0,8M-17,-5L17,-5M0,8L-15,28M0,8L15,28\" {paint}/>");
        }
        "hollow" => {
            let _ = write!(o, "<circle cx=\"0\" cy=\"-23\" r=\"9\" {hollow}/><path d=\"M-22,-10L22,-10L22,0L6,0L22,17L13,28L0,13L-13,28L-22,17L-6,0L-22,0Z\" {hollow}/>");
        }
        "awesome" => {
            let _ = write!(o, "<path d=\"M0,-34C7.18,-34 13,-28.18 13,-21C13,-13.82 7.18,-8 0,-8C-7.18,-8 -13,-13.82 -13,-21C-13,-28.18 -7.18,-34 0,-34ZM-24,25C-24,7 -14,-3 0,-3C14,-3 24,7 24,25C24,28 21,30 18,30L-18,30C-21,30 -24,28 -24,25Z\" {paint}/>");
        }
        _ => {
            let _ = write!(o, "<rect x=\"-26\" y=\"-28\" width=\"52\" height=\"52\" rx=\"4\" {paint}/>");
            icon = true;
        }
    }
    if a.business {
        let (x1, y1, x2, y2) = match a.r#type {
            "normal" => chord(-24.0, 12.0),
            "hollow" => chord(-23.0, 9.0),
            "awesome" => chord(-21.0, 13.0),
            _ => (12.0, -8.0, 26.0, -26.0),
        };
        let _ = write!(o, "<path d=\"M{x1:.2},{y1:.2}L{x2:.2},{y2:.2}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{sw}\"/>");
    }
    icon
}

fn chord(cy: f32, r: f32) -> (f32, f32, f32, f32) {
    let angle = std::f32::consts::FRAC_PI_3;
    let off = r * 0.6;
    let half = r * (1.0f32 - 0.36).sqrt();
    let (dx, dy) = (angle.cos(), -angle.sin());
    let cx = off * -dy;
    let my = cy + off * dx;
    (cx - half * dx, my - half * dy, cx + half * dx, my + half * dy)
}

/// lines of `lab` from `top`, centred on `x`
fn lines(o: &mut String, lab: &Lab, x: f32, top: f32, anchor: &str, fill: &str, class: &str) {
    let lh = lab.size * LH;
    let _ = write!(o, "<text");
    if !class.is_empty() {
        let _ = write!(o, " class=\"{class}\"");
    }
    let _ = write!(o, " font-size=\"{}\" text-anchor=\"{anchor}\" fill=\"{fill}\">", lab.size);
    if lab.lines.len() == 1 {
        // one line: the text's own x and y
        let _ = write!(o, "<tspan x=\"{x:.1}\" y=\"{:.2}\">", top + lh / 2.0 + lab.size * 0.33);
        esc(&lab.lines[0], o);
        o.push_str("</tspan>");
    } else {
        for (i, l) in lab.lines.iter().enumerate() {
            let _ = write!(o, "<tspan x=\"{x:.1}\" y=\"{:.2}\">", top + i as f32 * lh + lh / 2.0 + lab.size * 0.33);
            esc(l, o);
            o.push_str("</tspan>");
        }
    }
    o.push_str("</text>");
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

type Pt = (f32, f32);

/// how far a marker cuts the line short
fn trim_of(m: &str) -> f32 {
    match m {
        "point" => 7.0,
        "circle" => 6.6,
        "cross" => 6.5,
        "extension" => 17.0,
        _ => 0.0,
    }
}

/// A route as Mermaid draws it: straight runs, and a slanted step as an S-curve that leaves and
/// enters along the flow. The first and last points are pulled back by the marker's trim.
struct Geo {
    pts: Vec<Pt>,
    vertical: bool,
    /// tip and unit direction (pointing out of the line) at each end
    s: (Pt, Pt),
    e: (Pt, Pt),
}

fn unit(a: Pt, b: Pt) -> Pt {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx.hypot(dy);
    if l > 1e-3 { (dx / l, dy / l) } else { (1.0, 0.0) }
}

impl Geo {
    fn new(route: &[Pt], vertical: bool, trim_s: f32, trim_e: f32) -> Geo {
        let mut pts = route.to_vec();
        pts.dedup_by(|a, b| (a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05);
        if pts.len() < 2 {
            pts = vec![route[0], (route[0].0 + 1.0, route[0].1)];
        }
        let n = pts.len();
        // the end tangent is the flow's axis where the last step is slanted
        let tangent = |a: Pt, b: Pt| -> Pt {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            if dx.abs() > 1.0 && dy.abs() > 1.0 {
                if vertical { (0.0, dy.signum()) } else { (dx.signum(), 0.0) }
            } else {
                unit(a, b)
            }
        };
        let ds = tangent(pts[0], pts[1]);
        let de = tangent(pts[n - 1], pts[n - 2]);
        let s = pts[0];
        let e = pts[n - 1];
        let seg = |a: Pt, b: Pt| (b.0 - a.0).hypot(b.1 - a.1);
        if trim_s > 0.0 && seg(pts[0], pts[1]) > trim_s {
            pts[0] = (pts[0].0 + ds.0 * trim_s, pts[0].1 + ds.1 * trim_s);
        }
        if trim_e > 0.0 && seg(pts[n - 1], pts[n - 2]) > trim_e {
            pts[n - 1] = (pts[n - 1].0 + de.0 * trim_e, pts[n - 1].1 + de.1 * trim_e);
        }
        Geo { pts, vertical, s: (s, ds), e: (e, de) }
    }

    fn start(&self) -> (Pt, Pt) {
        self.s
    }
    fn end(&self) -> (Pt, Pt) {
        self.e
    }

    fn path(&self, o: &mut String) {
        let p = &self.pts;
        let _ = write!(o, "M{:.1},{:.1}", p[0].0, p[0].1);
        for w in p.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            if dx.abs() > 1.0 && dy.abs() > 1.0 {
                if self.vertical {
                    let m = a.1 + dy / 2.0;
                    let _ = write!(o, "C{:.1},{m:.1} {:.1},{m:.1} {:.1},{:.1}", a.0, b.0, b.0, b.1);
                } else {
                    let m = a.0 + dx / 2.0;
                    let _ = write!(o, "C{m:.1},{:.1} {m:.1},{:.1} {:.1},{:.1}", a.1, b.1, b.0, b.1);
                }
            } else {
                let _ = write!(o, "L{:.1},{:.1}", b.0, b.1);
            }
        }
    }
}

/// the marker at `tip`, `d` pointing back along the line
fn marker(o: &mut String, ty: &str, (tip, d): (Pt, Pt), line: &str, hollow: &str) {
    if ty == "none" {
        return;
    }
    // the tip is where the line met the node; the marker sits on it, pointing at the node
    let back = (d.0, d.1);
    let n = (-back.1, back.0);
    let at = |k: f32, w: f32| (tip.0 + back.0 * k + n.0 * w, tip.1 + back.1 * k + n.1 * w);
    match ty {
        "point" => {
            let (a, b) = (at(8.0, 4.0), at(8.0, -4.0));
            let _ = write!(o, "<path class=\"marker point\" d=\"M{:.1},{:.1}L{:.1},{:.1}L{:.1},{:.1}Z\" fill=\"{line}\" stroke=\"none\"/>", tip.0, tip.1, a.0, a.1, b.0, b.1);
        }
        "extension" => {
            let (a, b) = (at(17.0, 6.0), at(17.0, -6.0));
            let _ = write!(o, "<path class=\"marker extension\" d=\"M{:.1},{:.1}L{:.1},{:.1}L{:.1},{:.1}Z\" fill=\"{hollow}\" stroke=\"{line}\" stroke-width=\"1\" stroke-linejoin=\"miter\"/>", tip.0, tip.1, a.0, a.1, b.0, b.1);
        }
        "circle" => {
            let c = at(1.1 + 5.5, 0.0);
            let _ = write!(o, "<circle class=\"marker circle\" cx=\"{:.1}\" cy=\"{:.1}\" r=\"5.5\" fill=\"{line}\" stroke=\"none\"/>", c.0, c.1);
        }
        _ => {
            let (a, b, c, e) = (at(2.0, 4.5), at(11.0, -4.5), at(2.0, -4.5), at(11.0, 4.5));
            let _ = write!(o, "<path class=\"marker cross\" d=\"M{:.1},{:.1}L{:.1},{:.1}M{:.1},{:.1}L{:.1},{:.1}\" fill=\"none\" stroke=\"{line}\" stroke-width=\"2\"/>", a.0, a.1, b.0, b.1, c.0, c.1, e.0, e.1);
        }
    }
}

type Rect = (f32, f32, f32, f32);

/// Puts the two ends of a route on the faces of their nodes that face along the flow, at the
/// position of the neighbouring point; on an oval, on the oval and within the middle half.
fn attach(r: &mut [Pt], a: Rect, a_oval: bool, b: Rect, b_oval: bool, vertical: bool) {
    let n = r.len();
    if n < 2 {
        return;
    }
    let clamp = |v: f32, lo: f32, len: f32, oval: bool| if oval { v.clamp(lo + len / 4.0, lo + len * 0.75) } else { v.clamp(lo + len.min(20.0) / 2.0, lo + len - len.min(20.0) / 2.0) };
    // the point of the face `side` (-1: before, +1: after the node along the axis) at `across`
    let face = |rect: Rect, oval: bool, across: f32, side: f32| -> Pt {
        let (x, y, w, h) = rect;
        if vertical {
            let cx = clamp(across, x, w, oval);
            if oval {
                let (ex, ey) = (cx - (x + w / 2.0), h / 2.0);
                let dy = ey * (1.0 - (ex / (w / 2.0)).powi(2)).max(0.0).sqrt();
                (cx, y + h / 2.0 + side * dy)
            } else {
                (cx, if side > 0.0 { y + h } else { y })
            }
        } else {
            let cy = clamp(across, y, h, oval);
            if oval {
                let ey = cy - (y + h / 2.0);
                let dx = (w / 2.0) * (1.0 - (ey / (h / 2.0)).powi(2)).max(0.0).sqrt();
                (x + w / 2.0 + side * dx, cy)
            } else {
                (if side > 0.0 { x + w } else { x }, cy)
            }
        }
    };
    let (p0, p1) = (r[0], r[1]);
    let (along, across) = if vertical { (p1.1 - p0.1, p1.0) } else { (p1.0 - p0.0, p1.1) };
    if along.abs() > 0.5 {
        r[0] = face(a, a_oval, across, along.signum());
    }
    let (q0, q1) = (r[n - 1], r[n - 2]);
    let (along, across) = if vertical { (q1.1 - q0.1, q1.0) } else { (q1.0 - q0.0, q1.1) };
    if along.abs() > 0.5 {
        r[n - 1] = face(b, b_oval, across, along.signum());
    }
}
