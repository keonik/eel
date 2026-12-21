//! JSON diagrams end to end: Mermaid text -> model -> boxes of rows -> tree layout -> SVG.
//!
//! What Mermaid 13 draws: an object (or an array that is not all objects) is a box with one row
//! per key; a nested value is a summary in its row (`{2 keys}`, `[3 items]`) with a port, joined
//! by a stepped line to a box of its own; an array of nothing but objects or arrays fans out to one
//! box per item. Folded values (`path@{ view: collapsed }`, or deeper than `json.collapseDepth`)
//! leave their boxes out and mark the row with three dots. A box's header and border go by its
//! depth. The picture is a tree, so it is laid out by a linear tidy-tree pass, not the general
//! layered engine; the ranks sit on their incoming side, as in Mermaid.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use super::model::{Document, Value};
use super::parse_unlimited;
use crate::flowdraw::Style;
use crate::look::{self, Look};
use crate::text::Metrics;

const FONT: f32 = 14.0;
/// the height of one line of text (Arimo at 14 px)
const LH: f32 = 16.1;
const BOLD: f32 = 1.05;
const PAD_X: f32 = 14.0;
const ROW_PAD_Y: f32 = 8.0;
const HEADER_PAD_Y: f32 = 10.0;
const COLUMN_GAP: f32 = 16.0;
const SWATCH: f32 = 12.0;
const SWATCH_GAP: f32 = 8.0;
const FOLD_AFTER: f32 = 8.0 + 3.0 * 4.0 + 2.0 * 3.0;
const NODE_GAP: f32 = 24.0;
const RANK_GAP: f32 = 80.0;
const LANE_GAP: f32 = 14.0;
const STUB: f32 = 12.0;
const MARGIN: f32 = 8.0;
const STROKE: f32 = 2.0;
const RADIUS: f32 = 12.0;
/// distance from a text line's centre to its baseline
const BASE: f32 = 4.62;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    String,
    Number,
    Boolean,
    Null,
    Summary,
    Empty,
    /// a YAML alias to a box: `*name`, joined to the box by a dashed edge
    Alias,
}

/// what the YAML diagram says a row draws, where it is not what the value alone would give:
/// an alias (`*name`, or the anchored scalar with `(*name)` after it), a literal block (its text
/// has one line per `\n`)
#[derive(Clone, Debug)]
pub(crate) struct RowCell {
    pub text: String,
    pub kind: CellKind,
    /// the AST ids of the boxes an alias row points at: the target, then the items of an array
    /// that fans out, used when the target itself has no box
    pub targets: Vec<String>,
    /// the colour a string row shows a swatch of
    pub swatch: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CellKind {
    String,
    Number,
    Boolean,
    Null,
    Summary,
    Empty,
    Alias,
}

impl From<CellKind> for Kind {
    fn from(k: CellKind) -> Kind {
        match k {
            CellKind::String => Kind::String,
            CellKind::Number => Kind::Number,
            CellKind::Boolean => Kind::Boolean,
            CellKind::Null => Kind::Null,
            CellKind::Summary => Kind::Summary,
            CellKind::Empty => Kind::Empty,
            CellKind::Alias => Kind::Alias,
        }
    }
}

type Cells = HashMap<String, RowCell>;

struct Row {
    ast: String,
    key: Option<String>,
    index: bool,
    text: String,
    kind: Kind,
    /// the boxes that draw the value (their AST ids, then indices): the row has a port
    children: Vec<usize>,
    child_asts: Vec<String>,
    /// the value has boxes, and every one of them is folded
    folded: bool,
    /// an alias row: the boxes it points at, once resolved
    alias_to: Vec<usize>,
    alias_asts: Vec<String>,
    swatch: Option<String>,
}

struct JBox {
    ast: String,
    depth: usize,
    header: Option<String>,
    rows: Vec<Row>,
    stub: bool,
}

/// a box still to add
struct Pending<'a> {
    value: &'a Value,
    depth: usize,
    name: String,
    header: Option<String>,
    open: bool,
    stub: bool,
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// a string as drawn: each character a line of text cannot hold written as its JSON escape
pub(crate) fn drawn(text: &str) -> String {
    if !text.chars().any(|c| (c as u32) <= 0x1f || c == '\u{7f}') {
        return text.to_string();
    }
    let mut o = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            '\u{8}' => o.push_str("\\b"),
            '\u{c}' => o.push_str("\\f"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\u{7f}' => o.push_str("\\u007f"),
            c if (c as u32) <= 0x1f => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o
}

/// an array fans out from its row when every item is a non-empty object or array
fn fans_out(v: &Value) -> bool {
    matches!(v, Value::Array { items, .. } if !items.is_empty() && items.iter().all(Value::nested))
}

fn cell(v: &Value) -> (String, Kind) {
    match v {
        Value::String { value, .. } => (drawn(value), Kind::String),
        Value::Number { text, .. } => (text.clone(), Kind::Number),
        Value::Boolean { value, .. } => (value.to_string(), Kind::Boolean),
        Value::Null { .. } => ("null".into(), Kind::Null),
        Value::Object { members, .. } => {
            if members.is_empty() {
                ("{ }".into(), Kind::Empty)
            } else {
                (format!("{{{}}}", count(members.len(), "key")), Kind::Summary)
            }
        }
        Value::Array { items, .. } => {
            if items.is_empty() {
                ("[ ]".into(), Kind::Empty)
            } else {
                (format!("[{}]", count(items.len(), "item")), Kind::Summary)
            }
        }
    }
}

fn boxes_of<'a>(v: &'a Value, depth: usize, name: &str, header: &str) -> Vec<Pending<'a>> {
    if !v.nested() {
        return Vec::new();
    }
    if fans_out(v) {
        if let Value::Array { items, .. } = v {
            return items.iter().enumerate().map(|(i, item)| Pending { value: item, depth, name: i.to_string(), header: Some(format!("{name}[{i}]")), open: false, stub: false }).collect();
        }
    }
    vec![Pending { value: v, depth, name: name.to_string(), header: Some(header.to_string()), open: false, stub: false }]
}

struct Folds<'a> {
    folded: HashSet<&'a str>,
    expanded: HashSet<&'a str>,
    depth: Option<usize>,
}

impl Folds<'_> {
    fn by_depth(&self, b: &Pending) -> bool {
        self.depth.is_some_and(|d| b.depth > d) && !b.open
    }
    fn folds(&self, b: &Pending, value: &Value) -> bool {
        self.folded.contains(value.ast()) || self.folded.contains(b.value.ast()) || self.by_depth(b)
    }
    /// an item of the fan-out array `value`, folded on its own: a header-only stub
    fn stubs(&self, b: &Pending, value: &Value) -> bool {
        !std::ptr::eq(b.value, value) && self.folded.contains(b.value.ast()) && !self.folded.contains(value.ast()) && !self.by_depth(b)
    }
}

/// the row for `value`, and its boxes that are kept (pushed to `next`)
fn joined<'a>(value: &'a Value, key: Option<String>, index: bool, all: Vec<Pending<'a>>, b: &Pending<'a>, f: &Folds, next: &mut Vec<Pending<'a>>, cells: &Cells) -> Row {
    let mut row = plain_row(value, key, index, cells);
    let had = !all.is_empty();
    let kept: Vec<Pending> = all
        .into_iter()
        .map(|c| if b.open || f.expanded.contains(value.ast()) || f.expanded.contains(c.value.ast()) { Pending { open: true, ..c } } else { c })
        .map(|c| if f.stubs(&c, value) { Pending { stub: true, ..c } } else { c })
        .filter(|c| c.stub || !f.folds(c, value))
        .collect();
    if kept.is_empty() {
        row.folded = had;
    } else {
        row.child_asts = kept.iter().map(|c| c.value.ast().to_string()).collect();
        next.extend(kept);
    }
    row
}

/// the row of `value`, as its cell says (`cells` has what the YAML diagram says for a value)
fn plain_row(value: &Value, key: Option<String>, index: bool, cells: &Cells) -> Row {
    let (text, kind, alias_asts, swatch) = match cells.get(value.ast()) {
        Some(c) => (c.text.clone(), Kind::from(c.kind), c.targets.clone(), c.swatch.clone()),
        None => {
            let (t, k) = cell(value);
            (t, k, Vec::new(), None)
        }
    };
    Row { ast: value.ast().to_string(), key, index, text, kind, children: Vec::new(), child_asts: Vec::new(), folded: false, alias_to: Vec::new(), alias_asts, swatch }
}

/// the boxes of the document in document order, the root first, each box before its children
fn json_boxes(doc: &Document, collapse_depth: Option<usize>, cells: &Cells) -> Vec<JBox> {
    let Some(root) = &doc.root else { return Vec::new() };
    let f = Folds { folded: doc.folded.iter().map(String::as_str).collect(), expanded: doc.expanded.iter().map(String::as_str).collect(), depth: collapse_depth };
    let mut out: Vec<JBox> = Vec::new();
    let mut todo: Vec<Pending> = vec![Pending { value: root, depth: 0, name: "$".into(), header: doc.title.clone().filter(|t| !t.is_empty()), open: f.expanded.contains(root.ast()), stub: false }];
    while let Some(b) = todo.pop() {
        let mut rows: Vec<Row> = Vec::new();
        let mut next: Vec<Pending> = Vec::new();
        if !b.stub {
            match b.value {
                Value::Object { members, .. } => {
                    for m in members {
                        let key = drawn(&m.key);
                        let all = boxes_of(&m.value, b.depth + 1, &key, &key);
                        rows.push(joined(&m.value, Some(key), false, all, &b, &f, &mut next, cells));
                    }
                }
                Value::Array { items, .. } => {
                    for (i, item) in items.iter().enumerate() {
                        let all = boxes_of(item, b.depth + 1, &i.to_string(), &format!("{}[{i}]", b.name));
                        rows.push(joined(item, Some(i.to_string()), true, all, &b, &f, &mut next, cells));
                    }
                }
                v => rows.push(plain_row(v, None, false, cells)),
            }
        }
        out.push(JBox { ast: b.value.ast().to_string(), depth: b.depth, header: b.header, rows, stub: b.stub });
        // pushed last first, so the first child is the next box
        todo.extend(next.into_iter().rev());
    }
    // the rows' children as indices
    let at: HashMap<&str, usize> = out.iter().enumerate().map(|(i, b)| (b.ast.as_str(), i)).collect();
    let resolved: Vec<Vec<Vec<usize>>> = out.iter().map(|b| b.rows.iter().map(|r| r.child_asts.iter().filter_map(|a| at.get(a.as_str()).copied()).collect()).collect()).collect();
    // an alias points at the box of its target, or at the boxes of the items of an array that fans out
    let aliased: Vec<Vec<Vec<usize>>> = out
        .iter()
        .map(|b| {
            b.rows
                .iter()
                .map(|r| match r.alias_asts.first() {
                    None => Vec::new(),
                    Some(first) => match at.get(first.as_str()) {
                        Some(&k) => vec![k],
                        None => r.alias_asts[1..].iter().filter_map(|a| at.get(a.as_str()).copied()).collect(),
                    },
                })
                .collect()
        })
        .collect();
    for ((b, rs), al) in out.iter_mut().zip(resolved).zip(aliased) {
        for ((r, c), a) in b.rows.iter_mut().zip(rs).zip(al) {
            r.children = c;
            r.alias_to = a;
        }
    }
    out
}

/// text widths from the real font; ASCII is looked up in a table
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

/// `text` as lines at most `max` px wide: breaks at a single space (dropped at the break); a word
/// wider than the width breaks between two characters
fn wrapped(text: &str, max: f32, tm: &Tm) -> Vec<String> {
    if tm.w(text) <= max {
        return vec![text.to_string()];
    }
    let fits = |s: &str| tm.w(s) <= max;
    let mut lines: Vec<String> = Vec::new();
    let mut line: Option<String> = None;
    for word in text.split(' ') {
        if let Some(l) = &mut line {
            if fits(&format!("{l} {word}")) {
                l.push(' ');
                l.push_str(word);
                continue;
            }
        }
        if let Some(l) = line.take() {
            lines.push(l);
        }
        if fits(word) {
            line = Some(word.to_string());
            continue;
        }
        let (mut piece, mut width) = (String::new(), 0.0);
        let mut cut: Vec<String> = Vec::new();
        for ch in word.chars() {
            let mut b = [0u8; 4];
            let w = tm.w(ch.encode_utf8(&mut b));
            if !piece.is_empty() && width + w > max {
                cut.push(std::mem::take(&mut piece));
                width = 0.0;
            }
            piece.push(ch);
            width += w;
        }
        cut.push(piece);
        line = cut.pop();
        lines.extend(cut);
    }
    lines.push(line.unwrap_or_default());
    lines
}

struct RowView {
    y: f32,
    h: f32,
    lines: Vec<String>,
    swatch: Option<String>,
    offset: f32,
    style: Option<Style>,
}

struct BoxView {
    w: f32,
    h: f32,
    header_h: f32,
    key_x: f32,
    value_x: f32,
    rows: Vec<RowView>,
    style: Option<Style>,
}

/// `#rgb` or `#rrggbb`
fn swatch_of(r: &Row) -> Option<String> {
    let t = r.swatch.as_deref().unwrap_or(r.text.as_str());
    let hex = t.strip_prefix('#')?;
    (r.kind == Kind::String && (hex.len() == 3 || hex.len() == 6) && hex.bytes().all(|c| c.is_ascii_hexdigit())).then(|| t.to_string())
}

/// the style of a value that `class` or `style` names: its classes' declarations in order, then its own
struct Styles<'a> {
    defs: HashMap<&'a str, &'a [String]>,
    styled: HashMap<&'a str, (&'a [String], &'a [String])>,
    default: Option<&'a [String]>,
    skipped: usize,
}

impl<'a> Styles<'a> {
    fn new(doc: &'a Document) -> Self {
        let defs: HashMap<&str, &[String]> = doc.class_defs.iter().map(|d| (d.name.as_str(), d.styles.as_slice())).collect();
        let styled = doc.styled.iter().map(|s| (s.ast.as_str(), (s.classes.as_slice(), s.styles.as_slice()))).collect();
        let default = defs.get("default").copied();
        Styles { defs, styled, default, skipped: 0 }
    }

    fn lines(&self, ast: &str, with_default: bool) -> Option<Vec<String>> {
        let s = self.styled.get(ast);
        let d = if with_default { self.default } else { None };
        if s.is_none() && d.is_none() {
            return None;
        }
        let mut lines: Vec<String> = d.map(|d| d.to_vec()).unwrap_or_default();
        if let Some((classes, own)) = s {
            for c in *classes {
                if let Some(l) = self.defs.get(c.as_str()) {
                    lines.extend(l.iter().cloned());
                }
            }
            lines.extend(own.iter().cloned());
        }
        Some(lines)
    }

    /// a box's: `classDef default` first, then its classes and style
    fn of_box(&mut self, ast: &str) -> Option<Style> {
        let lines = self.lines(ast, true)?;
        let mut st = Style::default();
        self.skipped += st.apply(&lines);
        Some(st)
    }

    /// a row's: only its classes and style
    fn of_row(&mut self, ast: &str) -> Option<Style> {
        let lines = self.lines(ast, false)?;
        let mut st = Style::default();
        self.skipped += st.apply(&lines);
        Some(st)
    }
}

fn measure(b: &JBox, boxed: &HashSet<&str>, tm: &Tm, max_value: f32, styles: &mut Styles) -> BoxView {
    let style = styles.of_box(&b.ast);
    let header_w = b.header.as_deref().map_or(0.0, |h| tm.w(h) * BOLD);
    let header_h = if b.header.is_some() { LH + 2.0 * HEADER_PAD_Y } else { 0.0 };
    let (mut key_w, mut value_w) = (0.0f32, 0.0f32);
    let mut y = header_h;
    let mut rows: Vec<RowView> = Vec::with_capacity(b.rows.len());
    for r in &b.rows {
        // a class on a box does not reach the box's summary row in its parent
        let own = if boxed.contains(r.ast.as_str()) { None } else { styles.of_row(&r.ast) };
        let key_wd = r.key.as_deref().map_or(0.0, |k| tm.w(k));
        let lines: Vec<String> = if r.text.contains('\n') { r.text.split('\n').flat_map(|l| wrapped(l, max_value, tm)).collect() } else { wrapped(&r.text, max_value, tm) };
        let vw = lines.iter().map(|l| tm.w(l)).fold(0.0, f32::max);
        let swatch = swatch_of(r);
        let after = if r.folded { FOLD_AFTER } else { 0.0 };
        let offset = if swatch.is_some() { SWATCH + SWATCH_GAP } else { 0.0 };
        let h = (if r.key.is_some() { LH } else { 0.0 }).max(lines.len() as f32 * LH).max(if swatch.is_some() { SWATCH } else { 0.0 }) + 2.0 * ROW_PAD_Y;
        key_w = key_w.max(key_wd);
        value_w = value_w.max(offset + vw + after);
        rows.push(RowView { y, h, lines, swatch, offset, style: own });
        y += h;
    }
    let keyed = b.rows.iter().any(|r| r.key.is_some());
    let key_x = PAD_X;
    let value_x = key_x + if keyed { key_w + COLUMN_GAP } else { 0.0 };
    let w = (value_x + value_w).max(key_x + header_w + if b.stub { FOLD_AFTER } else { 0.0 }) + PAD_X;
    BoxView { w, h: y, header_h, key_x, value_x, rows, style }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dir {
    LR,
    RL,
    TB,
    BT,
}

struct Placed {
    x: f32,
    y: f32,
}

/// where each box goes (top-left), by a linear tidy-tree pass: the children of a box are stacked
/// along the cross axis in order, the box sits so that its ports line up with the middle of its
/// children, and each rank starts on the incoming side of its band
fn place(boxes: &[JBox], views: &[BoxView], dir: Dir) -> (Vec<Placed>, f32, f32) {
    let n = boxes.len();
    let horizontal = matches!(dir, Dir::LR | Dir::RL);
    let fw = |v: &BoxView| if horizontal { v.w } else { v.h };
    let cw = |v: &BoxView| if horizontal { v.h } else { v.w };
    // children in a flat list (the boxes come parents first)
    let mut count = vec![0usize; n + 1];
    let mut parent = vec![usize::MAX; n];
    for (i, b) in boxes.iter().enumerate() {
        for r in &b.rows {
            for &c in &r.children {
                parent[c] = i;
                count[i] += 1;
            }
        }
    }
    let mut start = vec![0usize; n + 1];
    for i in 0..n {
        start[i + 1] = start[i] + count[i];
    }
    let mut kids = vec![0usize; start[n]];
    let mut fill = start.clone();
    for (i, b) in boxes.iter().enumerate() {
        for r in &b.rows {
            for &c in &r.children {
                kids[fill[i]] = c;
                fill[i] += 1;
            }
        }
    }
    // anchor: where on the cross axis a box takes its edges and gives them
    let anchor_in = |v: &BoxView| if horizontal { (if v.header_h > 0.0 { v.header_h } else { v.h }) / if v.header_h > 0.0 { 2.0 } else { 2.0 } } else { v.w / 2.0 };
    let anchor_out = |i: usize| -> f32 {
        if !horizontal {
            return views[i].w / 2.0;
        }
        let (mut sum, mut k) = (0.0, 0);
        for (r, rv) in boxes[i].rows.iter().zip(&views[i].rows) {
            if !r.children.is_empty() {
                sum += rv.y + rv.h / 2.0;
                k += 1;
            }
        }
        if k == 0 { views[i].h / 2.0 } else { sum / k as f32 }
    };
    let mut ext = vec![0.0f32; n];
    let mut rel = vec![0.0f32; n];
    let mut off = vec![0.0f32; n]; // where the children block starts inside a box's extent
    for i in (0..n).rev() {
        let ks = &kids[start[i]..start[i + 1]];
        let total: f32 = ks.iter().map(|&k| ext[k]).sum::<f32>() + NODE_GAP * ks.len().saturating_sub(1) as f32;
        let own = cw(&views[i]);
        if ks.is_empty() {
            ext[i] = own;
            rel[i] = 0.0;
            continue;
        }
        // the children's block lined up with the box: the middle of its first and last child
        // (where their edges enter) on the middle of the box's ports
        let (mut run, mut first, mut last) = (0.0, 0.0, 0.0);
        for (j, &k) in ks.iter().enumerate() {
            let t = run + rel[k] + anchor_in(&views[k]);
            if j == 0 {
                first = t;
            }
            last = t;
            run += ext[k] + NODE_GAP;
        }
        let o = anchor_out(i) - (first + last) / 2.0;
        let (lo, hi) = (o.min(0.0), own.max(o + total));
        ext[i] = hi - lo;
        rel[i] = -lo;
        off[i] = o - lo;
    }
    let mut cpos = vec![0.0f32; n];
    let mut abs = vec![0.0f32; n];
    for i in 0..n {
        if parent[i] == usize::MAX {
            abs[i] = 0.0;
        }
        cpos[i] = abs[i] + rel[i];
        let mut run = abs[i] + off[i];
        for &k in &kids[start[i]..start[i + 1]] {
            abs[k] = run;
            run += ext[k] + NODE_GAP;
        }
    }
    // ranks: each starts where the one before ends, on the incoming side
    let depth = boxes.iter().map(|b| b.depth).max().unwrap_or(0);
    let mut thick = vec![0.0f32; depth + 1];
    for (b, v) in boxes.iter().zip(views) {
        thick[b.depth] = thick[b.depth].max(fw(v));
    }
    let mut rank_start = vec![0.0f32; depth + 1];
    for d in 1..=depth {
        rank_start[d] = rank_start[d - 1] + thick[d - 1] + RANK_GAP;
    }
    let total_f = rank_start[depth] + thick[depth];
    let total_c = ext.first().copied().unwrap_or(0.0);
    let placed = (0..n)
        .map(|i| {
            let f = rank_start[boxes[i].depth];
            let c = cpos[i];
            match dir {
                Dir::LR => Placed { x: f, y: c },
                Dir::RL => Placed { x: total_f - f - views[i].w, y: c },
                Dir::TB => Placed { x: c, y: f },
                Dir::BT => Placed { x: c, y: total_f - f - views[i].h },
            }
        })
        .collect();
    if horizontal { (placed, total_f, total_c) } else { (placed, total_c, total_f) }
}

struct Route {
    pts: Vec<(f32, f32)>,
    /// a YAML alias's edge
    dashed: bool,
}

/// the edges of every port, with the side each port is drawn on (true: the left of its box)
fn route(boxes: &[JBox], views: &[BoxView], at: &[Placed], dir: Dir) -> (Vec<Route>, Vec<Vec<bool>>) {
    let mut routes: Vec<Route> = Vec::new();
    let mut left: Vec<Vec<bool>> = boxes.iter().map(|b| vec![false; b.rows.len()]).collect();
    let header_mid = |k: usize| if views[k].header_h > 0.0 { views[k].header_h / 2.0 } else { views[k].h / 2.0 };
    let horizontal = matches!(dir, Dir::LR | Dir::RL);
    // scratch for one box: (port y, target y, kid)
    let mut edges: Vec<(f32, f32, usize)> = Vec::new();
    let mut lane_of: Vec<usize> = Vec::new();
    let mut order: Vec<usize> = Vec::new();
    for (i, b) in boxes.iter().enumerate() {
        let (bx, by, bw) = (at[i].x, at[i].y, views[i].w);
        if horizontal {
            let lr = dir == Dir::LR;
            let px = if lr { bx + bw } else { bx };
            edges.clear();
            for (ri, r) in b.rows.iter().enumerate() {
                if r.children.is_empty() {
                    continue;
                }
                left[i][ri] = !lr;
                let py = by + views[i].rows[ri].y + views[i].rows[ri].h / 2.0;
                for &k in &r.children {
                    edges.push((py, at[k].y + header_mid(k), k));
                }
            }
            // lanes: longest first, each in the first lane none of whose edges shares a stretch with it
            // (a stretch shared only at a port does not count)
            order.clear();
            order.extend(0..edges.len());
            order.sort_by(|&a, &b| {
                let (la, lb) = ((edges[a].0 - edges[a].1).abs(), (edges[b].0 - edges[b].1).abs());
                lb.partial_cmp(&la).unwrap_or(std::cmp::Ordering::Equal)
            });
            lane_of.clear();
            lane_of.resize(edges.len(), usize::MAX);
            let mut lanes: Vec<Vec<(f32, f32)>> = Vec::new();
            for &e in &order {
                let (py, ty, _) = edges[e];
                if (py - ty).abs() < 0.01 {
                    continue;
                }
                let (lo, hi) = (py.min(ty), py.max(ty));
                let k = lanes.iter().position(|l| l.iter().all(|&(a, b)| !(lo < b - 0.01 && a < hi - 0.01))).unwrap_or(lanes.len());
                if k == lanes.len() {
                    lanes.push(Vec::new());
                }
                lanes[k].push((lo, hi));
                lane_of[e] = k;
            }
            let n_lanes = lanes.len();
            for (e, &(py, ty, k)) in edges.iter().enumerate() {
                let tx = if lr { at[k].x } else { at[k].x + views[k].w };
                if lane_of[e] == usize::MAX {
                    routes.push(Route { pts: vec![(px, py), (tx, ty)], dashed: false });
                    continue;
                }
                let center = if lr { at[k].x - RANK_GAP / 2.0 } else { at[k].x + views[k].w + RANK_GAP / 2.0 };
                let d = (lane_of[e] as f32 - (n_lanes as f32 - 1.0) / 2.0) * LANE_GAP;
                let lx = if lr { center + d } else { center - d };
                routes.push(Route { pts: vec![(px, py), (lx, py), (lx, ty), (tx, ty)], dashed: false });
            }
        } else {
            let tb = dir == Dir::TB;
            // each port goes out on the side its children lie on
            let mut sides: Vec<(usize, bool)> = Vec::new();
            for (ri, r) in b.rows.iter().enumerate() {
                if r.children.is_empty() {
                    continue;
                }
                let mean = r.children.iter().map(|&k| at[k].x + views[k].w / 2.0).sum::<f32>() / r.children.len() as f32;
                let on_left = mean < bx + bw / 2.0;
                left[i][ri] = on_left;
                sides.push((ri, on_left));
            }
            let mut total = [0usize; 2];
            for &(_, l) in &sides {
                total[usize::from(l)] += 1;
            }
            let mut seen = [0usize; 2];
            for (si, &(ri, on_left)) in sides.iter().enumerate() {
                let r = &b.rows[ri];
                let py = by + views[i].rows[ri].y + views[i].rows[ri].h / 2.0;
                // ports on one side take lanes so their trunks do not run together: the one whose
                // trunk is longer goes outside
                let rank = seen[usize::from(on_left)];
                seen[usize::from(on_left)] += 1;
                let lane = if tb { total[usize::from(on_left)] - 1 - rank } else { rank };
                let _ = si;
                let off = STUB + lane as f32 * LANE_GAP;
                let (px, sx) = if on_left { (bx, bx - off) } else { (bx + bw, bx + bw + off) };
                for &k in &r.children {
                    let tcx = at[k].x + views[k].w / 2.0;
                    let (ty, bus) = if tb { (at[k].y, at[k].y - RANK_GAP / 2.0) } else { (at[k].y + views[k].h, at[k].y + views[k].h + RANK_GAP / 2.0) };
                    routes.push(Route { pts: vec![(px, py), (sx, py), (sx, bus), (tcx, bus), (tcx, ty)], dashed: false });
                }
            }
        }
    }
    (routes, left)
}

/// the dashed edges of the alias rows, from the row's port to the header of the box it points at.
/// An edge into a box ahead of its row runs in the gap before the box; any other goes round the
/// drawing. Unlike Mermaid's router, it does not steer clear of the boxes in between.
fn route_aliases(boxes: &[JBox], views: &[BoxView], at: &[Placed], dir: Dir, left: &mut [Vec<bool>], routes: &mut Vec<Route>) {
    if !boxes.iter().any(|b| b.rows.iter().any(|r| !r.alias_to.is_empty())) {
        return;
    }
    let horizontal = matches!(dir, Dir::LR | Dir::RL);
    let (top, bottom) = at.iter().zip(views).fold((f32::MAX, f32::MIN), |(t, b), (p, v)| (t.min(p.y), b.max(p.y + v.h)));
    let header_mid = |k: usize| if views[k].header_h > 0.0 { views[k].header_h / 2.0 } else { views[k].h / 2.0 };
    let mut lane = 0usize;
    for (i, b) in boxes.iter().enumerate() {
        for (ri, r) in b.rows.iter().enumerate() {
            if r.alias_to.is_empty() {
                continue;
            }
            let (bx, by, bw, bh) = (at[i].x, at[i].y, views[i].w, views[i].h);
            let py = by + views[i].rows[ri].y + views[i].rows[ri].h / 2.0;
            for &k in &r.alias_to {
                lane += 1;
                let off = (lane % 5) as f32 * 5.0;
                let (kx, ky, kw, kh) = (at[k].x, at[k].y, views[k].w, views[k].h);
                let pts = if horizontal {
                    let lr = dir == Dir::LR;
                    left[i][ri] = !lr;
                    let px = if lr { bx + bw } else { bx };
                    // a little below where the tree edge enters, so the two do not run together
                    let (tx, ty) = (if lr { kx } else { kx + kw }, (ky + header_mid(k) + 10.0).min(ky + kh - 6.0));
                    let forward = if lr { tx >= px + 2.0 * STUB } else { tx <= px - 2.0 * STUB };
                    let sgn = if lr { 1.0 } else { -1.0 };
                    if forward {
                        let lx = tx - sgn * (RANK_GAP / 2.0 - 5.0 + off);
                        vec![(px, py), (lx, py), (lx, ty), (tx, ty)]
                    } else {
                        let (sx, ex) = (px + sgn * (STUB + off), tx - sgn * (STUB + off));
                        let yb = top - 12.0 - off;
                        vec![(px, py), (sx, py), (sx, yb), (ex, yb), (ex, ty), (tx, ty)]
                    }
                } else {
                    let tb = dir == Dir::TB;
                    let on_left = kx + kw / 2.0 < bx + bw / 2.0;
                    left[i][ri] = on_left;
                    let (px, sx) = if on_left { (bx, bx - STUB - off) } else { (bx + bw, bx + bw + STUB + off) };
                    let tcx = (kx + kw / 2.0 + 10.0).min(kx + kw - 8.0);
                    let (ty, bus) = if tb { (ky, ky - 14.0 - off) } else { (ky + kh, ky + kh + 14.0 + off) };
                    let _ = (bh, bottom);
                    vec![(px, py), (sx, py), (sx, bus), (tcx, bus), (tcx, ty)]
                };
                routes.push(Route { pts, dashed: true });
            }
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
            c if (c as u32) < 32 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => o.push(c),
        }
    }
}

struct Paint {
    dark: bool,
    fill: String,
    text: String,
    key: String,
    number: String,
    boolean: String,
    null: String,
    summary: String,
    sep: String,
    edge: String,
    swatch_border: String,
}

impl Paint {
    fn new(l: &Look) -> Self {
        let (key, number, boolean, null, summary) = if l.dark { ("#a5b4fc", "#fdba74", "#5eead4", "#a8a5be", "#b4b2c6") } else { ("#4b48c9", "#b4530a", "#0b7a5c", "#6b6880", "#5c5a72") };
        let c = |x: &str| look::readable(x, &l.node_fill, 4.5);
        Paint {
            dark: l.dark,
            fill: l.node_fill.clone(),
            text: look::readable(&l.node_text, &l.node_fill, 4.5),
            key: c(key),
            number: c(number),
            boolean: c(boolean),
            null: c(null),
            summary: c(summary),
            sep: look::mix(&l.node_stroke, &l.node_fill, 0.14),
            edge: look::readable(&l.line, &l.bg, 3.0),
            swatch_border: l.node_stroke.clone(),
        }
    }

    fn value(&self, k: Kind) -> &str {
        match k {
            Kind::String => &self.text,
            Kind::Number => &self.number,
            Kind::Boolean => &self.boolean,
            Kind::Null => &self.null,
            Kind::Summary | Kind::Empty | Kind::Alias => &self.summary,
        }
    }
}

/// a band across the box from `top` to `bottom`, round at the top or the bottom
fn band(o: &mut String, left: f32, right: f32, top: f32, bottom: f32, rt: f32, rb: f32) {
    let _ = write!(o, "M{left:.2},{:.2}L{left:.2},{:.2}", bottom - rb, top + rt);
    if rt > 0.0 {
        let _ = write!(o, "A{rt:.2},{rt:.2} 0 0,1 {:.2},{top:.2}", left + rt);
    }
    let _ = write!(o, "L{:.2},{top:.2}", right - rt);
    if rt > 0.0 {
        let _ = write!(o, "A{rt:.2},{rt:.2} 0 0,1 {right:.2},{:.2}", top + rt);
    }
    let _ = write!(o, "L{right:.2},{:.2}", bottom - rb);
    if rb > 0.0 {
        let _ = write!(o, "A{rb:.2},{rb:.2} 0 0,1 {:.2},{bottom:.2}L{:.2},{bottom:.2}A{rb:.2},{rb:.2} 0 0,1 {left:.2},{:.2}", right - rb, left + rb, bottom - rb);
    }
    o.push('Z');
}

fn text_el(o: &mut String, cls: &str, x: f32, y: f32, fill: &str, extra: &str, s: &str) {
    if s.is_empty() {
        return;
    }
    let preserve = s.starts_with(' ') || s.ends_with(' ') || s.contains("  ");
    let _ = write!(o, "<text class=\"{cls}\" x=\"{x:.2}\" y=\"{y:.2}\" fill=\"{fill}\"{extra}{}>", if preserve { " xml:space=\"preserve\"" } else { "" });
    esc(s, o);
    o.push_str("</text>");
}

fn dots(o: &mut String, width: f32, cy: f32, fill: &str) {
    o.push_str("<g class=\"json-collapsed\">");
    let last = width - PAD_X - 2.0;
    for k in (0..3).rev() {
        let _ = write!(o, "<circle class=\"json-collapsed-dot\" cx=\"{:.2}\" cy=\"{cy:.2}\" r=\"2\" fill=\"{fill}\"/>", last - k as f32 * 7.0);
    }
    o.push_str("</g>");
}

#[allow(clippy::too_many_arguments)]
fn write_svg(doc: &Document, boxes: &[JBox], views: &[BoxView], at: &[Placed], routes: &[Route], left: &[Vec<bool>], size: (f32, f32), look: &Look, dir: Dir, kind: &str) -> String {
    let p = Paint::new(look);
    let (w, h) = size;
    let rows: usize = boxes.iter().map(|b| b.rows.len()).sum();
    let mut o = String::with_capacity(1024 + boxes.len() * 600 + rows * 420 + routes.len() * 160);
    let _ = write!(o, "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w:.0} {h:.0}\" width=\"{w:.0}\" height=\"{h:.0}\" role=\"img\" aria-roledescription=\"{kind}\" font-family=\"{}\" font-size=\"{FONT}\">", look.font);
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
    let _ = write!(o, "<rect width=\"{w:.0}\" height=\"{h:.0}\" fill=\"{}\"/>", look.bg);
    if !routes.is_empty() {
        o.push_str("<g class=\"json-edges\">");
        for r in routes {
            o.push_str(if r.dashed { "<path class=\"json-edge json-alias\" d=\"" } else { "<path class=\"json-edge\" d=\"" });
            for (i, (x, y)) in r.pts.iter().enumerate() {
                let _ = write!(o, "{}{x:.2},{y:.2}", if i == 0 { 'M' } else { 'L' });
            }
            let _ = write!(o, "\" fill=\"none\" stroke=\"{}\" stroke-width=\"1.5\" stroke-linejoin=\"round\"{}/>", p.edge, if r.dashed { " stroke-dasharray=\"6,4\"" } else { "" });
        }
        o.push_str("</g>");
    }
    o.push_str("<g class=\"json-boxes\">");
    let inset = STROKE / 2.0;
    for (i, (b, v)) in boxes.iter().zip(views).enumerate() {
        let st = v.style.as_ref();
        let border = st.and_then(|s| s.stroke.clone()).unwrap_or_else(|| look.series(b.depth));
        let fill = st.and_then(|s| s.fill.clone()).unwrap_or_else(|| p.fill.clone());
        let sw = st.and_then(|s| s.stroke_width.clone()).unwrap_or_else(|| format!("{STROKE}"));
        let dash = st.and_then(|s| s.dash.as_ref()).map(|d| format!(" stroke-dasharray=\"{d}\"")).unwrap_or_default();
        let ink = st.and_then(|s| s.color.clone());
        let tint = look::mix(&look.series(b.depth), &look.node_fill, if p.dark { 0.2 } else { 0.1 });
        let _ = write!(o, "<g class=\"json-box\" transform=\"translate({:.2},{:.2})\">", at[i].x, at[i].y);
        let _ = write!(o, "<rect class=\"json-box-outline\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{RADIUS}\" ry=\"{RADIUS}\" fill=\"{fill}\" stroke=\"{border}\" stroke-width=\"{sw}\"{dash}/>", v.w, v.h);
        if let Some(head) = &b.header {
            let r = RADIUS - inset;
            o.push_str("<path class=\"json-header-bkg\" d=\"");
            band(&mut o, inset, v.w - inset, inset, v.header_h, r, if b.stub { r } else { 0.0 });
            let _ = write!(o, "\" fill=\"{tint}\"/>");
            if !b.stub {
                let _ = write!(o, "<path class=\"json-header-rule\" d=\"M{inset},{:.2}L{:.2},{:.2}\" fill=\"none\" stroke=\"{border}\" stroke-width=\"1\"/>", v.header_h, v.w - inset, v.header_h);
            }
            text_el(&mut o, "json-header", v.key_x, v.header_h / 2.0 + BASE, ink.as_deref().unwrap_or(&p.text), " font-weight=\"bold\"", head);
            if b.stub {
                dots(&mut o, v.w, v.header_h / 2.0, &p.summary);
            }
        }
        for (ri, (r, rv)) in b.rows.iter().zip(&v.rows).enumerate() {
            let cy = rv.y + rv.h / 2.0;
            o.push_str("<g class=\"json-row\">");
            if ri > 0 {
                let _ = write!(o, "<path class=\"json-row-separator\" d=\"M{inset},{:.2}L{:.2},{:.2}\" fill=\"none\" stroke=\"{}\" stroke-width=\"1\"/>", rv.y, v.w - inset, rv.y, p.sep);
            }
            if let Some(rs) = &rv.style {
                if rs.fill.is_some() || rs.stroke.is_some() {
                    let half = rs.stroke_width.as_deref().and_then(|s| s.parse::<f32>().ok()).unwrap_or(1.0) / 2.0;
                    let first = ri == 0 && b.header.is_none();
                    let last = ri + 1 == b.rows.len();
                    let top = rv.y + if first { inset } else { 0.5 } + half;
                    let bottom = rv.y + rv.h - if last { inset } else { 0.5 } - half;
                    let rr = (RADIUS - inset - half).max(0.0).min((bottom - top) / 2.0);
                    o.push_str("<path class=\"json-row-bkg\" d=\"");
                    band(&mut o, inset + half, v.w - inset - half, top, bottom, if first { rr } else { 0.0 }, if last { rr } else { 0.0 });
                    let _ = write!(o, "\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>", rs.fill.as_deref().unwrap_or("none"), rs.stroke.as_deref().unwrap_or("none"), rs.stroke_width.as_deref().unwrap_or("1"));
                }
            }
            let row_ink = rv.style.as_ref().and_then(|s| s.color.clone()).or_else(|| ink.clone());
            if let Some(k) = &r.key {
                let (cls, fill) = if r.index { ("json-key json-index", p.summary.as_str()) } else { ("json-key", p.key.as_str()) };
                text_el(&mut o, cls, v.key_x, cy + BASE, row_ink.as_deref().unwrap_or(fill), "", k);
            }
            if let Some(sc) = &rv.swatch {
                let _ = write!(o, "<rect class=\"json-swatch\" x=\"{:.2}\" y=\"{:.2}\" width=\"{SWATCH}\" height=\"{SWATCH}\" rx=\"3\" ry=\"3\" fill=\"{sc}\" stroke=\"{}\" stroke-width=\"1\"/>", v.value_x, cy - SWATCH / 2.0, p.swatch_border);
            }
            let kind_cls = match r.kind {
                Kind::String => "string",
                Kind::Number => "number",
                Kind::Boolean => "boolean",
                Kind::Null => "null",
                Kind::Summary => "summary",
                Kind::Empty => "empty",
                Kind::Alias => "alias",
            };
            let n = rv.lines.len() as f32;
            for (li, line) in rv.lines.iter().enumerate() {
                let y = cy - n * LH / 2.0 + LH * li as f32 + LH / 2.0 + BASE;
                let fill = row_ink.as_deref().unwrap_or(p.value(r.kind));
                text_el(&mut o, &format!("json-value json-{kind_cls}"), v.value_x + rv.offset, y, fill, if r.kind == Kind::Null { " font-style=\"italic\"" } else { "" }, line);
            }
            if r.folded {
                dots(&mut o, v.w, cy, &p.summary);
            } else if !r.children.is_empty() || !r.alias_to.is_empty() {
                let on_left = left[i][ri];
                let _ = write!(o, "<circle class=\"json-port\" cx=\"{:.2}\" cy=\"{cy:.2}\" r=\"4\" fill=\"{fill}\" stroke=\"{border}\" stroke-width=\"2\"/>", if on_left { 0.0 } else { v.w });
            }
            o.push_str("</g>");
        }
        o.push_str("</g>");
    }
    o.push_str("</g></svg>");
    let _ = dir;
    o
}

fn config_number(src: &str, key: &str) -> Option<f64> {
    let mut out = None;
    for c in crate::flowchart::configs(src) {
        if let Some(v) = c.get("json").and_then(|j| j.get(key)) {
            if let Some(n) = v.as_f64() {
                out = Some(n);
            }
        }
    }
    out
}

/// parse, lay out and draw a JSON diagram. `theme` is a preset name or a theme file (see
/// [`crate::look`]), with the diagram's own `themeVariables` on top; `json.collapseDepth` and
/// `json.maxValueWidth` are read from the front matter's `config` and `init` directives.
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_unlimited(src)?;
    draw_doc(src, &look, &doc, &Cells::new(), "json", t0)
}

/// lay out and draw `doc`, which `src` says: the shared end of the JSON and the YAML diagram.
/// `cells` has the rows whose text is not what their value alone gives; `kind` is the diagram's
/// `aria-roledescription`.
pub(crate) fn draw_doc(src: &str, look: &Look, doc: &Document, cells: &HashMap<String, RowCell>, kind: &str, t0: crate::clock::Instant) -> Result<Rendered, String> {
    let (collapse, max_value) = if src.contains("json") && src.contains("config") || src.contains("init") {
        (config_number(src, "collapseDepth").filter(|d| *d >= 0.0).map(|d| d as usize), config_number(src, "maxValueWidth").filter(|w| *w > 0.0).map_or(300.0, |w| w as f32))
    } else {
        (None, 300.0)
    };
    let boxes = json_boxes(doc, collapse, cells);
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics);
    let boxed: HashSet<&str> = boxes.iter().map(|b| b.ast.as_str()).collect();
    let mut styles = Styles::new(doc);
    let views: Vec<BoxView> = boxes.iter().map(|b| measure(b, &boxed, &tm, max_value, &mut styles)).collect();
    let t1 = t0.elapsed();
    let dir = match doc.direction {
        "RL" => Dir::RL,
        "TB" => Dir::TB,
        "BT" => Dir::BT,
        _ => Dir::LR,
    };
    let (mut at, _, _) = place(&boxes, &views, dir);
    let (mut routes, mut left) = route(&boxes, &views, &at, dir);
    route_aliases(&boxes, &views, &at, dir, &mut left, &mut routes);
    // the drawing and its margin
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (p, v) in at.iter().zip(&views) {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x + v.w);
        y1 = y1.max(p.y + v.h);
    }
    for r in &routes {
        for &(x, y) in &r.pts {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    if boxes.is_empty() {
        (x0, y0, x1, y1) = (0.0, 0.0, 0.0, 0.0);
    }
    let (dx, dy) = (MARGIN - x0, MARGIN - y0);
    for p in &mut at {
        p.x += dx;
        p.y += dy;
    }
    for r in &mut routes {
        for pt in &mut r.pts {
            pt.0 += dx;
            pt.1 += dy;
        }
    }
    let size = ((x1 - x0) + 2.0 * MARGIN, (y1 - y0) + 2.0 * MARGIN);
    let t2 = t0.elapsed();
    let svg = write_svg(doc, &boxes, &views, &at, &routes, &left, size, look, dir, kind);
    let t3 = t0.elapsed();
    let mut notes = Vec::new();
    if styles.skipped > 0 {
        notes.push(format!("{} style properties are not drawn (only fill, stroke, stroke-width, stroke-dasharray and color are)", styles.skipped));
    }
    notes.push("the box drop shadow of Mermaid's redux themes is not drawn".into());
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    Ok(Rendered { svg, notes, phases: (ms(t1), ms(t2 - t1), ms(t3 - t2)) })
}
