//! ZenUML diagrams end to end: Mermaid text -> model -> columns and rows -> SVG.
//!
//! A port of Mermaid 13's own ZenUML layout and renderer (`diagram-zenuml`): participants in a row
//! across the top, a lifeline under each, messages as arrows between lifelines with activation
//! bars for the calls that are open, nested calls stacked on their caller's bar, replies dashed,
//! `new` drawing the created participant mid-diagram, fragments (`alt`, `loop`, `opt`, `par`,
//! `try`, `critical`, `section`) as labelled frames, `ref` boxes, `== dividers ==`, comments as
//! notes and `group`s as containers. Lengths are the px profile of Mermaid's metrics table.

use std::collections::HashMap;
use std::fmt::Write;

use super::model::{Document, IMPLICIT_STARTER, PKind, Participant, Stmt};
use super::parse_unlimited;
use crate::look::{self, Look};
use crate::text::Metrics;

const ACTOR_MARGIN: f32 = 50.0;
const PARTICIPANT_MIN_W: f32 = 110.0;
const PARTICIPANT_MIN_H: f32 = 44.0;
const PARTICIPANT_PAD_X: f32 = 18.0;
const PARTICIPANT_PAD_Y: f32 = 10.0;
const PARTICIPANT_LINE_GAP: f32 = 4.0;
const STARTER_W: f32 = 40.0;
const STARTER_R: f32 = 10.0;
const GLYPH_BAND: f32 = 44.0;
const GLYPH_LABEL_GAP: f32 = 6.0;
const ACTOR_RADIUS: f32 = 6.0;
const GROUP_PAD_X: f32 = 16.0;
const GROUP_PAD_TOP: f32 = 12.0;
const GROUP_PAD_BOTTOM: f32 = 16.0;
const GROUP_LABEL_GAP: f32 = 8.0;
const FIRST_ROW_GAP: f32 = 30.0;
const MESSAGE_ROW_GAP: f32 = 26.0;
const MESSAGE_LABEL_GAP: f32 = 8.0;
const MESSAGE_LABEL_PAD_X: f32 = 20.0;
const SELF_LOOP_REACH: f32 = 44.0;
const SELF_LOOP_DROP: f32 = 24.0;
const SELF_LOOP_AFTER_GAP: f32 = 14.0;
const ACT_W: f32 = 12.0;
const ACT_STEP_X: f32 = 5.0;
const ACT_MIN_H: f32 = 24.0;
const ACT_PAD_BOTTOM: f32 = 12.0;
const COMMENT_PAD_X: f32 = 12.0;
const COMMENT_PAD_Y: f32 = 8.0;
const COMMENT_GAP_Y: f32 = 14.0;
const COMMENT_MAX_W: f32 = 260.0;
const FRAG_PAD_X: f32 = 18.0;
const FRAG_PAD_TOP: f32 = 10.0;
const FRAG_PAD_BOTTOM: f32 = 14.0;
const FRAG_NEST_X: f32 = 12.0;
const FRAG_TAB_PAD_X: f32 = 10.0;
const FRAG_TAB_H: f32 = 22.0;
const FRAG_GUARD_GAP_X: f32 = 10.0;
const FRAG_SECTION_GAP_Y: f32 = 12.0;
const FRAG_SECTION_HEADER_H: f32 = 22.0;
const FRAG_AFTER_GAP: f32 = 14.0;
const REF_H: f32 = 54.0;
const REF_PAD_X: f32 = 16.0;
const REF_GAP_Y: f32 = 16.0;
const DIV_PAD_X: f32 = 14.0;
const DIV_PAD_Y: f32 = 6.0;
const DIV_GAP_Y: f32 = 18.0;
const TITLE_GAP_Y: f32 = 18.0;
const MARGIN_X: f32 = 36.0;
const MARGIN_Y: f32 = 24.0;
const FOOTER_GAP_Y: f32 = 28.0;
const NUMBER_R: f32 = 9.0;
const NUMBER_OFFSET_X: f32 = 14.0;
const ARROW_GAP: f32 = 2.0;
const EMPTY_W: f32 = 200.0;
const EMPTY_H: f32 = 80.0;

const FONT: f32 = 14.0;
const SMALL: f32 = 12.0;
const TITLE: f32 = 18.0;
const BOLD: f32 = 1.05;
/// the height of a line of text, per px of font size (Arimo)
const LH: f32 = 1.15;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

#[derive(Clone, Copy, PartialEq)]
enum Font {
    Main,
    Small,
    Bold,
    Title,
}

impl Font {
    fn size(self) -> f32 {
        match self {
            Font::Main | Font::Bold => FONT,
            Font::Small => SMALL,
            Font::Title => TITLE,
        }
    }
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
            *a = m.width((i as u8 as char).encode_utf8(&mut b), 1.0);
        }
        Tm { asc, m }
    }

    fn w(&self, s: &str, font: Font) -> f32 {
        let mut t = 0.0;
        for c in s.chars() {
            if (c as u32) < 128 {
                t += self.asc[c as usize];
            } else {
                let mut b = [0u8; 4];
                t += self.m.width(c.encode_utf8(&mut b), 1.0);
            }
        }
        t * font.size() * if font == Font::Bold || font == Font::Title { BOLD } else { 1.0 }
    }
}

/// a measured label: its lines, the widest, and the height
#[derive(Clone, Default)]
struct Label {
    lines: Vec<String>,
    w: f32,
    h: f32,
    lh: f32,
}

fn label(tm: &Tm, text: &str, font: Font, max: f32) -> Label {
    let plain = crate::flow::plain_label(text, crate::flowchart::LabelType::Text);
    let mut lines: Vec<String> = Vec::new();
    for part in plain.split('\n') {
        if tm.w(part, font) <= max {
            lines.push(part.to_string());
            continue;
        }
        let mut line = String::new();
        for word in part.split(' ') {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && tm.w(&cand, font) > max {
                lines.push(std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = cand;
            }
        }
        lines.push(line);
    }
    let lh = font.size() * LH;
    let w = lines.iter().map(|l| tm.w(l, font)).fold(0.0, f32::max);
    Label { h: lh * lines.len() as f32, lines, w, lh }
}

struct Col {
    id: String,
    kind: &'static str,
    implicit: bool,
    color: Option<String>,
    group_id: Option<String>,
    created_by: Option<String>,
    label: Label,
    stereo: Option<Label>,
    badge: Option<Label>,
    width: f32,
    height: f32,
    x: f32,
    cx: f32,
}

const GLYPH_KINDS: [&str; 6] = ["actor", "boundary", "control", "entity", "database", "starter"];

fn kind_name(k: PKind) -> &'static str {
    match k {
        PKind::Std(s) => s,
        _ => "participant",
    }
}

fn measure_participant(p: &Participant, tm: &Tm) -> Col {
    let kind = kind_name(p.kind);
    let label = label(tm, &p.label, Font::Bold, f32::INFINITY);
    let stereo = p.stereotype.as_ref().filter(|s| !s.is_empty()).map(|s| self::label(tm, &format!("\u{ab}{s}\u{bb}"), Font::Small, f32::INFINITY));
    let badge_text = if kind == "cloud" {
        Some(format!("@{}", p.annotator.as_deref().unwrap_or("Cloud")))
    } else if p.annotator.is_some() && kind == "participant" {
        p.annotator.as_ref().map(|a| format!("@{a}"))
    } else {
        None
    };
    let badge = badge_text.map(|t| self::label(tm, &t, Font::Small, f32::INFINITY));
    let boxes: Vec<&Label> = [Some(&label), stereo.as_ref(), badge.as_ref()].into_iter().flatten().collect();
    let max_w = boxes.iter().map(|b| b.w).fold(0.0, f32::max);
    let stack_h = boxes.iter().map(|b| b.h).sum::<f32>() + (boxes.len() as f32 - 1.0) * PARTICIPANT_LINE_GAP;
    let explicit = p.width.map_or(0.0, |w| w.0 as f32);
    let width = PARTICIPANT_MIN_W.max(max_w + 2.0 * PARTICIPANT_PAD_X).max(explicit);
    let height = if GLYPH_KINDS.contains(&kind) { PARTICIPANT_MIN_H.max(GLYPH_BAND + GLYPH_LABEL_GAP + stack_h + PARTICIPANT_PAD_Y) } else { PARTICIPANT_MIN_H.max(stack_h + 2.0 * PARTICIPANT_PAD_Y) };
    Col { id: p.id.clone(), kind, implicit: false, color: p.color.clone(), group_id: p.group_id.clone(), created_by: p.created_by.clone(), label, stereo, badge, width, height, x: 0.0, cx: 0.0 }
}

struct GroupM {
    label: Option<Label>,
    color: Option<String>,
    participants: Vec<String>,
}

struct Demand {
    from: usize,
    to: usize,
    w: f32,
}

fn call_label(method: &str, args: &Option<String>) -> String {
    format!("{method}({})", args.as_deref().unwrap_or(""))
}

fn assignee_label(assignee: &str, ty: &Option<String>) -> String {
    match ty {
        Some(t) if !t.is_empty() => format!("{t} {assignee}"),
        _ => assignee.to_string(),
    }
}

fn collect_demands(stmts: &[Stmt], tm: &Tm, index: &HashMap<&str, usize>, out: &mut Vec<Demand>) {
    for s in stmts {
        match s {
            Stmt::Sync { from, to, method, args, assignee, assignee_type, statements, .. } => {
                push_demand(out, index, from, to, tm.w(&call_label(method, args), Font::Main));
                collect_demands(statements, tm, index, out);
                if let Some(a) = assignee {
                    if !statements.iter().any(|s| matches!(s, Stmt::Return { .. })) {
                        push_demand(out, index, to, from, tm.w(&assignee_label(a, assignee_type), Font::Main));
                    }
                }
            }
            Stmt::Create { from, to, args, assignee, assignee_type, statements, .. } => {
                push_demand(out, index, from, to, tm.w(&format!("new {to}({})", args.as_deref().unwrap_or("")), Font::Main));
                collect_demands(statements, tm, index, out);
                if let Some(a) = assignee {
                    if !statements.iter().any(|s| matches!(s, Stmt::Return { .. })) {
                        push_demand(out, index, to, from, tm.w(&assignee_label(a, assignee_type), Font::Main));
                    }
                }
            }
            Stmt::Async { from, to, label, .. } | Stmt::Return { from, to, label, .. } => push_demand(out, index, from, to, tm.w(label, Font::Main)),
            Stmt::Fragment { sections, .. } => {
                for sec in sections {
                    collect_demands(&sec.statements, tm, index, out);
                }
            }
            _ => {}
        }
    }
}

fn push_demand(out: &mut Vec<Demand>, index: &HashMap<&str, usize>, from: &str, to: &str, w: f32) {
    if let (Some(&f), Some(&t)) = (index.get(from), index.get(to)) {
        out.push(Demand { from: f, to: t, w });
    }
}

struct Columns {
    cols: Vec<Col>,
    by_id: HashMap<String, usize>,
    groups: Vec<GroupM>,
    header_h: f32,
    group_header_h: f32,
}

fn layout_columns(doc: &Document, tm: &Tm, show_numbers: bool, actor_margin: f32) -> Columns {
    let mut cols: Vec<Col> = Vec::new();
    if doc.has_implicit_starter {
        cols.push(Col { id: IMPLICIT_STARTER.into(), kind: "starter", implicit: true, color: None, group_id: None, created_by: None, label: label(tm, "", Font::Main, f32::INFINITY), stereo: None, badge: None, width: STARTER_W, height: PARTICIPANT_MIN_H.max(STARTER_R * 2.0 + PARTICIPANT_PAD_Y * 2.0), x: 0.0, cx: 0.0 });
    }
    for p in &doc.participants {
        cols.push(measure_participant(p, tm));
    }
    let by_id: HashMap<String, usize> = cols.iter().enumerate().map(|(i, c)| (c.id.clone(), i)).collect();
    let groups: Vec<GroupM> = doc.groups.iter().map(|g| GroupM { label: g.label.as_ref().map(|l| label(tm, l, Font::Bold, f32::INFINITY)), color: g.color.clone(), participants: g.participants.clone() }).collect();
    // gaps between neighbours
    let mut gaps: Vec<f32> = Vec::with_capacity(cols.len().saturating_sub(1));
    for i in 0..cols.len().saturating_sub(1) {
        let (l, r) = (&cols[i], &cols[i + 1]);
        let mut gap = actor_margin;
        if l.group_id != r.group_id {
            gap += if l.group_id.is_some() { GROUP_PAD_X } else { 0.0 } + if r.group_id.is_some() { GROUP_PAD_X } else { 0.0 };
        }
        gaps.push(gap);
    }
    let index: HashMap<&str, usize> = cols.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect();
    let mut demands = Vec::new();
    collect_demands(&doc.statements, tm, &index, &mut demands);
    let num_extra = if show_numbers { NUMBER_R * 2.0 + NUMBER_OFFSET_X } else { 0.0 };
    for d in &demands {
        if d.from == d.to {
            if d.from >= gaps.len() {
                continue;
            }
            let need = SELF_LOOP_REACH.max(d.w) + MESSAGE_LABEL_PAD_X;
            let current = cols[d.from].width / 2.0 + gaps[d.from] + cols[d.from + 1].width / 2.0;
            if current < need {
                gaps[d.from] += need - current;
            }
            continue;
        }
        let (lo, hi) = (d.from.min(d.to), d.from.max(d.to));
        let needed = d.w + MESSAGE_LABEL_PAD_X + num_extra;
        let mut span = cols[lo].width / 2.0 + cols[hi].width / 2.0;
        span += gaps[lo..hi].iter().sum::<f32>();
        span += cols[lo + 1..hi].iter().map(|c| c.width).sum::<f32>();
        if span < needed {
            let share = (needed - span) / (hi - lo) as f32;
            for g in &mut gaps[lo..hi] {
                *g += share;
            }
        }
    }
    // groups wide enough for their labels
    for g in &groups {
        let Some(l) = &g.label else { continue };
        let idx: Vec<usize> = g.participants.iter().filter_map(|id| by_id.get(id).copied()).collect();
        let (Some(&lo), Some(&hi)) = (idx.iter().min(), idx.iter().max()) else { continue };
        let mut span = cols[lo].width;
        for i in lo..hi {
            span += gaps[i] + cols[i + 1].width;
        }
        let needed = l.w + 2.0 * GROUP_PAD_X;
        if span >= needed {
            continue;
        }
        let deficit = needed - span;
        if lo == hi {
            cols[lo].width += deficit;
        } else {
            let share = deficit / (hi - lo) as f32;
            for g in &mut gaps[lo..hi] {
                *g += share;
            }
        }
    }
    let mut cursor = 0.0;
    for (i, c) in cols.iter_mut().enumerate() {
        c.x = cursor;
        c.cx = cursor + c.width / 2.0;
        cursor += c.width + gaps.get(i).copied().unwrap_or(0.0);
    }
    let top: Vec<usize> = (0..cols.len()).filter(|&i| cols[i].created_by.is_none()).collect();
    let source: Vec<usize> = if top.is_empty() { (0..cols.len()).collect() } else { top.clone() };
    let header_h = source.iter().map(|&i| cols[i].height).fold(0.0, f32::max);
    for &i in &top {
        cols[i].height = header_h;
    }
    let max_label_h = groups.iter().map(|g| g.label.as_ref().map_or(0.0, |l| l.h)).fold(0.0, f32::max);
    let group_header_h = if groups.is_empty() { 0.0 } else { GROUP_PAD_TOP + if max_label_h > 0.0 { max_label_h + GROUP_LABEL_GAP } else { 0.0 } };
    Columns { cols, by_id, groups, header_h, group_header_h }
}

#[derive(Clone, Copy)]
struct R {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

struct Msg {
    kind: &'static str,
    from_x: f32,
    to_x: f32,
    y: f32,
    self_loop: Option<(f32, f32)>,
    label: Label,
    label_x: f32,
    label_y: f32,
    dashed: bool,
    filled: bool,
    seq: Option<usize>,
}

struct Act {
    depth: usize,
    rect: R,
}

struct Note {
    rect: R,
    label: Label,
}

struct SecL {
    y: f32,
    label: Option<Label>,
    label_x: f32,
    label_y: f32,
}

struct Frag {
    rect: R,
    tab: R,
    tab_label: Label,
    tab_name: &'static str,
    guard: Option<(Label, f32, f32)>,
    sections: Vec<SecL>,
}

struct RefL {
    rect: R,
    tab: R,
    tab_label: Label,
    label: Label,
}

struct Div {
    y: f32,
    x1: f32,
    x2: f32,
    rect: R,
    label: Label,
}

struct OpenAct {
    participant: usize,
    depth: usize,
    x: f32,
    start_y: f32,
}

struct Frame {
    min_x: f32,
    max_x: f32,
    has: bool,
}

struct Walker<'a> {
    cols: &'a Columns,
    tm: &'a Tm<'a>,
    show_numbers: bool,
    msgs: Vec<Msg>,
    acts: Vec<Act>,
    notes: Vec<Note>,
    frags: Vec<Frag>,
    refs: Vec<RefL>,
    divs: Vec<Div>,
    created_y: HashMap<usize, f32>,
    y: f32,
    seq: usize,
    stacks: HashMap<usize, Vec<OpenAct>>,
    frames: Vec<Frame>,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
}

fn guard_label(kind: &str, label: Option<&str>, first: bool) -> Option<String> {
    if first {
        return label.filter(|l| !l.is_empty()).map(|l| format!("[{l}]"));
    }
    Some(match label.filter(|l| !l.is_empty()) {
        Some(l) => format!("[{kind} {l}]"),
        None => format!("[{kind}]"),
    })
}

struct MsgSpec<'s> {
    kind: &'static str,
    from: usize,
    to: usize,
    label: &'s str,
    dashed: bool,
    filled: bool,
    to_box_edge: bool,
    implicit_return: bool,
}

impl<'a> Walker<'a> {
    fn walk(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            let comment = match s {
                Stmt::Sync { comment, .. } | Stmt::Async { comment, .. } | Stmt::Create { comment, .. } | Stmt::Return { comment, .. } | Stmt::Fragment { comment, .. } | Stmt::Ref { comment, .. } | Stmt::Divider { comment, .. } => comment,
            };
            if let Some(c) = comment.as_deref().filter(|c| !c.is_empty()) {
                self.place_comment(s, c);
            }
            match s {
                Stmt::Sync { from, to, method, args, assignee, assignee_type, statements, .. } => self.place_call(false, from, to, &call_label(method, args), assignee.as_deref(), assignee_type, statements),
                Stmt::Create { from, to, args, assignee, assignee_type, statements, ast, .. } => self.place_create(from, to, args, assignee.as_deref(), assignee_type, statements, ast),
                Stmt::Async { from, to, label, .. } => {
                    if let (Some(&f), Some(&t)) = (self.cols.by_id.get(from), self.cols.by_id.get(to)) {
                        self.emit(MsgSpec { kind: "async", from: f, to: t, label, dashed: false, filled: false, to_box_edge: false, implicit_return: false });
                    }
                }
                Stmt::Return { from, to, label, .. } => {
                    if let (Some(&f), Some(&t)) = (self.cols.by_id.get(from), self.cols.by_id.get(to)) {
                        self.emit(MsgSpec { kind: "return", from: f, to: t, label, dashed: true, filled: false, to_box_edge: false, implicit_return: false });
                    }
                }
                Stmt::Fragment { fragment, label, sections, .. } => self.place_fragment(fragment, label.as_deref(), sections),
                Stmt::Ref { participants, label, .. } => self.place_ref(participants, label),
                Stmt::Divider { label, .. } => self.place_divider(label),
            }
        }
    }

    fn expand(&mut self, x1: f32, x2: f32) {
        let (lo, hi) = (x1.min(x2), x1.max(x2));
        for f in &mut self.frames {
            f.min_x = f.min_x.min(lo);
            f.max_x = f.max_x.max(hi);
            f.has = true;
        }
    }

    fn anchor(&self, p: usize, side: Option<Side>) -> f32 {
        let col = &self.cols.cols[p];
        match self.stacks.get(&p).and_then(|s| s.last()) {
            None => col.cx,
            Some(top) => match side {
                Some(Side::Left) => top.x,
                Some(Side::Right) => top.x + ACT_W,
                None => top.x + ACT_W / 2.0,
            },
        }
    }

    fn push_act(&mut self, p: usize, start_y: f32) -> Option<usize> {
        let col = &self.cols.cols[p];
        let stack = self.stacks.entry(p).or_default();
        let depth = stack.len();
        let x = col.cx - ACT_W / 2.0 + depth as f32 * ACT_STEP_X;
        stack.push(OpenAct { participant: p, depth, x, start_y });
        self.expand(x, x + ACT_W);
        Some(p)
    }

    fn pop_act(&mut self, bar: Option<usize>, end_y: f32) {
        let Some(p) = bar else { return };
        let Some(open) = self.stacks.get_mut(&p).and_then(|s| s.pop()) else { return };
        let h = ACT_MIN_H.max(end_y - open.start_y);
        let rect = R { x: open.x, y: open.start_y, w: ACT_W, h };
        self.acts.push(Act { depth: open.depth, rect });
        let _ = open.participant;
        self.expand(rect.x, rect.x + rect.w);
    }

    fn place_comment(&mut self, s: &Stmt, text: &str) {
        let l = label(self.tm, text, Font::Small, COMMENT_MAX_W);
        let w = l.w + 2.0 * COMMENT_PAD_X;
        let h = l.h + 2.0 * COMMENT_PAD_Y;
        let anchor = match s {
            Stmt::Ref { participants, .. } => participants.first().and_then(|p| self.cols.by_id.get(p)).copied().or(if self.cols.cols.is_empty() { None } else { Some(0) }),
            Stmt::Fragment { .. } | Stmt::Divider { .. } => if self.cols.cols.is_empty() { None } else { Some(0) },
            Stmt::Sync { from, to, .. } | Stmt::Async { from, to, .. } | Stmt::Create { from, to, .. } | Stmt::Return { from, to, .. } => self.cols.by_id.get(to).or_else(|| self.cols.by_id.get(from)).copied(),
        };
        let cx = anchor.map_or(w / 2.0, |i| self.cols.cols[i].cx);
        let x = (cx - w / 2.0).max(0.0);
        let rect = R { x, y: self.y, w, h };
        self.expand(rect.x, rect.x + rect.w);
        self.y += h + COMMENT_GAP_Y;
        self.notes.push(Note { rect, label: l });
    }

    fn emit(&mut self, s: MsgSpec) -> usize {
        let l = label(self.tm, s.label, Font::Main, f32::INFINITY);
        let seq = if self.show_numbers && !s.implicit_return {
            self.seq += 1;
            Some(self.seq)
        } else {
            None
        };
        if s.from == s.to {
            let start_x = self.anchor(s.from, Some(Side::Right));
            let msg_y = self.y + l.h + MESSAGE_LABEL_GAP;
            let right = start_x + SELF_LOOP_REACH;
            let bottom = msg_y + SELF_LOOP_DROP;
            let label_x = start_x + (SELF_LOOP_REACH / 2.0).max(l.w / 2.0);
            let label_y = msg_y - MESSAGE_LABEL_GAP - l.h / 2.0;
            self.expand(start_x, right.max(label_x + l.w / 2.0));
            self.y = bottom + SELF_LOOP_AFTER_GAP;
            self.msgs.push(Msg { kind: s.kind, from_x: start_x, to_x: start_x, y: msg_y, self_loop: Some((right, bottom)), label: l, label_x, label_y, dashed: s.dashed, filled: s.filled, seq });
            return self.msgs.len() - 1;
        }
        let ltr = self.cols.cols[s.from].cx <= self.cols.cols[s.to].cx;
        let from_x = self.anchor(s.from, Some(if ltr { Side::Right } else { Side::Left }));
        let to_x = if s.to_box_edge {
            let c = &self.cols.cols[s.to];
            if ltr { c.x } else { c.x + c.width }
        } else {
            self.anchor(s.to, Some(if ltr { Side::Left } else { Side::Right }))
        };
        let msg_y = self.y + l.h + MESSAGE_LABEL_GAP;
        let label_x = (from_x + to_x) / 2.0;
        let label_y = msg_y - MESSAGE_LABEL_GAP - l.h / 2.0;
        let half = l.w / 2.0;
        self.expand(from_x.min(to_x).min(label_x - half), from_x.max(to_x).max(label_x + half));
        self.y = msg_y + MESSAGE_ROW_GAP;
        self.msgs.push(Msg { kind: s.kind, from_x, to_x, y: msg_y, self_loop: None, label: l, label_x, label_y, dashed: s.dashed, filled: s.filled, seq });
        self.msgs.len() - 1
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_call(&mut self, from: usize, to: usize, assignee: Option<&str>, assignee_type: &Option<String>, statements: &[Stmt], bar: Option<usize>, bar_start: f32, always_pad: bool) {
        let has_direct_return = statements.iter().any(|s| matches!(s, Stmt::Return { .. }));
        if let Some(a) = assignee {
            if !has_direct_return {
                let m = self.emit(MsgSpec { kind: "return", from: to, to: from, label: &assignee_label(a, assignee_type), dashed: true, filled: false, to_box_edge: false, implicit_return: true });
                let end = self.msgs[m].self_loop.map_or(self.msgs[m].y, |(_, b)| b);
                self.pop_act(bar, end);
                return;
            }
        }
        if bar.is_none() && !always_pad {
            return;
        }
        let end = (bar_start + ACT_MIN_H).max(self.y - MESSAGE_ROW_GAP / 2.0);
        self.pop_act(bar, end);
        self.y = self.y.max(end + ACT_PAD_BOTTOM);
    }

    #[allow(clippy::too_many_arguments)]
    fn run_body(&mut self, from: usize, to: usize, assignee: Option<&str>, assignee_type: &Option<String>, statements: &[Stmt], bar_start: f32, always: bool) {
        let nested = !statements.is_empty();
        let needs = always || nested || assignee.is_some();
        let bar = if needs { self.push_act(to, bar_start) } else { None };
        if nested {
            self.walk(statements);
        } else if always || bar.is_some() {
            self.y = self.y.max(bar_start + ACT_MIN_H);
        }
        self.finish_call(from, to, assignee, assignee_type, statements, bar, bar_start, always);
    }

    #[allow(clippy::too_many_arguments)]
    fn place_call(&mut self, _create: bool, from: &str, to: &str, text: &str, assignee: Option<&str>, assignee_type: &Option<String>, statements: &[Stmt]) {
        let (Some(&f), Some(&t)) = (self.cols.by_id.get(from), self.cols.by_id.get(to)) else { return };
        let m = self.emit(MsgSpec { kind: "sync", from: f, to: t, label: text, dashed: false, filled: true, to_box_edge: false, implicit_return: false });
        let bar_start = self.msgs[m].self_loop.map_or(self.msgs[m].y, |(_, b)| b);
        self.run_body(f, t, assignee, assignee_type, statements, bar_start, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn place_create(&mut self, from: &str, to: &str, args: &Option<String>, assignee: Option<&str>, assignee_type: &Option<String>, statements: &[Stmt], ast: &str) {
        let (Some(&f), Some(&t)) = (self.cols.by_id.get(from), self.cols.by_id.get(to)) else { return };
        let text = format!("new {to}({})", args.as_deref().unwrap_or(""));
        let to_col = &self.cols.cols[t];
        let bar_start;
        if to_col.created_by.as_deref() == Some(ast) && f != t && !self.created_y.contains_key(&t) {
            let l = label(self.tm, &text, Font::Main, f32::INFINITY);
            let box_top = self.y;
            self.created_y.insert(t, box_top);
            let mid = box_top + to_col.height / 2.0;
            self.y = self.y.max(mid - l.h - MESSAGE_LABEL_GAP);
            let m = self.emit(MsgSpec { kind: "create", from: f, to: t, label: &text, dashed: false, filled: true, to_box_edge: true, implicit_return: false });
            let aligned = self.msgs[m].y - to_col.height / 2.0;
            let final_top = box_top.max(aligned);
            self.created_y.insert(t, final_top);
            let (cx, cw, ch) = (to_col.x, to_col.width, to_col.height);
            self.expand(cx, cx + cw);
            bar_start = final_top + ch;
            self.y = self.y.max(bar_start + MESSAGE_ROW_GAP / 2.0);
        } else {
            let m = self.emit(MsgSpec { kind: "create", from: f, to: t, label: &text, dashed: false, filled: true, to_box_edge: false, implicit_return: false });
            bar_start = self.msgs[m].self_loop.map_or(self.msgs[m].y, |(_, b)| b);
        }
        self.run_body(f, t, assignee, assignee_type, statements, bar_start, false);
    }

    fn measure_tab(&self, text: &str) -> (Label, f32, f32) {
        let l = label(self.tm, text, Font::Bold, f32::INFINITY);
        let w = l.w + 2.0 * FRAG_TAB_PAD_X;
        let h = FRAG_TAB_H.max(l.h + 6.0);
        (l, w, h)
    }

    fn place_fragment(&mut self, fragment: &'static str, label_text: Option<&str>, sections: &[super::model::Section]) {
        let depth = self.frames.len();
        let top = self.y;
        let (tab_label, tab_w, tab_h) = self.measure_tab(fragment);
        let first = sections.first();
        let guard_text = guard_label(first.map_or(fragment, |s| s.kind.as_str()), first.and_then(|s| s.label.as_deref()).or(label_text), true);
        let guard = guard_text.map(|g| label(self.tm, &g, Font::Small, f32::INFINITY));
        let guard_h = guard.as_ref().map_or(0.0, |g| g.h + 6.0);
        self.frames.push(Frame { min_x: f32::INFINITY, max_x: f32::NEG_INFINITY, has: false });
        let header_h = tab_h.max(guard_h);
        self.y = top + header_h + FRAG_PAD_TOP;
        let mut secs: Vec<SecL> = Vec::new();
        let mut sec_labels: Vec<Option<Label>> = Vec::new();
        for (i, sec) in sections.iter().enumerate() {
            if i > 0 {
                let div_y = self.y;
                let text = guard_label(&sec.kind, sec.label.as_deref(), false);
                let l = text.map(|t| label(self.tm, &t, Font::Small, f32::INFINITY));
                self.y = div_y + FRAG_SECTION_HEADER_H.max(l.as_ref().map_or(0.0, |l| l.h) + FRAG_SECTION_GAP_Y);
                secs.push(SecL { y: div_y, label: None, label_x: 0.0, label_y: 0.0 });
                sec_labels.push(l);
            }
            self.walk(&sec.statements);
        }
        let frame = self.frames.pop().unwrap();
        let pad_x = FRAG_PAD_X + depth as f32 * FRAG_NEST_X;
        let (mut x1, mut x2) = if frame.has {
            (frame.min_x - pad_x, frame.max_x + pad_x)
        } else {
            let first = self.cols.cols.first().map_or(0.0, |c| c.x);
            let last = self.cols.cols.last().map_or(PARTICIPANT_MIN_W.max(EMPTY_W), |c| c.x + c.width);
            (first, last)
        };
        let guard_w = guard.as_ref().map_or(0.0, |g| g.w);
        let header_min = tab_w + if guard_w > 0.0 { FRAG_GUARD_GAP_X + guard_w + FRAG_TAB_PAD_X } else { 0.0 } + FRAG_TAB_PAD_X;
        let section_min = sec_labels.iter().map(|l| l.as_ref().map_or(0.0, |l| l.w) + 2.0 * FRAG_TAB_PAD_X).fold(0.0, f32::max);
        let min_w = header_min.max(section_min);
        if x2 - x1 < min_w {
            x2 = x1 + min_w;
        }
        let min_bottom = top + header_h + FRAG_PAD_TOP + FRAG_PAD_BOTTOM;
        let bottom = (self.y + FRAG_PAD_BOTTOM).max(min_bottom);
        let rect = R { x: x1, y: top, w: x2 - x1, h: bottom - top };
        let tab = R { x: x1, y: top, w: tab_w, h: tab_h };
        for (s, l) in secs.iter_mut().zip(sec_labels) {
            if let Some(l) = l {
                s.label_x = x1 + FRAG_TAB_PAD_X + l.w / 2.0;
                s.label_y = s.y + FRAG_SECTION_HEADER_H / 2.0;
                s.label = Some(l);
            }
        }
        let guard = guard.map(|g| {
            let gx = tab.x + tab.w + FRAG_GUARD_GAP_X + g.w / 2.0;
            (g, gx, top + tab.h / 2.0)
        });
        x1 = rect.x;
        self.frags.push(Frag { rect, tab, tab_label, tab_name: fragment, guard, sections: secs });
        self.expand(x1, rect.x + rect.w);
        self.y = bottom + FRAG_AFTER_GAP;
    }

    fn place_ref(&mut self, participants: &[String], text: &str) {
        let targets: Vec<usize> = participants.iter().filter_map(|p| self.cols.by_id.get(p).copied()).collect();
        let span: Vec<usize> = if targets.is_empty() { (0..self.cols.cols.len()).collect() } else { targets };
        let (mut x1, mut x2) = if span.is_empty() {
            (0.0, PARTICIPANT_MIN_W.max(EMPTY_W))
        } else {
            (span.iter().map(|&i| self.cols.cols[i].x).fold(f32::INFINITY, f32::min), span.iter().map(|&i| self.cols.cols[i].x + self.cols.cols[i].width).fold(f32::NEG_INFINITY, f32::max))
        };
        let (tab_label, tab_w, tab_h) = self.measure_tab("ref");
        let l = label(self.tm, text, Font::Main, f32::INFINITY);
        let min_w = (tab_w + REF_PAD_X).max(l.w + 2.0 * REF_PAD_X);
        if x2 - x1 < min_w {
            let extra = (min_w - (x2 - x1)) / 2.0;
            x1 -= extra;
            x2 += extra;
        }
        let height = REF_H.max(tab_h + l.h + REF_GAP_Y);
        let top = self.y;
        let rect = R { x: x1, y: top, w: x2 - x1, h: height };
        let tab = R { x: x1, y: top, w: tab_w, h: tab_h };
        self.expand(rect.x, rect.x + rect.w);
        self.y = top + height + REF_GAP_Y;
        self.refs.push(RefL { rect, tab, tab_label, label: l });
    }

    fn place_divider(&mut self, text: &str) {
        let l = label(self.tm, text, Font::Bold, f32::INFINITY);
        let box_w = l.w + 2.0 * DIV_PAD_X;
        let box_h = l.h + 2.0 * DIV_PAD_Y;
        let base1 = self.cols.cols.first().map_or(0.0, |c| c.x);
        let base2 = self.cols.cols.last().map_or(box_w.max(PARTICIPANT_MIN_W.max(EMPTY_W)), |c| c.x + c.width);
        let cx = (base1 + base2) / 2.0;
        let x1 = base1.min(cx - box_w / 2.0 - DIV_PAD_X);
        let x2 = base2.max(cx + box_w / 2.0 + DIV_PAD_X);
        let top = self.y;
        let rect = R { x: cx - box_w / 2.0, y: top, w: box_w, h: box_h };
        self.expand(x1, x2);
        self.y = top + box_h + DIV_GAP_Y;
        self.divs.push(Div { y: top + box_h / 2.0, x1, x2, rect, label: l });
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

fn text(o: &mut String, l: &Label, cx: f32, cy: f32, size: f32, fill: &str, extra: &str) {
    if l.lines.iter().all(|s| s.is_empty()) {
        return;
    }
    let n = l.lines.len() as f32;
    for (i, line) in l.lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let y = cy - n * l.lh / 2.0 + l.lh * i as f32 + l.lh / 2.0 + size * 0.33;
        let preserve = line.starts_with(' ') || line.ends_with(' ') || line.contains("  ");
        let _ = write!(o, "<text x=\"{cx:.2}\" y=\"{y:.2}\" text-anchor=\"middle\" fill=\"{fill}\" font-size=\"{size}\"{extra}{}>", if preserve { " xml:space=\"preserve\"" } else { "" });
        esc(line, o);
        o.push_str("</text>");
    }
}

fn arrowhead(o: &mut String, filled: bool, tx: f32, ty: f32, angle: f32, color: &str) {
    let (cos, sin) = (angle.cos(), angle.sin());
    let (len, hw) = (9.0, 4.5);
    let (bx1, by1) = (tx - len * cos - hw * sin, ty - len * sin + hw * cos);
    let (bx2, by2) = (tx - len * cos + hw * sin, ty - len * sin - hw * cos);
    if filled {
        let _ = write!(o, "<polygon points=\"{tx:.2},{ty:.2} {bx1:.2},{by1:.2} {bx2:.2},{by2:.2}\" fill=\"{color}\" stroke=\"{color}\" stroke-width=\"1\"/>");
    } else {
        let _ = write!(o, "<polyline points=\"{bx1:.2},{by1:.2} {tx:.2},{ty:.2} {bx2:.2},{by2:.2}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>");
    }
}

/// an author colour (`#hex` or a plain colour word); anything else is dropped
fn author_color(raw: &Option<String>, fallback: &str) -> String {
    match raw.as_deref().map(str::trim) {
        Some(c) if !c.is_empty() && look::parse_color(c).is_some() => look::parse_color(c).unwrap(),
        _ => fallback.to_string(),
    }
}

struct Paint {
    actor_fill: String,
    actor_stroke: String,
    actor_text: String,
    lifeline: String,
    msg: String,
    act_fill: String,
    act_stroke: String,
    frag_fill: String,
    frag_border: String,
    div_fill: String,
    div_border: String,
}

impl Paint {
    fn new(l: &Look) -> Self {
        Paint {
            actor_fill: l.node_fill.clone(),
            actor_stroke: l.node_stroke.clone(),
            actor_text: look::readable(&l.node_text, &l.node_fill, 4.5),
            lifeline: look::readable(&l.node_stroke, &l.bg, 2.0),
            msg: look::readable(&l.line, &l.bg, 4.5),
            act_fill: look::mix(&l.node_stroke, &l.node_fill, 0.25),
            act_stroke: l.node_stroke.clone(),
            frag_fill: l.node_fill.clone(),
            frag_border: look::readable(&l.cluster_stroke, &l.bg, 2.0),
            div_fill: l.cluster_fill.clone(),
            div_border: l.cluster_stroke.clone(),
        }
    }
}

fn config_flag(src: &str, key: &str) -> Option<serde_json::Value> {
    let mut out = None;
    for c in crate::flowchart::configs(src) {
        if let Some(v) = c.get("zenuml").and_then(|j| j.get(key)) {
            out = Some(v.clone());
        }
    }
    out
}

/// parse, lay out and draw a ZenUML diagram. `theme` is a preset name or a theme file (see
/// [`crate::look`]), with the diagram's own `themeVariables` on top; `zenuml.actorMargin`,
/// `zenuml.mirrorActors` and `zenuml.showSequenceNumbers` are read from the front matter's `config`
/// and `init` directives.
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_unlimited(src)?;
    let (mut actor_margin, mut mirror, mut numbers) = (ACTOR_MARGIN, false, false);
    if src.contains("config") || src.contains("init") {
        if let Some(n) = config_flag(src, "actorMargin").and_then(|v| v.as_f64()).filter(|n| (0.0..=1e4).contains(n)) {
            actor_margin = (n as f32).max(16.0);
        }
        mirror = config_flag(src, "mirrorActors").and_then(|v| v.as_bool()) == Some(true);
        numbers = config_flag(src, "showSequenceNumbers").and_then(|v| v.as_bool()) == Some(true);
    }
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics);
    let title = doc.title.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(|t| label(&tm, t, Font::Title, f32::INFINITY));
    let title_band = title.as_ref().map_or(0.0, |t| t.h + TITLE_GAP_Y);
    let cols = layout_columns(&doc, &tm, numbers, actor_margin);
    let group_top = title_band;
    let header_top = group_top + cols.group_header_h;
    let rows_start = header_top + cols.header_h + FIRST_ROW_GAP;
    let mut w = Walker { cols: &cols, tm: &tm, show_numbers: numbers, msgs: vec![], acts: vec![], notes: vec![], frags: vec![], refs: vec![], divs: vec![], created_y: HashMap::new(), y: rows_start, seq: 0, stacks: HashMap::new(), frames: vec![] };
    w.walk(&doc.statements);
    let has_content = !cols.cols.is_empty() || !doc.statements.is_empty();
    let lifeline_bottom = if has_content { w.y.max(header_top + cols.header_h + FOOTER_GAP_Y) } else { EMPTY_H };
    let t1 = t0.elapsed();

    // participants: top, bottom and lifeline ends
    struct P {
        top: f32,
        life_top: f32,
        bottom: f32,
    }
    let ps: Vec<P> = cols.cols.iter().enumerate().map(|(i, c)| {
        let top = w.created_y.get(&i).copied().unwrap_or(header_top);
        let life_top = top + c.height;
        P { top, life_top, bottom: lifeline_bottom.max(life_top) }
    }).collect();
    let max_footer = if mirror { cols.cols.iter().filter(|c| !c.implicit).map(|c| c.height).fold(0.0, f32::max) } else { 0.0 };
    let group_bottom = lifeline_bottom + max_footer + GROUP_PAD_BOTTOM;
    // group rectangles
    struct G {
        rect: R,
        gi: usize,
    }
    let mut groups: Vec<G> = Vec::new();
    for (gi, g) in cols.groups.iter().enumerate() {
        let members: Vec<usize> = g.participants.iter().filter_map(|id| cols.by_id.get(id).copied()).collect();
        if members.is_empty() {
            continue;
        }
        let min_x = members.iter().map(|&i| cols.cols[i].x).fold(f32::INFINITY, f32::min) - GROUP_PAD_X;
        let max_x = members.iter().map(|&i| cols.cols[i].x + cols.cols[i].width).fold(f32::NEG_INFINITY, f32::max) + GROUP_PAD_X;
        groups.push(G { rect: R { x: min_x, y: group_top, w: max_x - min_x, h: group_bottom - group_top }, gi });
    }
    // the extent of everything
    let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    let mut add = |x: f32, y: f32, w: f32, h: f32| {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + w);
        y1 = y1.max(y + h);
    };
    for (c, p) in cols.cols.iter().zip(&ps) {
        add(c.x, p.top, c.width, p.bottom - p.top);
        if mirror && !c.implicit {
            add(c.x, p.bottom, c.width, c.height);
        }
    }
    for g in &groups {
        add(g.rect.x, g.rect.y, g.rect.w, g.rect.h);
    }
    for a in &w.acts {
        add(a.rect.x, a.rect.y, a.rect.w, a.rect.h);
    }
    for n in &w.notes {
        add(n.rect.x, n.rect.y, n.rect.w, n.rect.h);
    }
    for f in &w.frags {
        add(f.rect.x, f.rect.y, f.rect.w, f.rect.h);
        add(f.tab.x, f.tab.y, f.tab.w, f.tab.h);
    }
    for r in &w.refs {
        add(r.rect.x, r.rect.y, r.rect.w, r.rect.h);
    }
    for d in &w.divs {
        add(d.x1, d.rect.y, d.x2 - d.x1, d.rect.h);
    }
    for m in &w.msgs {
        let right = m.from_x.max(m.to_x).max(m.self_loop.map_or(f32::NEG_INFINITY, |s| s.0));
        let left = m.from_x.min(m.to_x);
        let bottom = m.self_loop.map_or(m.y, |s| s.1);
        add(left, m.y, right - left, bottom - m.y);
        add(m.label_x - m.label.w / 2.0, m.label_y - m.label.h / 2.0, m.label.w, m.label.h);
    }
    if !x0.is_finite() || !y0.is_finite() {
        (x0, y0, x1, y1) = (0.0, 0.0, EMPTY_W, EMPTY_H);
    }
    let content_cx = (x0 + x1) / 2.0;
    let (cx_left, cx_right) = (x0, x1);
    let title_at = title.as_ref().map(|t| (t.clone(), content_cx, t.h / 2.0));
    if let Some((t, cx, cy)) = &title_at {
        x0 = x0.min(cx - t.w / 2.0);
        x1 = x1.max(cx + t.w / 2.0);
        y0 = y0.min(cy - t.h / 2.0);
        y1 = y1.max(cy + t.h / 2.0);
    }
    for d in &w.divs {
        x0 = x0.min(cx_left.min(d.x1));
        x1 = x1.max(cx_right.max(d.x2));
    }
    let vx = (x0 - MARGIN_X).floor();
    let vy = (y0 - MARGIN_Y).floor();
    let vw = ((x1 - x0) + 2.0 * MARGIN_X).ceil().max(1.0);
    let vh = ((y1 - y0) + 2.0 * MARGIN_Y).ceil().max(1.0);
    let t2 = t0.elapsed();

    let p = Paint::new(&look);
    let mut o = String::with_capacity(2048 + w.msgs.len() * 700 + cols.cols.len() * 1200);
    let _ = write!(o, "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{vx} {vy} {vw} {vh}\" width=\"{vw}\" height=\"{vh}\" role=\"img\" aria-roledescription=\"zenuml\" font-family=\"{}\" font-size=\"{FONT}\">", look.font);
    if let Some(t) = &doc.acc_title {
        o.push_str("<title>");
        esc(t, &mut o);
        o.push_str("</title>");
    }
    if let Some(d) = &doc.acc_descr {
        o.push_str("<desc>");
        esc(d, &mut o);
        o.push_str("</desc>");
    }
    let _ = write!(o, "<rect x=\"{vx}\" y=\"{vy}\" width=\"{vw}\" height=\"{vh}\" fill=\"{}\"/>", look.bg);
    // groups
    for g in &groups {
        let gm = &cols.groups[g.gi];
        let fill = author_color(&gm.color, &look.cluster_fill);
        let _ = write!(o, "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{ACTOR_RADIUS}\" ry=\"{ACTOR_RADIUS}\" fill=\"{fill}\" fill-opacity=\"0.35\" stroke=\"{}\" stroke-width=\"1.25\"/>", g.rect.x, g.rect.y, g.rect.w, g.rect.h, look.cluster_stroke);
        if let Some(l) = &gm.label {
            text(&mut o, l, g.rect.x + g.rect.w / 2.0, g.rect.y + GROUP_PAD_TOP + l.h / 2.0, FONT, &look::readable(&look.cluster_text, &look.bg, 4.5), " font-weight=\"bold\"");
        }
    }
    // lifelines
    for (c, pp) in cols.cols.iter().zip(&ps) {
        if pp.bottom > pp.life_top {
            let _ = write!(o, "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"{}\" stroke-width=\"1.25\" stroke-dasharray=\"4 4\"/>", c.cx, pp.life_top, c.cx, pp.bottom, p.lifeline);
        }
    }
    for a in &w.acts {
        let _ = write!(o, "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"2\" ry=\"2\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1\"/>", a.rect.x, a.rect.y, a.rect.w, a.rect.h, p.act_fill, p.act_stroke);
        let _ = a.depth;
    }
    let tab = |o: &mut String, r: &R, l: &Label| {
        let cut = 7.0f32.min(r.h).min(r.w / 2.0);
        let _ = write!(o, "<polygon points=\"{:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1\"/>", r.x, r.y, r.x + r.w, r.y, r.x + r.w, r.y + r.h - cut, r.x + r.w - cut, r.y + r.h, r.x, r.y + r.h, p.frag_fill, p.frag_border);
        text(o, l, r.x + r.w / 2.0, r.y + r.h / 2.0, FONT, &p.actor_text, " font-weight=\"bold\"");
    };
    for f in &w.frags {
        let _ = write!(o, "<g class=\"zenuml-fragment zenuml-fragment-{}\"><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"3\" ry=\"3\" fill=\"none\" stroke=\"{}\" stroke-width=\"1.5\"/>", f.tab_name, f.rect.x, f.rect.y, f.rect.w, f.rect.h, p.frag_border);
        tab(&mut o, &f.tab, &f.tab_label);
        if let Some((g, gx, gy)) = &f.guard {
            text(&mut o, g, *gx, *gy, SMALL, &p.actor_text, "");
        }
        for s in &f.sections {
            let _ = write!(o, "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"{}\" stroke-width=\"1\" stroke-dasharray=\"4 3\"/>", f.rect.x, s.y, f.rect.x + f.rect.w, s.y, p.frag_border);
            if let Some(l) = &s.label {
                text(&mut o, l, s.label_x, s.label_y, SMALL, &p.actor_text, "");
            }
        }
        o.push_str("</g>");
    }
    for r in &w.refs {
        let _ = write!(o, "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"3\" ry=\"3\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1.5\"/>", r.rect.x, r.rect.y, r.rect.w, r.rect.h, p.frag_fill, p.frag_border);
        tab(&mut o, &r.tab, &r.tab_label);
        text(&mut o, &r.label, r.rect.x + r.rect.w / 2.0, r.rect.y + r.tab.h + (r.rect.h - r.tab.h) / 2.0, FONT, &p.actor_text, "");
    }
    for d in &w.divs {
        let (dx1, dx2) = (d.x1.min(cx_left), d.x2.max(cx_right));
        let cxm = (dx1 + dx2) / 2.0;
        let _ = write!(o, "<line x1=\"{dx1:.2}\" y1=\"{:.2}\" x2=\"{dx2:.2}\" y2=\"{:.2}\" stroke=\"{}\" stroke-width=\"1.5\"/>", d.y, d.y, p.div_border);
        let _ = write!(o, "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"4\" ry=\"4\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1\"/>", cxm - d.rect.w / 2.0, d.rect.y, d.rect.w, d.rect.h, p.div_fill, p.div_border);
        text(&mut o, &d.label, cxm, d.rect.y + d.rect.h / 2.0, FONT, &p.actor_text, " font-weight=\"bold\"");
    }
    for n in &w.notes {
        let _ = write!(o, "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"3\" ry=\"3\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1\"/>", n.rect.x, n.rect.y, n.rect.w, n.rect.h, look.note_fill, look.note_stroke);
        text(&mut o, &n.label, n.rect.x + n.rect.w / 2.0, n.rect.y + n.rect.h / 2.0, SMALL, &look::readable(&look.note_text, &look.note_fill, 4.5), "");
    }
    // messages
    for m in &w.msgs {
        let _ = write!(o, "<g class=\"zenuml-message zenuml-message-{}\">", m.kind);
        if m.label.lines.iter().any(|l| !l.is_empty()) {
            text(&mut o, &m.label, m.label_x, m.label_y, FONT, &p.msg, "");
        }
        let dash = if m.dashed { " stroke-dasharray=\"4 4\"" } else { "" };
        if let Some((right, bottom)) = m.self_loop {
            let corner = 6.0f32.min((bottom - m.y) / 3.0).min((right - m.from_x) / 3.0);
            let _ = write!(o, "<path d=\"M{:.2},{:.2}L{:.2},{:.2}Q{right:.2},{:.2} {right:.2},{:.2}L{right:.2},{:.2}Q{right:.2},{bottom:.2} {:.2},{bottom:.2}L{:.2},{bottom:.2}\" fill=\"none\" stroke=\"{}\" stroke-width=\"1.5\"{dash}/>", m.from_x, m.y, right - corner, m.y, m.y, m.y + corner, bottom - corner, right - corner, m.to_x, p.msg);
            arrowhead(&mut o, m.filled, m.to_x, bottom, std::f32::consts::PI, &p.msg);
        } else {
            let ltr = m.to_x >= m.from_x;
            let trim = if m.filled { ARROW_GAP } else { 0.0 };
            let stop = if ltr { m.to_x - trim } else { m.to_x + trim };
            let _ = write!(o, "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{stop:.2}\" y2=\"{:.2}\" fill=\"none\" stroke=\"{}\" stroke-width=\"1.5\"{dash}/>", m.from_x, m.y, m.y, p.msg);
            arrowhead(&mut o, m.filled, m.to_x, m.y, if ltr { 0.0 } else { std::f32::consts::PI }, &p.msg);
        }
        if let Some(n) = m.seq {
            let dir = if m.self_loop.is_some() || m.to_x >= m.from_x { 1.0 } else { -1.0 };
            let cx = m.from_x + dir * NUMBER_OFFSET_X;
            let s = n.to_string();
            let _ = write!(o, "<circle cx=\"{cx:.2}\" cy=\"{:.2}\" r=\"{NUMBER_R}\" fill=\"{}\"/><text x=\"{cx:.2}\" y=\"{:.2}\" font-size=\"{}\" font-weight=\"bold\" text-anchor=\"middle\" fill=\"{}\">{s}</text>", m.y, p.msg, m.y + 3.5, if s.len() > 2 { 9 } else { 11 }, look::readable("#ffffff", &p.msg, 4.5));
        }
        o.push_str("</g>");
    }
    // participants
    let draw_participant = |o: &mut String, c: &Col, y: f32| {
        let fill = author_color(&c.color, &p.actor_fill);
        let (x, cxm, wd, ht) = (c.x, c.cx, c.width, c.height);
        let glyph_y = y;
        let box_attrs = format!("fill=\"{fill}\" stroke=\"{}\" stroke-width=\"1.5\"", p.actor_stroke);
        let fig = format!("fill=\"{fill}\" stroke=\"{}\" stroke-width=\"1.75\"", p.actor_stroke);
        let mut label_start = y + (ht - stack_height(c)) / 2.0;
        match c.kind {
            "participant" | "cloud" => {
                let _ = write!(o, "<rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{wd:.2}\" height=\"{ht:.2}\" rx=\"{ACTOR_RADIUS}\" ry=\"{ACTOR_RADIUS}\" {box_attrs}/>");
            }
            "collections" => {
                let h = 12.0f32.max(ht - 5.0);
                let _ = write!(o, "<rect x=\"{:.2}\" y=\"{y:.2}\" width=\"{:.2}\" height=\"{h:.2}\" rx=\"{ACTOR_RADIUS}\" ry=\"{ACTOR_RADIUS}\" {box_attrs}/><rect x=\"{x:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{h:.2}\" rx=\"{ACTOR_RADIUS}\" ry=\"{ACTOR_RADIUS}\" {box_attrs}/>", x + 5.0, wd - 5.0, y + 5.0, wd - 5.0);
                label_start = y + 5.0 + (h - stack_height(c)) / 2.0;
            }
            "queue" => {
                let rx = (wd / 6.0).min(10.0);
                let (l, r, t, b, ry) = (x + rx, x + wd - rx, y, y + ht, ht / 2.0);
                let _ = write!(o, "<path d=\"M{l:.2},{t:.2}A{rx:.2},{ry:.2} 0 0,0 {l:.2},{b:.2}L{r:.2},{b:.2}A{rx:.2},{ry:.2} 0 0,0 {r:.2},{t:.2}Z\" {box_attrs}/><path d=\"M{r:.2},{t:.2}A{rx:.2},{ry:.2} 0 0,0 {r:.2},{b:.2}\" fill=\"none\" stroke=\"{}\" stroke-width=\"1.5\"/>", p.actor_stroke);
            }
            "database" => {
                let band = GLYPH_BAND;
                let cyl_w = 44.0f32.min(wd * 0.5);
                let rx = cyl_w / 2.0;
                let ry = 7.0f32.min(band / 5.0);
                let h = (ry * 3.0).max(band - 4.0);
                let (xl, xr) = (cxm - rx, cxm + rx);
                let (top, bot) = (glyph_y + 2.0 + ry, glyph_y + 2.0 + h - ry);
                let _ = write!(o, "<path d=\"M{xl:.2},{top:.2}A{rx:.2},{ry:.2} 0 0,0 {xr:.2},{top:.2}A{rx:.2},{ry:.2} 0 0,0 {xl:.2},{top:.2}L{xl:.2},{bot:.2}A{rx:.2},{ry:.2} 0 0,0 {xr:.2},{bot:.2}L{xr:.2},{top:.2}\" {box_attrs}/>");
                label_start = y + GLYPH_BAND + GLYPH_LABEL_GAP;
            }
            "actor" => {
                let band = GLYPH_BAND;
                let head_r = 8.0f32.min(band * 0.2);
                let head_cy = y + head_r + 2.0;
                let neck = head_cy + head_r;
                let arm = neck + band * 0.16;
                let hip = neck + band * 0.4;
                let foot = y + band - 2.0;
                let (arm_span, leg_span) = (head_r * 1.8, head_r * 1.4);
                let _ = write!(o, "<g {fig}><circle cx=\"{cxm:.2}\" cy=\"{head_cy:.2}\" r=\"{head_r:.2}\"/><line x1=\"{cxm:.2}\" y1=\"{neck:.2}\" x2=\"{cxm:.2}\" y2=\"{hip:.2}\"/><line x1=\"{:.2}\" y1=\"{arm:.2}\" x2=\"{:.2}\" y2=\"{arm:.2}\"/><line x1=\"{cxm:.2}\" y1=\"{hip:.2}\" x2=\"{:.2}\" y2=\"{foot:.2}\"/><line x1=\"{cxm:.2}\" y1=\"{hip:.2}\" x2=\"{:.2}\" y2=\"{foot:.2}\"/></g>", cxm - arm_span, cxm + arm_span, cxm - leg_span, cxm + leg_span);
                label_start = y + GLYPH_BAND + GLYPH_LABEL_GAP;
            }
            "boundary" => {
                let band = GLYPH_BAND;
                let r = 16.0f32.min((band - 6.0) / 2.0);
                let (cx2, cy) = (cxm + r * 0.35, y + band / 2.0);
                let bar = cx2 - r * 2.1;
                let _ = write!(o, "<g {fig}><line x1=\"{bar:.2}\" y1=\"{:.2}\" x2=\"{bar:.2}\" y2=\"{:.2}\"/><line x1=\"{bar:.2}\" y1=\"{cy:.2}\" x2=\"{:.2}\" y2=\"{cy:.2}\"/><circle cx=\"{cx2:.2}\" cy=\"{cy:.2}\" r=\"{r:.2}\"/></g>", cy - r * 0.75, cy + r * 0.75, cx2 - r);
                label_start = y + GLYPH_BAND + GLYPH_LABEL_GAP;
            }
            "control" => {
                let band = GLYPH_BAND;
                let r = 16.0f32.min((band - 8.0) / 2.0);
                let cy = y + band / 2.0 + 2.0;
                let tip = cy - r;
                let _ = write!(o, "<g {fig}><circle cx=\"{cxm:.2}\" cy=\"{cy:.2}\" r=\"{r:.2}\"/><polyline points=\"{:.2},{:.2} {:.2},{tip:.2} {:.2},{:.2}\" fill=\"none\"/></g>", cxm + 5.0, tip - 5.0, cxm - 2.0, cxm + 5.0, tip + 5.0);
                label_start = y + GLYPH_BAND + GLYPH_LABEL_GAP;
            }
            "entity" => {
                let band = GLYPH_BAND;
                let r = 16.0f32.min((band - 6.0) / 2.0);
                let cy = y + band / 2.0;
                let _ = write!(o, "<g {fig}><circle cx=\"{cxm:.2}\" cy=\"{cy:.2}\" r=\"{r:.2}\"/><line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\"/></g>", cxm - r, cy + r, cxm + r, cy + r);
                label_start = y + GLYPH_BAND + GLYPH_LABEL_GAP;
            }
            _ => {
                // starter
                let cy = if c.implicit { y + ht / 2.0 } else { y + GLYPH_BAND / 2.0 };
                let _ = write!(o, "<circle cx=\"{cxm:.2}\" cy=\"{cy:.2}\" r=\"{STARTER_R}\" fill=\"{}\" stroke=\"{}\"/>", look.line, look.line);
                label_start = y + GLYPH_BAND + GLYPH_LABEL_GAP;
            }
        }
        if c.implicit {
            return;
        }
        let lx = if c.kind == "collections" { x + (wd - 5.0) / 2.0 } else { cxm };
        let mut cy = label_start;
        for (l, small) in [c.badge.as_ref().map(|b| (b, true)), c.stereo.as_ref().map(|b| (b, true)), Some((&c.label, false))].into_iter().flatten().map(|(a, b)| (a, b)) {
            text(o, l, lx, cy + l.h / 2.0, if small { SMALL } else { FONT }, &p.actor_text, if small { "" } else { " font-weight=\"bold\"" });
            cy += l.h + PARTICIPANT_LINE_GAP;
        }
    };
    for (c, pp) in cols.cols.iter().zip(&ps) {
        draw_participant(&mut o, c, pp.top);
        if mirror && !c.implicit {
            draw_participant(&mut o, c, pp.bottom);
        }
    }
    if let Some((t, cx, cy)) = &title_at {
        text(&mut o, t, *cx, *cy, TITLE, &look::readable(&look.text, &look.bg, 4.5), " font-weight=\"bold\"");
    }
    o.push_str("</svg>");
    let t3 = t0.elapsed();
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    let mut notes = vec!["the participant drop shadows of Mermaid's redux themes are not drawn".to_string()];
    if doc.participants.iter().any(|p| p.kind.is_missing()) {
        notes.push("an annotator that is a property of every JS object (such as `@constructor`) is drawn as a plain participant".into());
    }
    Ok(Rendered { svg: o, notes, phases: (ms(t1), ms(t2 - t1), ms(t3 - t2)) })
}

/// the height of a participant's stack of labels
fn stack_height(c: &Col) -> f32 {
    let boxes: Vec<f32> = [c.badge.as_ref(), c.stereo.as_ref(), Some(&c.label)].into_iter().flatten().map(|l| l.h).collect();
    boxes.iter().sum::<f32>() + (boxes.len() as f32 - 1.0) * PARTICIPANT_LINE_GAP
}
