//! Sequence diagrams end to end: Mermaid text -> model -> layout -> SVG.
//!
//! The geometry is Mermaid 13's own (see `layout.rs`); this file paints it: participant boxes and
//! `rect` blocks at the back, then participants with their lifelines, activation bars, fragment
//! frames, notes and messages, in Mermaid's stacking order. Every colour comes from the [`Look`],
//! so the diagram reads on every theme; participants are tinted from the theme's accents the way
//! Mermaid's redux look tints them.

use std::fmt::Write;

use serde_json::Value;

use super::layout::{self, Align, Cfg, FLay, Layout, MLay, PLay, Placed, Rect};
use super::model::Document;
use super::text::{Label, Tms};
use super::{Limits, parse_with};
use crate::look::{Accents, Look};
use crate::text::Metrics;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

/// `v` with up to two decimals, trailing zeros dropped
#[inline]
fn n(o: &mut String, v: f64) {
    let v = if v.is_finite() { v } else { 0.0 };
    let t = (v * 100.0).round() as i64;
    if t < 0 {
        o.push('-');
    }
    let a = t.unsigned_abs();
    let (int, frac) = (a / 100, a % 100);
    let _ = write!(o, "{int}");
    if frac != 0 {
        o.push('.');
        if frac % 10 == 0 {
            let _ = write!(o, "{}", frac / 10);
        } else {
            let _ = write!(o, "{frac:02}");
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

/// an attribute `name="n"`
fn attr(o: &mut String, name: &str, v: f64) {
    o.push(' ');
    o.push_str(name);
    o.push_str("=\"");
    n(o, v);
    o.push('"');
}

fn sattr(o: &mut String, name: &str, v: &str) {
    o.push(' ');
    o.push_str(name);
    o.push_str("=\"");
    esc(v, o);
    o.push('"');
}

/// a label as `<text>` centred (or anchored at an edge) on its box
fn text(o: &mut String, p: &Placed, class: &str, fill: &str, align: Option<Align>, root: f64) {
    text_at(o, &p.label, p.x, p.y, class, fill, align, root);
}

#[allow(clippy::too_many_arguments)]
fn text_at(o: &mut String, l: &Label, x: f64, y: f64, class: &str, fill: &str, align: Option<Align>, root: f64) {
    if l.lines.is_empty() {
        return;
    }
    // multi-line labels are anchored at the edge `messageAlign` / `noteAlign` names
    let (ax, anchor) = match (align, l.lines.len() > 1) {
        (Some(Align::Left), true) => (x, "start"),
        (Some(Align::Right), true) => (x + l.width, "end"),
        _ => (x + l.width / 2.0, "middle"),
    };
    o.push_str("<text");
    if !class.is_empty() {
        sattr(o, "class", class);
    }
    sattr(o, "fill", fill);
    if (l.size - root).abs() > 0.001 {
        attr(o, "font-size", l.size);
    }
    if l.lines.len() == 1 {
        attr(o, "x", ax);
        attr(o, "y", y + l.baseline);
        sattr(o, "text-anchor", anchor);
        o.push('>');
        esc(&l.lines[0], o);
    } else {
        sattr(o, "text-anchor", anchor);
        o.push_str(" xml:space=\"preserve\">");
        for (i, line) in l.lines.iter().enumerate() {
            o.push_str("<tspan");
            attr(o, "x", ax);
            attr(o, "y", y + l.baseline + i as f64 * l.line_height);
            o.push('>');
            esc(line, o);
            o.push_str("</tspan>");
        }
    }
    o.push_str("</text>");
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(x) => x.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|x| x.is_finite())
}

fn truthy(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match s.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn align(v: &Value) -> Option<Align> {
    match v.as_str()? {
        "left" => Some(Align::Left),
        "right" => Some(Align::Right),
        "center" => Some(Align::Center),
        _ => None,
    }
}

/// the settings that matter here, from the front matter's `config` and the `init` directives
fn config(src: &str) -> Cfg {
    let mut c = Cfg::default();
    if !src.contains("sequence") && !src.contains("wrap") {
        return c;
    }
    let mut top_size: Option<f64> = None;
    let mut sizes: [Option<f64>; 3] = [None; 3];
    for v in crate::flowchart::configs(src) {
        // an `init` directive may carry `wrap` in a nested `config`; its other settings are not read there
        if let Some(inner) = v.get("config").filter(|x| x.is_object()) {
            if let Some(b) = inner.get("wrap").and_then(truthy) {
                c.wrap = b;
            }
        }
        if let Some(b) = v.get("wrap").and_then(truthy) {
            c.wrap = b;
        }
        if let Some(x) = v.get("fontSize").and_then(font_px) {
            top_size = Some(x);
        }
        if let Some(b) = v.get("markdownAlwaysOn").and_then(truthy) {
            c.markdown_always = b;
        }
        let Some(s) = v.get("sequence").and_then(Value::as_object) else { continue };
        for (i, k) in ["actorFontSize", "messageFontSize", "noteFontSize"].iter().enumerate() {
            if let Some(x) = s.get(*k).and_then(font_px) {
                sizes[i] = Some(x);
            }
        }
        let len = |k: &str, d: &mut f64, min: f64| {
            if let Some(x) = s.get(k).and_then(num).filter(|x| (0.0..=1e4).contains(x)) {
                *d = x.max(min);
            }
        };
        let pair = |k: &str, d: &mut (f64, f64)| {
            if let Some(x) = s.get(k).and_then(num).filter(|x| (0.0..=1e4).contains(x)) {
                *d = (x, x);
            }
        };
        len("actorMargin", &mut c.actor_margin, 0.0);
        len("width", &mut c.width, 0.0);
        len("height", &mut c.height, 0.0);
        len("activationWidth", &mut c.activation_width, 1.0);
        len("wrapPadding", &mut c.wrap_padding, 0.0);
        len("labelBoxWidth", &mut c.label_box_width, 0.0);
        len("labelBoxHeight", &mut c.label_box_height, 0.0);
        len("diagramMarginX", &mut c.diagram_margin_x, 0.0);
        len("diagramMarginY", &mut c.diagram_margin_y, 0.0);
        len("bottomMarginAdj", &mut c.bottom_margin_adj, 0.0);
        pair("boxMargin", &mut c.box_margin);
        pair("boxTextMargin", &mut c.box_text_margin);
        pair("noteMargin", &mut c.note_margin);
        if let Some(b) = s.get("wrap").and_then(truthy) {
            c.wrap = b;
        }
        if let Some(b) = s.get("markdownAlwaysOn").and_then(truthy) {
            c.markdown_always = b;
        }
        if let Some(b) = s.get("mirrorActors").and_then(truthy) {
            c.mirror_actors = b;
        }
        if let Some(b) = s.get("rightAngles").and_then(truthy) {
            c.right_angles = b;
        }
        if let Some(b) = s.get("showSequenceNumbers").and_then(truthy) {
            c.show_sequence_numbers = b;
        }
        if let Some(b) = s.get("hideUnusedParticipants").and_then(truthy) {
            c.hide_unused_participants = b;
        }
        if let Some(b) = s.get("useMaxWidth").and_then(truthy) {
            c.use_max_width = b;
        }
        if let Some(a) = s.get("messageAlign").and_then(align) {
            c.message_align = a;
        }
        if let Some(a) = s.get("noteAlign").and_then(align) {
            c.note_align = a;
        }
    }
    // a set top-level `fontSize` comes before the theme's for participant, message and note text
    // (the title keeps the theme's); the per-kind sizes come before both
    c.top_size = top_size;
    c.set_sizes = sizes;
    c
}

/// a font size in px: a number, or a string such as `18px`
fn font_px(v: &Value) -> Option<f64> {
    match v {
        Value::Number(x) => x.as_f64(),
        Value::String(s) => s.trim().trim_end_matches("px").trim().parse().ok(),
        _ => None,
    }
    .filter(|x| *x > 0.0 && *x <= 1000.0)
}

/// the theme name in force: the `theme` argument, then the front matter's and the directives'
/// `theme`, as Mermaid applies them (any name, Mermaid's own included)
fn theme_name(theme: &str, src: &str) -> String {
    let mut name = theme.to_string();
    if src.contains("theme") {
        for c in crate::flowchart::configs(src) {
            for v in [c.get("config"), Some(&c)].into_iter().flatten() {
                if let Some(t) = v.get("theme").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) {
                    name = t.to_string();
                }
            }
        }
    }
    name
}

/// Mermaid draws its `base`, `forest`, `neutral`, `classic` and `classic-dark` themes with v12's
/// classic geometry (16 px text, plain boxes), and the rest with the redux look
fn is_classic(name: &str) -> bool {
    matches!(name, "base" | "forest" | "neutral" | "classic" | "classic-dark")
}

/// the preset a Mermaid theme name that eel has no preset for draws with
fn preset_for(name: &str) -> &str {
    match name {
        "classic" | "redux" | "redux-color" => "default",
        "classic-dark" | "redux-dark" | "redux-dark-color" => "dark",
        other => other,
    }
}

struct Tone {
    fill: String,
    stroke: String,
}

/// every colour the drawing uses: the look's, with Mermaid's sequence `themeVariables` applied
struct Colors {
    /// message lines, heads and number badges
    line: String,
    msg_text: String,
    lifeline: String,
    actor_text: String,
    actor_fill: Option<String>,
    actor_stroke: Option<String>,
    note_fill: String,
    note_stroke: String,
    note_text: String,
    tab_fill: String,
    tab_text: String,
    frame_stroke: String,
    loop_text: String,
    act_fill: Option<String>,
    act_stroke: Option<String>,
    number_text: String,
}

fn colors(look: &Look, src: &str) -> Colors {
    let mut tv: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    if src.contains("themeVariables") {
        for c in crate::flowchart::configs(src) {
            for v in [c.get("config"), Some(&c)].into_iter().flatten() {
                if let Some(m) = v.get("themeVariables").and_then(Value::as_object) {
                    for (k, val) in m {
                        if let Some(c) = val.as_str().and_then(crate::look::parse_color) {
                            tv.insert(k.clone(), c);
                        }
                    }
                }
            }
        }
    }
    let get = |k: &str| tv.get(k).cloned();
    let line = get("signalColor").unwrap_or_else(|| look.line.clone());
    let frame_stroke = get("labelBoxBorderColor").unwrap_or_else(|| if look.dark { look.line.clone() } else { crate::look::readable(&look.node_stroke, &look.bg, 3.0) });
    let tab_set = get("labelBoxBkgColor");
    let tab_fill = tab_set.clone().unwrap_or_else(|| look.node_fill.clone());
    Colors {
        msg_text: get("signalTextColor").unwrap_or_else(|| look.text.clone()),
        lifeline: get("actorLineColor").unwrap_or_else(|| line.clone()),
        actor_text: get("actorTextColor").unwrap_or_else(|| look.node_text.clone()),
        actor_fill: get("actorBkg"),
        actor_stroke: get("actorBorder"),
        note_fill: get("noteBkgColor").unwrap_or_else(|| look.note_fill.clone()),
        note_stroke: get("noteBorderColor").unwrap_or_else(|| look.note_stroke.clone()),
        note_text: get("noteTextColor").unwrap_or_else(|| look.note_text.clone()),
        tab_text: get("labelTextColor").unwrap_or_else(|| if tab_set.is_some() { look.on(&tab_fill) } else { look.node_text.clone() }),
        tab_fill,
        frame_stroke,
        loop_text: get("loopTextColor").unwrap_or_else(|| look.text.clone()),
        act_fill: get("activationBkgColor"),
        act_stroke: get("activationBorderColor"),
        number_text: get("sequenceNumberColor").unwrap_or_else(|| look.on(&line)),
        line,
    }
}

fn tones(doc: &Document, look: &Look, classic: bool, c: &Colors) -> Vec<Tone> {
    doc.participants
        .iter()
        .enumerate()
        .map(|(i, p)| match &look.accents {
            _ if c.actor_fill.is_some() || c.actor_stroke.is_some() => Tone { fill: c.actor_fill.clone().unwrap_or_else(|| look.node_fill.clone()), stroke: c.actor_stroke.clone().unwrap_or_else(|| look.node_stroke.clone()) },
            Accents::None => Tone { fill: look.node_fill.clone(), stroke: look.node_stroke.clone() },
            _ if classic => Tone { fill: look.node_fill.clone(), stroke: look.node_stroke.clone() },
            a => {
                let t = look.box_tone(a, &p.id, i, &look.node_text);
                Tone { fill: t.fill, stroke: t.stroke }
            }
        })
        .collect()
}

/// an author colour (`rect`, `box`): a CSS colour Mermaid accepts, else the fallback
fn author_color<'a>(c: &'a str, fallback: &'a str) -> &'a str {
    if !c.trim().is_empty() && super::parse::is_css_color(c.trim()) { c.trim() } else { fallback }
}

type Pt = (f64, f64);

/// `points` in a marker's units, placed with `ref_` on `at` and turned by `angle`
fn place(points: &[Pt], ref_: Pt, scale: f64, at: Pt, angle: f64) -> Vec<Pt> {
    let (cos, sin) = (angle.cos(), angle.sin());
    points
        .iter()
        .map(|&(px, py)| {
            let (dx, dy) = ((px - ref_.0) * scale, (py - ref_.1) * scale);
            (at.0 + dx * cos - dy * sin, at.1 + dx * sin + dy * cos)
        })
        .collect()
}

fn points_attr(o: &mut String, pts: &[Pt]) {
    o.push_str(" points=\"");
    for (i, &(x, y)) in pts.iter().enumerate() {
        if i > 0 {
            o.push(' ');
        }
        n(o, x);
        o.push(',');
        n(o, y);
    }
    o.push('"');
}

const MESSAGE_STROKE: f64 = 1.5;

fn head(o: &mut String, name: &str, at: Pt, angle: f64, color: &str) {
    let (paths, ref_, scale, stroked, sw): (&[&[Pt]], Pt, f64, bool, Option<f64>) = match name {
        "arrow" => (&[&[(-1.0, 0.0), (10.0, 5.0), (0.0, 10.0)]], (7.9, 5.0), 1.0, false, Some(1.0)),
        "open" => (&[&[(18.0, 7.0), (9.0, 13.0), (14.0, 7.0), (9.0, 1.0)]], (15.5, 7.0), MESSAGE_STROKE, false, None),
        "cross" => (&[&[(1.0, 2.0), (6.0, 7.0)], &[(6.0, 2.0), (1.0, 7.0)]], (4.0, 4.5), MESSAGE_STROKE, true, Some(4.0 / 3.0 * MESSAGE_STROKE)),
        "solidTop" => (&[&[(0.0, 0.0), (10.0, 8.0), (0.0, 8.0)]], (7.9, 7.25), 1.0, false, None),
        "solidBottom" => (&[&[(0.0, 0.0), (10.0, 0.0), (0.0, 8.0)]], (7.9, 0.75), 1.0, false, None),
        "stickTop" => (&[&[(0.0, 0.0), (7.0, 7.0)]], (7.5, 7.0), 1.0, true, Some(1.5)),
        _ => (&[&[(0.0, 7.0), (7.0, 0.0)]], (7.5, 0.0), 1.0, true, Some(1.5)),
    };
    for path in paths {
        let pts = place(path, ref_, scale, at, angle);
        if stroked {
            o.push_str("<polyline class=\"arrowhead\"");
            points_attr(o, &pts);
            o.push_str(" fill=\"none\"");
            sattr(o, "stroke", color);
            attr(o, "stroke-width", sw.unwrap_or(1.0));
        } else {
            o.push_str("<polygon class=\"arrowhead\"");
            points_attr(o, &pts);
            sattr(o, "fill", color);
            if let Some(w) = sw {
                sattr(o, "stroke", color);
                attr(o, "stroke-width", w);
            }
        }
        o.push_str("/>");
    }
}

struct Paint<'a> {
    cfg: &'a Cfg,
    tones: Vec<Tone>,
    c: Colors,
}

fn line(o: &mut String, class: &str, x1: f64, y1: f64, x2: f64, y2: f64, stroke: &str, sw: f64, dash: Option<&str>) {
    o.push_str("<line");
    if !class.is_empty() {
        sattr(o, "class", class);
    }
    attr(o, "x1", x1);
    attr(o, "y1", y1);
    attr(o, "x2", x2);
    attr(o, "y2", y2);
    sattr(o, "stroke", stroke);
    attr(o, "stroke-width", sw);
    if let Some(d) = dash {
        sattr(o, "stroke-dasharray", d);
    }
    o.push_str("/>");
}

fn rect_el(o: &mut String, class: &str, r: Rect, fill: &str, stroke: Option<(&str, f64)>, radius: f64) {
    o.push_str("<rect");
    if !class.is_empty() {
        sattr(o, "class", class);
    }
    attr(o, "x", r.x);
    attr(o, "y", r.y);
    attr(o, "width", r.w);
    attr(o, "height", r.h);
    if radius > 0.0 {
        attr(o, "rx", radius);
        attr(o, "ry", radius);
    }
    sattr(o, "fill", fill);
    if let Some((s, w)) = stroke {
        sattr(o, "stroke", s);
        attr(o, "stroke-width", w);
    }
    o.push_str("/>");
}

const STICK_HEAD: f64 = 10.0;
const STICK_HEAD_R: f64 = 15.0;
const STICK_NECK: f64 = 25.0;
const STICK_HIP: f64 = 45.0;
const STICK_ARMS: f64 = 33.0;
const STICK_FEET: f64 = 60.0;
const STICK_SPAN: f64 = 18.0;
const STICK_RIGHT_FOOT: f64 = 16.0;
const FIGURE_LABEL_HEIGHT: f64 = 65.0;
const FIGURE_STROKE: f64 = 2.0;
const FIGURE_RADIUS: f64 = 22.0;
const CONTROL_HEAD: ([Pt; 4], Pt) = ([(14.4, 5.6), (7.2, 10.4), (8.8, 5.6), (7.2, 0.8)], (11.0, 5.8));

fn circle(o: &mut String, cx: f64, cy: f64, r: f64) {
    o.push_str("<circle");
    attr(o, "cx", cx);
    attr(o, "cy", cy);
    attr(o, "r", r);
    o.push_str("/>");
}

fn plain_line(o: &mut String, x1: f64, y1: f64, x2: f64, y2: f64) {
    o.push_str("<line");
    attr(o, "x1", x1);
    attr(o, "y1", y1);
    attr(o, "x2", x2);
    attr(o, "y2", y2);
    o.push_str("/>");
}

/// one participant symbol (header or mirrored footer) and its label
fn symbol(o: &mut String, p: &PLay, y: f64, bottom: bool, tone: &Tone, paint: &Paint) {
    let cfg = paint.cfg;
    let figure = matches!(p.kind.as_str(), "actor" | "control" | "entity" | "boundary");
    let band = p.band;
    let glyph_bottom = band.map(|b| y + if bottom { b.bottom } else { b.top });
    o.push_str("<g class=\"");
    if figure {
        o.push_str("actor-man ");
    }
    o.push_str(if bottom { "actor-bottom" } else { "actor-top" });
    o.push_str("\">");
    let (fill, stroke) = (tone.fill.as_str(), tone.stroke.as_str());
    let box_attrs = |o: &mut String| {
        o.push_str(" class=\"actor\"");
        sattr(o, "fill", fill);
        sattr(o, "stroke", stroke);
        attr(o, "stroke-width", 2.0);
    };
    let cx = p.x + p.width / 2.0;
    match p.kind.as_str() {
        "actor" => {
            let (k, gy): (f64, Box<dyn Fn(f64) -> f64>) = match (band, glyph_bottom) {
                (Some(b), Some(gb)) => (b.height / FIGURE_LABEL_HEIGHT, Box::new(move |off| gb - (STICK_FEET - off) * (b.height / FIGURE_LABEL_HEIGHT))),
                _ => (1.0, Box::new(move |off| y + off)),
            };
            let gx = |off: f64| cx + off * k;
            o.push_str("<g");
            sattr(o, "fill", fill);
            sattr(o, "stroke", stroke);
            attr(o, "stroke-width", FIGURE_STROKE);
            o.push('>');
            plain_line(o, cx, gy(STICK_NECK), cx, gy(STICK_HIP));
            plain_line(o, gx(-STICK_SPAN), gy(STICK_ARMS), gx(STICK_SPAN), gy(STICK_ARMS));
            plain_line(o, gx(-STICK_SPAN), gy(STICK_FEET), cx, gy(STICK_HIP));
            plain_line(o, cx, gy(STICK_HIP), gx(STICK_RIGHT_FOOT), gy(STICK_FEET));
            circle(o, cx, gy(STICK_HEAD), STICK_HEAD_R * k);
            o.push_str("</g>");
        }
        "control" | "entity" | "boundary" => {
            let classic = match p.kind.as_str() {
                "control" => 32.0,
                "entity" => 31.0,
                _ => 33.0,
            };
            let (cy, r, k) = match (band, glyph_bottom) {
                (Some(b), Some(gb)) => (gb - b.height / 2.0, b.height / 2.0, b.height / 2.0 / FIGURE_RADIUS),
                _ => (y + classic, FIGURE_RADIUS, 1.0),
            };
            o.push_str("<g");
            sattr(o, "fill", fill);
            sattr(o, "stroke", stroke);
            attr(o, "stroke-width", FIGURE_STROKE);
            o.push('>');
            match p.kind.as_str() {
                "control" => {
                    circle(o, cx, cy, r);
                    let (pts, rf) = CONTROL_HEAD;
                    let placed = place(&pts, rf, FIGURE_STROKE * k.min(1.0), (cx, cy - r), 172.5f64.to_radians());
                    o.push_str("<polygon");
                    points_attr(o, &placed);
                    attr(o, "stroke-width", 1.2 * FIGURE_STROKE);
                    o.push_str("/>");
                }
                "entity" => {
                    circle(o, cx, cy, r);
                    plain_line(o, cx - r, cy + r, cx + r, cy + r);
                }
                _ => {
                    let bar = cx - 2.5 * r;
                    let tick = 10.0 * k;
                    plain_line(o, bar, cy, cx - 15.0 * k, cy);
                    plain_line(o, bar, cy - tick, bar, cy + tick);
                    circle(o, cx, cy, r);
                }
            }
            o.push_str("</g>");
        }
        "database" => {
            let third = p.width / 3.0;
            let rx = third / 2.0;
            let h = band.map_or(third, |b| b.height);
            let ry = (rx / (2.5 + third / 50.0)).min(h / 2.0);
            let y0 = glyph_bottom.map_or(y, |gb| gb - h - ry);
            let (x0, x1) = (p.x + third, p.x + 2.0 * third);
            let top = y0 + 2.0 * ry;
            o.push_str("<path");
            box_attrs(o);
            o.push_str(" d=\"");
            let pt = |o: &mut String, cmd: &str, a: f64, b: f64| {
                o.push_str(cmd);
                n(o, a);
                o.push(',');
                n(o, b);
            };
            let arc = |o: &mut String, x: f64, yy: f64| {
                o.push('A');
                n(o, rx);
                o.push(',');
                n(o, ry);
                o.push_str(" 0 0,0 ");
                n(o, x);
                o.push(',');
                n(o, yy);
            };
            pt(o, "M", x0, top);
            arc(o, x1, top);
            arc(o, x0, top);
            pt(o, "L", x0, y0 + h);
            arc(o, x1, y0 + h);
            pt(o, "L", x1, top);
            o.push_str("\"/>");
        }
        "collections" => {
            let off = layout::STACK_OFFSET;
            let h = p.height - p.stack_inset;
            o.push_str("<g>");
            rect_el(o, "actor", Rect { x: p.x, y, w: p.width, h }, fill, Some((stroke, 2.0)), 0.0);
            rect_el(o, "actor", Rect { x: p.x - off, y: y + off, w: p.width, h }, fill, Some((stroke, 2.0)), 0.0);
            o.push_str("</g>");
        }
        "queue" => {
            let h = p.height;
            let ry = h / 2.0;
            let rx = ry / (2.5 + h / 50.0);
            let (left, right) = (p.x + rx, p.x + p.width - rx);
            o.push_str("<g");
            box_attrs(o);
            o.push('>');
            let _ = write!(o, "<path d=\"M");
            n(o, left);
            o.push(',');
            n(o, y);
            let arc = |o: &mut String, x: f64, yy: f64| {
                o.push('A');
                n(o, rx);
                o.push(',');
                n(o, ry);
                o.push_str(" 0 0,0 ");
                n(o, x);
                o.push(',');
                n(o, yy);
            };
            arc(o, left, y + h);
            o.push('L');
            n(o, right);
            o.push(',');
            n(o, y + h);
            arc(o, right, y);
            o.push_str("Z\"/><path d=\"M");
            n(o, right);
            o.push(',');
            n(o, y);
            arc(o, right, y + h);
            o.push_str("\"/></g>");
        }
        _ => {
            let rect = Rect { x: p.x, y, w: p.width, h: p.height };
            rect_el(o, "actor", rect, fill, Some((stroke, 2.0)), cfg.actor_radius);
        }
    }
    let dx = if p.kind == "collections" { -layout::STACK_OFFSET } else { 0.0 };
    let label_y = if bottom { p.bottom_label_y.unwrap_or(p.label_y) } else { p.label_y };
    let ly = y + label_y - p.label.height / 2.0;
    text_at(o, &p.label, p.x + dx + p.width / 2.0 - p.label.width / 2.0, ly, if figure { "actor actor-man" } else { "actor actor-box" }, &paint.c.actor_text, None, cfg.font_size);
    o.push_str("</g>");
}

fn frame_lines(o: &mut String, f: &FLay, stroke: &str) {
    let r = f.rect;
    let (x2, y2) = (r.x + r.w, r.y + r.h);
    for (a, b, c, d) in [(r.x, r.y, x2, r.y), (x2, r.y, x2, y2), (r.x, y2, x2, y2), (r.x, r.y, r.x, y2)] {
        line(o, "loopLine", a, b, c, d, stroke, 2.0, Some("2, 2"));
    }
}

fn message(o: &mut String, m: &MLay, lifeline_x: &[f64], paint: &Paint) {
    let cfg = paint.cfg;
    let color = &paint.c.line;
    let text_color = &paint.c.msg_text;
    o.push_str("<g class=\"message\">");
    if let Some(l) = &m.label {
        text(o, l, "messageText", text_color, Some(cfg.message_align), cfg.font_size);
    }
    let dotted = m.arrow.contains("dotted");
    let (start, end) = layout::heads(m.arrow);
    let bidi = start.is_some() && end.is_some();
    let reverse = layout::reverse_arrow(m.arrow);
    let class = if dotted { "messageLine1" } else { "messageLine0" };
    let numbered = m.number.is_some();
    if let Some((right, bottom)) = m.self_loop {
        let (y, x) = (m.y, m.start_x);
        let x0 = x + if numbered && (start.is_some() || bidi) { 10.0 } else { 0.0 };
        let (end_angle, start_angle);
        o.push_str("<path");
        sattr(o, "class", class);
        o.push_str(" fill=\"none\"");
        sattr(o, "stroke", color);
        attr(o, "stroke-width", MESSAGE_STROKE);
        if dotted {
            o.push_str(" stroke-dasharray=\"3, 3\"");
        }
        o.push_str(" d=\"M");
        n(o, x0);
        o.push(',');
        n(o, y);
        if cfg.right_angles {
            for (a, b) in [(right, y), (right, bottom), (x, bottom)] {
                o.push('L');
                n(o, a);
                o.push(',');
                n(o, b);
            }
            end_angle = std::f64::consts::PI;
            start_angle = std::f64::consts::PI;
        } else {
            let drop = bottom - y;
            let c1 = (x0 + (right - x), y - drop / 2.0);
            let c2 = (right, y + drop * 1.5);
            o.push('C');
            for (a, b) in [c1, c2, (x, bottom)] {
                n(o, a);
                o.push(',');
                n(o, b);
                o.push(' ');
            }
            o.pop();
            end_angle = (bottom - c2.1).atan2(x - c2.0);
            start_angle = (c1.1 - y).atan2(c1.0 - x0) + std::f64::consts::PI;
        }
        o.push_str("\"/>");
        if let Some(h) = end {
            head(o, h, (x, bottom), end_angle, color);
        }
        if let Some(h) = start {
            head(o, h, (x0, y), start_angle, color);
        }
    } else {
        // moved clear of a sequence number, as v12 moved it
        let (mut x1, mut x2) = (m.start_x, m.stop_x);
        if numbered {
            let from_circle = matches!(m.central, Some("from") | Some("both"));
            const SHIFT: f64 = 6.0;
            if bidi {
                if x1 < x2 {
                    x1 += 2.0 * SHIFT;
                } else {
                    x1 -= SHIFT + if m.central.is_some() { 5.0 } else { 0.0 };
                    if from_circle {
                        x1 -= 7.5;
                    }
                }
            } else if reverse {
                if x2 > x1 {
                    x2 -= 2.0 * SHIFT;
                } else {
                    x2 -= SHIFT;
                    if from_circle {
                        x1 -= 7.5;
                    }
                }
                if m.central.is_some() {
                    x2 += 15.0;
                }
            } else {
                x1 += SHIFT;
            }
        }
        o.push_str("<line");
        sattr(o, "class", class);
        o.push_str(" fill=\"none\"");
        sattr(o, "stroke", color);
        attr(o, "stroke-width", MESSAGE_STROKE);
        if dotted {
            o.push_str(" stroke-dasharray=\"3, 3\"");
        }
        attr(o, "x1", x1);
        attr(o, "y1", m.y);
        attr(o, "x2", x2);
        attr(o, "y2", m.y);
        o.push_str("/>");
        let angle = if x2 >= x1 { 0.0 } else { std::f64::consts::PI };
        if let Some(h) = end {
            head(o, h, (x2, m.y), angle, color);
        }
        if let Some(h) = start {
            head(o, h, (x1, m.y), angle + std::f64::consts::PI, color);
        }
    }
    // central connections
    if let Some(central) = m.central {
        let mut from_x = lifeline_x[m.from];
        let mut to_x = lifeline_x[m.to];
        let offset = if from_x <= to_x { 16.5 } else { -16.5 };
        if numbered {
            if central == "to" && reverse {
                to_x -= offset;
            }
            if central == "from" && !reverse {
                from_x += offset;
            }
            if central == "both" {
                if reverse {
                    to_x -= offset;
                } else {
                    from_x += offset;
                }
            }
        }
        for (cond, cx) in [(matches!(central, "from" | "both"), from_x), (matches!(central, "to" | "both"), to_x)] {
            if cond {
                o.push_str("<circle class=\"centralConnection\"");
                attr(o, "cx", cx);
                attr(o, "cy", m.y);
                attr(o, "r", 5.0);
                sattr(o, "fill", color);
                o.push_str("/>");
            }
        }
    }
    // the sequence number badge
    if let Some((value, x)) = m.number {
        let t = fmt_number(value);
        let size = if t.len() > 5 { 7.0 } else if t.len() > 3 { 9.0 } else { 12.0 };
        o.push_str("<circle class=\"sequenceNumberCircle\"");
        attr(o, "cx", x);
        attr(o, "cy", m.y);
        attr(o, "r", layout::NUMBER_RADIUS);
        sattr(o, "fill", color);
        o.push_str("/><text class=\"sequenceNumber\"");
        attr(o, "x", x);
        attr(o, "y", m.y + 4.0);
        attr(o, "font-size", size);
        o.push_str(" text-anchor=\"middle\"");
        sattr(o, "fill", &paint.c.number_text);
        o.push('>');
        o.push_str(&t);
        o.push_str("</text>");
    }
    o.push_str("</g>");
}

/// JavaScript's `String(number)` for the two-decimal numbers autonumber makes
fn fmt_number(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }
}

fn write_svg(doc: &Document, lay: &Layout, cfg: &Cfg, look: &Look, src: &str) -> String {
    let b = lay.bounds;
    let mut o = String::with_capacity(2048 + lay.msgs.len() * 520 + lay.parts.len() * 1400 + lay.notes.len() * 420);
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"");
    for (i, v) in [b.x, b.y, b.w, b.h].into_iter().enumerate() {
        if i > 0 {
            o.push(' ');
        }
        n(&mut o, v);
    }
    o.push('"');
    attr(&mut o, "width", b.w.round());
    attr(&mut o, "height", b.h.round());
    sattr(&mut o, "font-family", &look.font);
    attr(&mut o, "font-size", cfg.font_size);
    o.push('>');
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
    rect_el(&mut o, "", b, &look.bg, None, 0.0);
    let c = colors(look, src);
    let paint = Paint { cfg, tones: Vec::new(), c };
    let paint = Paint { tones: tones(doc, look, cfg.glyph_band == 0.0, &paint.c), ..paint };

    // `box` groups behind their participants
    for bx in &lay.boxes {
        o.push_str("<g class=\"box\">");
        let fill = bx.color.as_deref().filter(|c| super::parse::is_css_color(c)).unwrap_or("none");
        // an author colour that is light would hide light text on a dark canvas: tint instead
        o.push_str("<rect class=\"rect\"");
        attr(&mut o, "x", bx.rect.x);
        attr(&mut o, "y", bx.rect.y);
        attr(&mut o, "width", bx.rect.w);
        attr(&mut o, "height", bx.rect.h);
        sattr(&mut o, "fill", fill);
        if look.dark && fill != "none" {
            o.push_str(" fill-opacity=\".35\"");
        }
        sattr(&mut o, "stroke", &look.cluster_stroke);
        o.push_str("/>");
        if let Some(l) = &bx.label {
            text(&mut o, l, "text", &look.text, None, cfg.font_size);
        }
        o.push_str("</g>");
    }
    // `rect` blocks
    for r in &lay.rects {
        let fill = author_color(&r.color, &look.cluster_fill);
        o.push_str("<rect class=\"rect\"");
        attr(&mut o, "x", r.rect.x);
        attr(&mut o, "y", r.rect.y);
        attr(&mut o, "width", r.rect.w);
        attr(&mut o, "height", r.rect.h);
        sattr(&mut o, "fill", fill);
        if look.dark && fill != look.cluster_fill {
            o.push_str(" fill-opacity=\".35\"");
        }
        o.push_str("/>");
    }
    // participants: lifelines, then the boxes and symbols
    for p in &lay.parts {
        let tone = &paint.tones[p.index];
        o.push_str("<g class=\"participant participant-");
        o.push_str(&p.kind);
        o.push_str("\">");
        let (x, y1, y2) = p.lifeline;
        if y2 > y1 {
            line(&mut o, "actor-line", x, y1, x, y2, &paint.c.lifeline, 2.0, None);
        }
        symbol(&mut o, p, p.top, false, tone, &paint);
        if let Some(bot) = p.bottom {
            symbol(&mut o, p, bot, true, tone, &paint);
        }
        o.push_str("</g>");
    }
    // activation bars
    for a in &lay.acts {
        let tone = &paint.tones[a.participant];
        let (fill, stroke) = (paint.c.act_fill.as_ref().unwrap_or(&tone.fill), paint.c.act_stroke.as_ref().unwrap_or(&tone.stroke));
        rect_el(&mut o, &format!("activation{}", a.depth % 3), Rect { x: a.x, y: a.y, w: a.w, h: a.h }, fill, Some((stroke, 1.0)), 0.0);
    }
    // fragment frames: a border that reads on the canvas and on the boxes and blocks behind it
    let frame_stroke = paint.c.frame_stroke.clone();
    for f in &lay.frags {
        o.push_str("<g class=\"fragment fragment-");
        o.push_str(f.kind);
        o.push_str("\">");
        frame_lines(&mut o, f, &frame_stroke);
        let t = f.tab;
        let cut = 7.0f64.min(t.h).min(t.w / 1.2);
        o.push_str("<polygon class=\"labelBox\"");
        points_attr(&mut o, &[(t.x, t.y), (t.x + t.w, t.y), (t.x + t.w, t.y + t.h - cut), (t.x + t.w - cut * 1.2, t.y + t.h), (t.x, t.y + t.h)]);
        sattr(&mut o, "fill", &paint.c.tab_fill);
        sattr(&mut o, "stroke", &frame_stroke);
        o.push_str("/>");
        text(&mut o, &f.tab_label, "labelText", &paint.c.tab_text, None, cfg.font_size);
        if let Some(l) = &f.title {
            text(&mut o, l, "loopText", &paint.c.loop_text, None, cfg.font_size);
        }
        for s in &f.sections {
            o.push_str("<g class=\"loopSection\">");
            line(&mut o, "loopLine", f.rect.x, s.y, f.rect.x + f.rect.w, s.y, &frame_stroke, 2.0, Some("3, 3"));
            if let Some(l) = &s.label {
                text(&mut o, l, "sectionTitle", &paint.c.loop_text, None, cfg.font_size);
            }
            o.push_str("</g>");
        }
        o.push_str("</g>");
    }
    // notes
    for nt in &lay.notes {
        o.push_str("<g class=\"note-");
        o.push_str(nt.placement);
        o.push_str("\">");
        rect_el(&mut o, "note", nt.rect, &paint.c.note_fill, Some((&paint.c.note_stroke, 1.0)), 0.0);
        text(&mut o, &nt.label, "noteText", &paint.c.note_text, Some(cfg.note_align), cfg.font_size);
        o.push_str("</g>");
    }
    // messages
    let mut lifeline_x = vec![0.0; doc.participants.len()];
    for p in &lay.parts {
        lifeline_x[p.index] = p.lifeline.0;
    }
    for m in &lay.msgs {
        message(&mut o, m, &lifeline_x, &paint);
    }
    if let Some(t) = &lay.title {
        text(&mut o, t, "sequenceTitle", &look.text, None, cfg.font_size);
    }
    o.push_str("</svg>");
    o
}

/// Draw a Mermaid sequence diagram as SVG, in `theme` (a preset name or theme file).
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let name = theme_name(theme, src);
    // a theme named in the text that is not one of eel's presets draws with its nearest one
    let look = if crate::look::PRESETS.contains(&name.as_str()) || name == theme { Look::resolve(Some(theme), Some(src), "paper")? } else { Look::resolve(Some(preset_for(&name)), Some(src), "paper").or_else(|_| Look::resolve(Some(theme), Some(src), "paper"))? };
    // Mermaid's nesting limit stays: layout recurses through blocks
    let doc = parse_with(src, &Limits { max_depth: Limits::MERMAID.max_depth, ..Limits::NONE })?;
    let mut cfg = config(src);
    if is_classic(&name) {
        cfg.glyph_band = 0.0;
        cfg.message_end_gap = 0.0;
        cfg.label_box_extra = 0.0;
        cfg.footer_padding = 0.0;
        cfg.actor_radius = 3.0;
        cfg.font_size = 16.0;
    }
    // text sizes: the theme's, then a set top-level `fontSize`, then the per-kind sizes
    let base = cfg.top_size.unwrap_or(cfg.font_size);
    cfg.sizes = [cfg.set_sizes[0].unwrap_or(base), cfg.set_sizes[1].unwrap_or(base), cfg.set_sizes[2].unwrap_or(base), cfg.font_size];
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tms::new(&metrics, cfg.sizes, cfg.markdown_always);
    let mut notes = Vec::new();
    if doc.participants.iter().any(|p| p.links.is_some() || p.properties.is_some()) {
        notes.push("participant links and properties are parsed but not drawn (a static SVG has no popup menu)".to_string());
    }
    let t1 = t0.elapsed();
    let lay = layout::layout(&doc, &cfg, &tm);
    let t2 = t0.elapsed();
    let svg = write_svg(&doc, &lay, &cfg, &look, src);
    let t3 = t0.elapsed();
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    Ok(Rendered { svg, notes, phases: (ms(t1), ms(t2 - t1), ms(t3 - t2)) })
}
