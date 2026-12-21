//! The parser: recursive descent over the tokens, a port of Mermaid 13's `parser.ts` (v12's
//! `wardley.langium` rule for rule). Unlike v12 it does not stop at the first error: it reports
//! it, skips to the next line break and carries on; a pipeline's braces are a block it recovers
//! inside. The model is then built as v12's `populateDb` built it (`Populate`).

use std::collections::HashMap;

use super::conv::{self, js_num, js_trim};
use super::lex::{K, Tok};
use super::model::*;
use super::prep::Prepared;
use super::Limits;

struct Stop;
type R<T> = Result<T, Stop>;

/// a diagnostic before its line is known
pub(crate) struct Diag {
    pub error: bool,
    pub code: &'static str,
    pub message: String,
    pub at: usize,
}

#[derive(Clone)]
struct Name {
    value: String,
    at: usize,
    drawn: Label,
}

#[derive(Clone, Copy)]
struct Num {
    value: f64,
    at: usize,
}

struct Stage {
    name: Name,
    boundary: Option<Num>,
    second: Option<Name>,
}

struct PipeComp {
    name: Name,
    evolution: Num,
    label: Option<(f64, f64)>,
    at: usize,
}

struct LinkStmt {
    from: Name,
    to: Name,
    from_port: Option<String>,
    to_port: Option<String>,
    arrow: Option<String>,
    link_label: Option<String>,
    drawn_label: Option<String>,
    at: usize,
    quoted: String,
}

enum Stmt {
    Size(Num, Num),
    Evolution(Vec<Stage>),
    Anchor { name: Name, vis: Num, evo: Num, at: usize },
    Component { name: Name, vis: Num, evo: Num, label: Option<(f64, f64)>, strategy: Option<String>, inertia: bool, at: usize },
    Link(LinkStmt),
    Evolve { name: Name, target: Num },
    Pipeline { parent: Name, children: Vec<PipeComp> },
    Note { text: String, drawn: Label, vis: Num, evo: Num },
    Annotations { vis: Num, evo: Num },
    Annotation { number: Num, vis: Num, evo: Num, text: String, drawn: Label },
    Accelerator { name: Name, vis: Num, evo: Num, deaccelerator: bool },
}

const KEYWORD_STARTS: [K; 11] = [K::Size, K::Evolution, K::Anchor, K::Component, K::Evolve, K::Pipeline, K::Note, K::Annotations, K::Annotation, K::Accelerator, K::Deaccelerator];
const LINE_END: [K; 2] = [K::Newline, K::Eof];
const AFTER_COORDINATES: [K; 5] = [K::Label, K::LParen, K::Inertia, K::Newline, K::Eof];
const AFTER_LABEL: [K; 4] = [K::LParen, K::Inertia, K::Newline, K::Eof];
const AFTER_STRATEGY: [K; 4] = [K::Inertia, K::LParen, K::Newline, K::Eof];
const AFTER_TO: [K; 4] = [K::LinkPort, K::LinkLabel, K::Newline, K::Eof];
const AFTER_TO_PORT: [K; 3] = [K::LinkLabel, K::Newline, K::Eof];
const AFTER_PIPELINE_CHILD: [K; 3] = [K::Label, K::Newline, K::Eof];
const AFTER_STAGES: [K; 3] = [K::Arrow, K::Newline, K::Eof];

fn is_name(k: K) -> bool {
    matches!(k, K::String | K::Id | K::Name)
}
fn is_text(k: K) -> bool {
    matches!(k, K::Title | K::AccTitle | K::AccDescr)
}
fn is_keyword_line(k: K) -> bool {
    KEYWORD_STARTS.contains(&k) || is_text(k)
}
fn is_start(k: K) -> bool {
    is_keyword_line(k) || is_name(k)
}

/// what an error message calls the kinds it expected, in the table's order
fn group(k: K) -> (usize, &'static str) {
    match k {
        K::WardleyBeta => (0, "`wardley-beta`"),
        k if KEYWORD_STARTS.contains(&k) => (1, "a statement such as `component Tea [0.5, 0.5]` or `A -> B`"),
        K::Title | K::AccTitle | K::AccDescr => (2, "`title`, `accTitle:` or `accDescr`"),
        K::String | K::Id | K::Name => (3, "a name such as `Tea` or `\"Hot water\"`"),
        K::Decimal => (4, "a decimal such as `0.5`"),
        K::Int => (5, "a whole number such as `10`"),
        K::LBracket => (6, "`[`"),
        K::Comma => (7, "`,`"),
        K::RBracket => (8, "`]`"),
        K::Label => (9, "`label [x, y]`"),
        K::LParen => (10, "a strategy such as `(build)`"),
        K::Strategy => (11, "`build`, `buy`, `outsource` or `market`"),
        K::Inertia => (12, "`inertia`"),
        K::RParen => (13, "`)`"),
        K::Dash => (14, "`-`"),
        K::LinkPort => (15, "a flow such as `+>`"),
        K::Arrow | K::LinkArrow => (16, "an arrow such as `->`"),
        K::LinkLabel => (17, "a link label such as `; label`"),
        K::At => (18, "`@` and a boundary"),
        K::Slash => (19, "`/` and a second name"),
        K::LBrace => (20, "`{`"),
        K::RBrace => (21, "`}`"),
        K::Newline => (22, "a line break"),
        K::Eof => (23, "the end of the text"),
        _ => (99, "something else"),
    }
}

fn expected_names(want: &[K]) -> Vec<&'static str> {
    let mut g: Vec<(usize, &'static str)> = want.iter().map(|&k| group(k)).collect();
    g.sort_unstable();
    g.dedup();
    g.truncate(5);
    g.into_iter().map(|x| x.1).collect()
}

fn format_expected(names: &[&str]) -> String {
    match names.len() {
        0 => "something else".into(),
        1 => names[0].into(),
        n => format!("{} or {}", names[..n - 1].join(", "), names[n - 1]),
    }
}

const PIPELINE_CHILD: &str = "a component such as `component Kettle [0.5]`";

struct Parser<'a> {
    prep: &'a Prepared,
    src: &'a str,
    text: &'a str,
    toks: Vec<Tok>,
    i: usize,
    stmt: usize,
    started: bool,
    in_pipeline: bool,
    description: bool,
    diags: Vec<Diag>,
    children: Vec<Stmt>,
    orphans: Vec<PipeComp>,
    title: String,
    acc_title: String,
    acc_descr: String,
    drawn_title: Option<Label>,
}

fn to_f64(s: &str) -> f64 {
    s.parse::<f64>().unwrap_or(f64::NAN)
}

impl<'a> Parser<'a> {
    fn kind(&self, j: usize) -> K {
        self.toks.get(j).map_or(K::Eof, |t| t.k)
    }
    fn k(&self) -> K {
        self.kind(self.i)
    }
    /// the token's offset in the source
    fn at(&self, j: usize) -> usize {
        self.toks.get(j).map_or(self.src.len(), |t| self.prep.source(t.s as usize))
    }
    fn raw(&self, j: usize) -> &'a str {
        match self.toks.get(j) {
            Some(t) if t.k != K::Newline => &self.text[t.s as usize..t.e as usize],
            _ => "",
        }
    }
    fn displayed(&self, j: usize) -> String {
        conv::display(self.raw(j))
    }
    fn cooked(&self, j: usize) -> String {
        conv::cook(self.raw(j))
    }
    fn found(&self, j: usize) -> String {
        match self.kind(j) {
            K::Eof => "the end of the text".into(),
            K::Newline => "a line break".into(),
            _ => {
                let raw = self.displayed(j);
                let text = js_trim(&raw);
                let line = text.split('\n').next().unwrap_or("");
                let n = line.chars().count();
                if n > 24 || line != text {
                    format!("`{}…`", line.chars().take(24).collect::<String>())
                } else {
                    format!("`{line}`")
                }
            }
        }
    }

    fn error(&mut self, code: &'static str, message: String, at: usize) {
        self.diags.push(Diag { error: true, code, message, at });
    }

    fn line_of(&self, at: usize) -> usize {
        super::line_of(self.src, at)
    }

    fn fail<T>(&mut self, want: &[K], hint: Option<&str>) -> R<T> {
        self.fail_with(want, hint, None)
    }

    fn fail_with<T>(&mut self, want: &[K], hint: Option<&str>, names: Option<Vec<&str>>) -> R<T> {
        if self.k() == K::Error {
            return self.bad_characters();
        }
        self.accessibility_name()?;
        self.report(want, hint, names);
        Err(Stop)
    }

    fn report(&mut self, want: &[K], hint: Option<&str>, names: Option<Vec<&str>>) {
        let names = names.unwrap_or_else(|| expected_names(want));
        let why = match hint {
            Some(h) => Some(h.to_string()),
            None => self.explain(want),
        };
        let message = format!("Expected {}, got {}{}.", format_expected(&names), self.found(self.i), why.map_or(String::new(), |w| format!("; {w}")));
        let at = self.at(self.i);
        self.error("UNEXPECTED", message, at);
    }

    fn bad_characters<T>(&mut self) -> R<T> {
        let text = self.displayed(self.i);
        let at = self.at(self.i);
        let line = self.line_of(at);
        if text.starts_with('"') || text.starts_with('\'') {
            let q = &text[..1];
            self.error("UNCLOSED_STRING", format!("Unclosed quote: the `{q}` at line {line} has no closing `{q}`. Add `{q}` after the text."), at);
            return Err(Stop);
        }
        let shown: String = if text.chars().count() > 24 { format!("{}…", text.chars().take(24).collect::<String>()) } else { text.clone() };
        self.error("UNEXPECTED_CHARACTER", format!("Unexpected character `{shown}`."), at);
        Err(Stop)
    }

    /// a statement that starts with `accDescr` or `accTitle` read as a name
    fn accessibility_name(&mut self) -> R<()> {
        if !self.started || self.kind(self.stmt) != K::Id || self.i > self.stmt + 1 {
            return Ok(());
        }
        let word = self.displayed(self.stmt);
        if word != "accDescr" && word != "accTitle" {
            return Ok(());
        }
        let at = self.at(self.stmt);
        let block = word == "accDescr" && self.kind(self.stmt + 1) == K::LBrace;
        if block {
            self.description = true;
        }
        let line = self.line_of(at);
        if word == "accDescr" && block {
            self.error("UNCLOSED_ACC_DESCR", format!("Unclosed accessible description: the `accDescr {{` at line {line} has no closing `}}`. Write `accDescr {{ … }}` or `accDescr: …`."), at);
        } else {
            self.error("UNEXPECTED", format!("Expected `:` after `{word}`; write it as `{word}: …`."), at);
        }
        Err(Stop)
    }

    fn explain(&self, want: &[K]) -> Option<String> {
        let k = self.k();
        let wants_name = want.iter().any(|&w| is_name(w));
        let keyword_prefix = |k: K| matches!(k, K::Strategy | K::WardleyBeta | K::Title | K::Label | K::Inertia) || KEYWORD_STARTS.contains(&k);
        if wants_name && keyword_prefix(k) {
            let word = if k == K::Title { "title".to_string() } else { self.displayed(self.i) };
            return Some(format!("`{word}` is a keyword, and an unquoted name cannot be or start with one: quote it, as `\"{word}\"`"));
        }
        if want.contains(&K::Decimal) && !want.contains(&K::Int) && k == K::Int {
            return Some("a coordinate is a decimal with a `.`, such as `0.5`: write `1.0` for 1 and `0.0` for 0".into());
        }
        if want.contains(&K::Int) && !want.contains(&K::Decimal) && k == K::Decimal {
            return Some("this is a whole number, without a `.`".into());
        }
        if k == K::WardleyBeta {
            return Some("a map has one `wardley-beta`, at its start".into());
        }
        if self.in_pipeline {
            if k == K::Comma && want.contains(&K::RBracket) {
                return Some("a pipeline component has one coordinate, its evolution (its visibility is the pipeline's): `component Kettle [0.5]`".into());
            }
            if k == K::RBrace && want.contains(&K::Newline) {
                return Some("the `}` goes on a line of its own".into());
            }
            if (k == K::LParen || k == K::Inertia) && want.contains(&K::Newline) {
                return Some("a pipeline component has no strategy or `inertia`".into());
            }
            if k == K::RBrace {
                return Some("a pipeline has at least one component".into());
            }
        }
        if want.contains(&K::Newline) && is_keyword_line(k) {
            return Some("each statement goes on a line of its own".into());
        }
        if k == K::RBrace {
            return Some("this `}` closes no pipeline".into());
        }
        None
    }

    fn line_start(&self, mut j: usize) -> usize {
        while self.kind(j) == K::Newline {
            j += 1;
        }
        j
    }

    fn recover(&mut self) {
        let mut continued = self.k() == K::Newline;
        let description = std::mem::take(&mut self.description);
        loop {
            let k = self.k();
            if k == K::Eof {
                return;
            }
            if k == K::Newline {
                let j = self.line_start(self.i);
                let next = self.kind(j);
                if if description { is_keyword_line(next) } else { !continued || is_start(next) } {
                    return;
                }
                continued = false;
                self.i = j;
                continue;
            }
            self.i += 1;
        }
    }

    fn statement(&mut self, rule: impl FnOnce(&mut Self) -> R<()>) {
        self.stmt = self.i;
        if rule(self).is_err() {
            self.recover();
        }
    }

    fn expect(&mut self, kind: K, hint: Option<&str>) -> R<usize> {
        if self.k() != kind {
            return self.fail(&[kind], hint);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn accept(&mut self, kind: K) -> bool {
        if self.k() != kind {
            return false;
        }
        self.i += 1;
        true
    }

    fn name(&mut self) -> R<Name> {
        let k = self.k();
        if !is_name(k) {
            return self.fail(&[K::String, K::Id, K::Name], None);
        }
        let j = self.i;
        self.i += 1;
        let at = self.at(j);
        let shown = self.displayed(j);
        if k == K::String {
            let quote = self.raw(j).chars().next().unwrap_or('"');
            return Ok(Name { value: conv::unquote(&shown), at, drawn: quoted_label(&self.cooked(j), quote) });
        }
        Ok(Name { value: shown, at, drawn: Label::plain(self.cooked(j)) })
    }

    fn number(&mut self, kind: K, hint: Option<&str>) -> R<Num> {
        let j = self.expect(kind, hint)?;
        Ok(Num { value: to_f64(&self.displayed(j)), at: self.at(j) })
    }

    fn coordinate(&mut self) -> R<Num> {
        let k = self.k();
        if k != K::Decimal && k != K::Int {
            return self.fail(&[K::Decimal, K::Int], None);
        }
        let n = Num { value: to_f64(&self.displayed(self.i)), at: self.at(self.i) };
        self.i += 1;
        Ok(n)
    }

    fn coordinates(&mut self) -> R<(Num, Num)> {
        self.expect(K::LBracket, None)?;
        let v = self.number(K::Decimal, None)?;
        self.expect(K::Comma, None)?;
        let e = self.number(K::Decimal, None)?;
        self.expect(K::RBracket, None)?;
        Ok((v, e))
    }

    fn eol(&mut self, next: &[K], hint: Option<&str>) -> R<()> {
        let k = self.k();
        if k == K::Eof {
            return Ok(());
        }
        if k != K::Newline {
            return self.fail(next, hint);
        }
        self.i += 1;
        Ok(())
    }

    fn header(&mut self) -> R<()> {
        while self.k() == K::Newline {
            self.i += 1;
        }
        if self.k() != K::WardleyBeta {
            let raw = if self.k() == K::Name { self.displayed(self.i) } else { String::new() };
            let hint = if raw.to_lowercase().starts_with("wardley-beta") { "a Wardley map starts with `wardley-beta`, in lower case" } else { "a Wardley map starts with `wardley-beta`" };
            return self.fail(&[K::WardleyBeta], Some(hint));
        }
        self.i += 1;
        Ok(())
    }

    fn document(&mut self) {
        self.started = true;
        loop {
            let k = self.k();
            if k == K::Eof {
                return;
            }
            if k == K::Newline {
                self.i += 1;
                continue;
            }
            self.statement(|p| p.dispatch(k));
        }
    }

    fn dispatch(&mut self, k: K) -> R<()> {
        match k {
            K::Title | K::AccTitle | K::AccDescr => self.text(k),
            K::Size => self.size(),
            K::Evolution => self.evolution(),
            K::Anchor => self.anchor(),
            K::Component => self.component(),
            K::Evolve => self.evolve(),
            K::Pipeline => self.pipeline(),
            K::Note => self.note(),
            K::Annotations => self.annotations(),
            K::Annotation => self.annotation(),
            K::Accelerator | K::Deaccelerator => self.accelerator(k),
            k if is_name(k) => self.link(),
            _ => {
                let mut want: Vec<K> = KEYWORD_STARTS.to_vec();
                want.extend([K::Title, K::AccTitle, K::AccDescr, K::String, K::Id, K::Name, K::Newline, K::Eof]);
                self.fail(&want, None)
            }
        }
    }

    fn size(&mut self) -> R<()> {
                self.i += 1;
        self.expect(K::LBracket, None)?;
        let hint = "a size is whole pixels, such as `size [1100, 800]`";
        let w = self.number(K::Int, Some(hint))?;
        self.expect(K::Comma, None)?;
        let h = self.number(K::Int, Some(hint))?;
        self.expect(K::RBracket, None)?;
        self.eol(&LINE_END, None)?;
        self.children.push(Stmt::Size(w, h));
        Ok(())
    }

    fn evolution(&mut self) -> R<()> {
        self.i += 1;
        let mut stages = vec![self.stage()?];
        self.expect(K::Arrow, Some("an evolution has at least two stages, joined by `->`"))?;
        stages.push(self.stage()?);
        while self.accept(K::Arrow) {
            stages.push(self.stage()?);
        }
        self.eol(&LINE_END, None)?;
        let _ = AFTER_STAGES;
        self.children.push(Stmt::Evolution(stages));
        Ok(())
    }

    fn stage(&mut self) -> R<Stage> {
        let name = self.name()?;
        let boundary = if self.accept(K::At) { Some(self.number(K::Decimal, None)?) } else { None };
        let second = if self.accept(K::Slash) { Some(self.name()?) } else { None };
        Ok(Stage { name, boundary, second })
    }

    fn anchor(&mut self) -> R<()> {
        let at = self.at(self.i);
        self.i += 1;
        let name = self.name()?;
        let (vis, evo) = self.coordinates()?;
        let hint = if self.k() == K::Label { Some("an anchor has no `label`") } else { None };
        self.eol(&LINE_END, hint)?;
        self.children.push(Stmt::Anchor { name, vis, evo, at });
        Ok(())
    }

    fn label_offset(&mut self) -> R<(f64, f64)> {
        self.i += 1;
        let hint = "a label offset is whole pixels, such as `label [-10, 5]`";
        self.expect(K::LBracket, None)?;
        let sx = if self.accept(K::Dash) { -1.0 } else { 1.0 };
        let x = self.number(K::Int, Some(hint))?;
        self.expect(K::Comma, None)?;
        let sy = if self.accept(K::Dash) { -1.0 } else { 1.0 };
        let y = self.number(K::Int, Some(hint))?;
        self.expect(K::RBracket, None)?;
        Ok((sx * x.value, sy * y.value))
    }

    fn component(&mut self) -> R<()> {
        let at = self.at(self.i);
        self.i += 1;
        let name = self.name()?;
        let (vis, evo) = self.coordinates()?;
        let mut label = None;
        let mut strategy = None;
        let mut inertia = false;
        if self.k() == K::Label {
            label = Some(self.label_offset()?);
        }
        if self.k() == K::LParen && self.kind(self.i + 1) == K::Strategy {
            self.i += 1;
            strategy = Some(self.displayed(self.i));
            self.i += 1;
            self.expect(K::RParen, None)?;
        }
        if self.k() == K::Inertia {
            self.i += 1;
            inertia = true;
        } else if self.k() == K::LParen && self.kind(self.i + 1) == K::Inertia {
            self.i += 2;
            self.expect(K::RParen, None)?;
            inertia = true;
        }
        let next: &[K] = if inertia {
            &LINE_END
        } else if strategy.is_some() {
            &AFTER_STRATEGY
        } else if label.is_some() {
            &AFTER_LABEL
        } else {
            &AFTER_COORDINATES
        };
        self.eol(next, None)?;
        self.children.push(Stmt::Component { name, vis, evo, label, strategy, inertia, at });
        Ok(())
    }

    fn link(&mut self) -> R<()> {
        let first = self.i;
        let from = self.name()?;
        let mut from_port = None;
        if self.k() == K::LinkPort {
            from_port = Some(self.displayed(self.i));
            self.i += 1;
        }
        let mut arrow: Option<usize> = None;
        let mut arrow_text = None;
        if self.k() == K::LinkArrow || self.k() == K::Arrow {
            arrow = Some(self.i);
            arrow_text = Some(self.displayed(self.i));
            self.i += 1;
        }
        if !is_name(self.k()) {
            if arrow_text.is_some() {
                return self.fail(&[K::String, K::Id, K::Name], None);
            }
            let mut want = vec![K::LinkArrow, K::Arrow, K::String, K::Id, K::Name];
            if from_port.is_none() {
                want.insert(0, K::LinkPort);
            }
            let hint = if self.k() == K::Newline || self.k() == K::Eof { if from.drawn.markdown.is_none() && js_trim(&from.value).contains([' ', '\t']) && self.kind(first) == K::Name { Some(format!("`{}` is one name: join two names with an arrow, such as `A -> B` (only quoted names may go without one)", from.value)) } else { Some("a link joins two names, such as `A -> B`".to_string()) } } else { None };
            return self.fail(&want, hint.as_deref());
        }
        let to = self.name()?;
        let mut to_port = None;
        if self.k() == K::LinkPort {
            to_port = Some(self.displayed(self.i));
            self.i += 1;
        }
        let mut link_label = None;
        if self.k() == K::LinkLabel {
            link_label = Some(js_trim(&self.displayed(self.i)[1..]).to_string());
            self.i += 1;
        }
        // the drawn label: the arrow's `+'…'`, else the `; label` as the label rule reads it
        let from_arrow = arrow.and_then(|a| arrow_flow(&self.cooked(a)).1);
        let drawn_label = from_arrow.or_else(|| link_label.as_ref().map(|_| js_trim(&self.cooked(self.i - 1)[1..]).to_string()));
        let end_tok = self.i.saturating_sub(1);
        if link_label.is_some() {
            self.eol(&LINE_END, None)?;
        } else {
            let next: &[K] = if to_port.is_some() { &AFTER_TO_PORT } else { &AFTER_TO };
            self.eol(next, None)?;
        }
        let start_t = self.toks[first].s as usize;
        let end_t = self.toks[end_tok.min(self.toks.len() - 1)].e as usize;
        let quoted = if arrow.is_some() { format!("{} -> {}", from.value, to.value) } else { js_trim(&conv::display(&self.text[start_t..end_t.max(start_t)])).to_string() };
        let at = from.at;
        self.children.push(Stmt::Link(LinkStmt { from, to, from_port, to_port, arrow: arrow_text, link_label, drawn_label, at, quoted }));
        let _ = AFTER_TO;
        Ok(())
    }

    fn evolve(&mut self) -> R<()> {
                self.i += 1;
        let name = self.name()?;
        let target = self.number(K::Decimal, None)?;
        self.eol(&LINE_END, None)?;
        self.children.push(Stmt::Evolve { name, target });
        Ok(())
    }

    fn pipeline(&mut self) -> R<()> {
        self.i += 1;
        let mut parent: Option<Name> = None;
        let mut brace: Option<usize> = None;
        let r = self.pipeline_header(&mut parent, &mut brace);
        if r.is_err() {
            if brace.is_none() {
                brace = self.open_brace();
            }
            if brace.is_none() {
                self.recover();
                return Ok(());
            }
            self.skip_line();
        }
        let brace = brace.unwrap_or(0);
        let (children, closed) = self.pipeline_body(parent.as_ref(), brace);
        match parent {
            None => self.orphans.extend(children),
            Some(parent) => self.children.push(Stmt::Pipeline { parent, children }),
        }
        if closed {
            self.eol(&LINE_END, Some("the `}` of a pipeline ends its line"))?;
        }
        Ok(())
    }

    fn pipeline_header(&mut self, parent: &mut Option<Name>, brace: &mut Option<usize>) -> R<()> {
        *parent = Some(self.name()?);
        if self.k() != K::LBrace {
            let next = self.line_start(self.i);
            let hint = if self.k() == K::Newline && self.kind(next) == K::LBrace { Some("a pipeline's `{` goes on the line of its name") } else { None };
            return self.fail(&[K::LBrace], hint);
        }
        *brace = Some(self.at(self.i));
        self.i += 1;
        if self.k() != K::Eof {
            self.expect(K::Newline, Some("the components of a pipeline start on the line after its `{`"))?;
        }
        Ok(())
    }

    fn open_brace(&mut self) -> Option<usize> {
        let mut j = self.i;
        while !matches!(self.kind(j), K::Newline | K::Eof | K::LBrace) {
            j += 1;
        }
        if self.kind(j) != K::LBrace {
            j = self.line_start(j);
        }
        if self.kind(j) != K::LBrace {
            return None;
        }
        self.i = j + 1;
        Some(self.at(j))
    }

    fn skip_line(&mut self) -> bool {
        let mut brace = false;
        loop {
            let k = self.k();
            if k == K::Newline || k == K::Eof {
                return brace;
            }
            if k == K::RBrace {
                brace = true;
            }
            self.i += 1;
        }
    }

    fn pipeline_body(&mut self, parent: Option<&Name>, brace: usize) -> (Vec<PipeComp>, bool) {
        let mut children = Vec::new();
        let mut failed = false;
        self.in_pipeline = true;
        let out = loop {
            while self.k() == K::Newline {
                self.i += 1;
            }
            let k = self.k();
            if k == K::RBrace {
                if children.is_empty() && !failed {
                    self.report(&[K::Component], None, Some(vec![PIPELINE_CHILD]));
                }
                self.i += 1;
                break (children, true);
            }
            if k == K::Eof || (is_start(k) && k != K::Component) {
                self.unclosed(parent, brace);
                break (children, false);
            }
            self.stmt = self.i;
            let r = (|| -> R<PipeComp> {
                if k != K::Component {
                    return self.fail_with(&[K::Component, K::RBrace], None, Some(vec![PIPELINE_CHILD, "`}`"]));
                }
                self.pipeline_component()
            })();
            match r {
                Ok(c) => children.push(c),
                Err(Stop) => {
                    failed = true;
                    if self.skip_line() {
                        break (children, false);
                    }
                }
            }
        };
        self.in_pipeline = false;
        out
    }

    fn pipeline_component(&mut self) -> R<PipeComp> {
        let at = self.at(self.i);
        self.i += 1;
        let name = self.name()?;
        self.expect(K::LBracket, None)?;
        let evolution = self.number(K::Decimal, None)?;
        self.expect(K::RBracket, None)?;
        let label = if self.k() == K::Label { Some(self.label_offset()?) } else { None };
        let _ = AFTER_PIPELINE_CHILD;
        if self.k() != K::Eof {
            self.expect(K::Newline, None)?;
        }
        Ok(PipeComp { name, evolution, label, at })
    }

    fn unclosed(&mut self, parent: Option<&Name>, brace: usize) {
        let of = parent.map_or(String::new(), |p| format!(" of `pipeline {}`", p.value));
        let line = self.line_of(brace);
        self.error("UNCLOSED_PIPELINE", format!("Unclosed pipeline: the `{{`{of} at line {line} has no `}}`. Add a line with `}}` after its components."), brace);
    }

    fn note(&mut self) -> R<()> {
                self.i += 1;
        if self.k() != K::String {
            return self.fail_with(&[K::String], None, Some(vec!["a text in quotes, such as `\"Note\"`"]));
        }
        let quote = self.raw(self.i).chars().next().unwrap_or('"');
        let drawn = quoted_label(&self.cooked(self.i), quote);
        let text = conv::unquote(&self.displayed(self.i));
        self.i += 1;
        let (vis, evo) = self.coordinates()?;
        self.eol(&LINE_END, None)?;
        self.children.push(Stmt::Note { text, drawn, vis, evo });
        Ok(())
    }

    fn annotations(&mut self) -> R<()> {
                self.i += 1;
        self.expect(K::LBracket, None)?;
        let vis = self.coordinate()?;
        self.expect(K::Comma, None)?;
        let evo = self.coordinate()?;
        self.expect(K::RBracket, None)?;
        self.eol(&LINE_END, None)?;
        self.children.push(Stmt::Annotations { vis, evo });
        Ok(())
    }

    fn annotation(&mut self) -> R<()> {
                self.i += 1;
        let number = self.number(K::Int, Some("an annotation has a whole number, such as `annotation 1, [0.5, 0.5] \"Text\"`"))?;
        self.expect(K::Comma, None)?;
        self.expect(K::LBracket, None)?;
        let vis = self.coordinate()?;
        self.expect(K::Comma, None)?;
        let evo = self.coordinate()?;
        self.expect(K::RBracket, None)?;
        if self.k() != K::String {
            return self.fail_with(&[K::String], None, Some(vec!["a text in quotes, such as `\"Annotation\"`"]));
        }
        let quote = self.raw(self.i).chars().next().unwrap_or('"');
        let drawn = quoted_label(&self.cooked(self.i), quote);
        let text = conv::unquote(&self.displayed(self.i));
        self.i += 1;
        self.eol(&LINE_END, None)?;
        self.children.push(Stmt::Annotation { number, vis, evo, text, drawn });
        Ok(())
    }

    fn accelerator(&mut self, k: K) -> R<()> {
                self.i += 1;
        let name = self.name()?;
        let (vis, evo) = self.coordinates()?;
        self.eol(&LINE_END, None)?;
        self.children.push(Stmt::Accelerator { name, vis, evo, deaccelerator: k == K::Deaccelerator });
        Ok(())
    }

    fn text(&mut self, k: K) -> R<()> {
        let j = self.i;
        self.i += 1;
        let shown = self.displayed(j);
        match k {
            K::Title => {
                self.title = conv::title_value(&shown);
                self.drawn_title = Some(Label::plain(conv::title_value(&self.cooked(j))));
            }
            K::AccTitle => self.acc_title = conv::acc_title_value(&shown),
            _ => self.acc_descr = conv::acc_descr_value(&shown),
        }
        self.eol(&LINE_END, Some("`title`, `accTitle` and `accDescr` end their line"))
    }
}

fn quoted_label(cooked: &str, quote: char) -> Label {
    let text = conv::unquote(cooked);
    if quote == '"' && text.len() >= 2 && text.starts_with('`') && text.ends_with('`') && !text[1..text.len() - 1].contains('`') {
        return Label { text: text[1..text.len() - 1].to_string(), markdown: Some(true) };
    }
    Label::plain(text)
}

/// `(flow, label)` of an arrow: the label of a `+'…'` arrow, and its flow from the `<>`, `<` or
/// `>` anywhere in the arrow
fn arrow_flow(arrow: &str) -> (Option<&'static str>, Option<String>) {
    if !arrow.starts_with('+') {
        return (None, None);
    }
    let label = if arrow[1..].starts_with('\'') { arrow[2..].find('\'').map(|q| arrow[2..2 + q].to_string()) } else { None };
    if arrow.contains("<>") {
        return (Some("bidirectional"), label);
    }
    if arrow.contains('<') {
        return (Some("backward"), label);
    }
    if arrow.contains('>') {
        return (Some("forward"), label);
    }
    (None, label)
}

fn port_flow(port: Option<&str>) -> Option<&'static str> {
    match port {
        Some("+<>") => Some("bidirectional"),
        Some("+<") => Some("backward"),
        Some("+>") => Some("forward"),
        _ => None,
    }
}

#[derive(Clone)]
struct Draft {
    id: String,
    label: String,
    drawn: Label,
    x: f64,
    y: f64,
    class_name: Option<&'static str>,
    lox: Option<f64>,
    loy: Option<f64>,
    inertia: Option<bool>,
    strategy: Option<String>,
    in_pipeline: bool,
    is_parent: bool,
}

#[derive(Default)]
struct Nodes {
    list: Vec<Draft>,
    by_id: HashMap<String, usize>,
    by_label: Option<HashMap<String, String>>,
}

impl Nodes {
    fn add(&mut self, n: Draft) {
        match self.by_id.get(&n.id) {
            Some(&i) => {
                let old = &self.list[i];
                let merged = Draft {
                    class_name: n.class_name.or(old.class_name),
                    lox: n.lox.or(old.lox),
                    loy: n.loy.or(old.loy),
                    in_pipeline: old.in_pipeline,
                    is_parent: old.is_parent,
                    ..n
                };
                self.list[i] = merged;
            }
            None => {
                self.by_id.insert(n.id.clone(), self.list.len());
                self.list.push(n);
            }
        }
        self.by_label = None;
    }
    fn get(&self, id: &str) -> Option<&Draft> {
        self.by_id.get(id).map(|&i| &self.list[i])
    }
    fn get_mut(&mut self, id: &str) -> Option<&mut Draft> {
        self.by_id.get(id).copied().map(move |i| &mut self.list[i])
    }
    fn has(&self, id: &str) -> bool {
        self.by_id.contains_key(id)
    }
    fn resolve(&mut self, name: &str) -> String {
        if self.by_id.contains_key(name) {
            return name.to_string();
        }
        if self.by_label.is_none() {
            let mut m: HashMap<String, String> = HashMap::new();
            for n in &self.list {
                m.entry(n.label.clone()).or_insert_with(|| n.id.clone());
            }
            self.by_label = Some(m);
        }
        self.by_label.as_ref().and_then(|m| m.get(name)).cloned().unwrap_or_else(|| name.to_string())
    }
}

struct Raised {
    message: String,
    at: usize,
}

struct ReadLink {
    link: Link,
    at: usize,
    from: String,
    to: String,
    quoted: String,
}

struct Populate<'a> {
    nodes: Nodes,
    raised: Vec<(&'static str, Vec<Raised>)>,
    child_of: HashMap<String, String>,
    diags: &'a mut Vec<Diag>,
}

fn pct(value: f64) -> (f64, bool, bool) {
    let fraction = value <= 1.0;
    let percent = if fraction { value * 100.0 } else { value };
    if percent < 0.0 || percent > 100.0 || percent.is_nan() { (100.0, fraction, false) } else { (percent, fraction, true) }
}

fn trimmed(n: &Name) -> Label {
    if n.drawn.markdown.is_some() { n.drawn.clone() } else { Label::plain(js_trim(&n.drawn.text)) }
}

fn written(l: &Label) -> String {
    if l.markdown.is_some() { format!("`{}`", l.text) } else { l.text.clone() }
}

fn stage_label(s: &Stage) -> Label {
    let first = trimmed(&s.name);
    let Some(second) = &s.second else { return first };
    let second = trimmed(second);
    if first.markdown.is_some() && second.markdown.is_some() {
        return Label { text: format!("{} / {}", first.text, second.text), markdown: Some(true) };
    }
    Label::plain(format!("{} / {}", written(&first), written(&second)))
}

impl<'a> Populate<'a> {
    fn raise(&mut self, code: &'static str, message: String, at: usize) {
        match self.raised.iter_mut().find(|(c, _)| *c == code) {
            Some((_, l)) => l.push(Raised { message, at }),
            None => self.raised.push((code, vec![Raised { message, at }])),
        }
    }

    fn percent(&mut self, n: Num, context: &str) -> f64 {
        let (percent, fraction, in_range) = pct(n.value);
        if !in_range {
            self.diags.push(Diag { error: true, code: "WARDLEY_OUT_OF_RANGE", message: format!("{context} must be between 0-1 (decimal) or 0-100 (percentage). Received: {}", js_num(n.value)), at: n.at });
            return percent;
        }
        if !fraction && n.value < 2.0 {
            let v = js_num(n.value);
            self.raise("WARDLEY_COORDINATE_AMBIGUOUS", format!("`{v}` is read as {v} %, not as a fraction: only values up to 1 are fractions of the axis (`1.0` is 100 %). Write the fraction you meant, such as `0.5`, or a percentage of 2 or more."), n.at);
        }
        percent
    }

    fn at(&mut self, vis: Num, evo: Num, context: &str) -> (f64, f64) {
        let x = self.percent(evo, &format!("{context} evolution"));
        let y = self.percent(vis, &format!("{context} visibility"));
        (x, y)
    }

    fn check(&mut self, children: &[PipeComp]) {
        for c in children {
            self.percent(c.evolution, &format!("Pipeline component \"{}\" evolution", c.name.value));
        }
    }
}

fn limit(diags: &mut Vec<Diag>, code: &'static str, what: &str, count: usize, max: usize, at: usize) {
    if count == max.saturating_add(1) {
        diags.push(Diag { error: true, code, message: format!("The diagram has more than {max} {what}."), at });
    }
}

fn build(p: &mut Parser, limits: &Limits, front_title: Option<String>) -> Document {
    let stmts = std::mem::take(&mut p.children);
    let orphans = std::mem::take(&mut p.orphans);
    // the caps
    let (mut nodes_n, mut edges_n) = (0usize, 0usize);
    for s in &stmts {
        match s {
            Stmt::Anchor { at, .. } | Stmt::Component { at, .. } => {
                nodes_n += 1;
                limit(&mut p.diags, "NODE_LIMIT", "anchors and components", nodes_n, limits.max_nodes, *at);
            }
            Stmt::Pipeline { children, .. } => {
                for c in children {
                    nodes_n += 1;
                    limit(&mut p.diags, "NODE_LIMIT", "anchors and components", nodes_n, limits.max_nodes, c.at);
                }
            }
            Stmt::Link(l) => {
                edges_n += 1;
                limit(&mut p.diags, "EDGE_LIMIT", "links", edges_n, limits.max_edges, l.at);
            }
            _ => {}
        }
    }
    let mut pop = Populate { nodes: Nodes::default(), raised: Vec::new(), child_of: HashMap::new(), diags: &mut p.diags };

    let mut size = None;
    for s in &stmts {
        if let Stmt::Size(w, h) = s {
            size = Some(Size { width: w.value, height: h.value });
        }
    }
    let mut evolution = None;
    for s in &stmts {
        if let Stmt::Evolution(stages) = s {
            let names: Vec<String> = stages.iter().map(|s| match &s.second { Some(sec) => format!("{} / {}", js_trim(&s.name.value), js_trim(&sec.value)), None => js_trim(&s.name.value).to_string() }).collect();
            let boundaries: Vec<f64> = stages.iter().filter_map(|s| s.boundary.map(|b| b.value)).collect();
            evolution = Some(Evolution { stages: names, drawn: stages.iter().map(stage_label).collect(), boundaries });
        }
    }
    for s in &stmts {
        if let Stmt::Anchor { name, vis, evo, .. } = s {
            let (x, y) = pop.at(*vis, *evo, &format!("Anchor \"{}\"", name.value));
            pop.nodes.add(Draft { id: name.value.clone(), label: name.value.clone(), drawn: name.drawn.clone(), x, y, class_name: Some("anchor"), lox: None, loy: None, inertia: None, strategy: None, in_pipeline: false, is_parent: false });
        }
    }
    for s in &stmts {
        if let Stmt::Component { name, vis, evo, label, strategy, inertia, .. } = s {
            let (x, y) = pop.at(*vis, *evo, &format!("Component \"{}\"", name.value));
            pop.nodes.add(Draft { id: name.value.clone(), label: name.value.clone(), drawn: name.drawn.clone(), x, y, class_name: Some("component"), lox: label.map(|l| l.0), loy: label.map(|l| l.1), inertia: Some(*inertia), strategy: strategy.clone(), in_pipeline: false, is_parent: false });
        }
    }
    let mut notes = Vec::new();
    for s in &stmts {
        if let Stmt::Note { text, drawn, vis, evo, .. } = s {
            let (x, y) = pop.at(*vis, *evo, &format!("Note \"{text}\""));
            notes.push(Note { text: text.clone(), drawn: drawn.clone(), x, y });
        }
    }

    // pipelines: one per parent, at its first block, with the last block's children
    let mut pipelines: Vec<Pipeline> = Vec::new();
    let mut by_parent: HashMap<String, usize> = HashMap::new();
    for s in &stmts {
        let Stmt::Pipeline { parent, children } = s else { continue };
        let pv = parent.value.as_str();
        let Some(parent_node) = pop.nodes.get(pv) else {
            pop.diags.push(Diag { error: true, code: "WARDLEY_UNKNOWN_PARENT", message: format!("Pipeline \"{pv}\" must reference an existing component with coordinates."), at: parent.at });
            pop.check(children);
            continue;
        };
        let parent_y = parent_node.y;
        let before = by_parent.get(pv).copied();
        if before.is_some() {
            pop.raise("WARDLEY_PIPELINE_REPLACED", format!("A second `pipeline {pv}` replaces the first one's components, which stay on the map outside the pipeline. Write one `pipeline {pv} {{ … }}` with all its components."), parent.at);
        }
        let idx = match before {
            Some(i) => {
                pipelines[i].component_ids = Vec::new();
                i
            }
            None => {
                pipelines.push(Pipeline { node_id: pv.to_string(), component_ids: Vec::new() });
                by_parent.insert(pv.to_string(), pipelines.len() - 1);
                pipelines.len() - 1
            }
        };
        if let Some(n) = pop.nodes.get_mut(pv) {
            n.is_parent = true;
        }
        for c in children {
            let id = format!("{}_{}", pv, c.name.value);
            pop.child_of.entry(c.name.value.clone()).or_insert_with(|| pv.to_string());
            let x = pop.percent(c.evolution, &format!("Pipeline component \"{}\" evolution", c.name.value));
            pop.nodes.add(Draft { id: id.clone(), label: c.name.value.clone(), drawn: c.name.drawn.clone(), x, y: parent_y, class_name: Some("pipeline-component"), lox: c.label.map(|l| l.0), loy: c.label.map(|l| l.1), inertia: None, strategy: None, in_pipeline: false, is_parent: false });
            if let Some(n) = pop.nodes.get_mut(&id) {
                n.in_pipeline = true;
            }
            pipelines[idx].component_ids.push(id);
        }
    }
    pop.check(&orphans);

    // links
    let mut read: Vec<ReadLink> = Vec::new();
    for s in &stmts {
        let Stmt::Link(l) = s else { continue };
        let dashed = l.arrow.as_deref().is_some_and(|a| a.contains("-.->") || a.contains(".-."));
        let (arrow_flow_v, arrow_label) = arrow_flow(l.arrow.as_deref().unwrap_or(""));
        let flow = port_flow(l.from_port.as_deref()).or_else(|| port_flow(l.to_port.as_deref())).or(arrow_flow_v);
        let label = arrow_label.or_else(|| l.link_label.clone());
        let source = pop.nodes.resolve(&l.from.value);
        let target = pop.nodes.resolve(&l.to.value);
        let drawn = label.as_ref().map(|lb| Label::plain(l.drawn_label.clone().unwrap_or_else(|| lb.clone())));
        read.push(ReadLink { link: Link { source, target, dashed, label, drawn, flow: flow.map(str::to_string) }, at: l.at, from: l.from.value.clone(), to: l.to.value.clone(), quoted: l.quoted.clone() });
    }

    // trends
    let mut trends: Vec<Trend> = Vec::new();
    let mut trend_ix: HashMap<String, usize> = HashMap::new();
    for s in &stmts {
        let Stmt::Evolve { name, target, .. } = s else { continue };
        let nv = name.value.as_str();
        let Some(node) = pop.nodes.get(nv) else {
            let at = name.at;
            match pop.child_of.get(nv).cloned() {
                None => pop.raise("WARDLEY_UNKNOWN_TARGET", format!("`evolve {nv}` names no anchor or component, so it draws nothing. Name a component by its name as written."), at),
                Some(parent) => pop.raise("WARDLEY_EVOLVE_PIPELINE_COMPONENT", format!("`{nv}` is a pipeline component of `{parent}`; it can't evolve by its name. Use its id `{parent}_{nv}`."), at),
            }
            continue;
        };
        let target_y = node.y;
        let target_x = pop.percent(*target, &format!("Evolve target for \"{nv}\""));
        let t = Trend { node_id: nv.to_string(), target_x, target_y };
        match trend_ix.get(nv) {
            Some(&i) => trends[i] = t,
            None => {
                trend_ix.insert(nv.to_string(), trends.len());
                trends.push(t);
            }
        }
    }

    let mut annotations_box = None;
    for s in &stmts {
        if let Stmt::Annotations { vis, evo, .. } = s {
            let (x, y) = pop.at(*vis, *evo, "Annotations box");
            annotations_box = Some(Point { x, y });
            break;
        }
    }
    let mut annotations = Vec::new();
    for s in &stmts {
        if let Stmt::Annotation { number, vis, evo, text, drawn, .. } = s {
            let (x, y) = pop.at(*vis, *evo, &format!("Annotation {}", js_num(number.value)));
            annotations.push(Annotation { number: number.value, x, y, text: text.clone(), drawn: drawn.clone() });
        }
    }
    let (mut accelerators, mut deaccelerators) = (Vec::new(), Vec::new());
    for s in &stmts {
        if let Stmt::Accelerator { name, vis, evo, deaccelerator, .. } = s {
            let context = if *deaccelerator { "Deaccelerator" } else { "Accelerator" };
            let (x, y) = pop.at(*vis, *evo, &format!("{context} \"{}\"", name.value));
            let a = Accelerator { name: name.value.clone(), drawn: name.drawn.clone(), x, y };
            if *deaccelerator { deaccelerators.push(a) } else { accelerators.push(a) }
        }
    }

    // links that cannot be drawn
    {
        let moved: Vec<&str> = pipelines.iter().filter(|p| !p.component_ids.is_empty()).map(|p| p.node_id.as_str()).collect();
        let quote = |s: &str| format!("`{s}`");
        let mut drops: Vec<(String, usize)> = Vec::new();
        for r in &read {
            let mut unknown: Vec<String> = Vec::new();
            if !pop.nodes.has(&r.link.source) {
                unknown.push(quote(&r.from));
            }
            if !pop.nodes.has(&r.link.target) && r.to != r.from {
                unknown.push(quote(&r.to));
            }
            let why = if !unknown.is_empty() {
                Some(format!("{} {} no anchor or component", unknown.join(" and "), if unknown.len() > 1 { "name" } else { "names" }))
            } else if r.link.source == r.link.target {
                Some(format!("it links {} to itself", quote(&r.from)))
            } else {
                let (s, t) = (pop.nodes.get(&r.link.source), pop.nodes.get(&r.link.target));
                let child_of_target = pipelines.iter().any(|p| p.node_id == r.link.target && p.component_ids.contains(&r.link.source));
                match (s, t) {
                    (Some(s), Some(t)) if !moved.contains(&r.link.source.as_str()) && !moved.contains(&r.link.target.as_str()) && !child_of_target && s.x == t.x && s.y == t.y => Some(format!("{} and {} are at the same place", quote(&r.from), quote(&r.to))),
                    _ => None,
                }
            };
            if let Some(why) = why {
                drops.push((format!("The link {} is not drawn: {why}.", quote(&r.quoted)), r.at));
            }
        }
        for (m, at) in drops {
            pop.raise("WARDLEY_LINK_DROPPED", m, at);
        }
    }

    // one warning per kind, at its first place
    let mut warnings: Vec<Diag> = Vec::new();
    for (code, mut list) in std::mem::take(&mut pop.raised) {
        list.sort_by_key(|r| r.at);
        if let Some(first) = list.into_iter().next() {
            warnings.push(Diag { error: false, code, message: first.message, at: first.at });
        }
    }
    let nodes_final = std::mem::take(&mut pop.nodes.list);
    drop(pop);
    p.diags.extend(warnings);

    let nodes: Vec<Node> = nodes_final
        .into_iter()
        .map(|n| Node { id: n.id, label: n.label, drawn: n.drawn, x: n.x, y: n.y, class_name: n.class_name.unwrap_or("component").to_string(), label_offset_x: n.lox, label_offset_y: n.loy, inertia: n.inertia == Some(true), source_strategy: n.strategy, in_pipeline: n.in_pipeline, is_pipeline_parent: n.is_parent })
        .collect();
    let (title, drawn_title) = if !p.title.is_empty() {
        (Some(p.title.clone()), Some(p.drawn_title.clone().unwrap_or_else(|| Label::plain(p.title.clone()))))
    } else if let Some(t) = front_title.filter(|t| !t.is_empty()) {
        (Some(t.clone()), Some(Label::plain(t)))
    } else {
        (None, None)
    };
    Document { nodes, links: read.into_iter().map(|r| r.link).collect(), trends, pipelines, notes, annotations, annotations_box, accelerators, deaccelerators, evolution, size, title, drawn_title, acc_title: p.acc_title.clone(), acc_descr: p.acc_descr.clone(), warnings: Vec::new() }
}

/// the result of a parse that recovers from errors
pub struct Recovered {
    pub doc: Document,
    /// the error diagnostics, in source order
    pub errors: Vec<Diagnostic>,
}

pub(crate) fn parse_prepared(src: &str, prep: &Prepared, limits: &Limits) -> Recovered {
    let toks = super::lex::lex(&prep.text);
    let mut p = Parser {
        prep,
        src,
        text: &prep.text,
        toks,
        i: 0,
        stmt: 0,
        started: false,
        in_pipeline: false,
        description: false,
        diags: Vec::new(),
        children: Vec::new(),
        orphans: Vec::new(),
        title: String::new(),
        acc_title: String::new(),
        acc_descr: String::new(),
        drawn_title: None,
    };
    p.statement(|p| p.header());
    p.document();
    let mut doc = build(&mut p, limits, prep.title.clone());
    // the model's diagnostics are found after the parse: keep the list in source order
    p.diags.sort_by_key(|d| d.at);
    let all: Vec<Diagnostic> = p.diags.iter().map(|d| Diagnostic { error: d.error, code: d.code, message: d.message.clone(), line: super::line_of(src, d.at), at: d.at }).collect();
    doc.warnings = all.iter().filter(|d| !d.error).cloned().collect();
    Recovered { doc, errors: all.into_iter().filter(|d| d.error).collect() }
}

pub(crate) fn empty_document() -> Document {
    Document { nodes: vec![], links: vec![], trends: vec![], pipelines: vec![], notes: vec![], annotations: vec![], annotations_box: None, accelerators: vec![], deaccelerators: vec![], evolution: None, size: None, title: None, drawn_title: None, acc_title: String::new(), acc_descr: String::new(), warnings: vec![] }
}
