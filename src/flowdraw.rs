//! Drawing a laid-out flowchart as SVG.
//!
//! `Flow` is the renderer's own view of a flowchart (nodes with a shape, a label and a style;
//! edges with a stroke, heads and a label; subgraphs). Parsing builds one, `size_nodes` gives
//! the layout engine each box's size, and `draw` writes the SVG from the layout's positions and
//! routes. The SVG is written straight into one pre-sized buffer.

use crate::lines::{Lines, Route};
use crate::text::Metrics;
use std::fmt::Write;

pub const FONT: f32 = 14.0;
const LINE_H: f32 = 20.0;
const PAD_X: f32 = 16.0;
const PAD_Y: f32 = 10.0;
/// labels wrap at this width, like Mermaid's `wrappingWidth`
const WRAP: f32 = 200.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Rect,
    Round,
    Stadium,
    Subroutine,
    Cylinder,
    Circle,
    DoubleCircle,
    Diamond,
    Hexagon,
    LeanRight,
    LeanLeft,
    Trapezoid,
    InvTrapezoid,
    Odd,
    Ellipse,
    /// text with no outline
    Text,
    SmallCircle,
    FramedCircle,
    FilledCircle,
    Fork,
    NotchRect,
    LinRect,
    Doc,
    Delay,
    HCyl,
    Tri,
    FlipTri,
    CrossCirc,
    Hourglass,
    DivRect,
    WinPane,
    StRect,
    SlRect,
    NotchPent,
}

impl Shape {
    /// a shape from Mermaid's names (`square`, `round`, `diamond`, ... and the `@{ shape: }` aliases)
    pub fn from_name(name: &str) -> Shape {
        // Mermaid's shape groups: the first name, then its aliases (`@{ shape: }` and the bracket forms)
        match name {
            "square" | "rect" | "proc" | "process" | "rectangle" | "squareRect" | "note" | "task" => Shape::Rect,
            "round" | "rounded" | "event" | "roundedRect" | "state" => Shape::Round,
            "stadium" | "terminal" | "pill" => Shape::Stadium,
            "subroutine" | "fr-rect" | "subprocess" | "subproc" | "framed-rectangle" => Shape::Subroutine,
            "cylinder" | "cyl" | "db" | "database" | "lin-cyl" | "disk" | "lined-cylinder" => Shape::Cylinder,
            "circle" | "circ" => Shape::Circle,
            "doublecircle" | "dbl-circ" | "double-circle" => Shape::DoubleCircle,
            "diamond" | "diam" | "decision" | "question" | "rhombus" => Shape::Diamond,
            "hex" | "hexagon" | "prepare" => Shape::Hexagon,
            "lean_right" | "lean-r" | "lean-right" | "in-out" | "parallelogram" => Shape::LeanRight,
            "lean_left" | "lean-l" | "lean-left" | "out-in" => Shape::LeanLeft,
            "trapezoid" | "trap-b" | "priority" | "trapezoid-bottom" => Shape::Trapezoid,
            "inv_trapezoid" | "trap-t" | "manual" | "trapezoid-top" | "inv-trapezoid" => Shape::InvTrapezoid,
            "odd" | "rect_left_inv_arrow" | "odd-shape" | "flag" | "paper-tape" => Shape::Odd,
            "ellipse" => Shape::Ellipse,
            "text" => Shape::Text,
            "sm-circ" | "start" | "small-circle" | "stateStart" => Shape::SmallCircle,
            "fr-circ" | "stop" | "framed-circle" | "stateEnd" => Shape::FramedCircle,
            "f-circ" | "junction" | "filled-circle" => Shape::FilledCircle,
            "fork" | "join" | "forkJoin" => Shape::Fork,
            "notch-rect" | "card" | "notched-rectangle" => Shape::NotchRect,
            "lin-rect" | "lined-rectangle" | "lined-process" | "lin-proc" | "shaded-process" => Shape::LinRect,
            "doc" | "document" | "lin-doc" | "lined-document" | "tag-doc" | "tagged-document" => Shape::Doc,
            "delay" | "half-rounded-rectangle" => Shape::Delay,
            "h-cyl" | "das" | "horizontal-cylinder" => Shape::HCyl,
            "tri" | "extract" | "triangle" => Shape::Tri,
            "flip-tri" | "manual-file" | "flipped-triangle" => Shape::FlipTri,
            "cross-circ" | "summary" | "crossed-circle" => Shape::CrossCirc,
            "hourglass" | "collate" => Shape::Hourglass,
            "div-rect" | "div-proc" | "divided-rectangle" | "divided-process" => Shape::DivRect,
            "win-pane" | "internal-storage" | "window-pane" => Shape::WinPane,
            "st-rect" | "procs" | "processes" | "stacked-rectangle" | "docs" | "documents" | "st-doc" | "stacked-document" => Shape::StRect,
            "sl-rect" | "manual-input" | "sloped-rectangle" => Shape::SlRect,
            "notch-pent" | "loop-limit" | "notched-pentagon" => Shape::NotchPent,
            "tag-rect" | "tagged-rectangle" | "tag-proc" | "tagged-process" | "bow-rect" | "stored-data" | "bow-tie-rectangle" | "curv-trap" | "curved-trapezoid" | "display" | "datastore" | "data-store" | "folder" | "directory" | "brace" | "comment" | "brace-l" | "bolt" | "com-link" | "lightning-bolt" => Shape::Rect,
            _ => Shape::Rect,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    Normal,
    Thick,
    Dotted,
    Invisible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Head {
    None,
    Arrow,
    Circle,
    Cross,
}

/// what `style`, `classDef` and `linkStyle` change
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub stroke_width: Option<String>,
    pub color: Option<String>,
    pub dash: Option<String>,
}

impl Style {
    /// apply `key:value` lines in order (later lines win); returns how many were not understood
    pub fn apply(&mut self, lines: &[String]) -> usize {
        let mut skipped = 0;
        for line in lines {
            let Some((k, v)) = line.split_once(':') else {
                skipped += 1;
                continue;
            };
            let v = v.trim().trim_end_matches("!important").trim();
            let safe = !v.is_empty() && v.len() <= 60 && v.chars().all(|c| c.is_ascii_alphanumeric() || "#(),.% -/".contains(c));
            match (k.trim(), safe) {
                ("fill", true) => self.fill = Some(v.into()),
                ("stroke", true) => self.stroke = Some(v.into()),
                ("stroke-width", true) => self.stroke_width = Some(v.trim_end_matches("px").into()),
                ("color", true) => self.color = Some(v.into()),
                ("stroke-dasharray", true) => self.dash = Some(v.into()),
                _ => skipped += 1,
            }
        }
        skipped
    }
}

pub struct Node {
    pub id: String,
    /// plain text; `\n` separates lines (`<br>` already converted), tags and markdown stripped
    pub label: String,
    pub shape: Shape,
    pub style: Style,
}

pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub stroke: Stroke,
    pub start: Head,
    pub end: Head,
    pub label: String,
    pub style: Style,
    /// the link names a subgraph at this end: the line stops at the subgraph's border
    pub from_cluster: Option<usize>,
    pub to_cluster: Option<usize>,
    /// ranks the link spans at least (Mermaid's link length: `-->` is 1, `--->` is 2)
    pub min_len: u32,
    pub curve: Option<String>,
}

pub struct Cluster {
    pub title: String,
    pub style: Style,
}

pub struct Flow {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub clusters: Vec<Cluster>,
}

pub use crate::look::Look as Palette;

/// a node's size and its wrapped label, for the layout engine and the drawing
pub struct Sized {
    pub w: f32,
    pub h: f32,
    pub lines: Vec<String>,
}

/// greedy word wrap at `WRAP` px; explicit line breaks stay
pub fn wrap(m: &Metrics, text: &str, size: f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        let mut lw = 0.0;
        let space = m.width(" ", size);
        for word in para.split(' ').filter(|w| !w.is_empty()) {
            let ww = m.width(word, size);
            if !line.is_empty() && lw + space + ww > WRAP {
                out.push(std::mem::take(&mut line));
                lw = 0.0;
            }
            if !line.is_empty() {
                line.push(' ');
                lw += space;
            }
            line.push_str(word);
            lw += ww;
        }
        out.push(line);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// the box a label needs in a shape, as (width, height)
fn fit(shape: Shape, tw: f32, th: f32) -> (f32, f32) {
    let (w, h) = (tw + 2.0 * PAD_X, th + 2.0 * PAD_Y);
    match shape {
        Shape::Rect | Shape::Round | Shape::Text => (w.max(40.0), h.max(34.0)),
        Shape::Stadium => (w + h * 0.5, h.max(34.0)),
        Shape::Subroutine => (w + 16.0, h.max(34.0)),
        Shape::Cylinder => (w.max(50.0), h + 22.0),
        Shape::Circle => {
            let d = tw.hypot(th) + 2.0 * PAD_Y;
            (d.max(40.0), d.max(40.0))
        }
        Shape::DoubleCircle => {
            let d = tw.hypot(th) + 2.0 * PAD_Y + 10.0;
            (d.max(48.0), d.max(48.0))
        }
        // a rhombus whose inscribed label box is w x h
        Shape::Diamond => ((w + h).max(60.0), (w + h).max(60.0) * 0.62),
        Shape::Hexagon => (w + h * 0.6, h.max(34.0)),
        Shape::LeanRight | Shape::LeanLeft | Shape::Trapezoid | Shape::InvTrapezoid => (w + h * 0.6, h.max(34.0)),
        Shape::Odd => (w + h * 0.4, h.max(34.0)),
        Shape::Ellipse => (w * 1.3, h * 1.25),
        Shape::SmallCircle | Shape::FilledCircle => (14.0, 14.0),
        Shape::FramedCircle => (20.0, 20.0),
        Shape::Fork => (80.0, 8.0),
        Shape::NotchRect | Shape::LinRect | Shape::DivRect | Shape::WinPane | Shape::StRect | Shape::SlRect => (w.max(40.0) + 6.0, h.max(34.0) + 4.0),
        Shape::Doc => (w.max(40.0), h.max(34.0) + 12.0),
        Shape::Delay => (w + h * 0.5, h.max(34.0)),
        Shape::HCyl => (w + 24.0, h.max(34.0)),
        Shape::Tri | Shape::FlipTri => (w * 1.5, h * 1.5),
        Shape::CrossCirc => {
            let d = tw.hypot(th) + 2.0 * PAD_Y;
            (d.max(40.0), d.max(40.0))
        }
        Shape::Hourglass => (60.0, 60.0),
        Shape::NotchPent => (w + 12.0, h.max(34.0)),
    }
}

pub fn size_nodes(flow: &Flow, m: &Metrics) -> Vec<Sized> {
    flow.nodes
        .iter()
        .map(|n| {
            let lines = wrap(m, &n.label, FONT);
            let tw = lines.iter().map(|l| m.width(l, FONT)).fold(0.0, f32::max);
            let th = lines.len() as f32 * LINE_H;
            let (w, h) = fit(n.shape, tw, th);
            Sized { w, h, lines }
        })
        .collect()
}

/// an edge label's box (width, height): the text plus a little room
pub fn label_size(m: &Metrics, text: &str) -> (f32, f32) {
    let lines = wrap(m, text, FONT - 1.0);
    let w = lines.iter().map(|l| m.width(l, FONT - 1.0)).fold(0.0, f32::max);
    (w + 10.0, lines.len() as f32 * (LINE_H - 2.0) + 6.0)
}

/// where a laid-out flowchart is: top-left of each node, polylines for edges, label boxes
/// (top-left) and cluster rectangles (x, y, w, h)
pub struct Placed<'a> {
    pub pos: &'a [(f32, f32)],
    pub routes: &'a [Vec<(f32, f32)>],
    pub labels: &'a [Option<(f32, f32)>],
    pub clusters: &'a [(f32, f32, f32, f32)],
    pub size: (f32, f32),
    pub drawn: &'a [Option<Route>],
    pub label_sizes: &'a [(f32, f32)],
}

fn esc(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 0x20 && c != '\n' => {}
            c => out.push(c),
        }
    }
}

/// the outline of a shape as SVG, filled and stroked with `attrs`
fn shape_svg(o: &mut String, shape: Shape, x: f32, y: f32, w: f32, h: f32, attrs: &str) {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    match shape {
        Shape::Rect | Shape::Text => {
            let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" {attrs}/>");
        }
        Shape::Round => {
            let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" rx=\"8\" {attrs}/>");
        }
        Shape::Stadium => {
            let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" rx=\"{:.1}\" {attrs}/>", h / 2.0);
        }
        Shape::Subroutine => {
            let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" {attrs}/><path d=\"M{:.1},{y:.1}V{:.1}M{:.1},{y:.1}V{:.1}\" fill=\"none\" {}/>", x + 8.0, y + h, x + w - 8.0, y + h, stroke_attrs(attrs));
        }
        Shape::Cylinder => {
            let ry = (h * 0.12).clamp(6.0, 12.0);
            let rx = w / 2.0;
            let _ = write!(o, "<path d=\"M{x:.1},{:.1}A{rx:.1},{ry:.1} 0 0 1 {:.1},{:.1}V{:.1}A{rx:.1},{ry:.1} 0 0 1 {x:.1},{:.1}Z\" {attrs}/><path d=\"M{x:.1},{:.1}A{rx:.1},{ry:.1} 0 0 0 {:.1},{:.1}\" fill=\"none\" {}/>", y + ry, x + w, y + ry, y + h - ry, y + h - ry, y + ry, x + w, y + ry, stroke_attrs(attrs));
        }
        Shape::Circle => {
            let _ = write!(o, "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{:.1}\" {attrs}/>", w.min(h) / 2.0);
        }
        Shape::DoubleCircle => {
            let r = w.min(h) / 2.0;
            let _ = write!(o, "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{r:.1}\" {attrs}/><circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{:.1}\" fill=\"none\" {}/>", r - 5.0, stroke_attrs(attrs));
        }
        Shape::Ellipse => {
            let _ = write!(o, "<ellipse cx=\"{cx:.1}\" cy=\"{cy:.1}\" rx=\"{:.1}\" ry=\"{:.1}\" {attrs}/>", w / 2.0, h / 2.0);
        }
        Shape::Diamond => {
            let _ = write!(o, "<polygon points=\"{cx:.1},{y:.1} {:.1},{cy:.1} {cx:.1},{:.1} {x:.1},{cy:.1}\" {attrs}/>", x + w, y + h);
        }
        Shape::Hexagon => {
            let d = (h / 2.0).min(w / 3.0);
            let _ = write!(o, "<polygon points=\"{:.1},{y:.1} {:.1},{y:.1} {:.1},{cy:.1} {:.1},{:.1} {:.1},{:.1} {x:.1},{cy:.1}\" {attrs}/>", x + d, x + w - d, x + w, x + w - d, y + h, x + d, y + h);
        }
        Shape::LeanRight | Shape::LeanLeft | Shape::Trapezoid | Shape::InvTrapezoid => {
            let d = (h * 0.3).min(w / 3.0);
            let (tl, tr, br, bl) = match shape {
                Shape::LeanRight => ((x + d, y), (x + w, y), (x + w - d, y + h), (x, y + h)),
                Shape::LeanLeft => ((x, y), (x + w - d, y), (x + w, y + h), (x + d, y + h)),
                Shape::Trapezoid => ((x + d, y), (x + w - d, y), (x + w, y + h), (x, y + h)),
                _ => ((x, y), (x + w, y), (x + w - d, y + h), (x + d, y + h)),
            };
            let _ = write!(o, "<polygon points=\"{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}\" {attrs}/>", tl.0, tl.1, tr.0, tr.1, br.0, br.1, bl.0, bl.1);
        }
        Shape::Odd => {
            // a flag: the left edge has a notch
            let d = (h * 0.3).min(w / 3.0);
            let _ = write!(o, "<polygon points=\"{x:.1},{y:.1} {:.1},{y:.1} {:.1},{:.1} {x:.1},{:.1} {:.1},{cy:.1}\" {attrs}/>", x + w, x + w, y + h, y + h, x + d);
        }
        Shape::SmallCircle | Shape::FilledCircle => {
            let _ = write!(o, "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{:.1}\" {} fill=\"{}\"/>", w.min(h) / 2.0, stroke_attrs(attrs), stroke_color(attrs));
        }
        Shape::FramedCircle => {
            let r = w.min(h) / 2.0;
            let _ = write!(o, "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{r:.1}\" fill=\"none\" {}/><circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{:.1}\" fill=\"{}\"/>", stroke_attrs(attrs), r - 4.0, stroke_color(attrs));
        }
        Shape::Fork => {
            let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" rx=\"2\" fill=\"{}\"/>", stroke_color(attrs));
        }
        Shape::NotchRect => {
            let d = 10.0f32.min(h / 3.0);
            let _ = write!(o, "<polygon points=\"{:.1},{y:.1} {:.1},{y:.1} {:.1},{:.1} {x:.1},{:.1} {x:.1},{:.1}\" {attrs}/>", x + d, x + w, x + w, y + h, y + h, y + d);
        }
        Shape::LinRect => {
            let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" {attrs}/><path d=\"M{:.1},{y:.1}V{:.1}\" fill=\"none\" {}/>", x + 8.0, y + h, stroke_attrs(attrs));
        }
        Shape::DivRect => {
            let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" {attrs}/><path d=\"M{x:.1},{:.1}H{:.1}\" fill=\"none\" {}/>", y + 8.0, x + w, stroke_attrs(attrs));
        }
        Shape::WinPane => {
            let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" {attrs}/><path d=\"M{:.1},{y:.1}V{:.1}M{x:.1},{:.1}H{:.1}\" fill=\"none\" {}/>", x + 8.0, y + h, y + 8.0, x + w, stroke_attrs(attrs));
        }
        Shape::StRect => {
            let _ = write!(o, "<rect x=\"{:.1}\" y=\"{y:.1}\" width=\"{:.1}\" height=\"{:.1}\" {attrs}/><rect x=\"{x:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" {attrs}/>", x + 6.0, w - 6.0, h - 6.0, y + 6.0, w - 6.0, h - 6.0);
        }
        Shape::SlRect => {
            let d = 10.0f32.min(h / 3.0);
            let _ = write!(o, "<polygon points=\"{x:.1},{:.1} {:.1},{y:.1} {:.1},{y:.1} {:.1},{:.1} {x:.1},{:.1}\" {attrs}/>", y + d, x + w, x + w, x + w, y + h, y + h);
        }
        Shape::Doc => {
            let b = h - 8.0;
            let _ = write!(o, "<path d=\"M{x:.1},{y:.1}H{:.1}V{:.1}C{:.1},{:.1} {:.1},{:.1} {x:.1},{:.1}Z\" {attrs}/>", x + w, y + b, x + w * 0.75, y + b - 10.0, x + w * 0.25, y + b + 12.0, y + b);
        }
        Shape::Delay => {
            let _ = write!(o, "<path d=\"M{x:.1},{y:.1}H{:.1}A{:.1},{:.1} 0 0 1 {:.1},{:.1}H{x:.1}Z\" {attrs}/>", x + w - h / 2.0, h / 2.0, h / 2.0, x + w - h / 2.0, y + h);
        }
        Shape::HCyl => {
            let rx = (w * 0.1).clamp(6.0, 12.0);
            let ry = h / 2.0;
            let _ = write!(o, "<path d=\"M{:.1},{y:.1}H{:.1}A{rx:.1},{ry:.1} 0 0 1 {:.1},{:.1}H{:.1}A{rx:.1},{ry:.1} 0 0 1 {:.1},{y:.1}Z\" {attrs}/><path d=\"M{:.1},{y:.1}A{rx:.1},{ry:.1} 0 0 0 {:.1},{:.1}\" fill=\"none\" {}/>", x + rx, x + w - rx, x + w - rx, y + h, x + rx, x + rx, x + rx, x + rx, y + h, stroke_attrs(attrs));
        }
        Shape::Tri => {
            let _ = write!(o, "<polygon points=\"{cx:.1},{y:.1} {:.1},{:.1} {x:.1},{:.1}\" {attrs}/>", x + w, y + h, y + h);
        }
        Shape::FlipTri => {
            let _ = write!(o, "<polygon points=\"{x:.1},{y:.1} {:.1},{y:.1} {cx:.1},{:.1}\" {attrs}/>", x + w, y + h);
        }
        Shape::CrossCirc => {
            let r = w.min(h) / 2.0;
            let k = r * 0.7071;
            let _ = write!(o, "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{r:.1}\" {attrs}/><path d=\"M{:.1},{:.1}L{:.1},{:.1}M{:.1},{:.1}L{:.1},{:.1}\" fill=\"none\" {}/>", cx - k, cy - k, cx + k, cy + k, cx - k, cy + k, cx + k, cy - k, stroke_attrs(attrs));
        }
        Shape::Hourglass => {
            let _ = write!(o, "<polygon points=\"{x:.1},{y:.1} {:.1},{y:.1} {x:.1},{:.1} {:.1},{:.1}\" {attrs}/>", x + w, y + h, x + w, y + h);
        }
        Shape::NotchPent => {
            let d = 10.0f32.min(h / 3.0);
            let _ = write!(o, "<polygon points=\"{:.1},{y:.1} {:.1},{y:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {x:.1},{:.1}\" {attrs}/>", x + d, x + w - d, x + w, y + d, x + w, y + h, x, y + h, y + d);
        }
    }
}

/// the corners of a polygonal shape, or None for the round and rectangular ones
pub(crate) fn polygon(shape: Shape, x: f32, y: f32, w: f32, h: f32) -> Option<Vec<(f32, f32)>> {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    Some(match shape {
        Shape::Diamond => vec![(cx, y), (x + w, cy), (cx, y + h), (x, cy)],
        Shape::Hexagon => {
            let d = (h / 2.0).min(w / 3.0);
            vec![(x + d, y), (x + w - d, y), (x + w, cy), (x + w - d, y + h), (x + d, y + h), (x, cy)]
        }
        Shape::LeanRight | Shape::LeanLeft | Shape::Trapezoid | Shape::InvTrapezoid => {
            let d = (h * 0.3).min(w / 3.0);
            match shape {
                Shape::LeanRight => vec![(x + d, y), (x + w, y), (x + w - d, y + h), (x, y + h)],
                Shape::LeanLeft => vec![(x, y), (x + w - d, y), (x + w, y + h), (x + d, y + h)],
                Shape::Trapezoid => vec![(x + d, y), (x + w - d, y), (x + w, y + h), (x, y + h)],
                _ => vec![(x, y), (x + w, y), (x + w - d, y + h), (x + d, y + h)],
            }
        }
        Shape::Odd => {
            let d = (h * 0.3).min(w / 3.0);
            vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x + d, cy)]
        }
        Shape::Tri => vec![(cx, y), (x + w, y + h), (x, y + h)],
        Shape::FlipTri => vec![(x, y), (x + w, y), (cx, y + h)],
        Shape::Hourglass => vec![(x, y), (x + w, y), (x, y + h), (x + w, y + h)],
        _ => return None,
    })
}

/// where the line from a node's centre towards `to` leaves the node's outline
fn clip(shape: Shape, x: f32, y: f32, w: f32, h: f32, to: (f32, f32)) -> (f32, f32) {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (dx, dy) = (to.0 - cx, to.1 - cy);
    if dx.abs() < 1e-3 && dy.abs() < 1e-3 {
        return (cx, cy);
    }
    match shape {
        Shape::Circle | Shape::DoubleCircle | Shape::Ellipse | Shape::SmallCircle | Shape::FramedCircle | Shape::FilledCircle | Shape::CrossCirc => {
            let (rx, ry) = if shape == Shape::Ellipse { (w / 2.0, h / 2.0) } else { (w.min(h) / 2.0, w.min(h) / 2.0) };
            let t = 1.0 / ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt();
            (cx + dx * t, cy + dy * t)
        }
        _ => match polygon(shape, x, y, w, h) {
            Some(pts) => {
                // the nearest crossing of the ray with an edge of the polygon
                let mut best = f32::INFINITY;
                for i in 0..pts.len() {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    let (ex, ey) = (b.0 - a.0, b.1 - a.1);
                    let den = dx * ey - dy * ex;
                    if den.abs() < 1e-6 {
                        continue;
                    }
                    let t = ((a.0 - cx) * ey - (a.1 - cy) * ex) / den;
                    let u = ((a.0 - cx) * dy - (a.1 - cy) * dx) / den;
                    if t > 0.0 && (0.0..=1.0).contains(&u) && t < best {
                        best = t;
                    }
                }
                if best.is_finite() { (cx + dx * best, cy + dy * best) } else { to }
            }
            None => {
                // the bounding box
                let t = (w / 2.0 / dx.abs().max(1e-6)).min(h / 2.0 / dy.abs().max(1e-6));
                (cx + dx * t, cy + dy * t)
            }
        },
    }
}

/// `pts` from its start up to where it first leaves the rectangle `r` (x, y, w, h); the start
/// point must be inside. The rest of the path before the exit is dropped.
fn leave_rect(pts: &[(f32, f32)], r: (f32, f32, f32, f32)) -> Vec<(f32, f32)> {
    let inside = |p: (f32, f32)| p.0 >= r.0 && p.0 <= r.0 + r.2 && p.1 >= r.1 && p.1 <= r.1 + r.3;
    for i in 0..pts.len() - 1 {
        let (a, b) = (pts[i], pts[i + 1]);
        if inside(a) && !inside(b) {
            // where segment a-b crosses the rectangle's border: the smallest t in (0, 1]
            let mut t = 1.0f32;
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            for (edge, d, lo) in [(r.0, dx, a.0), (r.0 + r.2, dx, a.0), (r.1, dy, a.1), (r.1 + r.3, dy, a.1)] {
                if d.abs() > 1e-6 {
                    let k = (edge - lo) / d;
                    if k > 1e-4 && k < t {
                        t = k;
                    }
                }
            }
            let mut out = vec![(a.0 + dx * t, a.1 + dy * t)];
            out.extend_from_slice(&pts[i + 1..]);
            return out;
        }
    }
    pts.to_vec()
}

/// the colour in `stroke="..."`
fn stroke_color(attrs: &str) -> &str {
    attrs.find("stroke=\"").map_or("#000", |i| {
        let rest = &attrs[i + 8..];
        &rest[..rest.find('"').unwrap_or(rest.len())]
    })
}

/// just the `stroke=...` part of an attribute string
fn stroke_attrs(attrs: &str) -> &str {
    attrs.find("stroke=").map_or("", |i| &attrs[i..])
}

/// the `fill`/`stroke`/... attributes of a node
fn node_attrs(s: &Style, p: &Palette) -> String {
    let mut a = String::with_capacity(96);
    let _ = write!(a, "fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"", s.fill.as_deref().unwrap_or(&p.node_fill), s.stroke.as_deref().unwrap_or(&p.node_stroke), s.stroke_width.as_deref().unwrap_or("1.5"));
    if let Some(d) = &s.dash {
        let _ = write!(a, " stroke-dasharray=\"{d}\"");
    }
    a
}

/// a path through `pts` with rounded corners
pub(crate) fn smooth(o: &mut String, pts: &[(f32, f32)], clear: [f32; 2]) {
    let r = 10.0f32;
    let _ = write!(o, "M{:.1},{:.1}", pts[0].0, pts[0].1);
    for i in 1..pts.len() {
        if i + 1 == pts.len() {
            let _ = write!(o, "L{:.1},{:.1}", pts[i].0, pts[i].1);
            break;
        }
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let (l1, l2) = ((b.0 - a.0).hypot(b.1 - a.1), (c.0 - b.0).hypot(c.1 - b.1));
        let k = crate::lines::clear_of_ends(pts, i, r.min(l1 / 2.0).min(l2 / 2.0), clear);
        if l1 < 0.01 || l2 < 0.01 || k < 0.5 {
            let _ = write!(o, "L{:.1},{:.1}", b.0, b.1);
            continue;
        }
        let (p, q) = ((b.0 - (b.0 - a.0) / l1 * k, b.1 - (b.1 - a.1) / l1 * k), (b.0 + (c.0 - b.0) / l2 * k, b.1 + (c.1 - b.1) / l2 * k));
        let _ = write!(o, "L{:.1},{:.1}Q{:.1},{:.1} {:.1},{:.1}", p.0, p.1, b.0, b.1, q.0, q.1);
    }
}

/// a marker definition for a head in one colour
fn marker(o: &mut String, id: &str, head: Head, color: &str, start: bool) {
    let rot = if start { "auto-start-reverse" } else { "auto" };
    match head {
        Head::Arrow => {
            let _ = write!(o, "<marker id=\"{id}\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"9\" markerHeight=\"9\" markerUnits=\"userSpaceOnUse\" orient=\"{rot}\"><path d=\"M0,0L10,5L0,10Z\" fill=\"{color}\"/></marker>");
        }
        Head::Circle => {
            let _ = write!(o, "<marker id=\"{id}\" viewBox=\"0 0 10 10\" refX=\"11\" refY=\"5\" markerWidth=\"9\" markerHeight=\"9\" markerUnits=\"userSpaceOnUse\" orient=\"{rot}\"><circle cx=\"5\" cy=\"5\" r=\"4\" fill=\"{color}\"/></marker>");
        }
        Head::Cross => {
            let _ = write!(o, "<marker id=\"{id}\" viewBox=\"0 0 12 12\" refX=\"12\" refY=\"6\" markerWidth=\"11\" markerHeight=\"11\" markerUnits=\"userSpaceOnUse\" orient=\"{rot}\"><path d=\"M2,2L10,10M10,2L2,10\" stroke=\"{color}\" stroke-width=\"2\" fill=\"none\"/></marker>");
        }
        Head::None => {}
    }
}


/// The edge's route as drawn: its ends brought to the node outlines (or to a subgraph's border for
/// a link that names one). None when there is nothing to draw (no route, or invisible).
pub fn final_route(flow: &Flow, sized: &[Sized], placed: &Placed, k: usize) -> Option<Vec<(f32, f32)>> {
    final_line(flow, sized, placed, k).map(|r| r.flatten())
}

pub fn final_line(flow: &Flow, sized: &[Sized], placed: &Placed, k: usize) -> Option<Route> {
    let e = &flow.edges[k];
    let shaped = placed.drawn.get(k).and_then(|r| r.as_ref());
    let mut line = match shaped {
        Some(r) => r.clone(),
        None => {
            let route = placed.routes.get(k).filter(|r| r.len() >= 2)?;
            let mut pts = route.clone();
            if e.from != e.to {
                let (a, b) = (e.from, e.to);
                let (sa, sb) = (&sized[a], &sized[b]);
                pts[0] = clip(flow.nodes[a].shape, placed.pos[a].0, placed.pos[a].1, sa.w, sa.h, pts[1]);
                let n = pts.len();
                pts[n - 1] = clip(flow.nodes[b].shape, placed.pos[b].0, placed.pos[b].1, sb.w, sb.h, pts[n - 2]);
                if !placed.drawn.is_empty() {
                    pts = crate::lines::without_straight_points(&pts);
                }
            }
            Route::straight(pts)
        }
    };
    if e.from != e.to {
        // a link to a subgraph stops at its border, not at the node inside it
        if let Some(&r) = e.from_cluster.and_then(|c| placed.clusters.get(c)) {
            let before = line.points.len();
            line.points = leave_rect(&line.points, r);
            line.sweeps.drain(..(before - line.points.len()).min(line.sweeps.len()));
        }
        if let Some(&r) = e.to_cluster.and_then(|c| placed.clusters.get(c)) {
            line.points.reverse();
            line.points = leave_rect(&line.points, r);
            line.points.reverse();
        }
    }
    (line.points.len() >= 2).then_some(line)
}

const BOLD_WIDER: f32 = 1.08;
const TITLE_PATCH_PAD: f32 = 4.0;

fn cluster_title(o: &mut String, c: &Cluster, (x, y, width): (f32, f32, f32), p: &Palette) {
    let _ = write!(o, "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-weight=\"700\" fill=\"{}\">", x + width / 2.0, y + 19.0, c.style.color.as_deref().unwrap_or(&p.cluster_text));
    esc(&c.title, o);
    o.push_str("</text>");
}

pub fn draw(flow: &Flow, sized: &[Sized], placed: &Placed, p: &Palette, m: &Metrics) -> String {
    let (w, h) = placed.size;
    let (w, h) = (w + 20.0, h + 20.0);
    let mut o = String::with_capacity(2048 + flow.nodes.len() * 360 + flow.edges.len() * 420);
    let _ = write!(o, "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-10 -10 {w:.0} {h:.0}\" width=\"{w:.0}\" height=\"{h:.0}\" font-family=\"{}\" font-size=\"{FONT}\"><rect x=\"-10\" y=\"-10\" width=\"{w:.0}\" height=\"{h:.0}\" fill=\"{}\"/>", p.font, p.bg);

    // marker definitions: one per (head, colour, end) used
    let mut defs = String::new();
    let mut made: Vec<(Head, String, bool)> = vec![];
    let line_color = |e: &Edge| e.style.stroke.as_deref().unwrap_or(&p.line).to_string();
    let marker_id = |h: Head, c: &str, s: bool| format!("m{}{}{}", h as u8, if s { "s" } else { "e" }, c.trim_start_matches('#').replace(|ch: char| !ch.is_ascii_alphanumeric(), ""));
    for e in &flow.edges {
        let c = line_color(e);
        for (hd, st) in [(e.start, true), (e.end, false)] {
            if hd != Head::None && !made.iter().any(|(a, b, s)| *a == hd && *b == c && *s == st) {
                marker(&mut defs, &marker_id(hd, &c, st), hd, &c, st);
                made.push((hd, c.clone(), st));
            }
        }
    }
    if !defs.is_empty() {
        let _ = write!(o, "<defs>{defs}</defs>");
    }

    let titles_above_lines = placed.drawn.iter().flatten().any(|r| r.lines != Lines::Straight);
    // subgraphs, outermost first (the layout lists parents before children)
    for (i, c) in flow.clusters.iter().enumerate() {
        let Some(&(x, y, cw, ch)) = placed.clusters.get(i) else { continue };
        let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{cw:.1}\" height=\"{ch:.1}\" rx=\"6\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>", c.style.fill.as_deref().unwrap_or(&p.cluster_fill), c.style.stroke.as_deref().unwrap_or(&p.cluster_stroke), c.style.stroke_width.as_deref().unwrap_or("1"));
        if !titles_above_lines && !c.title.is_empty() {
            cluster_title(&mut o, c, (x, y, cw), p);
        }
    }

    // edges
    for (k, e) in flow.edges.iter().enumerate() {
        if e.stroke == Stroke::Invisible {
            continue;
        }
        let Some(line) = final_line(flow, sized, placed, k) else { continue };
        let color = line_color(e);
        let width = e.style.stroke_width.as_deref().unwrap_or(if e.stroke == Stroke::Thick { "3.5" } else { "1.8" });
        let _ = write!(o, "<path d=\"");
        if line.lines == Lines::Curved {
            line.write_curve(&mut o);
        } else {
            smooth(&mut o, &line.points, line.clear);
        }
        let _ = write!(o, "\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{width}\"");
        match (e.stroke, &e.style.dash) {
            (_, Some(d)) => {
                let _ = write!(o, " stroke-dasharray=\"{d}\"");
            }
            (Stroke::Dotted, None) => o.push_str(" stroke-dasharray=\"3 4\""),
            _ => {}
        }
        if e.start != Head::None {
            let _ = write!(o, " marker-start=\"url(#{})\"", marker_id(e.start, &color, true));
        }
        if e.end != Head::None {
            let _ = write!(o, " marker-end=\"url(#{})\"", marker_id(e.end, &color, false));
        }
        o.push_str("/>");
    }

    if titles_above_lines {
        for (c, &(x, y, cw, _)) in flow.clusters.iter().zip(placed.clusters).filter(|(c, _)| !c.title.is_empty()) {
            let width = m.width(&c.title, FONT) * BOLD_WIDER + TITLE_PATCH_PAD * 2.0;
            let fill = c.style.fill.as_deref().unwrap_or(&p.cluster_fill);
            let _ = write!(o, "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{width:.1}\" height=\"{LINE_H:.1}\" rx=\"3\" fill=\"{fill}\"/>", x + (cw - width) / 2.0, y + 5.0);
            cluster_title(&mut o, c, (x, y, cw), p);
        }
    }

    // nodes
    for (i, n) in flow.nodes.iter().enumerate() {
        let (x, y) = placed.pos[i];
        let s = &sized[i];
        let attrs = if n.shape == Shape::Text { "fill=\"none\" stroke=\"none\"".to_string() } else { node_attrs(&n.style, p) };
        o.push_str("<g class=\"node\" data-id=\"");
        esc(&n.id, &mut o);
        o.push_str("\">");
        shape_svg(&mut o, n.shape, x, y, s.w, s.h, &attrs);
        let color = n.style.color.as_deref().unwrap_or(&p.node_text);
        let n_lines = if matches!(n.shape, Shape::SmallCircle | Shape::FramedCircle | Shape::FilledCircle | Shape::Fork | Shape::CrossCirc | Shape::Hourglass) { 0.0 } else { s.lines.len() as f32 };
        let (cx, cy) = (x + s.w / 2.0, y + s.h / 2.0);
        // a cylinder's label sits below the top ellipse
        let cy = if n.shape == Shape::Cylinder { cy + 5.0 } else { cy };
        let top = cy - n_lines * LINE_H / 2.0;
        for (j, line) in s.lines.iter().enumerate().take(n_lines as usize) {
            if line.is_empty() {
                continue;
            }
            let _ = write!(o, "<text x=\"{cx:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"{color}\">", top + LINE_H * j as f32 + LINE_H * 0.72);
            esc(line, &mut o);
            o.push_str("</text>");
        }
        o.push_str("</g>");
    }

    // edge labels last, on a background so the line behind does not cross the text
    for (k, e) in flow.edges.iter().enumerate() {
        let (Some(Some((lx, ly))), false) = (placed.labels.get(k), e.label.is_empty()) else { continue };
        let lines = wrap(m, &e.label, FONT - 1.0);
        let (lw, lh) = label_size(m, &e.label);
        let _ = write!(o, "<rect x=\"{lx:.1}\" y=\"{ly:.1}\" width=\"{lw:.1}\" height=\"{lh:.1}\" rx=\"3\" fill=\"{}\" fill-opacity=\"0.92\"/>", p.label_bg);
        for (j, line) in lines.iter().enumerate() {
            let _ = write!(o, "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"{}\" fill=\"{}\">", lx + lw / 2.0, ly + 3.0 + (LINE_H - 2.0) * (j as f32 + 0.75), FONT - 1.0, p.text);
            esc(line, &mut o);
            o.push_str("</text>");
        }
    }
    o.push_str("</svg>");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> Metrics<'static> {
        Metrics::new(include_bytes!("../assets/Arimo.ttf"))
    }

    /// every shape, a few edge kinds, and a subgraph, on a plain grid (not a real layout)
    #[test]
    fn draws_every_shape() {
        let m = metrics();
        let shapes = [Shape::Rect, Shape::Round, Shape::Stadium, Shape::Subroutine, Shape::Cylinder, Shape::Circle, Shape::DoubleCircle, Shape::Diamond, Shape::Hexagon, Shape::LeanRight, Shape::LeanLeft, Shape::Trapezoid, Shape::InvTrapezoid, Shape::Odd, Shape::Ellipse, Shape::Text];
        let nodes: Vec<Node> = shapes.iter().enumerate().map(|(i, s)| Node { id: format!("n{i}"), label: format!("{s:?} node\nwith two lines"), shape: *s, style: Style::default() }).collect();
        let mut edges = vec![];
        for i in 0..shapes.len() - 1 {
            let stroke = [Stroke::Normal, Stroke::Thick, Stroke::Dotted][i % 3];
            let end = [Head::Arrow, Head::Circle, Head::Cross, Head::None][i % 4];
            edges.push(Edge { from: i, to: i + 1, stroke, start: if i % 5 == 0 { Head::Arrow } else { Head::None }, end, label: if i % 2 == 0 { format!("link {i}") } else { String::new() }, style: Style::default(), from_cluster: None, to_cluster: None, min_len: 1, curve: None });
        }
        let flow = Flow { nodes, edges, clusters: vec![Cluster { title: "A group".into(), style: Style::default() }] };
        let sized = size_nodes(&flow, &m);
        let pos: Vec<(f32, f32)> = (0..shapes.len()).map(|i| (40.0 + (i % 4) as f32 * 220.0, 60.0 + (i / 4) as f32 * 130.0)).collect();
        let routes: Vec<Vec<(f32, f32)>> = flow.edges.iter().map(|e| {
            let (a, b) = (pos[e.from], pos[e.to]);
            let (sa, sb) = (&sized[e.from], &sized[e.to]);
            vec![(a.0 + sa.w / 2.0, a.1 + sa.h / 2.0), (b.0 + sb.w / 2.0, b.1 + sb.h / 2.0)]
        }).collect();
        let labels: Vec<Option<(f32, f32)>> = flow.edges.iter().zip(&routes).map(|(e, r)| (!e.label.is_empty()).then(|| ((r[0].0 + r[1].0) / 2.0 - 25.0, (r[0].1 + r[1].1) / 2.0 - 10.0))).collect();
        let placed = Placed { pos: &pos, routes: &routes, labels: &labels, clusters: &[(20.0, 30.0, 900.0, 300.0)], size: (960.0, 600.0), drawn: &[], label_sizes: &[] };
        let svg = draw(&flow, &sized, &placed, &Palette::by_name("default").unwrap(), &m);
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert_eq!(svg.matches("class=\"node\"").count(), shapes.len());
        if let Ok(dir) = std::env::var("EEL_FLOW_OUT") {
            std::fs::write(format!("{dir}/shapes.svg"), &svg).unwrap();
        }
    }

    #[test]
    fn wraps_long_labels() {
        let m = metrics();
        let lines = wrap(&m, "a very long label that goes on and on and on and on and on and on and on", FONT);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| m.width(l, FONT) <= WRAP + 1.0));
        assert_eq!(wrap(&m, "one\ntwo", FONT), ["one", "two"]);
    }

    #[test]
    fn styles_apply_in_order() {
        let mut s = Style::default();
        let skipped = s.apply(&["fill:#f9f".into(), "stroke:red".into(), "fill:#ff0".into(), "font-size:20px".into()]);
        assert_eq!((s.fill.as_deref(), s.stroke.as_deref(), skipped), (Some("#ff0"), Some("red"), 1));
    }
}
