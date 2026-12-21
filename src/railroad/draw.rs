//! Railroad diagrams end to end: Mermaid text -> model -> track layout -> SVG.
//!
//! The layout is Mermaid 13's own (`railroadRenderer.ts`, without the drawing): each expression is
//! a box `width` wide whose track enters `up` below its top and leaves at the same height. A
//! terminal is a rounded box, a nonterminal a square one, a special a dashed one; a sequence puts
//! its elements in a row, a choice stacks its branches around the track, an optional draws a
//! bypass above its element and a repetition a loop below it (and, for zero or more, a bypass
//! above). Each rule is `name =`, a start marker, the definition, an end marker.
//!
//! What is left out: a special's text that holds markup (`<br>`, `<b>`, Markdown) is drawn as
//! written, and `railroad:` configuration (lengths, colours) is read for its lengths only.

use std::borrow::Cow;
use std::fmt::Write;

use super::model::{Document, Node};
use super::value::decode_entities;
use super::{Limits, parse_with};
use crate::look::Look;
use crate::text::Metrics;

/// the font size of the themes that are not the classic family's
const FONT: f64 = 14.0;
/// a line of text is this many times its size high (Arimo)
const LINE: f64 = 1.15;
/// Arimo bold's advances for ASCII 32..127, in thousandths of an em
const BOLD_ADV: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667,
    944, 667, 667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];
/// non-ASCII text in bold is this much wider than regular
const BOLD: f64 = 1.06;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

/// the `railroad` lengths
#[derive(Clone, Copy)]
struct Cfg {
    font: f64,
    padding: f64,
    vs: f64,
    hs: f64,
    r: f64,
    stroke: f64,
    marker: f64,
}

const DEFAULTS: Cfg = Cfg { font: FONT, padding: 10.0, vs: 8.0, hs: 10.0, r: 10.0, stroke: 2.0, marker: 5.0 };
const CORNER: f64 = 10.0;
const NAME_GAP: f64 = 20.0;
const DEF_GAP: f64 = 20.0;
const END_GAP: f64 = 10.0;
const MIN_BASELINE: f64 = 20.0;
const MIN_RULE: f64 = 40.0;
/// what the largest length is allowed to be (Mermaid draws none of 10000 or more)
const MAX_LENGTH: f64 = 1e4;

/// text widths from the real font; ASCII is looked up in a table
struct Tm<'a> {
    asc: [f64; 128],
    m: &'a Metrics<'a>,
    size: f64,
}

impl<'a> Tm<'a> {
    fn lh(&self) -> f64 {
        self.size * LINE
    }

    /// a rule name's width, in bold
    fn bold(&self, s: &str) -> f64 {
        s.chars().map(|c| if (' '..='~').contains(&c) { BOLD_ADV[c as usize - 32] as f64 * self.size / 1000.0 } else { self.w(c.encode_utf8(&mut [0u8; 4])) * BOLD }).sum()
    }

    fn new(m: &'a Metrics<'a>, size: f64) -> Self {
        let mut asc = [0.0; 128];
        let mut b = [0u8; 4];
        for (i, a) in asc.iter_mut().enumerate().skip(32) {
            *a = m.width((i as u8 as char).encode_utf8(&mut b), size as f32) as f64;
        }
        Tm { asc, m, size }
    }

    fn w(&self, s: &str) -> f64 {
        let mut t = 0.0;
        for c in s.chars() {
            if (c as u32) < 128 {
                t += self.asc[c as usize];
            } else {
                let mut b = [0u8; 4];
                t += self.m.width(c.encode_utf8(&mut b), self.size as f32) as f64;
            }
        }
        t
    }
}

#[derive(Clone, Copy, PartialEq)]
enum K {
    Terminal,
    Nonterminal,
    Special,
    Sequence,
    Choice,
    Optional,
    Repetition,
}

/// One laid-out expression: its size and where its children are in `Lay::kid_ix`.
struct Lay<'a> {
    k: K,
    node: &'a Node,
    w: f64,
    up: f64,
    down: f64,
    /// children: `kid_ix[kids..kids + nk]`
    kids: u32,
    nk: u32,
    /// a choice's branch tops then sides, from `aux`
    aux: u32,
    /// a choice's main line; a repetition's loop line
    mark: f64,
    /// the text a box draws
    text: Cow<'a, str>,
    /// the text is a special's, drawn between `? ` and ` ?`
    wrap: bool,
    /// the text draws nothing (blank)
    blank: bool,
}

struct Layout<'a> {
    cfg: Cfg,
    tm: &'a Tm<'a>,
    lays: Vec<Lay<'a>>,
    kid_ix: Vec<u32>,
    aux: Vec<f64>,
    notes: Vec<String>,
    markup: bool,
}

fn is_blank(s: &str) -> bool {
    s.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
}

/// each tab and line break a space, as the SVG draws it
fn one_line(s: &str) -> Cow<'_, str> {
    if s.contains(['\t', '\n', '\r']) { Cow::Owned(s.replace(['\t', '\n', '\r'], " ")) } else { Cow::Borrowed(s) }
}

impl<'a> Layout<'a> {
    fn gap(&self) -> f64 {
        (2.0 * self.cfg.r).max(self.cfg.vs)
    }

    fn push(&mut self, l: Lay<'a>) -> usize {
        self.lays.push(l);
        self.lays.len() - 1
    }

    fn new_lay(&self, k: K, node: &'a Node) -> Lay<'a> {
        Lay { k, node, w: 0.0, up: 0.0, down: 0.0, kids: 0, nk: 0, aux: 0, mark: 0.0, text: Cow::Borrowed(""), wrap: false, blank: false }
    }

    fn expression(&mut self, node: &'a Node) -> usize {
        match node {
            Node::Terminal { value, .. } => {
                let text = one_line(value);
                let blank = is_blank(&text);
                let tw = if blank { 0.0 } else { self.tm.w(&text) };
                let th = if blank { 0.0 } else { self.tm.lh() };
                self.leaf(K::Terminal, node, text, false, blank, tw, th)
            }
            Node::Nonterminal { name, .. } => {
                let tw = self.tm.w(name);
                self.leaf(K::Nonterminal, node, Cow::Borrowed(name), false, false, tw, self.tm.lh())
            }
            Node::Special { text, literal, .. } => {
                // a line break or tab in it measures as nothing, as in Mermaid
                let text: Cow<'a, str> = if *literal { one_line(text) } else { Cow::Borrowed(text) };
                if !*literal && text.contains('<') {
                    self.markup = true;
                }
                // a plain text has its character references decoded
                let text = if !*literal && text.contains('&') { Cow::Owned(decode_entities(&text)) } else { text };
                let tw = self.tm.w(&text) + self.tm.w("?") * 2.0 + self.tm.w(" ") * 2.0;
                self.leaf(K::Special, node, text, true, false, tw, self.tm.lh())
            }
            Node::Sequence { elements, .. } => {
                let ids: Vec<usize> = elements.iter().map(|e| self.expression(e)).collect();
                self.sequence(node, &ids)
            }
            Node::Choice { alternatives, .. } => {
                let ids: Vec<usize> = alternatives.iter().map(|e| self.expression(e)).collect();
                self.choice(node, &ids)
            }
            Node::Optional { element, .. } => {
                let i = self.expression(element);
                self.optional(node, i)
            }
            Node::Repetition { element, min, .. } => {
                let i = self.expression(element);
                self.repetition(node, i, *min == 0.0)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn leaf(&mut self, k: K, node: &'a Node, text: Cow<'a, str>, wrap: bool, blank: bool, tw: f64, th: f64) -> usize {
        let p = self.cfg.padding;
        let w = tw + 2.0 * p;
        let h = th + 2.0 * p;
        let mut l = self.new_lay(k, node);
        l.w = w;
        l.up = h / 2.0;
        l.down = h / 2.0;
        l.text = text;
        l.wrap = wrap;
        l.blank = blank;
        self.push(l)
    }

    fn kids(&mut self, ids: &[usize]) -> (u32, u32) {
        let at = self.kid_ix.len() as u32;
        self.kid_ix.extend(ids.iter().map(|&i| i as u32));
        (at, ids.len() as u32)
    }

    fn sequence(&mut self, node: &'a Node, ids: &[usize]) -> usize {
        let hs = self.cfg.hs;
        let (mut up, mut down) = (0.0f64, 0.0f64);
        let mut width = ids.len().saturating_sub(1) as f64 * hs;
        for &i in ids {
            let c = &self.lays[i];
            width += c.w;
            up = up.max(c.up);
            down = down.max(c.down);
        }
        let (kids, nk) = self.kids(ids);
        let mut l = self.new_lay(K::Sequence, node);
        (l.w, l.up, l.down, l.kids, l.nk) = (width, up, down, kids, nk);
        self.push(l)
    }

    /// Branches stacked `verticalSeparation` apart and centred across `maxWidth + 4r`; a branch
    /// closer than `2r` to the main line moves out to `2r`, and so does everything beyond it.
    fn choice(&mut self, node: &'a Node, ids: &[usize]) -> usize {
        let (vs, r) = (self.cfg.vs, self.cfg.r);
        let mut max_width = 0.0f64;
        let mut total = ids.len().saturating_sub(1) as f64 * vs;
        for &i in ids {
            let c = &self.lays[i];
            max_width = max_width.max(c.w);
            total += c.up + c.down;
        }
        let width = max_width + 4.0 * r;
        let centre = total / 2.0;
        let mut tops = Vec::with_capacity(ids.len());
        let mut y = 0.0;
        for &i in ids {
            let c = &self.lays[i];
            tops.push(y);
            y += c.up + c.down + vs;
        }
        // which side of the main line each branch's track is on (a little noise is on it)
        let side: Vec<f64> = ids
            .iter()
            .zip(&tops)
            .map(|(&i, &t)| {
                let d = t + self.lays[i].up - centre;
                if d.abs() <= 1e-6 { 0.0 } else { d.signum() }
            })
            .collect();
        let (mut near_above, mut near_below) = (f64::INFINITY, f64::INFINITY);
        for (k, &i) in ids.iter().enumerate() {
            let d = (tops[k] + self.lays[i].up - centre).abs();
            if side[k] < 0.0 {
                near_above = near_above.min(d);
            } else if side[k] > 0.0 {
                near_below = near_below.min(d);
            }
        }
        let raise = if near_above < 2.0 * r { 2.0 * r - near_above } else { 0.0 };
        let lower = if near_below < 2.0 * r { 2.0 * r - near_below } else { 0.0 };
        let main = centre + raise;
        let mut bottom = 0.0f64;
        for (k, &i) in ids.iter().enumerate() {
            let c = &self.lays[i];
            if side[k] == 0.0 {
                tops[k] = main - c.up;
            } else if side[k] > 0.0 {
                tops[k] += raise + lower;
            }
            bottom = bottom.max(tops[k] + c.up + c.down);
        }
        let aux = self.aux.len() as u32;
        self.aux.extend_from_slice(&tops);
        self.aux.extend_from_slice(&side);
        let (kids, nk) = self.kids(ids);
        let mut l = self.new_lay(K::Choice, node);
        (l.w, l.up, l.down, l.kids, l.nk, l.aux, l.mark) = (width, main, bottom - main, kids, nk, aux, main);
        self.push(l)
    }

    fn optional(&mut self, node: &'a Node, inner: usize) -> usize {
        let r = self.cfg.r;
        let top = self.gap();
        let c = &self.lays[inner];
        let (width, track, down) = (c.w + 4.0 * r, top + c.up, c.down);
        let (kids, nk) = self.kids(&[inner]);
        let mut l = self.new_lay(K::Optional, node);
        (l.w, l.up, l.down, l.kids, l.nk) = (width, track, down, kids, nk);
        self.push(l)
    }

    fn repetition(&mut self, node: &'a Node, inner: usize, skippable: bool) -> usize {
        let r = self.cfg.r;
        let top = if skippable { self.gap() } else { 0.0 };
        let c = &self.lays[inner];
        let width = c.w + 4.0 * r;
        let track = top + c.up;
        // the loop's lower line runs `gap` below the element
        let loop_y = top + c.up + c.down + self.gap() - r;
        let (kids, nk) = self.kids(&[inner]);
        let mut l = self.new_lay(K::Repetition, node);
        (l.w, l.up, l.down, l.kids, l.nk, l.mark) = (width, track, loop_y + r - track, kids, nk, loop_y);
        self.push(l)
    }
}

/// a number as Mermaid prints one: two decimals at most, none when whole
fn num(o: &mut String, v: f64) {
    let v = if v.is_finite() { v } else { 0.0 };
    let scaled = (v.abs() * 100.0).round() as u64;
    if scaled == 0 {
        o.push('0');
        return;
    }
    if v < 0.0 {
        o.push('-');
    }
    let _ = write!(o, "{}", scaled / 100);
    let f = scaled % 100;
    if f != 0 {
        if f % 10 == 0 {
            let _ = write!(o, ".{}", f / 10);
        } else {
            let _ = write!(o, ".{f:02}");
        }
    }
}

fn esc(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 32 && !matches!(c, '\t' | '\n' | '\r') => out.push(' '),
            c => out.push(c),
        }
    }
}

/// where the drawing reaches, for the viewBox
struct Extent {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Extent {
    fn add(&mut self, x: f64, y: f64) {
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }
}

struct Writer<'a, 'b> {
    lay: &'b Layout<'a>,
    look: &'b Look,
    o: String,
    ext: Extent,
    half: f64,
    /// the rule's `Look` colours, resolved once
    c: Colours,
}

struct Colours {
    line: String,
    t_fill: String,
    t_stroke: String,
    t_text: String,
    n_fill: String,
    n_stroke: String,
    n_text: String,
    s_fill: String,
    s_stroke: String,
    s_text: String,
    name: String,
    marker: String,
}

impl Writer<'_, '_> {
    /// a track path, in the coordinates of the group it is in (at `gx`, `gy` in the diagram)
    fn path(&mut self, gx: f64, gy: f64, d: impl FnOnce(&mut Pen<'_>)) {
        self.o.push_str("<path class=\"railroad-line\" d=\"");
        let mut pen = Pen { o: &mut self.o, gx, gy, ext: &mut self.ext, half: self.half };
        d(&mut pen);
        self.o.push_str("\" fill=\"none\" stroke=\"");
        self.o.push_str(&self.c.line);
        self.o.push_str("\"/>");
    }

    /// expression `i`, whose top left is (`x`, `y`) in its parent; `gx`, `gy` is its parent's
    /// position in the diagram
    fn expression(&mut self, i: usize, x: f64, y: f64, gx: f64, gy: f64, translated: bool) {
        let lay = self.lay;
        let l = &lay.lays[i];
        let (ax, ay) = (gx + x, gy + y);
        let cls = match l.k {
            K::Terminal => "terminal",
            K::Nonterminal => "nonterminal",
            K::Special => "special",
            K::Sequence => "sequence",
            K::Choice => "choice",
            K::Optional => "optional",
            K::Repetition => "repetition",
        };
        let _ = write!(self.o, "<g class=\"railroad-{cls}\" data-ast=\"");
        esc(l.node.ast_id(), &mut self.o);
        self.o.push('"');
        if translated {
            self.o.push_str(" transform=\"translate(");
            num(&mut self.o, x);
            self.o.push(',');
            num(&mut self.o, y);
            self.o.push_str(")\"");
        }
        self.o.push('>');
        let (r, hs) = (lay.cfg.r, lay.cfg.hs);
        let kids = &lay.kid_ix[l.kids as usize..(l.kids + l.nk) as usize];
        match l.k {
            K::Terminal | K::Nonterminal | K::Special => self.boxed(l, ax, ay),
            K::Sequence => {
                let mut px = 0.0;
                for (n, &ki) in kids.iter().enumerate() {
                    let c = &lay.lays[ki as usize];
                    self.expression(ki as usize, px, l.up - c.up, ax, ay, true);
                    if n + 1 < kids.len() {
                        let (a, b) = (px + c.w, px + c.w + hs);
                        let up = l.up;
                        self.path(ax, ay, |p| {
                            p.m(a, up);
                            p.l(b, up);
                        });
                    }
                    px += c.w + hs;
                }
            }
            K::Choice => {
                let width = l.w;
                let max_width = width - 4.0 * r;
                let centre = l.mark;
                let n = kids.len();
                for (k, &ki) in kids.iter().enumerate() {
                    let c = &lay.lays[ki as usize];
                    let top = lay.aux[l.aux as usize + k];
                    let side = lay.aux[l.aux as usize + n + k];
                    let ty = top + c.up;
                    let bx = 2.0 * r + (max_width - c.w) / 2.0;
                    self.expression(ki as usize, bx, top, ax, ay, true);
                    let exit = bx + c.w;
                    if side == 0.0 {
                        self.path(ax, ay, |p| {
                            p.m(0.0, centre);
                            p.l(bx, ty);
                        });
                        self.path(ax, ay, |p| {
                            p.m(exit, ty);
                            p.l(width, centre);
                        });
                        continue;
                    }
                    let below = side > 0.0;
                    let toward = if below { r } else { -r };
                    self.path(ax, ay, |p| {
                        p.m(0.0, centre);
                        p.a(r, below, r, centre + toward);
                        p.l(r, ty - toward);
                        p.a(r, !below, 2.0 * r, ty);
                        p.l(bx, ty);
                    });
                    self.path(ax, ay, |p| {
                        p.m(exit, ty);
                        p.l(width - 2.0 * r, ty);
                        p.a(r, !below, width - r, ty - toward);
                        p.l(width - r, centre + toward);
                        p.a(r, below, width, centre);
                    });
                }
            }
            K::Optional | K::Repetition => {
                let ki = kids[0] as usize;
                let c = &lay.lays[ki];
                let skippable = l.k == K::Optional || matches!(l.node, Node::Repetition { min, .. } if *min == 0.0);
                let top = if skippable { lay.gap() } else { 0.0 };
                let track = top + c.up;
                self.expression(ki, 2.0 * r, top, ax, ay, true);
                let (width, cw) = (l.w, c.w);
                self.path(ax, ay, |p| {
                    p.m(0.0, track);
                    p.l(2.0 * r, track);
                });
                self.path(ax, ay, |p| {
                    p.m(2.0 * r + cw, track);
                    p.l(width, track);
                });
                if l.k == K::Repetition {
                    let (ex, exit, loop_y) = (2.0 * r, 2.0 * r + cw, l.mark);
                    self.path(ax, ay, |p| {
                        p.m(exit, track);
                        p.a(r, true, exit + r, track + r);
                        p.l(exit + r, loop_y);
                        p.a(r, true, exit, loop_y + r);
                        p.l(ex, loop_y + r);
                        p.a(r, true, r, loop_y);
                        p.l(r, track + r);
                        p.a(r, true, ex, track);
                    });
                }
                if skippable {
                    self.path(ax, ay, |p| {
                        p.m(0.0, track);
                        p.a(r, false, r, track - r);
                        p.l(r, r);
                        p.a(r, true, 2.0 * r, 0.0);
                        p.l(width - 2.0 * r, 0.0);
                        p.a(r, true, width - r, r);
                        p.l(width - r, track - r);
                        p.a(r, false, width, track);
                    });
                }
            }
        }
        self.o.push_str("</g>");
    }

    /// a terminal's, nonterminal's or special's box and text, with its top left at (`ax`, `ay`)
    fn boxed(&mut self, l: &Lay<'_>, ax: f64, ay: f64) {
        let c = &self.c;
        let (fill, stroke, text) = match l.k {
            K::Terminal => (&c.t_fill, &c.t_stroke, &c.t_text),
            K::Nonterminal => (&c.n_fill, &c.n_stroke, &c.n_text),
            _ => (&c.s_fill, &c.s_stroke, &c.s_text),
        };
        let h = l.up + l.down;
        let _ = write!(self.o, "<rect x=\"0\" y=\"0\" width=\"");
        num(&mut self.o, l.w);
        self.o.push_str("\" height=\"");
        num(&mut self.o, h);
        self.o.push('"');
        if l.k == K::Terminal {
            let _ = write!(self.o, " rx=\"{CORNER}\" ry=\"{CORNER}\"");
        }
        let _ = write!(self.o, " fill=\"{fill}\" stroke=\"{stroke}\"");
        if l.k == K::Special {
            self.o.push_str(" stroke-dasharray=\"5,3\"");
        }
        self.o.push_str("/>");
        let half = self.half;
        self.ext.add(ax - half, ay - half);
        self.ext.add(ax + l.w + half, ay + h + half);
        if l.blank {
            return;
        }
        let keep = l.k == K::Terminal && (l.text.starts_with(' ') || l.text.ends_with(' ') || l.text.contains("  "));
        let _ = write!(self.o, "<text fill=\"{text}\" x=\"");
        num(&mut self.o, l.w / 2.0);
        self.o.push_str("\" y=\"");
        num(&mut self.o, h / 2.0);
        self.o.push_str("\" text-anchor=\"middle\" dominant-baseline=\"middle\"");
        if keep {
            self.o.push_str(" xml:space=\"preserve\"");
        }
        self.o.push('>');
        if l.wrap {
            self.o.push_str("? ");
        }
        esc(&l.text, &mut self.o);
        if l.wrap {
            self.o.push_str(" ?");
        }
        self.o.push_str("</text>");
    }
}

/// writes one path's data, and reaches the viewBox over each point
struct Pen<'a> {
    o: &'a mut String,
    gx: f64,
    gy: f64,
    ext: &'a mut Extent,
    half: f64,
}

impl Pen<'_> {
    fn pt(&mut self, x: f64, y: f64) {
        num(self.o, x);
        self.o.push(',');
        num(self.o, y);
        let h = self.half;
        self.ext.add(self.gx + x - h, self.gy + y - h);
        self.ext.add(self.gx + x + h, self.gy + y + h);
    }

    fn m(&mut self, x: f64, y: f64) {
        self.o.push('M');
        self.pt(x, y);
    }

    fn l(&mut self, x: f64, y: f64) {
        self.o.push('L');
        self.pt(x, y);
    }

    /// a quarter-circle corner to (`x`, `y`); `sweep` is SVG's sweep flag
    fn a(&mut self, r: f64, sweep: bool, x: f64, y: f64) {
        self.o.push('A');
        num(self.o, r);
        self.o.push(',');
        num(self.o, r);
        self.o.push_str(if sweep { " 0 0,1 " } else { " 0 0,0 " });
        self.pt(x, y);
    }
}

/// `theme`: a preset name. `fast` skips nothing here (the drawing is linear already).
pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_with(src, &Limits::MERMAID)?;
    let (cfg, overrides) = config(src, theme);
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics, cfg.font);
    let t1 = crate::clock::Instant::now();
    let mut lay = Layout { cfg, tm: &tm, lays: Vec::with_capacity(64), kid_ix: Vec::new(), aux: Vec::new(), notes: vec![], markup: false };
    let roots: Vec<usize> = doc.rules.iter().map(|r| lay.expression(&r.definition)).collect();
    let t2 = crate::clock::Instant::now();
    let svg = write_svg(&doc, &lay, &roots, &look, &tm, &overrides);
    let mut notes = std::mem::take(&mut lay.notes);
    if lay.markup {
        notes.push("a special's text with markup (`<br>`, `<b>`, Markdown) is drawn as written".into());
    }
    let ms = |a: crate::clock::Instant, b: crate::clock::Instant| b.duration_since(a).as_secs_f64() * 1000.0;
    let t3 = crate::clock::Instant::now();
    Ok(Rendered { svg, notes, phases: (ms(t0, t1), ms(t1, t2), ms(t2, t3)) })
}

/// the themes of Mermaid's classic family draw in 16 px text, the others in 14 px
const CLASSIC: [&str; 5] = ["classic", "classic-dark", "forest", "neutral", "base"];

/// colour overrides from the `railroad` section: key, and where each goes
type Overrides = Vec<(String, String)>;

/// the lengths, font size and colours of the diagram's `railroad` config section
fn config(src: &str, theme: &str) -> (Cfg, Overrides) {
    let mut cfg = DEFAULTS;
    let set = super::prep::settings(src);
    let name = set.theme.as_deref().unwrap_or(theme);
    cfg.font = if CLASSIC.contains(&name) { 16.0 } else { FONT };
    let mut colours = vec![];
    let s = &set.railroad;
    let len = |name: &str| -> Option<f64> {
        let n = match s.get(name) {
            Some(serde_json::Value::Number(n)) => n.as_f64(),
            Some(serde_json::Value::String(t)) => t.trim().parse::<f64>().ok().or_else(|| t.trim().trim_end_matches("px").parse::<f64>().ok()),
            _ => None,
        };
        n.filter(|n| n.is_finite() && *n >= 0.0 && *n < MAX_LENGTH)
    };
    for (name, into) in [("padding", &mut cfg.padding), ("verticalSeparation", &mut cfg.vs), ("horizontalSeparation", &mut cfg.hs), ("arcRadius", &mut cfg.r), ("strokeWidth", &mut cfg.stroke), ("markerRadius", &mut cfg.marker)] {
        if let Some(n) = len(name) {
            *into = n;
        }
    }
    if let Some(n) = len("fontSize").filter(|n| *n > 0.0) {
        cfg.font = n;
    }
    for key in ["terminalFill", "terminalStroke", "terminalTextColor", "nonTerminalFill", "nonTerminalStroke", "nonTerminalTextColor", "lineColor", "markerFill", "specialFill", "specialStroke", "ruleNameColor"] {
        if let Some(c) = s.get(key).and_then(|v| v.as_str()).and_then(|c| crate::look::parse_color(c.trim())) {
            colours.push((key.to_string(), c));
        }
    }
    (cfg, colours)
}

fn write_svg(doc: &Document, lay: &Layout<'_>, roots: &[usize], look: &Look, tm: &Tm<'_>, overrides: &Overrides) -> String {
    let cfg = lay.cfg;
    let c = Colours {
        line: look.line.clone(),
        t_fill: look.cluster_fill.clone(),
        t_stroke: look.cluster_stroke.clone(),
        t_text: look.cluster_text.clone(),
        n_fill: look.node_fill.clone(),
        n_stroke: look.node_stroke.clone(),
        n_text: look.node_text.clone(),
        s_fill: look.note_fill.clone(),
        s_stroke: look.note_stroke.clone(),
        s_text: look.note_text.clone(),
        name: look.text.clone(),
        marker: look.line.clone(),
    };
    let mut c = c;
    for (k, v) in overrides {
        let slot = match k.as_str() {
            "terminalFill" => &mut c.t_fill,
            "terminalStroke" => &mut c.t_stroke,
            "terminalTextColor" => &mut c.t_text,
            "nonTerminalFill" => &mut c.n_fill,
            "nonTerminalStroke" => &mut c.n_stroke,
            "nonTerminalTextColor" => &mut c.n_text,
            "lineColor" => &mut c.line,
            "specialFill" => &mut c.s_fill,
            "specialStroke" => &mut c.s_stroke,
            "ruleNameColor" => &mut c.name,
            "markerFill" => &mut c.marker,
            _ => continue,
        };
        *slot = v.clone();
    }
    let mut w = Writer { lay, look, o: String::with_capacity(512 + lay.lays.len() * 260), ext: Extent { x0: 0.0, y0: 0.0, x1: 0.0, y1: 0.0 }, half: cfg.stroke / 2.0, c };
    let _ = w.look;
    // rules
    let mut y = cfg.padding;
    let mut widest = 0.0f64;
    let mut body = String::new();
    for (rule, &root) in doc.rules.iter().zip(roots) {
        let def = &lay.lays[root];
        let name = format!("{} =", rule.name);
        let name_w = tm.bold(&name);
        let marker_x = name_w + NAME_GAP;
        let def_x = marker_x + DEF_GAP;
        let baseline = MIN_BASELINE.max(def.up);
        let def_y = baseline - def.up;
        let def_end = def_x + def.w;
        let end_x = def_end + END_GAP;
        let height = MIN_RULE.max(def_y + def.up + def.down + 2.0 * cfg.padding);
        let width = end_x + cfg.marker;
        w.o.clear();
        let _ = write!(w.o, "<g class=\"railroad-rule\" data-ast=\"");
        esc(&rule.ast_id, &mut w.o);
        w.o.push_str("\" transform=\"translate(0,");
        num(&mut w.o, y);
        w.o.push_str(")\"><g transform=\"translate(");
        num(&mut w.o, def_x);
        w.o.push(',');
        num(&mut w.o, def_y);
        w.o.push_str(")\">");
        w.expression(root, 0.0, 0.0, def_x, y + def_y, false);
        w.o.push_str("</g>");
        let _ = write!(w.o, "<g class=\"railroad-rule-name-group\"><text class=\"railroad-rule-name\" font-weight=\"bold\" fill=\"{}\" x=\"0\" y=\"", w.c.name);
        num(&mut w.o, baseline);
        w.o.push_str("\">");
        esc(&name, &mut w.o);
        w.o.push_str("</text></g>");
        // the name reaches the left edge and about a line above and below its baseline
        w.ext.add(0.0, y + baseline - tm.lh() * 0.8);
        w.ext.add(name_w, y + baseline + tm.lh() * 0.25);
        for (cls, cx) in [("railroad-start", marker_x), ("railroad-end", end_x)] {
            let _ = write!(w.o, "<g class=\"{cls}\"><circle cx=\"");
            num(&mut w.o, cx);
            w.o.push_str("\" cy=\"");
            num(&mut w.o, baseline);
            w.o.push_str("\" r=\"");
            num(&mut w.o, cfg.marker);
            let _ = write!(w.o, "\" fill=\"{}\"/></g>", w.c.marker);
            w.ext.add(cx - cfg.marker, y + baseline - cfg.marker);
            w.ext.add(cx + cfg.marker, y + baseline + cfg.marker);
        }
        w.path(0.0, y, |p| {
            p.m(marker_x + cfg.marker, baseline);
            p.l(def_x, baseline);
        });
        w.path(0.0, y, |p| {
            p.m(def_end, baseline);
            p.l(end_x - cfg.marker, baseline);
        });
        w.o.push_str("</g>");
        body.push_str(&w.o);
        y += height + cfg.vs;
        widest = widest.max(width);
    }
    let (cw, ch) = if doc.rules.is_empty() { (200.0, 100.0) } else { (widest + 2.0 * cfg.padding, y + cfg.padding) };
    // the canvas grows to cover everything drawn, half the stroke included
    let (x0, y0) = (w.ext.x0.min(0.0), w.ext.y0.min(0.0));
    let (x1, y1) = (w.ext.x1.max(cw), w.ext.y1.max(ch));
    let (vw, vh) = (x1 - x0, y1 - y0);
    let mut o = String::with_capacity(body.len() + 512);
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"");
    for (i, v) in [x0, y0, vw, vh].into_iter().enumerate() {
        if i > 0 {
            o.push(' ');
        }
        num(&mut o, v);
    }
    o.push_str("\" width=\"");
    num(&mut o, vw);
    o.push_str("\" height=\"");
    num(&mut o, vh);
    let _ = write!(o, "\" role=\"img\" aria-roledescription=\"{}\" font-family=\"{}\" font-size=\"{}\" stroke-width=\"", doc.notation, look.font.replace('"', "&quot;"), tm.size);
    num(&mut o, cfg.stroke);
    o.push_str("\">");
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
    num(&mut o, x0);
    o.push_str("\" y=\"");
    num(&mut o, y0);
    o.push_str("\" width=\"");
    num(&mut o, vw);
    o.push_str("\" height=\"");
    num(&mut o, vh);
    let _ = write!(o, "\" fill=\"{}\"/>", look.bg);
    o.push_str(&body);
    o.push_str("</svg>");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_every_notation() {
        for src in [
            "railroad-beta\nexpr = sequence(nonterminal(\"term\"), zeroOrMore(terminal(\"+\"))) ;\nterm = choice(terminal(\"1\"), special(\"digit\"), optional(nonterminal(\"expr\"))) ;",
            "railroad-ebnf-beta\na = \"x\" , { b | c } , [ d ] - e ;",
            "railroad-abnf-beta\na = 1*3b / %x41-5A ;\n",
            "railroad-peg-beta\nA <- !\"x\" . (B / C)+ ;",
            "railroad-beta",
        ] {
            let r = render(src, "default", false).unwrap();
            assert!(r.svg.starts_with("<svg") && r.svg.ends_with("</svg>"), "{src}");
        }
    }

    #[test]
    fn numbers_print_short() {
        let mut s = String::new();
        for v in [0.0, 1.0, 10.5, 60.1, 28.18, -3.25, 0.004] {
            num(&mut s, v);
            s.push(' ');
        }
        assert_eq!(s, "0 1 10.5 60.1 28.18 -3.25 0 ");
    }
}
