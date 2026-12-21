//! The sequence layout: a port of Mermaid 13's `diagram-sequence` custom layout (itself v12's
//! `sequenceRenderer.ts` draw pass with the drawing taken out), in px and Mermaid's default
//! (redux) geometry: every label is measured first, then the columns are placed, then one pass
//! computes the x geometry of messages, notes and fragments, and a second moves down the rows.
//! Frames are open on the running bounds while their statements are laid out, so they grow to
//! hold them.

use std::collections::HashMap;

use super::model::{Document, Message, Note, Statement};
use super::text::{Label, Tms};

/// Mermaid's `sequence` config lengths (defaults) and the fixed lengths its renderer writes
#[derive(Clone, Debug)]
pub struct Cfg {
    pub actor_margin: f64,
    pub width: f64,
    pub height: f64,
    pub box_margin: (f64, f64),
    pub box_text_margin: (f64, f64),
    pub note_margin: (f64, f64),
    pub activation_width: f64,
    pub wrap_padding: f64,
    pub label_box_width: f64,
    pub label_box_height: f64,
    pub diagram_margin_x: f64,
    pub diagram_margin_y: f64,
    pub bottom_margin_adj: f64,
    pub wrap: bool,
    pub mirror_actors: bool,
    pub right_angles: bool,
    pub show_sequence_numbers: bool,
    pub hide_unused_participants: bool,
    pub message_align: Align,
    pub note_align: Align,
    pub use_max_width: bool,
    /// the redux band model: a symbol stands on a band this tall (0 = classic symbols)
    pub glyph_band: f64,
    pub message_end_gap: f64,
    pub label_box_extra: f64,
    pub footer_padding: f64,
    pub actor_radius: f64,
    /// the text size: 14 px in the redux look, 16 px in the classic one
    pub font_size: f64,
    /// the text sizes of participants, messages (and frames), notes and the title
    pub sizes: [f64; 4],
    pub top_size: Option<f64>,
    pub markdown_always: bool,
    pub set_sizes: [Option<f64>; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg {
            actor_margin: 50.0,
            width: 150.0,
            height: 65.0,
            box_margin: (10.0, 10.0),
            box_text_margin: (5.0, 5.0),
            note_margin: (10.0, 10.0),
            activation_width: 10.0,
            wrap_padding: 10.0,
            label_box_width: 50.0,
            label_box_height: 20.0,
            diagram_margin_x: 50.0,
            diagram_margin_y: 10.0,
            bottom_margin_adj: 1.0,
            wrap: false,
            mirror_actors: true,
            right_angles: false,
            show_sequence_numbers: false,
            hide_unused_participants: false,
            message_align: Align::Center,
            note_align: Align::Center,
            use_max_width: true,
            glyph_band: 44.0,
            message_end_gap: 3.0,
            label_box_extra: 15.0,
            footer_padding: 30.0,
            actor_radius: 6.0,
            font_size: 14.0,
            sizes: [14.0; 4],
            top_size: None,
            markdown_always: false,
            set_sizes: [None; 3],
        }
    }
}

pub const MESSAGE_LEAD: f64 = 10.0;
pub const MESSAGE_RISE: f64 = 10.0;
pub const SELF_LOOP_REACH: f64 = 60.0;
pub const SELF_LOOP_DROP: f64 = 20.0;
pub const SELF_LOOP_SQUARE_DROP: f64 = 25.0;
pub const SELF_LOOP_ADVANCE: f64 = 30.0;
pub const SELF_LOOP_RESERVE: f64 = 30.0;
pub const SELF_LOOP_RISE: f64 = 10.0;
pub const LIFELINE_HALF: f64 = 1.0;
pub const ARROW_GAP: f64 = 3.0;
pub const CENTRAL_OFFSET: f64 = 4.0;
pub const CENTRAL_BIDI_OFFSET: f64 = 6.0;
pub const ACTIVATION_LEAD: f64 = 2.0;
pub const ACTIVATION_MIN: f64 = 18.0;
pub const ACTIVATION_SHORT_LEAD: f64 = 6.0;
pub const ACTIVATION_SHORT_TAIL: f64 = 12.0;
pub const ACTIVATION_RISE: f64 = 10.0;
pub const CREATE_GAP: f64 = 3.0;
pub const SYMBOL_WIDTH: f64 = 36.0;
pub const NUMBER_RADIUS: f64 = 12.0;
pub const NUMBER_LABEL_GAP: f64 = 2.0;
pub const TITLE_BAND: f64 = 40.0;
pub const BOX_LABEL_MARGINS: f64 = 8.0;
pub const STACK_OFFSET: f64 = 6.0;
pub const GLYPH_LABEL_GAP: f64 = 6.0;
pub const LABEL_LIFELINE_GAP: f64 = 6.0;
/// classic lifeline starts (below the top of a drawn symbol), per kind
const GLYPH_LIFELINE: [(&str, f64); 4] = [("actor", 80.0), ("boundary", 80.0), ("control", 75.0), ("entity", 75.0)];
const SYMBOL_LABEL_TOP: [(&str, f64); 5] = [("database", 35.0), ("actor", 35.0), ("control", 34.0), ("entity", 36.0), ("boundary", 36.0)];
const FIGURE_LABEL_HEIGHT: f64 = 65.0;
const DATABASE_TEXT_MARGINS: f64 = 2.0;

fn lookup(t: &[(&str, f64)], k: &str) -> Option<f64> {
    t.iter().find(|(n, _)| *n == k).map(|(_, v)| *v)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Debug)]
pub struct Placed {
    pub x: f64,
    pub y: f64,
    pub label: Label,
}

impl Placed {
    pub fn w(&self) -> f64 {
        self.label.width
    }
    pub fn h(&self) -> f64 {
        self.label.height
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GlyphBand {
    pub height: f64,
    /// from the top of the top box to the band's bottom edge
    pub top: f64,
    /// from the top of the bottom box to the band's bottom edge
    pub bottom: f64,
}

pub struct PLay {
    pub kind: String,
    pub label: Label,
    pub x: f64,
    pub width: f64,
    pub height: f64,
    pub label_y: f64,
    pub bottom_label_y: Option<f64>,
    pub band: Option<GlyphBand>,
    pub stack_inset: f64,
    pub top: f64,
    pub bottom: Option<f64>,
    pub lifeline: (f64, f64, f64),
    pub index: usize,
}

pub struct MLay {
    pub from: usize,
    pub to: usize,
    pub arrow: &'static str,
    pub y: f64,
    pub start_x: f64,
    pub stop_x: f64,
    pub label: Option<Placed>,
    pub self_loop: Option<(f64, f64)>,
    pub number: Option<(f64, f64)>,
    pub central: Option<&'static str>,
}

pub struct ALay {
    pub participant: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub depth: usize,
}

pub struct NLay {
    pub placement: &'static str,
    pub rect: Rect,
    pub label: Placed,
}

pub struct SectionLay {
    pub y: f64,
    pub label: Option<Placed>,
}

pub struct FLay {
    pub kind: &'static str,
    pub rect: Rect,
    pub tab: Rect,
    pub tab_label: Placed,
    pub title: Option<Placed>,
    pub sections: Vec<SectionLay>,
}

pub struct RLay {
    pub color: String,
    pub rect: Rect,
}

pub struct BLay {
    pub rect: Rect,
    pub color: Option<String>,
    pub label: Option<Placed>,
}

pub struct Layout {
    pub parts: Vec<PLay>,
    pub boxes: Vec<BLay>,
    pub msgs: Vec<MLay>,
    pub acts: Vec<ALay>,
    pub notes: Vec<NLay>,
    pub frags: Vec<FLay>,
    pub rects: Vec<RLay>,
    pub title: Option<Placed>,
    pub bounds: Rect,
}

#[derive(Clone, Copy, Default)]
struct Extent {
    startx: Option<f64>,
    stopx: Option<f64>,
    starty: Option<f64>,
    stopy: Option<f64>,
}

fn lower(a: Option<f64>, b: f64) -> Option<f64> {
    Some(a.map_or(b, |a| a.min(b)))
}
fn upper(a: Option<f64>, b: f64) -> Option<f64> {
    Some(a.map_or(b, |a| a.max(b)))
}

impl Extent {
    fn grow(&mut self, sx: f64, sy: f64, ex: f64, ey: f64) {
        self.startx = lower(self.startx, sx);
        self.starty = lower(self.starty, sy);
        self.stopx = upper(self.stopx, ex);
        self.stopy = upper(self.stopy, ey);
    }
}

struct Bounds {
    data: Extent,
    frames: Vec<Extent>,
    y: f64,
    margin: (f64, f64),
}

impl Bounds {
    fn new(margin: (f64, f64)) -> Self {
        Bounds { data: Extent::default(), frames: Vec::new(), y: 0.0, margin }
    }

    fn insert(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        let (sx, ex) = (x1.min(x2), x1.max(x2));
        let (sy, ey) = (y1.min(y2), y1.max(y2));
        self.data.grow(sx, sy, ex, ey);
        let count = self.frames.len();
        for (i, f) in self.frames.iter_mut().enumerate() {
            let nx = (count - i) as f64 * self.margin.0;
            let ny = (count - i) as f64 * self.margin.1;
            f.grow(sx - nx, sy - ny, ex + nx, ey + ny);
            self.data.grow(sx - nx, sy - ny, ex + nx, ey + ny);
        }
    }

    fn bump(&mut self, dy: f64) {
        self.y += dy;
        self.data.stopy = upper(self.data.stopy, self.y);
    }

    fn open(&mut self) {
        self.frames.push(Extent { starty: Some(self.y), ..Default::default() });
    }

    fn close(&mut self) -> Extent {
        self.frames.pop().unwrap_or_default()
    }
}

struct Col {
    idx: usize,
    kind: String,
    label: Label,
    width: f64,
    height: f64,
    margin: f64,
    x: f64,
    top: f64,
    stopy: Option<f64>,
    visible: bool,
    created: bool,
}

struct Env<'a> {
    cfg: &'a Cfg,
    tm: &'a Tms<'a>,
    cols: Vec<Col>,
    ids: HashMap<&'a str, usize>,
    /// the sequence number of each message (by ordinal), when shown
    numbers: Vec<Option<f64>>,
}

impl Env<'_> {
    fn col(&self, id: &str) -> Option<usize> {
        self.ids.get(id).copied()
    }

    fn center(&self, c: usize) -> f64 {
        self.cols[c].x + self.cols[c].width / 2.0
    }

    fn max_wrap(&self, wrap: bool) -> f64 {
        if wrap { self.cfg.width - 2.0 * self.cfg.wrap_padding } else { f64::INFINITY }
    }

    fn prev_of(&self, c: usize) -> Option<usize> {
        c.checked_sub(1)
    }

    fn next_of(&self, c: usize) -> Option<usize> {
        (c + 1 < self.cols.len()).then_some(c + 1)
    }
}

fn walk<'d>(list: &'d [Statement], f: &mut impl FnMut(&'d Statement)) {
    for s in list {
        f(s);
        match s {
            Statement::Fragment { sections, .. } => sections.iter().for_each(|x| walk(&x.statements, f)),
            Statement::Rect { statements, .. } => walk(statements, f),
            _ => {}
        }
    }
}

fn or_keep(v: Option<f64>, cur: f64) -> f64 {
    match v {
        Some(v) if v != 0.0 && !v.is_nan() => v,
        _ => cur,
    }
}

/// v12's message numbers: from 1 by 1, restarted by `autonumber [start [step]]`, shown while
/// `autonumber` (or `showSequenceNumbers`) is on
fn sequence_numbers(doc: &Document, cfg: &Cfg) -> Vec<Option<f64>> {
    let mut out = Vec::new();
    let mut index = 1.0;
    let mut step = 1.0;
    let mut shown = cfg.show_sequence_numbers;
    walk(&doc.statements, &mut |s| match s {
        Statement::Autonumber { start, step: st, visible } => {
            index = or_keep(*start, index);
            step = or_keep(st.or(if start.is_none() { None } else { Some(1.0) }), step);
            shown = *visible || cfg.show_sequence_numbers;
        }
        Statement::Message(_) => {
            out.push(if shown { Some(index) } else { None });
            index = ((index + step) * 100.0).round() / 100.0;
        }
        _ => {}
    });
    out
}

fn is_symbol(kind: &str) -> bool {
    matches!(kind, "actor" | "control" | "entity" | "database")
}

fn used_participants(doc: &Document) -> std::collections::HashSet<&str> {
    let mut used = std::collections::HashSet::new();
    walk(&doc.statements, &mut |s| match s {
        Statement::Message(m) => {
            used.insert(m.from.as_str());
            used.insert(m.to.as_str());
        }
        Statement::Note(n) => n.participants.iter().for_each(|p| {
            used.insert(p.as_str());
        }),
        Statement::Activation { participant, .. } => {
            used.insert(participant.as_str());
        }
        _ => {}
    });
    used
}

fn band_stack(cfg: &Cfg, text: f64) -> f64 {
    cfg.glyph_band + GLYPH_LABEL_GAP + text + LABEL_LIFELINE_GAP
}

fn measure_columns<'a>(doc: &'a Document, cfg: &Cfg, tm: &Tms) -> Vec<Col> {
    let mut cols: Vec<Col> = Vec::with_capacity(doc.participants.len());
    let mut row_height = cfg.height;
    for (i, p) in doc.participants.iter().enumerate() {
        let wrap = p.wrap.unwrap_or(cfg.wrap);
        let label = tm.actor.label(&p.label, if wrap { (cfg.width - 2.0 * cfg.wrap_padding).max(1.0) - 0.0 } else { f64::INFINITY }, false, None);
        // v12 keeps a wrapped label at `width`; a word longer than that widens the box here
        let width = cfg.width.max(label.width + 2.0 * cfg.wrap_padding);
        let stack = if cfg.glyph_band > 0.0 { band_stack(cfg, label.height) } else { 0.0 };
        let height = cfg.height.max(label.height).max(stack);
        row_height = row_height.max(height);
        cols.push(Col { idx: i, kind: p.kind.clone(), label, width, height, margin: cfg.actor_margin, x: 0.0, top: 0.0, stopy: None, visible: true, created: p.created_by.is_some() });
    }
    for c in &mut cols {
        c.height = row_height;
    }
    if cfg.hide_unused_participants {
        let used = used_participants(doc);
        for (c, p) in cols.iter_mut().zip(&doc.participants) {
            c.visible = used.contains(p.id.as_str());
        }
    }
    cols
}

type Gap = (Option<usize>, f64);

/// the gaps a note widens, `w` being its text and padding
fn note_gaps(env: &Env, n: &Note, from: usize, to: usize, w: f64) -> Vec<Gap> {
    let prev = env.prev_of(to);
    let next = env.next_of(to);
    match n.placement {
        "right" => {
            if next.is_none() {
                vec![]
            } else {
                vec![(Some(from), w)]
            }
        }
        "left" => {
            if prev.is_none() {
                vec![]
            } else {
                vec![(prev, w)]
            }
        }
        _ => {
            if next.is_none() {
                vec![(prev, w / 2.0)]
            } else {
                vec![(prev, w / 2.0), (Some(from), w / 2.0)]
            }
        }
    }
}

/// the ids whose gap a message or note widens, and by how much
fn gaps_widened(env: &Env, doc: &Document, s: &Statement, mi: usize) -> Vec<Gap> {
    let cfg = env.cfg;
    match s {
        Statement::Message(m) => {
            let (Some(from), Some(to)) = (env.col(&m.from), env.col(&m.to)) else { return vec![] };
            let wrap = m.wrap.unwrap_or(cfg.wrap);
            let w = env.tm.message.label(&m.text, env.max_wrap(wrap), false, None).width + 2.0 * cfg.wrap_padding;
            let _ = (doc, mi);
            if Some(from) == env.next_of(to) {
                vec![(Some(to), w)]
            } else if Some(from) == env.prev_of(to) {
                vec![(Some(from), w)]
            } else if from == to {
                vec![(Some(from), w / 2.0)]
            } else {
                vec![]
            }
        }
        Statement::Note(n) => {
            let from = env.col(&n.participants[0]);
            let to = env.col(n.participants.get(1).unwrap_or(&n.participants[0]));
            let (Some(from), Some(to)) = (from, to) else { return vec![] };
            let wrap = n.wrap.unwrap_or(cfg.wrap);
            let w = env.tm.note.label(&n.text, env.max_wrap(wrap), false, None).width + 2.0 * cfg.wrap_padding;
            note_gaps(env, n, from, to, w)
        }
        _ => vec![],
    }
}

fn actor_margins(doc: &Document, env: &mut Env) {
    let mut widths: HashMap<usize, f64> = HashMap::new();
    let mut mi = 0;
    let mut gaps: Vec<Gap> = Vec::new();
    walk(&doc.statements, &mut |s| {
        gaps.extend(gaps_widened(env, doc, s, mi));
        if matches!(s, Statement::Message(_)) {
            mi += 1;
        }
    });
    for (id, w) in gaps {
        if let Some(id) = id {
            let e = widths.entry(id).or_insert(0.0);
            *e = e.max(w);
        }
    }
    let cfg = env.cfg;
    let mut sorted: Vec<_> = widths.into_iter().collect();
    sorted.sort_by_key(|x| x.0);
    for (id, w) in sorted {
        let next_half = env.next_of(id).map_or(0.0, |n| env.cols[n].width / 2.0);
        let need = w + cfg.actor_margin - env.cols[id].width / 2.0 - next_half;
        env.cols[id].margin = need.max(cfg.actor_margin);
    }
}

struct BoxGeom {
    index: usize,
    x: f64,
    width: f64,
}

struct BoxSizes {
    labels: Vec<Option<Label>>,
    margins: Vec<f64>,
    label_height: f64,
}

fn shown_boxes(doc: &Document, env: &Env) -> Vec<usize> {
    doc.boxes
        .iter()
        .enumerate()
        .filter(|(_, b)| b.participants.iter().any(|id| env.col(id).is_some_and(|c| env.cols[c].visible)))
        .map(|(i, _)| i)
        .collect()
}

fn box_sizes(doc: &Document, env: &Env) -> BoxSizes {
    let cfg = env.cfg;
    let mut labels = vec![None; doc.boxes.len()];
    let mut margins = vec![0.0; doc.boxes.len()];
    let mut label_height: f64 = 0.0;
    for bi in shown_boxes(doc, env) {
        let b = &doc.boxes[bi];
        let mut total = 0.0;
        for id in &b.participants {
            if let Some(c) = env.col(id) {
                total += env.cols[c].width + env.cols[c].margin;
            }
        }
        total += BOX_LABEL_MARGINS * cfg.box_margin.0 - 2.0 * cfg.box_text_margin.0;
        let wrap = b.wrap.unwrap_or(cfg.wrap);
        let max = if wrap { total - 2.0 * cfg.wrap_padding } else { f64::INFINITY };
        let text = env.tm.message.label(&b.label, max, false, None);
        label_height = label_height.max(text.height);
        let min = total.max(text.width + 2.0 * cfg.wrap_padding);
        margins[bi] = cfg.box_text_margin.0 + ((min - total) / 2.0).max(0.0);
        labels[bi] = Some(text);
    }
    BoxSizes { labels, margins, label_height }
}

/// places the visible columns left to right, boxes around their members, at the current row
fn place_columns(doc: &Document, env: &mut Env, sizes: &BoxSizes, b: &mut Bounds) -> Vec<BoxGeom> {
    let cfg = env.cfg;
    let mut out: Vec<BoxGeom> = Vec::new();
    let mut geom: HashMap<usize, usize> = HashMap::new();
    let margin = |g: &BoxGeom| sizes.margins[g.index];
    let mut prev_width = 0.0;
    let mut prev_margin = 0.0;
    let mut prev_box: Option<usize> = None;
    for ci in 0..env.cols.len() {
        if !env.cols[ci].visible {
            continue;
        }
        let index = doc.participants[ci].box_index;
        let mut g = index.and_then(|i| geom.get(&i).copied());
        if let Some(pb) = prev_box {
            if Some(pb) != g {
                prev_margin += cfg.box_margin.0 + margin(&out[pb]);
            }
        }
        if let (Some(index), None) = (index, g) {
            out.push(BoxGeom { index, x: prev_width + prev_margin, width: 0.0 });
            let gi = out.len() - 1;
            geom.insert(index, gi);
            prev_margin += margin(&out[gi]);
            g = Some(gi);
        } else if let Some(gi) = g {
            if Some(gi) != prev_box {
                prev_margin += margin(&out[gi]);
            }
        }
        if env.cols[ci].created {
            prev_margin += env.cols[ci].width / 2.0;
        }
        env.cols[ci].x = prev_width + prev_margin;
        env.cols[ci].top = b.y;
        let (x, w, h) = (env.cols[ci].x, env.cols[ci].width, env.cols[ci].height);
        b.insert(x, 0.0, x + w, h);
        prev_width += w + prev_margin;
        if let Some(gi) = g {
            let m = margin(&out[gi]);
            out[gi].width = prev_width + m - out[gi].x;
        }
        prev_margin = env.cols[ci].margin;
        prev_box = g;
    }
    out
}

fn column_span(env: &Env) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for c in env.cols.iter().filter(|c| c.visible) {
        lo = lo.min(c.x);
        hi = hi.max(c.x + c.width);
    }
    if lo == f64::INFINITY { (0.0, env.cfg.label_box_width) } else { (lo, hi) }
}

// the first pass: x geometry

fn is_stick(h: &str) -> bool {
    h.starts_with("stick")
}

/// (start head, end head) of an arrow kind, by name
pub fn heads(arrow: &str) -> (Option<&'static str>, Option<&'static str>) {
    match arrow {
        "solid" | "dotted" => (None, Some("arrow")),
        "solid_cross" | "dotted_cross" => (None, Some("cross")),
        "solid_open" | "dotted_open" => (None, None),
        "solid_point" | "dotted_point" => (None, Some("open")),
        "bidirectional_solid" | "bidirectional_dotted" => (Some("arrow"), Some("arrow")),
        "solid_top" | "solid_top_dotted" => (None, Some("solidTop")),
        "solid_bottom" | "solid_bottom_dotted" => (None, Some("solidBottom")),
        "stick_top" | "stick_top_dotted" => (None, Some("stickTop")),
        "stick_bottom" | "stick_bottom_dotted" => (None, Some("stickBottom")),
        "solid_arrow_top_reverse" | "solid_arrow_top_reverse_dotted" => (Some("solidBottom"), None),
        "solid_arrow_bottom_reverse" | "solid_arrow_bottom_reverse_dotted" => (Some("solidTop"), None),
        "stick_arrow_top_reverse" | "stick_arrow_top_reverse_dotted" => (Some("stickBottom"), None),
        "stick_arrow_bottom_reverse" | "stick_arrow_bottom_reverse_dotted" => (Some("stickTop"), None),
        _ => (None, Some("arrow")),
    }
}

fn no_head_gap(arrow: &str) -> bool {
    let (_, e) = heads(arrow);
    e.is_none_or(is_stick)
}
fn start_gap(arrow: &str) -> bool {
    let (s, _) = heads(arrow);
    s.is_some_and(|s| !is_stick(s))
}
fn bidirectional(arrow: &str) -> bool {
    let (s, e) = heads(arrow);
    s.is_some() && e.is_some()
}
pub fn reverse_arrow(arrow: &str) -> bool {
    let (s, e) = heads(arrow);
    s.is_some() && e.is_none()
}

struct MsgX {
    startx: f64,
    stopx: f64,
    width: f64,
    from_bounds: f64,
    to_bounds: f64,
    label: Label,
    inside: bool,
}

struct NoteX {
    startx: f64,
    width: f64,
    label: Label,
}

#[derive(Clone, Copy)]
struct Reach {
    from: f64,
    to: f64,
    width: f64,
}

struct Bar {
    actor: usize,
    startx: f64,
    stopx: f64,
}

fn bar_x(env: &Env, c: usize, depth: usize) -> f64 {
    env.center(c) + (depth as f64 - 1.0) * env.cfg.activation_width / 2.0
}

struct XPass<'a, 'e> {
    env: &'a Env<'e>,
    msgs: Vec<Option<MsgX>>,
    notes: Vec<Option<NoteX>>,
    reach: Vec<Reach>,
    open: Vec<Bar>,
    stack: Vec<usize>,
}

impl XPass<'_, '_> {
    fn visit(&mut self, list: &[Statement]) {
        for s in list {
            match s {
                Statement::Fragment { sections, .. } => {
                    let ri = self.reach.len();
                    self.reach.push(Reach { from: f64::INFINITY, to: f64::NEG_INFINITY, width: 0.0 });
                    self.stack.push(ri);
                    for sec in sections {
                        self.visit(&sec.statements);
                    }
                    self.stack.pop();
                }
                Statement::Rect { statements, .. } => self.visit(statements),
                Statement::Activation { participant, active } => {
                    if let Some(c) = self.env.col(participant) {
                        if *active {
                            self.activate(c);
                        } else {
                            self.deactivate(c);
                        }
                    }
                }
                Statement::Note(n) => self.note(n),
                Statement::Message(m) => self.message(m),
                Statement::Autonumber { .. } => {}
            }
        }
    }

    fn activate(&mut self, c: usize) {
        let depth = self.open.iter().filter(|a| a.actor == c).count();
        let x = bar_x(self.env, c, depth);
        self.open.push(Bar { actor: c, startx: x, stopx: x + self.env.cfg.activation_width });
    }

    fn deactivate(&mut self, c: usize) {
        if let Some(i) = self.open.iter().rposition(|a| a.actor == c) {
            self.open.remove(i);
        }
    }

    /// the x span of a lifeline and the bars open on it
    fn bar_bounds(&self, c: usize) -> (f64, f64) {
        let center = self.env.center(c);
        let mut left = center - LIFELINE_HALF;
        let mut right = center + LIFELINE_HALF;
        for a in self.open.iter().filter(|a| a.actor == c) {
            left = left.min(a.startx);
            right = right.max(a.stopx);
        }
        (left, right)
    }

    fn message(&mut self, s: &Message) {
        let env = self.env;
        let (Some(from), Some(to)) = (env.col(&s.from), env.col(&s.to)) else {
            self.msgs.push(None);
            return;
        };
        let g = self.message_x(s, from, to);
        let cfg = env.cfg;
        for &ri in &self.stack {
            let r = &mut self.reach[ri];
            if g.startx == g.stopx {
                r.from = (env.cols[from].x - g.width / 2.0).min(env.cols[from].x - env.cols[from].width / 2.0).min(r.from);
                r.to = (env.cols[to].x + g.width / 2.0).max(env.cols[to].x + env.cols[from].width / 2.0).max(r.to);
                r.width = r.width.max((r.to - r.from).abs()) - cfg.label_box_width;
            } else {
                r.from = g.startx.min(r.from);
                r.to = g.stopx.max(r.to);
                r.width = r.width.max(g.width) - cfg.label_box_width;
            }
        }
        match s.activation {
            Some("activate") => self.activate(to),
            Some(_) => self.deactivate(from),
            None => {}
        }
        self.msgs.push(Some(g));
    }

    /// whether no shown column stands between `a` and `b`
    fn neighbours(&self, a: usize, b: usize) -> bool {
        let (lo, hi) = (a.min(b), a.max(b));
        !(lo + 1..hi).any(|k| self.env.cols[k].visible)
    }

    fn message_x(&self, s: &Message, from: usize, to: usize) -> MsgX {
        let env = self.env;
        let cfg = env.cfg;
        let (from_left, from_right) = self.bar_bounds(from);
        let (to_left, to_right) = self.bar_bounds(to);
        let right = from_left <= to_left;
        let mut startx = if right { from_right } else { from_left };
        let mut stopx = if right { to_left } else { to_right };
        let toward = |v: f64| if right { -v } else { v };
        // v12 neo: every arrow but `->` stops short of its target, a bidirectional one starts in
        if s.arrow != "solid_open" {
            stopx += toward(cfg.message_end_gap);
        }
        if bidirectional(s.arrow) {
            startx -= toward(cfg.message_end_gap);
        }
        if matches!(s.central, Some("from") | Some("both")) {
            startx += CENTRAL_OFFSET;
            if bidirectional(s.arrow) && !right {
                startx -= CENTRAL_BIDI_OFFSET;
            }
        }
        if s.from == s.to {
            stopx = startx;
        } else {
            let to_bar = (to_left - to_right).abs() > 2.0 * LIFELINE_HALF;
            let activates = s.activation == Some("activate") || matches!(s.central, Some("to") | Some("both"));
            if activates && !to_bar {
                stopx += toward(cfg.activation_width / 2.0 - LIFELINE_HALF);
            }
            if !no_head_gap(s.arrow) {
                stopx += toward(ARROW_GAP);
            }
            if start_gap(s.arrow) {
                startx -= toward(ARROW_GAP);
            }
        }
        let span = (startx - stopx).abs();
        let wrap = s.wrap.unwrap_or(cfg.wrap) && !s.text.is_empty();
        let inside = s.from != s.to && self.neighbours(from, to);
        let (max, keep) = if !wrap {
            (f64::INFINITY, false)
        } else {
            let max = if inside { (span - 2.0 * cfg.wrap_padding).max(1.0) } else { (span + 2.0 * cfg.wrap_padding).max(cfg.width) };
            (max, inside)
        };
        let label = env.tm.message.label(&s.text, max, keep, None);
        let all = [from_left, from_right, to_left, to_right];
        let own = if wrap { 0.0 } else { label.width + 2.0 * cfg.wrap_padding };
        MsgX {
            startx,
            stopx,
            width: own.max(span + 2.0 * cfg.wrap_padding).max(cfg.width),
            from_bounds: all.iter().cloned().fold(f64::INFINITY, f64::min),
            to_bounds: all.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
            label,
            inside: keep,
        }
    }

    fn note(&mut self, s: &Note) {
        let env = self.env;
        let (Some(from), Some(to)) = (env.col(&s.participants[0]), env.col(s.participants.get(1).unwrap_or(&s.participants[0]))) else {
            self.notes.push(None);
            return;
        };
        let g = self.note_x(s, from, to);
        for &ri in &self.stack {
            let r = &mut self.reach[ri];
            r.from = r.from.min(g.startx);
            r.to = r.to.max(g.startx + g.width);
            r.width = r.width.max((r.from - r.to).abs()) - env.cfg.label_box_width;
        }
        self.notes.push(Some(g));
    }

    fn note_x(&self, s: &Note, from: usize, to: usize) -> NoteX {
        let env = self.env;
        let cfg = env.cfg;
        let wrap = s.wrap.unwrap_or(cfg.wrap) && !s.text.is_empty();
        let wrap_width = cfg.width;
        let mut text = env.tm.note.label(&s.text, if wrap { wrap_width } else { f64::INFINITY }, false, None);
        let pad = 2.0 * cfg.note_margin.0;
        let (fc, tc) = (&env.cols[from], &env.cols[to]);
        let halves = fc.width / 2.0 + tc.width / 2.0;
        let (width, startx);
        if s.placement == "right" {
            width = if wrap { wrap_width.max(text.width) } else { halves.max(text.width + pad) };
            startx = fc.x + (fc.width + cfg.actor_margin) / 2.0;
        } else if s.placement == "left" {
            width = if wrap { wrap_width.max(text.width + pad) } else { halves.max(text.width + pad) };
            startx = fc.x - width + (fc.width - cfg.actor_margin) / 2.0;
        } else if from == to {
            let wide = (if wrap { wrap_width } else { cfg.width }).max(fc.width);
            text = env.tm.note.label(&s.text, if wrap { wide } else { f64::INFINITY }, false, None);
            width = if wrap { wide } else { wide.max(text.width + pad) };
            startx = fc.x + (fc.width - width) / 2.0;
        } else {
            let a = env.center(from);
            let z = env.center(to);
            width = (a - z).abs() + cfg.actor_margin;
            startx = a.min(z) - cfg.actor_margin / 2.0;
        }
        if wrap {
            text = env.tm.note.label(&s.text, width - 2.0 * cfg.wrap_padding, false, None);
        }
        NoteX { startx, width, label: text }
    }
}

struct OpenBar {
    actor: usize,
    startx: f64,
    stopx: f64,
    y: f64,
    depth: usize,
    seq: usize,
}

struct Rows<'a, 'e> {
    env: &'a mut Env<'e>,
    msgs_x: Vec<Option<MsgX>>,
    notes_x: Vec<Option<NoteX>>,
    reach: Vec<Reach>,
    b: Bounds,
    messages: Vec<MLay>,
    notes: Vec<NLay>,
    acts: Vec<ALay>,
    bar_starts: Vec<usize>,
    started: usize,
    frags: Vec<Option<FLay>>,
    rects: Vec<Option<RLay>>,
    open: Vec<OpenBar>,
    /// ordinals, in the order visited
    mi: usize,
    ni: usize,
    fi: usize,
    created_by: HashMap<usize, usize>,
    destroyed_by: HashMap<usize, usize>,
}

fn lifeline_offset(cfg: &Cfg, c: &Col) -> f64 {
    if cfg.glyph_band > 0.0 {
        return c.height;
    }
    if c.kind == "database" {
        return c.height + DATABASE_TEXT_MARGINS * cfg.box_text_margin.1;
    }
    c.height.max(lookup(&GLYPH_LIFELINE, &c.kind).unwrap_or(0.0))
}

fn tab_keyword(f: &str) -> &'static str {
    match f {
        "loop" => "loop",
        "alt" => "alt",
        "opt" => "opt",
        "par" | "par_over" => "par",
        "critical" => "critical",
        _ => "break",
    }
}

impl Rows<'_, '_> {
    fn statements(&mut self, list: &[Statement]) {
        for s in list {
            match s {
                Statement::Message(m) => self.message(m),
                Statement::Note(n) => self.note(n),
                Statement::Activation { participant, active } => {
                    if let Some(c) = self.env.col(participant) {
                        if *active {
                            self.activate(c, None);
                        } else {
                            self.deactivate(c);
                        }
                    }
                }
                Statement::Fragment { fragment, sections } => self.fragment(fragment, sections),
                Statement::Rect { color, statements } => self.rect(color, statements),
                Statement::Autonumber { .. } => {}
            }
        }
    }

    fn activate(&mut self, c: usize, _message: Option<usize>) {
        let depth = self.open.iter().filter(|a| a.actor == c).count();
        let x = bar_x(self.env, c, depth);
        let seq = self.started;
        self.started += 1;
        self.open.push(OpenBar { actor: c, startx: x, stopx: x + self.env.cfg.activation_width, y: self.b.y + ACTIVATION_LEAD, depth, seq });
    }

    fn deactivate(&mut self, c: usize) {
        let Some(i) = self.open.iter().rposition(|a| a.actor == c) else { return };
        let mut a = self.open.remove(i);
        let mut end = self.b.y;
        if a.y + ACTIVATION_MIN > end {
            a.y = end - ACTIVATION_SHORT_LEAD;
            end += ACTIVATION_SHORT_TAIL;
        }
        let mut at = self.bar_starts.len();
        while at > 0 && self.bar_starts[at - 1] > a.seq {
            at -= 1;
        }
        self.bar_starts.insert(at, a.seq);
        self.acts.insert(at, ALay { participant: a.actor, x: a.startx, y: a.y, w: a.stopx - a.startx, h: end - a.y, depth: a.depth });
        self.b.insert(a.startx, end - ACTIVATION_RISE, a.stopx, end);
    }

    fn line_gap(&self, is_self: bool) -> f64 {
        if !is_self || !self.env.cfg.right_angles { self.env.cfg.box_margin.1 } else { 0.0 }
    }

    /// v12 `boundMessage`: the rows of a message; returns the top of the row and the y of the line
    fn bound_message(&mut self, mi: usize, is_self: bool, reserve: f64) -> (f64, f64) {
        let cfg = self.env.cfg;
        let (text_h, first, lines, label_w);
        {
            let g = self.msgs_x[mi].as_ref().unwrap();
            text_h = g.label.height;
            lines = g.label.lines.len();
            first = if lines > 0 { g.label.line_height } else { 0.0 };
            label_w = g.label.width;
        }
        let above = first + text_h + self.line_gap(is_self);
        if above < reserve {
            self.b.bump(reserve - above);
        }
        let starty = self.b.y;
        self.b.bump(MESSAGE_LEAD);
        self.b.bump(first);
        let mut total = text_h - MESSAGE_LEAD;
        let line_y;
        let (startx, stopx, from_bounds, to_bounds) = {
            let g = self.msgs_x[mi].as_ref().unwrap();
            (g.startx, g.stopx, g.from_bounds, g.to_bounds)
        };
        if is_self {
            if !cfg.right_angles {
                total += cfg.box_margin.1;
            }
            line_y = self.b.y + total;
            total += SELF_LOOP_ADVANCE;
            let dx = (label_w / 2.0).max(cfg.width / 2.0);
            let top = self.b.y - SELF_LOOP_RISE + total;
            let right = (stopx + dx).max(self.self_loop(startx, label_w, line_y).0);
            self.b.insert(startx - dx, top, right, self.b.y + SELF_LOOP_RESERVE + total);
        } else {
            total += cfg.box_margin.1;
            line_y = self.b.y + total;
            self.b.insert(startx, line_y - MESSAGE_RISE, stopx, line_y);
        }
        self.b.bump(total);
        self.b.insert(from_bounds, starty, to_bounds, self.b.y);
        (starty, line_y)
    }

    /// (right, bottom) of a self message's loop
    fn self_loop(&self, startx: f64, label_w: f64, line_y: f64) -> (f64, f64) {
        let cfg = self.env.cfg;
        if cfg.right_angles {
            (startx + (cfg.width / 2.0).max(label_w / 2.0), line_y + SELF_LOOP_SQUARE_DROP)
        } else {
            (startx + SELF_LOOP_REACH, line_y + SELF_LOOP_DROP)
        }
    }

    /// the top of a message label: its last baseline sits 1 em plus `lineGap`, less the lead and half
    /// the wrap padding, above the line; the label never reaches below its line
    fn message_label_y(&self, label: &Label, is_self: bool, line_y: f64) -> f64 {
        let cfg = self.env.cfg;
        let n = label.lines.len();
        let last = (n as f64 - 1.0) * label.line_height + label.baseline;
        let rise = label.size + self.line_gap(is_self) - MESSAGE_LEAD - cfg.wrap_padding / 2.0;
        (line_y - rise - last).min(line_y - label.height)
    }

    fn align_x(&self, align: Align, lo: f64, hi: f64, w: f64, pad: f64) -> f64 {
        match align {
            Align::Left => lo + pad,
            Align::Right => hi - pad - w,
            Align::Center => lo + (hi - lo - w) / 2.0,
        }
    }

    fn label_x(&self, g: &MsgX, lo: f64, hi: f64) -> f64 {
        let cfg = self.env.cfg;
        let w = g.label.width;
        let x = self.align_x(cfg.message_align, lo, hi, w, cfg.wrap_padding);
        if !g.inside {
            return x;
        }
        if w > hi - lo { lo + (hi - lo - w) / 2.0 } else { x.max(lo).min(hi - w) }
    }

    fn clear_of_number(&self, label: &Label, x: f64, y: f64, cx: f64, line_y: f64) -> f64 {
        let r = NUMBER_RADIUS + NUMBER_LABEL_GAP;
        let dx = (x - cx).max(cx - (x + label.width)).max(0.0);
        if dx >= r {
            return y;
        }
        y.min(line_y - (r * r - dx * dx).sqrt() - label.height)
    }

    fn number_x(&self, arrow: &str, from_eq_to: bool, g: &MsgX) -> f64 {
        let left = g.from_bounds + LIFELINE_HALF;
        if from_eq_to {
            return left;
        }
        let ltr = g.startx <= g.stopx;
        if reverse_arrow(arrow) == ltr { g.to_bounds - LIFELINE_HALF } else { left }
    }

    fn lifecycle(&mut self, mi: usize, from: usize, to: usize, starty: f64, line_y: f64) {
        let cfg = self.env.cfg;
        let stopy = self.b.y;
        let created = self.created_by.get(&mi).copied();
        let destroyed = self.destroyed_by.get(&mi).copied();
        let reach = |env: &Env, c: usize| stopy + env.cols[c].height / 2.0 + cfg.note_margin.1;
        let half_symbol = |env: &Env, c: usize| {
            if is_symbol(&env.cols[c].kind) { SYMBOL_WIDTH / 2.0 } else { env.cols[c].width / 2.0 }
        };
        let (startx, stopx) = {
            let g = self.msgs_x[mi].as_ref().unwrap();
            (g.startx, g.stopx)
        };
        let mut new_start = startx;
        let mut new_stop = stopx;
        if let Some(c) = created.filter(|&c| c == to) {
            let adjust = half_symbol(self.env, c) + CREATE_GAP;
            let r = reach(self.env, c);
            if self.env.cols[c].x < self.env.cols[from].x {
                self.b.insert(stopx - adjust, starty, startx, r);
                new_stop += adjust;
            } else {
                self.b.insert(startx, starty, stopx + adjust, r);
                new_stop -= adjust;
            }
            self.env.cols[c].top = line_y - self.env.cols[c].height / 2.0;
            let off = lifeline_offset(cfg, &self.env.cols[c]) - self.env.cols[c].height / 2.0;
            self.b.bump(off);
        } else if let Some(c) = destroyed.filter(|&c| c == from || c == to) {
            if cfg.mirror_actors {
                if c == from {
                    let adjust = half_symbol(self.env, c);
                    let r = reach(self.env, c);
                    if self.env.cols[c].x < self.env.cols[to].x {
                        self.b.insert(startx - adjust, starty, stopx, r);
                        new_start += adjust;
                    } else {
                        self.b.insert(stopx, starty, startx + adjust, r);
                        new_start -= adjust;
                    }
                } else {
                    let adjust = half_symbol(self.env, c) + CREATE_GAP;
                    let r = reach(self.env, c);
                    if self.env.cols[c].x < self.env.cols[from].x {
                        self.b.insert(stopx - adjust, starty, startx, r);
                        new_stop += adjust;
                    } else {
                        self.b.insert(startx, starty, stopx + adjust, r);
                        new_stop -= adjust;
                    }
                }
            }
            self.env.cols[c].stopy = Some(line_y - self.env.cols[c].height / 2.0);
            let h = self.env.cols[c].height / 2.0;
            self.b.bump(h);
        }
        let g = self.msgs_x[mi].as_mut().unwrap();
        g.startx = new_start;
        g.stopx = new_stop;
    }

    /// the column a message creates, or destroys with a bottom box drawn at its row
    fn box_at(&self, mi: usize, to: usize, from: usize) -> Option<usize> {
        if let Some(c) = self.created_by.get(&mi).copied().filter(|&c| c == to) {
            return Some(c);
        }
        let d = self.destroyed_by.get(&mi).copied()?;
        (self.env.cfg.mirror_actors && (d == from || d == to)).then_some(d)
    }

    fn message(&mut self, s: &Message) {
        let mi = self.mi;
        self.mi += 1;
        if self.msgs_x[mi].is_none() {
            return;
        }
        let cfg = self.env.cfg;
        let (Some(from), Some(to)) = (self.env.col(&s.from), self.env.col(&s.to)) else { return };
        let number = self.env.numbers[mi];
        let is_self = s.from == s.to;
        let boxc = self.box_at(mi, to, from);
        let (label_h, lines, label_clone) = {
            let g = self.msgs_x[mi].as_ref().unwrap();
            (g.label.height, g.label.lines.len(), g.label.clone())
        };
        let badge_x = number.map(|_| self.number_x(s.arrow, is_self, self.msgs_x[mi].as_ref().unwrap()));
        let lifted = if badge_x.is_some() && lines > 0 { NUMBER_RADIUS + NUMBER_LABEL_GAP + label_h } else { 0.0 };
        let reserve = boxc.map_or(0.0, |c| self.env.cols[c].height / 2.0).max(lifted);
        let (starty, line_y) = self.bound_message(mi, is_self, reserve);
        self.lifecycle(mi, from, to, starty, line_y);
        let (startx, stopx, inside_g_label_x) = {
            let g = self.msgs_x[mi].as_ref().unwrap();
            let (lo, hi) = (g.startx.min(g.stopx), g.startx.max(g.stopx));
            (g.startx, g.stopx, self.label_x(g, lo, hi))
        };
        let label = if lines > 0 {
            let x = inside_g_label_x;
            let y0 = self.message_label_y(&label_clone, is_self, line_y);
            let y = match badge_x {
                None => y0,
                Some(cx) => self.clear_of_number(&label_clone, x, y0, cx, line_y),
            };
            Some(Placed { x, y, label: label_clone.clone() })
        } else {
            None
        };
        let self_loop = is_self.then(|| self.self_loop(startx, label_clone.width, line_y));
        if let Some(l) = &label {
            self.b.insert(l.x, l.y, l.x + l.w(), l.y + l.h());
        }
        self.messages.push(MLay { from, to, arrow: s.arrow, y: line_y, start_x: startx, stop_x: stopx, label, self_loop, number: number.zip(badge_x), central: s.central });
        let _ = cfg;
        match s.activation {
            Some("activate") => self.activate(to, Some(mi)),
            Some(_) => self.deactivate(from),
            None => {}
        }
        if matches!(s.central, Some("to") | Some("both")) {
            self.activate(to, Some(mi));
        }
        if matches!(s.central, Some("from") | Some("both")) {
            self.activate(from, Some(mi));
        }
    }

    fn note(&mut self, s: &Note) {
        let ni = self.ni;
        self.ni += 1;
        let Some(g) = self.notes_x[ni].take() else { return };
        let cfg = self.env.cfg;
        self.b.bump(cfg.box_margin.1);
        let y = self.b.y;
        let height = g.label.height + 2.0 * cfg.note_margin.1;
        let at = self.align_x(cfg.note_align, g.startx, g.startx + g.width, g.label.width, cfg.note_margin.0);
        self.b.bump(height);
        self.b.insert(g.startx, y, g.startx + g.width, y + height);
        let ly = y + (height - g.label.height) / 2.0;
        self.notes.push(NLay { placement: s.placement, rect: Rect { x: g.startx, y, w: g.width, h: height }, label: Placed { x: at, y: ly, label: g.label } });
    }

    fn close_frame(&mut self, min_width: f64, min_bottom: f64) -> Rect {
        let frame = self.b.close();
        let empty = frame.startx.is_none() || frame.stopx.is_none();
        let (sx, stopx) = if empty { column_span(self.env) } else { (frame.startx.unwrap(), frame.stopx.unwrap()) };
        let ex = stopx.max(sx + min_width);
        let sy = frame.starty.unwrap_or(self.b.y);
        let ey = frame.stopy.unwrap_or(self.b.y).max(self.b.y).max(min_bottom);
        if empty || Some(ex) != frame.stopx || Some(ey) != frame.stopy {
            self.b.insert(sx, sy, ex, ey);
        }
        let d = ey - self.b.y;
        self.b.bump(d);
        Rect { x: sx, y: sy, w: ex - sx, h: ey - sy }
    }

    /// v12 wraps a fragment's titles, in brackets, to the fragment's reach
    fn title_of(&self, label: &str, ri: usize) -> Option<Label> {
        if label.is_empty() {
            return None;
        }
        let cfg = self.env.cfg;
        let reach = self.reach[ri];
        let max = (reach.width - 2.0 * cfg.wrap_padding).max(cfg.label_box_width);
        // v12 skips a title that is empty once read (`loop </style>`), rather than drawing `[]`
        let read = self.env.tm.message.label(label, f64::INFINITY, false, None);
        if read.lines.iter().all(|l| l.trim().is_empty()) {
            return None;
        }
        Some(self.env.tm.message.label(label, max, false, Some(&|t: &str| format!("[{t}]"))))
    }

    fn fragment(&mut self, fragment: &'static str, sections: &[super::model::Section]) {
        let ri = self.fi;
        self.fi += 1;
        let cfg = self.env.cfg;
        let title_room = |t: &Option<Label>| t.as_ref().map_or(0.0, |t| t.height.max(cfg.label_box_height));
        self.b.bump(cfg.box_margin.1);
        self.b.open();
        let starty = self.b.y;
        let title = self.title_of(&sections[0].label, ri);
        self.b.bump(cfg.box_margin.1 + cfg.box_text_margin.1 + title_room(&title));
        let index = self.frags.len();
        self.frags.push(None);
        let mut secs: Vec<(f64, Option<Label>)> = Vec::new();
        for (i, section) in sections.iter().enumerate() {
            if i > 0 {
                self.b.bump(cfg.box_margin.1 + cfg.box_text_margin.1);
                let text = self.title_of(&section.label, ri);
                secs.push((self.b.y, text.clone()));
                self.b.bump(cfg.box_margin.1 + title_room(&text));
            }
            self.statements(&section.statements);
        }
        let kind = self.env.tm.message.label(tab_keyword(fragment), f64::INFINITY, false, None);
        let tab_w = cfg.label_box_width.max(kind.width + 2.0 * cfg.box_text_margin.0);
        let tab_h = cfg.label_box_height.max(kind.height) + cfg.label_box_extra;
        let beside = tab_w;
        let min_width = secs.iter().map(|s| s.1.as_ref().map_or(0.0, |t| t.width)).fold(tab_w.max(title.as_ref().map_or(0.0, |t| t.width + beside)), f64::max);
        let text_y = |y: f64| y + cfg.box_margin.1 + cfg.box_text_margin.1;
        let bottom = secs.iter().map(|s| s.1.as_ref().map_or(0.0, |t| text_y(s.0) + t.height)).fold((starty + tab_h).max(title.as_ref().map_or(0.0, |t| text_y(starty) + t.height)), f64::max);
        let r = self.close_frame(min_width, bottom);
        let frame_label_y = |label: &Label, y: f64| {
            let top = text_y(y);
            top.min(y.max(top + cfg.box_text_margin.1 / 2.0 - label.baseline))
        };
        let in_frame = |x: f64, _w: f64| x;
        let title_p = title.map(|t| {
            let x = in_frame(r.x + beside / 2.0 + r.w / 2.0 - t.width / 2.0, t.width);
            let y = frame_label_y(&t, r.y);
            Placed { x, y, label: t }
        });
        let sections_p: Vec<SectionLay> = secs
            .into_iter()
            .map(|(y, text)| SectionLay {
                y,
                label: text.map(|t| {
                    let x = in_frame(r.x + (r.w - t.width) / 2.0, t.width);
                    let ly = frame_label_y(&t, y);
                    Placed { x, y: ly, label: t }
                }),
            })
            .collect();
        let tab = Rect { x: r.x, y: r.y, w: tab_w, h: tab_h };
        let tab_label = Placed { x: tab.x + (tab_w - kind.width) / 2.0, y: tab.y + (tab_h - kind.height) / 2.0, label: kind };
        self.frags[index] = Some(FLay { kind: tab_keyword(fragment), rect: r, tab, tab_label, title: title_p, sections: sections_p });
    }

    fn rect(&mut self, color: &str, statements: &[Statement]) {
        let cfg = self.env.cfg;
        self.b.bump(cfg.box_margin.1);
        self.b.open();
        self.b.bump(cfg.box_margin.1);
        let index = self.rects.len();
        self.rects.push(None);
        self.statements(statements);
        let start = self.b.frames.last().and_then(|f| f.starty).unwrap_or(self.b.y);
        let r = self.close_frame(0.0, start);
        self.rects[index] = Some(RLay { color: color.to_string(), rect: r });
    }
}

/// From the top of a participant's box to the centre of its label, and the glyph band under the
/// band model (v12 `svgDraw.js` rows, `actorBands.ts`).
fn labels_of(cfg: &Cfg, c: &Col) -> (f64, Option<f64>, Option<GlyphBand>, f64) {
    let neo = cfg.glyph_band > 0.0;
    if c.kind == "collections" {
        let inset = if neo { STACK_OFFSET } else { 0.0 };
        return (STACK_OFFSET + (c.height - inset) / 2.0, None, None, inset);
    }
    if !neo {
        let row = if c.kind == "actor" { FIGURE_LABEL_HEIGHT } else { c.height };
        return (lookup(&SYMBOL_LABEL_TOP, &c.kind).unwrap_or(0.0) + row / 2.0, None, None, 0.0);
    }
    if !matches!(c.kind.as_str(), "actor" | "boundary" | "control" | "entity" | "database") {
        return (c.height / 2.0, None, None, 0.0);
    }
    let text = c.label.height;
    let band = GlyphBand { height: cfg.glyph_band, top: c.height - LABEL_LIFELINE_GAP - text - GLYPH_LABEL_GAP, bottom: LABEL_LIFELINE_GAP + cfg.glyph_band };
    (c.height - LABEL_LIFELINE_GAP - text / 2.0, Some(band.bottom + GLYPH_LABEL_GAP + text / 2.0), Some(band), 0.0)
}

pub fn layout(doc: &Document, cfg: &Cfg, tm: &Tms) -> Layout {
    let cols = measure_columns(doc, cfg, tm);
    let ids: HashMap<&str, usize> = doc.participants.iter().enumerate().map(|(i, p)| (p.id.as_str(), i)).collect();
    let mut env = Env { cfg, tm, cols, ids, numbers: sequence_numbers(doc, cfg) };
    actor_margins(doc, &mut env);
    let sizes = box_sizes(doc, &env);

    let mut b = Bounds::new((cfg.box_margin.0, cfg.box_margin.1));
    let shown = shown_boxes(doc, &env);
    if !shown.is_empty() {
        b.bump(cfg.box_margin.1);
        if shown.iter().any(|&i| !doc.boxes[i].label.is_empty()) {
            b.bump(sizes.label_height);
        }
    }
    let boxes = place_columns(doc, &mut env, &sizes, &mut b);
    let row_height = env.cols.first().map_or(cfg.height, |c| c.height);
    // the first row holds the label of every participant drawn in it
    let in_row = env.cols.iter().filter(|c| c.visible && !c.created).map(|c| labels_of(cfg, c).0 + c.label.height / 2.0).fold(row_height, f64::max);
    b.bump(in_row);

    // first pass
    let mut xp = XPass { env: &env, msgs: Vec::new(), notes: Vec::new(), reach: Vec::new(), open: Vec::new(), stack: Vec::new() };
    xp.visit(&doc.statements);
    let (msgs_x, notes_x, reach) = (xp.msgs, xp.notes, xp.reach);

    let mut created_by = HashMap::new();
    let mut destroyed_by = HashMap::new();
    for (i, p) in doc.participants.iter().enumerate() {
        if let Some(m) = p.created_by {
            created_by.insert(m, i);
        }
        if let Some(m) = p.destroyed_by {
            destroyed_by.insert(m, i);
        }
    }
    let mut rows = Rows { env: &mut env, msgs_x, notes_x, reach, b, messages: Vec::new(), notes: Vec::new(), acts: Vec::new(), bar_starts: Vec::new(), started: 0, frags: Vec::new(), rects: Vec::new(), open: Vec::new(), mi: 0, ni: 0, fi: 0, created_by, destroyed_by };
    rows.statements(&doc.statements);
    let Rows { mut b, messages, notes, acts, frags, rects, .. } = rows;

    // the bottom row: mirrored boxes, or where they would be; below the tail of any activation
    let footer = acts.iter().map(|a| a.y + a.h).fold(b.y + 2.0 * cfg.box_margin.1, f64::max);
    if cfg.mirror_actors {
        b.bump(footer - b.y);
        b.bump(row_height + cfg.box_margin.1);
    }
    let mut parts = Vec::with_capacity(env.cols.len());
    for c in env.cols.iter().filter(|c| c.visible) {
        let destroyed = c.stopy.is_some();
        let stopy = c.stopy.unwrap_or(footer);
        let mut y2 = footer;
        if cfg.mirror_actors {
            y2 = stopy;
        } else if destroyed {
            y2 = stopy + c.height / 2.0;
        }
        let (label_y, bottom_label_y, band, inset) = labels_of(cfg, c);
        parts.push(PLay {
            kind: c.kind.clone(),
            label: c.label.clone(),
            x: c.x,
            width: c.width,
            height: c.height,
            label_y,
            bottom_label_y,
            band,
            stack_inset: inset,
            top: c.top,
            bottom: cfg.mirror_actors.then_some(stopy),
            lifeline: (c.x + c.width / 2.0, c.top + lifeline_offset(cfg, c), y2),
            index: c.idx,
        });
    }
    // boxes
    let mut box_lays = Vec::new();
    for g in &boxes {
        let height = b.y;
        b.insert(g.x, 0.0, g.x + g.width, height);
        let pad = 2.0 * cfg.box_margin.0;
        let y = -cfg.box_margin.1 / 2.0;
        let text = sizes.labels[g.index].clone();
        let label_y = cfg.box_text_margin.1 + sizes.label_height / 2.0;
        let label = text.filter(|t| !t.lines.is_empty()).map(|t| Placed { x: g.x + (g.width - t.width) / 2.0, y: label_y - t.height / 2.0, label: t });
        box_lays.push(BLay { rect: Rect { x: g.x - pad, y, w: g.width + 2.0 * pad, h: height + cfg.box_margin.1 - y }, color: doc.boxes[g.index].color.clone(), label });
    }
    if !shown.is_empty() {
        b.bump(cfg.box_margin.1);
    }

    // the title, centred in a band above the drawing
    let mut band = 0.0;
    let mut title = None;
    if let Some(t) = doc.title.as_deref().filter(|t| !t.is_empty()) {
        let text = tm.title.label(t, f64::INFINITY, false, None);
        let sx = b.data.startx.unwrap_or(0.0);
        let ex = b.data.stopx.unwrap_or(0.0);
        let top = b.data.starty.unwrap_or(0.0) - cfg.diagram_margin_y - TITLE_BAND;
        title = Some(Placed { x: sx + (ex - sx - text.width) / 2.0, y: top + (TITLE_BAND - text.height) / 2.0, label: text });
        band = TITLE_BAND;
    }
    // v12's viewBox
    let sx = b.data.startx.unwrap_or(0.0);
    let ex = b.data.stopx.unwrap_or(0.0);
    let sy = b.data.starty.unwrap_or(0.0);
    let ey = b.data.stopy.unwrap_or(0.0);
    let mut height = ey - sy + 2.0 * cfg.diagram_margin_y + band;
    if cfg.mirror_actors {
        height += cfg.bottom_margin_adj - cfg.box_margin.1;
    }
    if !doc.participants.is_empty() {
        height += cfg.footer_padding;
    }
    let view = Rect { x: sx - cfg.diagram_margin_x, y: sy - cfg.diagram_margin_y - band, w: ex - sx + 2.0 * cfg.diagram_margin_x, h: height };
    let frags: Vec<FLay> = frags.into_iter().flatten().collect();
    let rects: Vec<RLay> = rects.into_iter().flatten().collect();
    let mut lay = Layout { parts, boxes: box_lays, msgs: messages, acts, notes, frags, rects, title, bounds: view };
    enclose(&mut lay);
    lay
}

/// the view box grown to hold every rectangle of the layout
fn enclose(l: &mut Layout) {
    let b = l.bounds;
    let (mut x1, mut y1, mut x2, mut y2) = (b.x, b.y, b.x + b.w, b.y + b.h);
    let mut add = |x: f64, y: f64, w: f64, h: f64| {
        x1 = x1.min(x);
        y1 = y1.min(y);
        x2 = x2.max(x + w);
        y2 = y2.max(y + h);
    };
    for p in &l.parts {
        add(p.x, p.top, p.width, p.lifeline.1 - p.top);
        let lbl = |top: f64, at: f64| (p.x, top + at - p.label.height / 2.0, p.width, p.label.height);
        let r = lbl(p.top, p.label_y);
        add(r.0, r.1, r.2, r.3);
        if let Some(bot) = p.bottom {
            add(p.x, bot, p.width, p.height);
            let r = lbl(bot, p.bottom_label_y.unwrap_or(p.label_y));
            add(r.0, r.1, r.2, r.3);
        }
        add(p.lifeline.0, p.lifeline.1, 0.0, p.lifeline.2 - p.lifeline.1);
    }
    for m in &l.msgs {
        if let Some(lb) = &m.label {
            add(lb.x, lb.y, lb.w(), lb.h());
        }
        let lo = m.start_x.min(m.stop_x);
        let hi = m.start_x.max(m.stop_x).max(m.self_loop.map_or(m.stop_x, |s| s.0));
        add(lo, m.y, hi - lo, m.self_loop.map_or(m.y, |s| s.1) - m.y);
    }
    for r in l.boxes.iter().map(|b| b.rect).chain(l.notes.iter().map(|n| n.rect)).chain(l.frags.iter().map(|f| f.rect)).chain(l.rects.iter().map(|r| r.rect)) {
        add(r.x, r.y, r.w, r.h);
    }
    for a in &l.acts {
        add(a.x, a.y, a.w, a.h);
    }
    for f in &l.frags {
        if let Some(t) = &f.title {
            add(t.x, t.y, t.w(), t.h());
        }
    }
    if let Some(t) = &l.title {
        add(t.x, t.y, t.w(), t.h());
    }
    l.bounds = Rect { x: x1, y: y1, w: x2 - x1, h: y2 - y1 };
}
