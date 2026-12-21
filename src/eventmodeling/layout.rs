//! The event model layout, a port of Mermaid 13's `layoutEventModel`: lanes stacked top to
//! bottom, boxes placed left to right with a stagger, relations between lanes as one segment (or
//! a detour around the boxes in the way), within a lane along its edge or under its row, and a
//! loop under a box that names itself as its source. All lengths in px, as Mermaid's metrics.

use std::collections::HashMap;

use super::model::Document;
use super::structure::{Structure, structure};

// metrics (Mermaid's `EVENTMODELING_METRICS`)
pub(crate) const LANE_MIN_HEIGHT: f64 = 70.0;
pub(crate) const LANE_PADDING: f64 = 15.0;
pub(crate) const LANE_GAP: f64 = 10.0;
pub(crate) const BOX_PADDING: f64 = 10.0;
const BOX_OVERLAP: f64 = 90.0;
const BOX_MIN_W: f64 = 80.0;
const BOX_MAX_W: f64 = 450.0;
const BOX_MIN_H: f64 = 80.0;
const BOX_MAX_H: f64 = 750.0;
const CONTENT_START_X: f64 = 250.0;
const TEXT_WRAP: f64 = 430.0;
const BOX_TEXT_PADDING: f64 = 10.0;
pub(crate) const LANE_LABEL_X: f64 = 30.0;
pub(crate) const LANE_LABEL_Y: f64 = 30.0;
const HEAD_LENGTH: f64 = 10.0;
const HEAD_WIDTH: f64 = 7.0;
const SELF_LOOP_DEPTH: f64 = 25.0;
const SELF_LOOP_WIDTH: f64 = 20.0;
const SELF_LOOP_INSET: f64 = 10.0;
const UNDER_DROP: f64 = 25.0;
const UNDER_STEP: f64 = 10.0;
const RELATION_GAP: f64 = 5.0;
const DETOUR_CLEARANCE: f64 = 10.0;
const DETOUR_STEP: f64 = 8.0;
const DETOUR_RUN_STEP: f64 = 3.0;
const DETOUR_RUN_MARGIN: f64 = 2.0;
const DETOUR_REACH: f64 = 100.0;

pub(crate) const FONT: f64 = 14.0;
pub(crate) const LANE_FONT: f64 = 12.0;
pub(crate) const LANE_SPACING: f64 = 0.4;
/// Arimo's ascent, descent and line gap over 1000 em
const ASCENT: f64 = 0.905;
const LINE_H: f64 = 1.150;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pt {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// a measured block of text lines
#[derive(Clone, Debug, Default)]
pub(crate) struct Label {
    pub lines: Vec<String>,
    pub indents: Vec<f64>,
    pub widths: Vec<f64>,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug)]
pub(crate) struct LaneL {
    pub index: i32,
    pub label: String,
    pub label_w: f64,
    pub rect: Rect,
}

#[derive(Debug)]
pub(crate) struct BoxL {
    pub frame: usize,
    pub lane: usize,
    pub rect: Rect,
    pub name: Label,
    pub name_at: Pt,
    pub data: Option<Label>,
    pub data_at: Pt,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Route {
    Down,
    Up,
    Along,
    Under,
    SelfLoop,
}

#[derive(Debug)]
pub(crate) struct RelL {
    pub id: String,
    pub route: Route,
    pub points: Vec<Pt>,
    pub head: [Pt; 3],
}

pub(crate) struct Layout {
    pub lanes: Vec<LaneL>,
    pub boxes: Vec<BoxL>,
    pub relations: Vec<RelL>,
    pub bounds: Rect,
}

/// Arimo's regular advances in 1/1000 em for U+0020-U+007E and U+00A0-U+00FF (Mermaid's table)
const ARIMO: &str = "7q7q9vfgfgopij5b9999atg87q997q7qfgfgfgfgfgfgfgfgfgfg7q7qg8g8g8fgs7ijijk2k2ijgzlmk27qdwijfgn5k2lmijlmk2ijgzk2ijq8ijijgz7q7q7qd1fg99fgfgdwfgfg7qfgfg6666dw66n5fgfgfgfg99dw7qfgdwk2dwdwdw9a789ag87q99fgfgfgfg78fg99khaafgg800khfcb4f9999999g0ex999999a5fgn6n6n6gzijijijijijijrsk2ijijijij7q7q7q7qk2k2lmlmlmlmlmg8lmk2k2k2k2ijijgzfgfgfgfgfgfgopdwfgfgfgfg7q7q7q7qfgfgfgfgfgfgfgf9gzfgfgfgfgdwfgdw";

pub(crate) struct Measure {
    table: Vec<u16>,
    other: f64,
}

impl Measure {
    pub fn new() -> Self {
        let b = ARIMO.as_bytes();
        let d = |c: u8| (c as char).to_digit(36).unwrap_or(0) as u16;
        let table: Vec<u16> = b.chunks(2).map(|p| d(p[0]) * 36 + d(p[1])).collect();
        let mut sum = 0.0;
        for c in 0x61..=0x7a {
            sum += table[c - 0x20] as f64;
        }
        Measure { table, other: (sum / 26.0).round() }
    }

    fn units(&self, c: char) -> f64 {
        let cp = c as u32;
        if (0x20..0x7f).contains(&cp) {
            return self.table[(cp - 0x20) as usize] as f64;
        }
        if (0xa0..=0xff).contains(&cp) {
            return self.table[(cp - 0xa0) as usize + 0x7f - 0x20] as f64;
        }
        if cp < 0x20 || (0x7f..0xa0).contains(&cp) || matches!(cp, 0x200b..=0x200f | 0xfe0f | 0x300..=0x36f) {
            return 0.0;
        }
        if wide(cp) { 1000.0 } else { self.other }
    }

    /// the width of regular proportional text at `size` px
    pub fn width(&self, s: &str, size: f64) -> f64 {
        s.chars().map(|c| self.units(c)).sum::<f64>() * size / 1000.0
    }

    fn mono_char(c: char) -> f64 {
        let cp = c as u32;
        if cp < 0x20 || matches!(cp, 0x200b..=0x200f | 0xfe0f | 0x300..=0x36f) { 0.0 } else if wide(cp) { 1200.0 } else { 600.0 }
    }

    pub fn mono_width(&self, s: &str, size: f64) -> f64 {
        s.chars().map(Self::mono_char).sum::<f64>() * size / 1000.0
    }
}

fn wide(cp: u32) -> bool {
    matches!(cp, 0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe6f | 0xff00..=0xff60 | 0xffe0..=0xffe6 | 0x1f300..=0x1faff | 0x20000..=0x3fffd)
}

/// greedy wrap of `text` at `max` px: at spaces, else inside a word (Mermaid breaks a long word
/// where it overflows). `w` measures a string.
fn wrap_lines(text: &str, max: f64, w: &dyn Fn(&str) -> f64) -> Vec<(String, f64)> {
    let trim = |s: &str| s.trim_end_matches([' ', '\u{a0}']).to_string();
    let mut lines: Vec<(String, f64)> = Vec::new();
    let mut cur = String::new();
    for word in split_words(text) {
        let joined = format!("{cur}{word}");
        if cur.is_empty() || w(&trim(&joined)) <= max {
            cur = joined;
        } else {
            let t = trim(&cur);
            let tw = w(&t);
            lines.push((t, tw));
            cur = word.to_string();
        }
        if w(&trim(&cur)) > max {
            // a word wider than the line: break it where it overflows
            let mut rest = std::mem::take(&mut cur);
            loop {
                let mut taken = 0;
                let mut tw = 0.0;
                for (i, ch) in rest.char_indices() {
                    let mut buf = [0u8; 4];
                    let cw = w(ch.encode_utf8(&mut buf));
                    if tw + cw > max && taken > 0 {
                        break;
                    }
                    tw += cw;
                    taken = i + ch.len_utf8();
                }
                if taken >= rest.len() {
                    cur = rest;
                    break;
                }
                lines.push((rest[..taken].to_string(), tw));
                rest = rest[taken..].to_string();
            }
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        let t = trim(&cur);
        let tw = w(&t);
        lines.push((t, tw));
    }
    lines
}

fn split_words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev_space = false;
    for (i, c) in text.char_indices() {
        let sp = c == ' ' || c == '\u{a0}';
        if prev_space && !sp {
            out.push(&text[start..i]);
            start = i;
        }
        prev_space = sp;
    }
    out.push(&text[start..]);
    out
}

fn label_of(lines: Vec<(String, f64)>) -> Label {
    let mut l = Label::default();
    for (s, w) in lines {
        l.width = l.width.max(w);
        l.lines.push(s);
        l.widths.push(w);
        l.indents.push(0.0);
    }
    l.height = l.lines.len() as f64 * FONT * LINE_H;
    l
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}

/// the first `room` px of lines of `l`
fn up_to(mut l: Label, room: f64) -> Label {
    if l.height <= room {
        return l;
    }
    let lh = FONT * LINE_H;
    let n = (room / lh).floor().max(0.0) as usize;
    l.lines.truncate(n);
    l.indents.truncate(n);
    l.widths.truncate(n);
    l.width = l.widths.iter().cloned().fold(0.0, f64::max);
    l.height = n as f64 * lh;
    l
}

struct BoxText {
    name: Label,
    data: Option<Label>,
    gap: f64,
    width: f64,
    height: f64,
}

fn data_label(m: &Measure, text: &str) -> Label {
    let mut l = Label::default();
    for written in text.split('\n') {
        let body = written.trim_start_matches(crate::shared::yaml::is_js_space);
        let lead = &written[..written.len() - body.len()];
        let indent = if lead.is_empty() { 0.0 } else { m.mono_width(lead, FONT).min(TEXT_WRAP / 2.0) };
        if body.is_empty() {
            l.lines.push(String::new());
            l.indents.push(0.0);
            l.widths.push(0.0);
            continue;
        }
        let mono = |s: &str| m.mono_width(s, FONT);
        for (s, w) in wrap_lines(body, TEXT_WRAP - indent, &mono) {
            l.lines.push(s);
            l.indents.push(indent);
            l.widths.push(indent + w);
        }
    }
    l.width = l.widths.iter().cloned().fold(0.0, f64::max);
    l.height = l.lines.len() as f64 * FONT * LINE_H;
    l
}

fn box_text(m: &Measure, name: &str, data: Option<&str>) -> BoxText {
    let room = BOX_MAX_H - 2.0 * BOX_TEXT_PADDING;
    let prop = |s: &str| m.width(s, FONT);
    let full_name = label_of(wrap_lines(name, TEXT_WRAP, &prop));
    let name_l = up_to(full_name.clone(), room);
    let gap = FONT * LINE_H;
    let full_data = data.filter(|d| !d.is_empty()).map(|d| data_label(m, d));
    let fit = full_data.as_ref().map(|d| up_to(d.clone(), room - name_l.height - gap));
    let shown = fit.filter(|d| !d.lines.is_empty());
    let clipped = name_l.lines.len() < full_name.lines.len() || full_data.as_ref().is_some_and(|f| shown.as_ref().map_or(0, |s| s.lines.len()) < f.lines.len());
    let width = name_l.width.max(shown.as_ref().map_or(0.0, |s| s.width));
    let height = if clipped { room } else { name_l.height + shown.as_ref().map_or(0.0, |s| gap + s.height) };
    BoxText { name: name_l, data: shown, gap, width, height }
}

fn share(width: f64, (n, d): (f64, f64)) -> f64 {
    (width * n) / d
}
const SOURCE_ANCHOR: (f64, f64) = (2.0, 3.0);
const TARGET_ANCHOR: (f64, f64) = (1.0, 3.0);

fn departure(width: f64, k: usize, n: usize) -> f64 {
    if k == 0 { share(width, SOURCE_ANCHOR) } else { share(width, SOURCE_ANCHOR) + (share(width, TARGET_ANCHOR) * k as f64) / (n as f64 + 1.0) }
}

fn departure_before_loop(width: f64, k: usize, n: usize) -> f64 {
    let leg = width - SELF_LOOP_INSET - SELF_LOOP_WIDTH;
    let two_thirds = share(width, SOURCE_ANCHOR);
    let last = if two_thirds < leg { two_thirds } else { leg - DETOUR_STEP };
    last - (share(width, TARGET_ANCHOR) * (n - 1 - k) as f64) / (n as f64 + 1.0)
}

/// Liang-Barsky: the part of the segment from `p` by `d` inside the closed box, as fractions
fn clip_segment(p: Pt, d: Pt, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> Option<(f64, f64)> {
    let (mut enter, mut leave) = (0.0f64, 1.0f64);
    for (dd, room) in [(-d.x, p.x - x0), (d.x, x1 - p.x), (-d.y, p.y - y0), (d.y, y1 - p.y)] {
        if dd == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if dd < 0.0 {
            enter = enter.max(room / dd);
        } else {
            leave = leave.min(room / dd);
        }
    }
    if enter <= leave { Some((enter, leave)) } else { None }
}

fn segment_meets(p: Pt, q: Pt, r: Rect) -> bool {
    clip_segment(p, Pt { x: q.x - p.x, y: q.y - p.y }, (r.x, r.y, r.x + r.w, r.y + r.h)).is_some()
}

fn head_at(tip: Pt, ux: f64, uy: f64) -> [Pt; 3] {
    let bx = tip.x - ux * HEAD_LENGTH;
    let by = tip.y - uy * HEAD_LENGTH;
    let half = HEAD_WIDTH / 2.0;
    [Pt { x: bx - uy * half, y: by + ux * half }, tip, Pt { x: bx + uy * half, y: by - ux * half }]
}

fn head_of(points: &[Pt]) -> [Pt; 3] {
    let tip = points[points.len() - 1];
    let from = if points.len() >= 2 { points[points.len() - 2] } else { tip };
    let (dx, dy) = (tip.x - from.x, tip.y - from.y);
    let len = dx.hypot(dy);
    if len > 0.0 { head_at(tip, dx / len, dy / len) } else { head_at(tip, 0.0, 1.0) }
}

// routes under a row (D659)

struct Arc {
    index: usize,
    lane: usize,
    a: usize,
    b: usize,
    forward: bool,
    depth: f64,
    left: f64,
    right: f64,
}

struct UnderRoute {
    from: f64,
    to: f64,
    depth: f64,
}

struct RowBox {
    lane: usize,
    x: f64,
    width: f64,
    height: f64,
}

fn bottom_of(b: &RowBox) -> f64 {
    LANE_PADDING + b.height
}

fn plan_under(rels: &[(usize, usize)], boxes: &[RowBox], lane_count: usize) -> (HashMap<usize, UnderRoute>, Vec<f64>) {
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); lane_count];
    let mut place: Vec<usize> = Vec::with_capacity(boxes.len());
    for (k, b) in boxes.iter().enumerate() {
        place.push(rows[b.lane].len());
        rows[b.lane].push(k);
    }
    let mut depth = vec![0.0f64; lane_count];
    let mut looped: Vec<bool> = vec![false; boxes.len()];
    for &(s, t) in rels {
        if s != t {
            continue;
        }
        looped[s] = true;
        let b = &boxes[s];
        depth[b.lane] = depth[b.lane].max(bottom_of(b) + SELF_LOOP_DEPTH);
    }
    let mut arcs: Vec<Arc> = Vec::new();
    for (index, &(s, t)) in rels.iter().enumerate() {
        if boxes[s].lane != boxes[t].lane {
            continue;
        }
        let (from, to) = (place[s], place[t]);
        let (a, b) = (from.min(to), from.max(to));
        if b - a > 1 {
            arcs.push(Arc { index, lane: boxes[s].lane, a, b, forward: from < to, depth: 0.0, left: 0.0, right: 0.0 });
        }
    }
    arcs.sort_by(|p, q| (p.b - p.a).cmp(&(q.b - q.a)).then(p.a.cmp(&q.a)));
    let mut taken: Vec<Vec<f64>> = rows.iter().map(|r| vec![0.0; r.len()]).collect();
    for arc in arcs.iter_mut() {
        let row = &rows[arc.lane];
        let gaps = &mut taken[arc.lane];
        let mut y = 0.0f64;
        for p in arc.a..=arc.b {
            let k = row[p];
            y = y.max(bottom_of(&boxes[k]) + UNDER_DROP);
            if looped[k] {
                y = y.max(bottom_of(&boxes[k]) + SELF_LOOP_DEPTH + UNDER_STEP);
            }
        }
        for p in arc.a..arc.b {
            let g = gaps[p];
            if g > 0.0 {
                y = y.max(g + UNDER_STEP);
            }
        }
        for p in arc.a..arc.b {
            gaps[p] = gaps[p].max(y);
        }
        arc.depth = y;
        depth[arc.lane] = depth[arc.lane].max(y);
    }
    // spread the legs
    let mut ends: HashMap<usize, Vec<(usize, bool)>> = HashMap::new(); // box -> (arc index in arcs, right)
    let mut order: Vec<usize> = Vec::new();
    for (i, arc) in arcs.iter().enumerate() {
        let row = &rows[arc.lane];
        for (k, right) in [(row[arc.a], true), (row[arc.b], false)] {
            if !ends.contains_key(&k) {
                order.push(k);
            }
            ends.entry(k).or_default().push((i, right));
        }
    }
    for k in order {
        let mut list = ends.remove(&k).unwrap();
        let rank = |arcs: &[Arc], e: &(usize, bool)| if e.1 { -arcs[e.0].depth } else { arcs[e.0].depth };
        list.sort_by(|p, q| (p.1 as u8).cmp(&(q.1 as u8)).then(rank(&arcs, p).partial_cmp(&rank(&arcs, q)).unwrap_or(std::cmp::Ordering::Equal)));
        let b = &boxes[k];
        let lo = share(b.width, TARGET_ANCHOR);
        let room = share(b.width, SOURCE_ANCHOR) - lo;
        let n = list.len();
        for (i, &(ai, right)) in list.iter().enumerate() {
            let x = b.x + lo + (room * (i as f64 + 1.0)) / (n as f64 + 1.0);
            if right { arcs[ai].left = x } else { arcs[ai].right = x }
        }
    }
    let mut routes = HashMap::new();
    for arc in &arcs {
        routes.insert(arc.index, UnderRoute { from: if arc.forward { arc.left } else { arc.right }, to: if arc.forward { arc.right } else { arc.left }, depth: arc.depth });
    }
    (routes, depth)
}

// departures and self loops (D659, D743, #1457)

#[derive(Clone, Copy)]
struct Outgoing {
    k: usize,
    target_x: f64,
    target_y: f64,
}

#[derive(Clone, Copy)]
struct Placed {
    o: Outgoing,
    from_x: f64,
}

struct Incoming {
    from_x: f64,
    from_y: f64,
}

/// whether a relation between lanes runs up (None: within a lane)
fn upward(s: usize, t: usize, boxes: &[BoxL], lanes: &[LaneL]) -> Option<bool> {
    let (sb, tb) = (&boxes[s], &boxes[t]);
    if sb.lane == tb.lane {
        return None;
    }
    Some(lanes[sb.lane].rect.y > lanes[tb.lane].rect.y)
}

fn sort_outgoing(list: &[Outgoing]) -> Vec<Outgoing> {
    let mut v = list.to_vec();
    v.sort_by(|a, b| a.target_x.partial_cmp(&b.target_x).unwrap_or(std::cmp::Ordering::Equal).then(a.k.cmp(&b.k)));
    v
}

fn loop_legs(s: Rect, side: u8) -> (f64, f64) {
    match side {
        0 => {
            let to = s.x + s.w - SELF_LOOP_INSET;
            (to - SELF_LOOP_WIDTH, to)
        }
        1 => {
            let to = s.x + SELF_LOOP_INSET;
            (to + SELF_LOOP_WIDTH, to)
        }
        _ => {
            let from = s.x + (s.w - SELF_LOOP_WIDTH) / 2.0;
            (from, from + SELF_LOOP_WIDTH)
        }
    }
}

fn loop_rect(s: Rect, (from, to): (f64, f64), pad: f64) -> Rect {
    let lo = from.min(to) - pad;
    let hi = from.max(to) + pad;
    Rect { x: lo, y: s.y + s.h, w: hi - lo, h: SELF_LOOP_DEPTH }
}

fn clears_downs(s: Rect, legs: (f64, f64), placed: &[Placed]) -> bool {
    let b = loop_rect(s, legs, 0.0);
    let bottom = s.y + s.h;
    placed.iter().all(|d| !segment_meets(Pt { x: d.from_x, y: bottom }, Pt { x: d.o.target_x, y: d.o.target_y }, b))
}

fn clears_ups(s: Rect, legs: (f64, f64), ups: &[Incoming]) -> bool {
    let b = loop_rect(s, legs, HEAD_WIDTH / 2.0);
    let target = Pt { x: s.x + share(s.w, TARGET_ANCHOR), y: s.y + s.h };
    ups.iter().all(|u| !segment_meets(Pt { x: u.from_x, y: u.from_y }, target, b))
}

fn choose_loop(s: Rect, downs: &[Outgoing], ups: &[Incoming], has_under: bool) -> ((f64, f64), Vec<Placed>) {
    let right = loop_legs(s, 0);
    let right_placed: Vec<Placed> = downs.iter().enumerate().map(|(i, d)| Placed { o: *d, from_x: s.x + departure_before_loop(s.w, i, downs.len()) }).collect();
    if clears_downs(s, right, &right_placed) {
        return (right, right_placed);
    }
    let placed: Vec<Placed> = downs.iter().enumerate().map(|(i, d)| Placed { o: *d, from_x: s.x + departure(s.w, i, downs.len()) }).collect();
    let left = loop_legs(s, 1);
    if has_under || clears_ups(s, left, ups) {
        return (left, placed);
    }
    let center = loop_legs(s, 2);
    (if clears_ups(s, center, ups) { center } else { left }, placed)
}

fn plan_departures(rels: &[(usize, usize)], boxes: &[BoxL], lanes: &[LaneL], under_boxes: &[bool]) -> (HashMap<usize, f64>, HashMap<usize, (f64, f64)>) {
    let mut tops: HashMap<usize, Vec<Outgoing>> = HashMap::new();
    let mut bottoms: HashMap<usize, Vec<Outgoing>> = HashMap::new();
    let mut looped: Vec<usize> = Vec::new();
    let mut is_looped = vec![false; boxes.len()];
    for (k, &(s, t)) in rels.iter().enumerate() {
        if s == t {
            if !is_looped[s] {
                is_looped[s] = true;
                looped.push(s);
            }
            continue;
        }
        let Some(up) = upward(s, t, boxes, lanes) else { continue };
        let tb = &boxes[t];
        let list = if up { &mut tops } else { &mut bottoms };
        list.entry(s).or_default().push(Outgoing { k, target_x: tb.rect.x + share(tb.rect.w, TARGET_ANCHOR), target_y: if up { tb.rect.y + tb.rect.h } else { tb.rect.y } });
    }
    let mut departures: HashMap<usize, f64> = HashMap::new();
    let place = |box_: usize, list: &[Outgoing], departures: &mut HashMap<usize, f64>| {
        let s = &boxes[box_];
        let ordered = sort_outgoing(list);
        for (i, o) in ordered.iter().enumerate() {
            departures.insert(o.k, s.rect.x + departure(s.rect.w, i, ordered.len()));
        }
    };
    for (b, list) in &tops {
        place(*b, list, &mut departures);
    }
    for (b, list) in &bottoms {
        if !is_looped[*b] {
            place(*b, list, &mut departures);
        }
    }
    let mut arrivals: HashMap<usize, Vec<Incoming>> = HashMap::new();
    for (k, &(s, t)) in rels.iter().enumerate() {
        if !is_looped[t] || upward(s, t, boxes, lanes) != Some(true) {
            continue;
        }
        let Some(&fx) = departures.get(&k) else { continue };
        arrivals.entry(t).or_default().push(Incoming { from_x: fx, from_y: boxes[s].rect.y });
    }
    let mut loops = HashMap::new();
    for b in looped {
        let s = boxes[b].rect;
        let downs = sort_outgoing(bottoms.get(&b).map_or(&[][..], |v| &v[..]));
        let (legs, placed) = choose_loop(s, &downs, arrivals.get(&b).map_or(&[][..], |v| &v[..]), under_boxes[b]);
        loops.insert(b, legs);
        for d in placed {
            departures.insert(d.o.k, d.from_x);
        }
    }
    (departures, loops)
}

type Span = (f64, f64);

struct FirstRoute {
    source: usize,
    target: usize,
    route: Route,
    points: Vec<Pt>,
}

#[derive(Clone, Copy)]
struct Run {
    gap: isize,
    level: i32,
    span: Span,
}

#[derive(Clone, Copy)]
struct Column {
    x: f64,
    span: Span,
}

struct Scene<'a> {
    boxes: &'a [BoxL],
    lanes: &'a [LaneL],
    rows: Vec<Vec<usize>>,
    bands: Vec<Span>,
    loops: HashMap<usize, Rect>,
    runs: HashMap<(isize, i32), Vec<Run>>,
    columns: HashMap<i64, Vec<Column>>,
    ends: HashMap<usize, Vec<f64>>,
}

fn segment_enters(p: Pt, q: Pt, r: Rect, inset: f64) -> bool {
    let inner = (r.x + inset, r.y + inset, r.x + r.w - inset, r.y + r.h - inset);
    match clip_segment(p, Pt { x: q.x - p.x, y: q.y - p.y }, inner) {
        Some((a, b)) => b - a > 0.0,
        None => false,
    }
}

fn side_of(b: Rect, y: f64) -> Option<usize> {
    if y == b.y {
        Some(0)
    } else if y == b.y + b.h {
        Some(1)
    } else {
        None
    }
}

fn end_key(scene: &Scene, k: usize, y: f64) -> Option<usize> {
    side_of(scene.boxes[k].rect, y).map(|s| 2 * k + s)
}

fn some_in_row(scene: &Scene, lane: usize, (lo, hi): Span, pad: f64, mut test: impl FnMut(usize) -> bool) -> bool {
    let row = &scene.rows[lane];
    let right = |k: usize| scene.boxes[k].rect.x + scene.boxes[k].rect.w + pad;
    let (mut a, mut b) = (0usize, row.len());
    while a < b {
        let mid = (a + b) >> 1;
        if right(row[mid]) < lo { a = mid + 1 } else { b = mid }
    }
    for &k in &row[a..] {
        if scene.boxes[k].rect.x - pad > hi {
            return false;
        }
        if test(k) {
            return true;
        }
    }
    false
}

fn xs_within(p: Pt, q: Pt, (lo, hi): Span) -> Option<Span> {
    let dy = q.y - p.y;
    if dy == 0.0 {
        return if p.y < lo || p.y > hi { None } else { Some((p.x.min(q.x), p.x.max(q.x))) };
    }
    let ta = 0.0f64.max(((lo - p.y) / dy).min((hi - p.y) / dy));
    let tb = 1.0f64.min(((lo - p.y) / dy).max((hi - p.y) / dy));
    if ta > tb {
        return None;
    }
    let xa = p.x + (q.x - p.x) * ta;
    let xb = p.x + (q.x - p.x) * tb;
    Some((xa.min(xb), xa.max(xb)))
}

fn meets_another(scene: &Scene, r: &FirstRoute) -> bool {
    let (p, q) = (r.points[0], r.points[1]);
    let (s, t) = (&scene.boxes[r.source], &scene.boxes[r.target]);
    let gap = RELATION_GAP;
    for lane in s.lane.min(t.lane)..=s.lane.max(t.lane) {
        let (top, bottom) = scene.bands[lane];
        let Some(xs) = xs_within(p, q, (top - gap, bottom + gap)) else { continue };
        let meets = |k: usize| k != r.source && k != r.target && segment_enters(p, q, scene.boxes[k].rect, -gap);
        if some_in_row(scene, lane, xs, gap, meets) {
            return true;
        }
    }
    false
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Column,
    JogAtTarget,
    JogAtSource,
    Jogs,
}
const SHAPES: [Shape; 4] = [Shape::Column, Shape::JogAtTarget, Shape::JogAtSource, Shape::Jogs];

struct Candidate {
    shape: Shape,
    x: f64,
    cost: f64,
}

fn inner_span(b: Rect) -> Span {
    (b.x + DETOUR_CLEARANCE, b.x + b.w - DETOUR_CLEARANCE)
}

fn meet(a: Option<Span>, b: Span) -> Option<Span> {
    let a = a?;
    let lo = a.0.max(b.0);
    let hi = a.1.min(b.1);
    if lo <= hi { Some((lo, hi)) } else { None }
}

fn clamp_to(v: f64, (lo, hi): Span) -> f64 {
    v.min(hi).max(lo)
}

fn reach_of(s: Rect, t: Rect) -> Vec<Span> {
    let around = |b: Rect| (b.x - DETOUR_REACH, b.x + b.w + DETOUR_REACH);
    let mut v = [around(s), around(t)];
    v.sort_by(|u, w| u.0.partial_cmp(&w.0).unwrap_or(std::cmp::Ordering::Equal));
    let (a, b) = (v[0], v[1]);
    if a.1 >= b.0 { vec![(a.0, a.1.max(b.1))] } else { vec![a, b] }
}

fn cell_of(x: f64) -> i64 {
    (x / BOX_MIN_W).floor() as i64
}

fn columns_near(scene: &Scene, (lo, hi): Span) -> Vec<Column> {
    let mut out = Vec::new();
    for c in cell_of(lo)..=cell_of(hi) {
        if let Some(v) = scene.columns.get(&c) {
            out.extend(v.iter().copied());
        }
    }
    out
}

fn complement(blocked: &mut Vec<Span>, (from, to): Span) -> Vec<Span> {
    blocked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = Vec::new();
    let mut x = from;
    for &(a, b) in blocked.iter() {
        if a > x {
            out.push((x, a.min(to)));
        }
        x = x.max(b);
        if x > to {
            return out;
        }
    }
    out.push((x, to));
    out
}

fn free_spans(scene: &Scene, s: usize, t: usize, reach: Span, ys: Span) -> Vec<Span> {
    let mut blocked: Vec<Span> = Vec::new();
    let c = DETOUR_CLEARANCE;
    let (sl, tl) = (scene.boxes[s].lane, scene.boxes[t].lane);
    for lane in sl.min(tl) + 1..sl.max(tl) {
        some_in_row(scene, lane, reach, c, |k| {
            let r = scene.boxes[k].rect;
            blocked.push((r.x - c, r.x + r.w + c));
            false
        });
        // the lane label
        let l = &scene.lanes[lane];
        blocked.push((LANE_LABEL_X - c, LANE_LABEL_X + l.label_w + c));
    }
    let step = DETOUR_STEP;
    for col in columns_near(scene, (reach.0 - step, reach.1 + step)) {
        if col.span.0 < ys.1 && ys.0 < col.span.1 {
            blocked.push((col.x - step, col.x + step));
        }
    }
    complement(&mut blocked, reach)
}

fn candidates(free: &[Span], source: Span, target: Span, from_x: f64, to_x: f64) -> Vec<Candidate> {
    let mid = (from_x + to_x) / 2.0;
    let mut out = Vec::new();
    for &span in free {
        let room = [
            (meet(meet(Some(span), source), target), mid),
            (meet(Some(span), source), to_x),
            (meet(Some(span), target), from_x),
            (Some(span), mid),
        ];
        for (i, shape) in SHAPES.iter().enumerate() {
            let (within, aim) = room[i];
            let Some(w) = within else { continue };
            let x = clamp_to(aim, w);
            out.push(Candidate { shape: *shape, x, cost: (x - from_x).abs() + (x - to_x).abs() });
        }
    }
    let rank = |c: &Candidate| SHAPES.iter().position(|s| *s == c.shape).unwrap_or(0);
    out.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.cost.partial_cmp(&b.cost).unwrap_or(std::cmp::Ordering::Equal)));
    out
}

fn ends_of<'s>(scene: &'s mut Scene<'_>, key: usize) -> &'s mut Vec<f64> {
    scene.ends.entry(key).or_default()
}

fn in_loop(scene: &Scene, k: usize, y: f64, x: f64) -> bool {
    let Some(l) = scene.loops.get(&k) else { return false };
    if y != l.y {
        return false;
    }
    x > l.x - DETOUR_STEP && x < l.x + l.w + DETOUR_STEP
}

fn end_fits(scene: &Scene, k: usize, was: Pt, x: f64) -> bool {
    if x == was.x {
        return true;
    }
    if in_loop(scene, k, was.y, x) {
        return false;
    }
    let mut own = false;
    if let Some(key) = end_key(scene, k, was.y) {
        if let Some(others) = scene.ends.get(&key) {
            for &o in others {
                if !own && o == was.x {
                    own = true;
                    continue;
                }
                if (o - x).abs() < DETOUR_STEP {
                    return false;
                }
            }
        }
    }
    true
}

fn toward(scene: &Scene, k: usize, at: Pt, x: f64) -> f64 {
    let near = clamp_to(x, inner_span(scene.boxes[k].rect));
    if end_fits(scene, k, at, near) { near } else { at.x }
}

fn gap_middle(scene: &Scene, k: isize) -> f64 {
    let lane = &scene.lanes[k as usize].rect;
    lane.y + lane.h + LANE_GAP / 2.0
}

fn levels() -> Vec<i32> {
    [0, 1, -1].into_iter().filter(|l| (*l as f64).abs() * DETOUR_RUN_STEP <= LANE_GAP / 2.0 - DETOUR_RUN_MARGIN).collect()
}

fn first_run_after(list: &[Run], x: f64) -> usize {
    let (mut a, mut b) = (0, list.len());
    while a < b {
        let mid = (a + b) >> 1;
        if list[mid].span.0 < x { a = mid + 1 } else { b = mid }
    }
    a
}

fn free_run(scene: &Scene, gap: isize, span: Span, own: &[Run]) -> Option<Run> {
    let apart = |o: &Run| o.span.1 + DETOUR_STEP <= span.0 || span.1 + DETOUR_STEP <= o.span.0;
    for level in levels() {
        if own.iter().any(|o| o.gap == gap && o.level == level && !apart(o)) {
            continue;
        }
        let empty: Vec<Run> = Vec::new();
        let list = scene.runs.get(&(gap, level)).unwrap_or(&empty);
        let i = first_run_after(list, span.0);
        let before = if i > 0 { list.get(i - 1) } else { None };
        let after = list.get(i);
        if before.is_none_or(&apart) && after.is_none_or(&apart) {
            return Some(Run { gap, level, span });
        }
    }
    None
}

fn verticals(points: &[Pt]) -> Vec<Column> {
    let mut out = Vec::new();
    for k in 1..points.len() {
        let (p, q) = (points[k - 1], points[k]);
        if p.x == q.x && p.y != q.y {
            out.push(Column { x: p.x, span: (p.y.min(q.y), p.y.max(q.y)) });
        }
    }
    out
}

fn verticals_free(scene: &Scene, points: &[Pt], kept: [f64; 2]) -> bool {
    verticals(points).iter().all(|&Column { x, span }| {
        let beside = |c: &Column| if kept.contains(&x) { c.x != x } else { (c.x - x).abs() >= DETOUR_STEP };
        columns_near(scene, (x - DETOUR_STEP, x + DETOUR_STEP)).iter().all(|c| beside(c) || c.span.1 <= span.0 || span.1 <= c.span.0)
    })
}

fn place_detour(scene: &mut Scene, r: &FirstRoute, c: &Candidate) -> Option<Vec<Pt>> {
    let (s, t) = (r.source, r.target);
    let boxes = scene.boxes;
    let (sb, tb) = (&boxes[s], &boxes[t]);
    let (from, to) = (r.points[0], r.points[1]);
    let start = if matches!(c.shape, Shape::Column | Shape::JogAtTarget) { c.x } else { toward(scene, s, from, c.x) };
    let end = if matches!(c.shape, Shape::Column | Shape::JogAtSource) { c.x } else { toward(scene, t, to, c.x) };
    if !end_fits(scene, s, from, start) || !end_fits(scene, t, to, end) {
        return None;
    }
    let up = sb.lane > tb.lane;
    let (g_source, g_target) = if up { (sb.lane as isize - 1, tb.lane as isize) } else { (sb.lane as isize, tb.lane as isize - 1) };
    let away = if up { 1.0 } else { -1.0 };
    let mut runs: Vec<Run> = Vec::new();
    let mut points = vec![Pt { x: start, y: from.y }];
    for (gap, a, b) in [(g_source, start, c.x), (g_target, c.x, end)] {
        if a == b {
            continue;
        }
        let run = free_run(scene, gap, (a.min(b), a.max(b)), &runs)?;
        runs.push(run);
        let y = gap_middle(scene, gap) + away * run.level as f64 * DETOUR_RUN_STEP;
        points.push(Pt { x: a, y });
        points.push(Pt { x: b, y });
    }
    points.push(Pt { x: end, y: to.y });
    if !verticals_free(scene, &points, [from.x, to.x]) {
        return None;
    }
    // take
    for run in &runs {
        let list = scene.runs.entry((run.gap, run.level)).or_default();
        let i = first_run_after(list, run.span.0);
        list.insert(i, *run);
    }
    for col in verticals(&points) {
        scene.columns.entry(cell_of(col.x)).or_default().push(col);
    }
    move_end(scene, s, r.points[0], points[0]);
    move_end(scene, t, r.points[1], points[points.len() - 1]);
    Some(points)
}

fn move_end(scene: &mut Scene, k: usize, was: Pt, now: Pt) {
    if let Some(key) = end_key(scene, k, was.y) {
        let list = ends_of(scene, key);
        if let Some(i) = list.iter().position(|&x| x == was.x) {
            list[i] = now.x;
        }
    }
}

fn detour(scene: &mut Scene, r: &FirstRoute) -> Option<Vec<Pt>> {
    let (s, t) = (scene.boxes[r.source].rect, scene.boxes[r.target].rect);
    let (from, to) = (r.points[0], r.points[1]);
    let ys = (from.y.min(to.y), from.y.max(to.y));
    let free: Vec<Span> = reach_of(s, t).into_iter().flat_map(|reach| free_spans(scene, r.source, r.target, reach, ys)).collect();
    for c in candidates(&free, inner_span(s), inner_span(t), from.x, to.x) {
        if let Some(p) = place_detour(scene, r, &c) {
            return Some(p);
        }
    }
    None
}

fn detour_routes(routes: &[FirstRoute], boxes: &[BoxL], lanes: &[LaneL]) -> Vec<Vec<Pt>> {
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); lanes.len()];
    let mut bands: Vec<Span> = vec![(f64::INFINITY, f64::NEG_INFINITY); lanes.len()];
    for (k, b) in boxes.iter().enumerate() {
        rows[b.lane].push(k);
        let band = &mut bands[b.lane];
        band.0 = band.0.min(b.rect.y);
        band.1 = band.1.max(b.rect.y + b.rect.h);
    }
    let mut loops = HashMap::new();
    for r in routes {
        if r.route == Route::SelfLoop {
            let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for p in &r.points {
                x0 = x0.min(p.x);
                y0 = y0.min(p.y);
                x1 = x1.max(p.x);
                y1 = y1.max(p.y);
            }
            loops.insert(r.source, Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 });
        }
    }
    let mut scene = Scene { boxes, lanes, rows, bands, loops, runs: HashMap::new(), columns: HashMap::new(), ends: HashMap::new() };
    for r in routes {
        for (k, p) in [(r.source, r.points[0]), (r.target, r.points[r.points.len() - 1])] {
            if let Some(key) = end_key(&scene, k, p.y) {
                ends_of(&mut scene, key).push(p.x);
            }
        }
    }
    routes
        .iter()
        .map(|r| {
            if !matches!(r.route, Route::Up | Route::Down) || !meets_another(&scene, r) {
                return r.points.clone();
            }
            detour(&mut scene, r).unwrap_or_else(|| r.points.clone())
        })
        .collect()
}

fn under_row(s: Rect, t: Rect, from: f64, to: f64, channel: f64) -> Vec<Pt> {
    vec![Pt { x: from, y: s.y + s.h }, Pt { x: from, y: channel }, Pt { x: to, y: channel }, Pt { x: to, y: t.y + t.h }]
}

/// Lay out an event model.
pub(crate) fn layout(st: &Structure) -> Layout {
    let m = Measure::new();
    let mut lane_right: Vec<Option<f64>> = vec![None; st.lanes.len()];
    let mut lane_tallest = vec![0.0f64; st.lanes.len()];
    struct Sized {
        lane: usize,
        x: f64,
        w: f64,
        h: f64,
    }
    let mut sized: Vec<Sized> = Vec::with_capacity(st.boxes.len());
    let mut texts: Vec<BoxText> = Vec::with_capacity(st.boxes.len());
    let mut previous: Option<(f64, f64)> = None;
    for b in &st.boxes {
        let text = box_text(&m, &b.name, b.data.as_deref());
        let width = clamp(text.width + 2.0 * BOX_TEXT_PADDING, BOX_MIN_W, BOX_MAX_W);
        let height = clamp(text.height + 2.0 * BOX_TEXT_PADDING, BOX_MIN_H, BOX_MAX_H);
        let (w, h) = (width + 2.0 * BOX_PADDING, height + 2.0 * BOX_PADDING);
        let mut x = CONTENT_START_X;
        if let Some((px, pw)) = previous {
            let stagger = px + pw + 2.0 * BOX_PADDING - BOX_OVERLAP;
            x = match lane_right[b.lane] {
                None => stagger,
                Some(r) => stagger.max(r + BOX_PADDING),
            };
        }
        lane_right[b.lane] = Some(x + w);
        lane_tallest[b.lane] = lane_tallest[b.lane].max(h);
        previous = Some((x, w));
        texts.push(text);
        sized.push(Sized { lane: b.lane, x, w, h });
    }
    let mut max_r = 0.0f64;
    for b in &sized {
        max_r = max_r.max(b.x + b.w + BOX_PADDING);
    }
    let rels: Vec<(usize, usize)> = st.relations.iter().map(|r| (r.source, r.target)).collect();
    let row_boxes: Vec<RowBox> = sized.iter().map(|b| RowBox { lane: b.lane, x: b.x, width: b.w, height: b.h }).collect();
    let (under, under_depth) = plan_under(&rels, &row_boxes, st.lanes.len());

    let mut lanes: Vec<LaneL> = Vec::with_capacity(st.lanes.len());
    let mut y = 0.0;
    for (k, lane) in st.lanes.iter().enumerate() {
        let fit = LANE_MIN_HEIGHT.max(lane_tallest[k]) + 2.0 * LANE_PADDING;
        let height = fit.max(under_depth[k] + LANE_PADDING);
        let label_w = m.width(&lane.label, LANE_FONT) * 1.05 + LANE_SPACING * lane.label.chars().count() as f64;
        lanes.push(LaneL { index: lane.index, label: lane.label.clone(), label_w, rect: Rect { x: 0.0, y, w: max_r + LANE_PADDING, h: height } });
        y += height + LANE_GAP;
    }
    let lh = FONT * LINE_H;
    let boxes: Vec<BoxL> = sized
        .iter()
        .enumerate()
        .zip(texts)
        .map(|((k, b), text)| {
            let top_y = lanes[b.lane].rect.y + LANE_PADDING;
            let rect = Rect { x: b.x, y: top_y, w: b.w, h: b.h };
            let inset = BOX_PADDING + BOX_TEXT_PADDING;
            let top = rect.y + (rect.h - text.height) / 2.0;
            let name_at = Pt { x: rect.x + (rect.w - text.name.width) / 2.0, y: top };
            let data_at = Pt { x: rect.x + inset, y: top + text.name.height + text.gap };
            BoxL { frame: k, lane: b.lane, rect, name: text.name, name_at, data: text.data, data_at }
        })
        .collect();
    let _ = lh;

    let under_boxes: Vec<bool> = {
        let mut v = vec![false; boxes.len()];
        for (k, _) in &under.iter().map(|(k, r)| (*k, r.depth)).collect::<Vec<_>>() {
            v[rels[*k].0] = true;
            v[rels[*k].1] = true;
        }
        v
    };
    let (departures, loops) = plan_departures(&rels, &boxes, &lanes, &under_boxes);
    let mut first: Vec<FirstRoute> = Vec::with_capacity(rels.len());
    for (k, &(si, ti)) in rels.iter().enumerate() {
        let (s, t) = (boxes[si].rect, boxes[ti].rect);
        let lane_top = lanes[boxes[si].lane].rect.y;
        let (route, points) = if si == ti {
            let (from, end) = loops[&si];
            (Route::SelfLoop, under_row(s, s, from, end, s.y + s.h + SELF_LOOP_DEPTH))
        } else if let Some(u) = under.get(&k) {
            (Route::Under, under_row(s, t, u.from, u.to, lane_top + u.depth))
        } else {
            match upward(si, ti, &boxes, &lanes) {
                None => (Route::Along, vec![Pt { x: s.x + s.w, y: s.y + s.h / 2.0 }, Pt { x: t.x, y: t.y + t.h / 2.0 }]),
                Some(up) => (
                    if up { Route::Up } else { Route::Down },
                    vec![
                        Pt { x: departures.get(&k).copied().unwrap_or(s.x + share(s.w, SOURCE_ANCHOR)), y: if up { s.y } else { s.y + s.h } },
                        Pt { x: t.x + share(t.w, TARGET_ANCHOR), y: if up { t.y + t.h } else { t.y } },
                    ],
                ),
            }
        };
        first.push(FirstRoute { source: si, target: ti, route, points });
    }
    let lines = detour_routes(&first, &boxes, &lanes);
    let relations: Vec<RelL> = first
        .iter()
        .zip(lines)
        .enumerate()
        .map(|(k, (f, points))| {
            let head = head_of(&points);
            RelL { id: st.relations[k].id.clone(), route: f.route, points, head }
        })
        .collect();

    // bounds: everything drawn
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut add = |x: f64, y: f64, w: f64, h: f64| {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + w);
        y1 = y1.max(y + h);
    };
    for l in &lanes {
        add(l.rect.x, l.rect.y, l.rect.w, l.rect.h);
        add(LANE_LABEL_X, l.rect.y + LANE_LABEL_Y - LANE_FONT * ASCENT, l.label_w, LANE_FONT * LINE_H);
    }
    for b in &boxes {
        add(b.rect.x, b.rect.y, b.rect.w, b.rect.h);
    }
    for r in &relations {
        for p in r.points.iter().chain(r.head.iter()) {
            add(p.x, p.y, 0.0, 0.0);
        }
    }
    let bounds = if x0.is_finite() { Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 } } else { Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 } };
    Layout { lanes, boxes, relations, bounds }
}

pub(crate) fn build(doc: &Document) -> (Structure, Layout) {
    let st = structure(doc);
    let l = layout(&st);
    (st, l)
}

pub(crate) const ASCENT_EM: f64 = ASCENT;
pub(crate) const LINE_EM: f64 = LINE_H;
