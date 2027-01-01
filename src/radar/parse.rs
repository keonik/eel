//! The radar lexer, parser and model builder (`packages/diagram-radar/src/parser`): the token
//! rules of Mermaid 12's Chevrotain lexer in its order, the recursive-descent parser and the
//! normalisation of curves against axes.

use std::collections::HashMap;

use super::model::*;
use crate::shared::prep::Prepared;
use crate::chartkit::scan::{self, ACC_DESCR, ACC_TITLE, EOF, ERROR, Lx, NEWLINE, OWN, STRING, TITLE, Tok, is_word};
use crate::chartkit::text;

type R<T> = Result<T, String>;

const RADAR_BETA_COLON: u16 = OWN;
const RADAR_BETA: u16 = OWN + 1;
const SHOW_LEGEND: u16 = OWN + 2;
const GRATICULE: u16 = OWN + 3;
const CURVE: u16 = OWN + 4;
const TICKS: u16 = OWN + 5;
const AXIS: u16 = OWN + 6;
const MAX: u16 = OWN + 7;
const MIN: u16 = OWN + 8;
const COLON: u16 = OWN + 9;
const COMMA: u16 = OWN + 10;
const LBRACKET: u16 = OWN + 11;
const RBRACKET: u16 = OWN + 12;
const LBRACE: u16 = OWN + 13;
const RBRACE: u16 = OWN + 14;
const GRATICULE_VALUE: u16 = OWN + 15;
const BOOLEAN: u16 = OWN + 16;
const NUMBER: u16 = OWN + 17;
const ID: u16 = OWN + 18;

/// Langium's ID, `\w(?:[-\w]*\w)?`, from `p` (a `\w`)
fn id_end(lx: &Lx, p: usize) -> usize {
    let mut j = p + 1;
    let mut end = j;
    while j < lx.n {
        let c = lx.b[j];
        if is_word(c) {
            j += 1;
            end = j;
        } else if c == b'-' {
            j += 1;
        } else {
            break;
        }
    }
    end
}

/// NUMBER: `[0-9]+\.[0-9]+(?!\.)|0|[1-9][0-9]*(?!\.)`, with the regex's backtracking
fn number(lx: &mut Lx, p: usize) -> Option<usize> {
    let d = lx.digits(p);
    if lx.at(d) == b'.' && lx.at(d + 1).is_ascii_digit() {
        let f = lx.digits(d + 1);
        if lx.at(f) != b'.' {
            return Some(f);
        }
        if f - (d + 1) >= 2 {
            return Some(f - 1);
        }
    }
    if lx.at(p) == b'0' {
        return Some(p + 1);
    }
    if lx.at(d) != b'.' {
        return Some(d);
    }
    (d - p >= 2).then_some(d - 1)
}

fn lex(text: &str) -> Vec<Tok> {
    const WORDS: [(&str, u16); 7] = [("showLegend", SHOW_LEGEND), ("graticule", GRATICULE), ("curve", CURVE), ("ticks", TICKS), ("axis", AXIS), ("max", MAX), ("min", MIN)];
    const TERMINALS: [(&str, u16); 4] = [("circle", GRATICULE_VALUE), ("polygon", GRATICULE_VALUE), ("true", BOOLEAN), ("false", BOOLEAN)];
    scan::run(text, &[scan::YAML, scan::DIRECTIVE, scan::COMMENT], |lx, p| {
        let c = lx.at(p);
        // `radar-beta:` / `radar-beta`, then the word keywords, each yielding to a longer ID
        if lx.starts(p, "radar-beta") {
            let q = p + 10;
            if lx.at(q) == b':' {
                return Some((RADAR_BETA_COLON, q + 1));
            }
            if lx.boundary(q) {
                return Some((RADAR_BETA, q));
            }
        } else {
            if lx.starts(p, "radar") && crate::shared::prep::at_diagram_start(text, p) && (lx.at(p + 5) == b':' || lx.boundary(p + 5)) {
                return Some((RADAR_BETA, p + 5));
            }
            for (w, k) in WORDS {
                if lx.starts(p, w) {
                    let q = p + w.len();
                    let end = id_end(lx, p);
                    return Some(if end > q { (ID, end) } else { (k, q) });
                }
            }
        }
        let punct = match c {
            b':' => Some(COLON),
            b',' => Some(COMMA),
            b'[' => Some(LBRACKET),
            b']' => Some(RBRACKET),
            b'{' => Some(LBRACE),
            b'}' => Some(RBRACE),
            _ => None,
        };
        if let Some(k) = punct {
            return Some((k, p + 1));
        }
        for (w, k) in TERMINALS {
            if lx.starts(p, w) {
                return Some((k, p + w.len()));
            }
        }
        if let Some(r) = lx.accessibility(p) {
            return Some(r);
        }
        if c.is_ascii_digit() {
            if let Some(e) = number(lx, p) {
                return Some((NUMBER, e));
            }
        }
        if c == b'"' || c == b'\'' {
            if let Some(e) = lx.string(p, c) {
                return Some((STRING, e));
            }
        }
        if is_word(c) {
            return Some((ID, id_end(lx, p)));
        }
        lx.common(p, true)
    })
}

struct P<'a> {
    text: &'a str,
    toks: Vec<Tok>,
    i: usize,
}

impl P<'_> {
    fn kind(&self) -> u16 {
        self.toks[self.i].kind
    }
    fn raw(&self, j: usize) -> std::borrow::Cow<'_, str> {
        text::cook(&self.text[self.toks[j].s..self.toks[j].e])
    }
    fn fail<T>(&self, what: &str) -> R<T> {
        let t = self.toks[self.i];
        let line = self.text[..t.s].matches('\n').count() + 1;
        let found = if t.kind == EOF || t.kind == NEWLINE { "the end of the line".to_string() } else { format!("`{}`", self.raw(self.i).chars().take(24).collect::<String>()) };
        Err(format!("Line {line}: expected {what}, found {found}"))
    }
    fn expect(&mut self, k: u16, what: &str) -> R<usize> {
        if self.kind() != k {
            return self.fail(what);
        }
        self.i += 1;
        Ok(self.i - 1)
    }
    fn skip_newlines(&mut self) {
        while self.kind() == NEWLINE {
            self.i += 1;
        }
    }
    fn eol(&mut self) -> R<()> {
        match self.kind() {
            EOF => Ok(()),
            NEWLINE => {
                self.i += 1;
                Ok(())
            }
            _ => self.fail("a line break (`title`, `accTitle` and `accDescr` end their line)"),
        }
    }
    fn label(&mut self) -> R<(Option<String>, bool)> {
        if self.kind() != LBRACKET {
            return Ok((None, false));
        }
        self.i += 1;
        let s = self.expect(STRING, "a label in quotes")?;
        let raw = self.raw(s).into_owned();
        self.expect(RBRACKET, "`]`")?;
        Ok((Some(text::string_value(&raw)), text::is_markdown_string(&raw)))
    }
}

struct CurveNode {
    name: String,
    label: Option<String>,
    markdown: bool,
    /// `(axis, value)`; the axis is empty for a positional entry
    entries: Vec<(Option<String>, f64)>,
}

pub(super) fn parse(prep: &Prepared, max_nodes: usize) -> R<Document> {
    let start = crate::chartkit::detect_start(&prep.text);
    if !(start.starts_with("radar-beta") || crate::diagrams::word(start, "radar")) {
        return Err("not a radar chart".into());
    }
    let toks = lex(&prep.text);
    let mut p = P { text: &prep.text, toks, i: 0 };
    p.skip_newlines();
    let k = p.kind();
    if k != RADAR_BETA && k != RADAR_BETA_COLON {
        return p.fail("`radar-beta`");
    }
    p.i += 1;
    if k == RADAR_BETA && p.kind() == COLON {
        p.i += 1;
    }

    let mut axes: Vec<(String, Option<String>, bool)> = vec![];
    let mut curves: Vec<CurveNode> = vec![];
    let mut opts: HashMap<&'static str, OptVal> = HashMap::new();
    let (mut title, mut acc_title, mut acc_descr) = (String::new(), String::new(), String::new());
    loop {
        let k = p.kind();
        match k {
            EOF => break,
            NEWLINE => p.i += 1,
            TITLE | ACC_TITLE | ACC_DESCR => {
                let image = p.raw(p.i).into_owned();
                p.i += 1;
                match k {
                    TITLE => title = text::title_value(&image),
                    ACC_TITLE => acc_title = text::acc_title_value(&image),
                    _ => acc_descr = text::acc_descr_value(&image),
                }
                p.eol()?;
            }
            AXIS | CURVE => {
                p.i += 1;
                loop {
                    let n = p.expect(ID, "a name such as `A`")?;
                    let name = p.raw(n).into_owned();
                    let (label, markdown) = p.label()?;
                    if k == AXIS {
                        axes.push((name, label, markdown));
                    } else {
                        p.expect(LBRACE, "`{` and the values")?;
                        p.skip_newlines();
                        let first = p.kind();
                        if first != NUMBER && first != ID {
                            return p.fail("a value such as `42` or `3.5`, or an axis name");
                        }
                        let detailed = first == ID;
                        let mut entries = vec![];
                        loop {
                            if detailed {
                                let a = p.expect(ID, "a name such as `A`")?;
                                let axis = p.raw(a).into_owned();
                                if p.kind() == COLON {
                                    p.i += 1;
                                }
                                let v = p.expect(NUMBER, "a value such as `42` or `3.5`")?;
                                entries.push((Some(axis), p.raw(v).parse().unwrap_or(f64::NAN)));
                            } else {
                                let v = p.expect(NUMBER, "a value such as `42` or `3.5`")?;
                                entries.push((None, p.raw(v).parse().unwrap_or(f64::NAN)));
                            }
                            if p.kind() != COMMA {
                                break;
                            }
                            p.i += 1;
                            p.skip_newlines();
                        }
                        p.skip_newlines();
                        p.expect(RBRACE, "`}`")?;
                        curves.push(CurveNode { name, label, markdown, entries });
                    }
                    if axes.len() + curves.len() > max_nodes {
                        return Err(format!("The chart has more than {max_nodes} axes and curves."));
                    }
                    if p.kind() != COMMA {
                        break;
                    }
                    p.i += 1;
                }
            }
            SHOW_LEGEND | TICKS | MAX | MIN | GRATICULE => loop {
                let k = p.kind();
                let (name, vk): (&'static str, u16) = match k {
                    SHOW_LEGEND => ("showLegend", BOOLEAN),
                    TICKS => ("ticks", NUMBER),
                    MAX => ("max", NUMBER),
                    MIN => ("min", NUMBER),
                    GRATICULE => ("graticule", GRATICULE_VALUE),
                    _ => return p.fail("an option such as `ticks 5` or `showLegend false`"),
                };
                p.i += 1;
                let v = p.expect(vk, "the option's value")?;
                let image = p.raw(v).into_owned();
                opts.insert(
                    name,
                    match vk {
                        NUMBER => OptVal::Num(image.parse().unwrap_or(f64::NAN)),
                        BOOLEAN => OptVal::Bool(image == "true"),
                        _ => OptVal::Grat(if image == "polygon" { "polygon" } else { "circle" }),
                    },
                );
                if p.kind() != COMMA {
                    break;
                }
                p.i += 1;
            },
            _ => {
                let _ = ERROR;
                return p.fail("`axis`, `curve`, an option, `title`, `accTitle:` or `accDescr`");
            }
        }
    }

    // normalise the curves against the axes
    let axis_list: Vec<Axis> = axes.iter().map(|(n, l, m)| Axis { name: n.clone(), label: l.clone().unwrap_or_else(|| n.clone()), markdown: *m }).collect();
    let mut out_curves = Vec::with_capacity(curves.len());
    for c in &curves {
        let entries = if c.entries[0].0.is_none() {
            c.entries.iter().map(|(_, v)| Entry { value: *v }).collect()
        } else {
            if axis_list.is_empty() {
                return Err("Axes must be populated before curves for reference entries".into());
            }
            let mut first: HashMap<&str, f64> = HashMap::new();
            for (a, v) in &c.entries {
                if let Some(a) = a {
                    first.entry(a.as_str()).or_insert(*v);
                }
            }
            let mut es = vec![];
            for a in &axis_list {
                match first.get(a.name.as_str()) {
                    Some(v) => es.push(Entry { value: *v }),
                    None => return Err(format!("Missing entry for axis {}", a.label)),
                }
            }
            es
        };
        out_curves.push(Curve { name: c.name.clone(), label: c.label.clone().unwrap_or_else(|| c.name.clone()), markdown: c.markdown, entries });
    }
    let num = |n: &str| match opts.get(n) {
        Some(OptVal::Num(v)) => Some(*v),
        _ => None,
    };
    let options = Options {
        show_legend: match opts.get("showLegend") {
            Some(OptVal::Bool(b)) => *b,
            _ => true,
        },
        ticks: num("ticks").map_or(5.0, |t| t.min(32.0)),
        max: num("max"),
        min: num("min").unwrap_or(0.0),
        graticule: match opts.get("graticule") {
            Some(OptVal::Grat(g)) => g,
            _ => "circle",
        },
    };
    let title = if title.is_empty() { prep.title.clone() } else { Some(title) };
    Ok(Document { axes: axis_list, curves: out_curves, options, title, acc_title, acc_descr })
}

enum OptVal {
    Num(f64),
    Bool(bool),
    Grat(&'static str),
}
