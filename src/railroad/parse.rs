//! The four railroad parsers (IR, EBNF, ABNF, PEG): recursive descent over the lexer's tokens,
//! with Mermaid 13's recovery. The part they share (the header, `title`, `accTitle` and
//! `accDescr` lines, then rules) reads each rule `name <define> definition ;`; a rule that does
//! not parse is reported and left out, and reading resumes after its next `;`, or at a name
//! followed by the notation's `=` (a rule whose `;` is missing).

use std::collections::HashMap;

use super::Notation;
use super::lex::*;
use super::model::{Diagnostic, Document, Node, Rule};
use super::prep::Prepared;
use super::value::*;

/// a rule that fails stops here
pub(crate) struct Stop;
type R<T> = Result<T, Stop>;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ty {
    Terminal,
    Nonterminal,
    Special,
    Sequence,
    Choice,
    Optional,
    Repetition,
}

/// An expression as the parsers build it: its kind, where it starts, its children.
struct Draft {
    ty: Ty,
    /// offset of the start of its range in the prepared text
    s: u32,
    text: String,
    min: f64,
    max: f64,
    kids: Vec<Draft>,
    /// levels of the tree from this node down: 1 for a leaf
    height: u32,
    literal: bool,
}

fn leaf(ty: Ty, text: String, s: u32) -> Draft {
    Draft { ty, s, text, min: 0.0, max: 0.0, kids: vec![], height: 1, literal: false }
}

fn above(items: &[Draft]) -> u32 {
    1 + items.iter().map(|d| d.height).max().unwrap_or(0)
}

/// a sequence of `items` (starting at `s`, by default where the first does), or the one item
fn sequence(mut items: Vec<Draft>, s: Option<u32>) -> Draft {
    if items.len() == 1 {
        return items.pop().unwrap();
    }
    let s = s.unwrap_or_else(|| items.first().map_or(0, |d| d.s));
    let height = above(&items);
    Draft { ty: Ty::Sequence, s, text: String::new(), min: 0.0, max: 0.0, kids: items, height, literal: false }
}

fn choice(mut items: Vec<Draft>, s: Option<u32>) -> Draft {
    if items.len() == 1 {
        return items.pop().unwrap();
    }
    let s = s.unwrap_or_else(|| items.first().map_or(0, |d| d.s));
    let height = above(&items);
    Draft { ty: Ty::Choice, s, text: String::new(), min: 0.0, max: 0.0, kids: items, height, literal: false }
}

fn optional(item: Draft, s: u32) -> Draft {
    let height = item.height + 1;
    Draft { ty: Ty::Optional, s, text: String::new(), min: 0.0, max: 0.0, kids: vec![item], height, literal: false }
}

fn repetition(item: Draft, min: f64, max: f64, s: u32) -> Draft {
    let height = item.height + 1;
    Draft { ty: Ty::Repetition, s, text: String::new(), min, max, kids: vec![item], height, literal: false }
}

/// the model node of `d` with id `id`; its children's ids extend it
fn build(d: Draft, id: String) -> Node {
    let Draft { ty, text, min, max, kids, literal, .. } = d;
    let mut nodes: Vec<Node> = kids.into_iter().enumerate().map(|(k, c)| build(c, format!("{id}/{k}"))).collect();
    match ty {
        Ty::Terminal => Node::Terminal { ast_id: id, value: text },
        Ty::Nonterminal => Node::Nonterminal { ast_id: id, name: text },
        Ty::Special => Node::Special { ast_id: id, text, literal },
        Ty::Sequence => Node::Sequence { ast_id: id, elements: nodes },
        Ty::Choice => Node::Choice { ast_id: id, alternatives: nodes },
        Ty::Optional => Node::Optional { ast_id: id, element: Box::new(nodes.remove(0)) },
        Ty::Repetition => Node::Repetition { ast_id: id, element: Box::new(nodes.remove(0)), min, max },
    }
}

const TEXT: [u8; 3] = [TITLE, ACC_TITLE, ACC_DESCR];
const IR_LISTS: [u8; 2] = [KW_SEQUENCE, KW_CHOICE];
const IR_WRAPS: [u8; 3] = [KW_OPTIONAL, KW_ONE_OR_MORE, KW_ZERO_OR_MORE];
const IR_LEAVES: [u8; 3] = [KW_TERMINAL, KW_NONTERMINAL, KW_SPECIAL];
const IR_EXPRESSION: [u8; 8] = [KW_SEQUENCE, KW_CHOICE, KW_OPTIONAL, KW_ONE_OR_MORE, KW_ZERO_OR_MORE, KW_TERMINAL, KW_NONTERMINAL, KW_SPECIAL];
const EB_PRIMARY: [u8; 6] = [STRING, ID, SPECIAL, LPAREN, LBRACKET, LBRACE];
const EB_POSTFIX: [u8; 4] = [QUESTION, STAR, PLUS, MINUS];
const AB_REPEATS: [u8; 2] = [REPEAT, EXACT_REPEAT];
const AB_PRIMARY: [u8; 5] = [STRING, NUMVAL, ID, LPAREN, LBRACKET];
const AB_ELEMENT: [u8; 7] = [REPEAT, EXACT_REPEAT, STRING, NUMVAL, ID, LPAREN, LBRACKET];
const PG_PRIMARY: [u8; 4] = [STRING, ID, LPAREN, DOT];
const PG_PREDICATES: [u8; 2] = [AMP, BANG];
const PG_PREFIX: [u8; 6] = [AMP, BANG, STRING, ID, LPAREN, DOT];
const PG_SUFFIX: [u8; 3] = [QUESTION, STAR, PLUS];

/// Groups and calls the parser reads inside one another before it stops: a guard for the stack
const NESTING_GUARD: usize = 500;

struct Error {
    code: &'static str,
    /// offset in the source
    at: usize,
    message: String,
}

pub(crate) struct Parser<'a> {
    prep: &'a Prepared,
    text: &'a str,
    src_len: usize,
    toks: Vec<Tok>,
    i: usize,
    notation: Notation,
    max_depth: usize,
    nest: usize,
    errors: Vec<Error>,
    rules: Vec<Rule>,
    named: HashMap<String, usize>,
    title: String,
    acc_title: String,
    acc_descr: String,
}

pub(crate) struct Parsed {
    pub rules: Vec<Rule>,
    pub title: String,
    pub acc_title: String,
    pub acc_descr: String,
    pub errors: Vec<(&'static str, usize, String)>,
}

pub(crate) fn parse_tokens(prep: &Prepared, src_len: usize, notation: Notation, max_depth: usize) -> Parsed {
    let mut toks = lex(&prep.text, notation);
    toks.push(Tok { kind: EOF, s: u32::MAX, e: u32::MAX });
    let mut p = Parser {
        prep,
        text: &prep.text,
        src_len,
        toks,
        i: 0,
        notation,
        max_depth,
        nest: 0,
        errors: vec![],
        rules: vec![],
        named: HashMap::new(),
        title: String::new(),
        acc_title: String::new(),
        acc_descr: String::new(),
    };
    p.header();
    p.header_statements();
    p.rule_list();
    Parsed {
        rules: p.rules,
        title: p.title,
        acc_title: p.acc_title,
        acc_descr: p.acc_descr,
        errors: p.errors.into_iter().map(|e| (e.code, e.at, e.message)).collect(),
    }
}

impl Parser<'_> {
    fn kind(&self, j: usize) -> u8 {
        self.toks.get(j).map_or(EOF, |t| t.kind)
    }

    fn k(&self) -> u8 {
        self.kind(self.i)
    }

    /// the source offset where token `j` starts
    fn start(&self, j: usize) -> usize {
        match self.toks.get(j) {
            Some(t) if t.kind != EOF => self.prep.source(t.s as usize),
            _ => self.src_len,
        }
    }

    /// right after token `j`
    fn end(&self, j: usize) -> usize {
        match self.toks.get(j) {
            Some(t) if t.kind != EOF => self.prep.source(t.e as usize - 1) + 1,
            _ => self.src_len,
        }
    }

    fn tok_start(&self, j: usize) -> u32 {
        self.toks.get(j).map_or(0, |t| t.s)
    }

    fn txt(&self, j: usize) -> &str {
        match self.toks.get(j) {
            Some(t) if t.kind != EOF => &self.text[t.s as usize..t.e as usize],
            _ => "",
        }
    }

    fn err(&mut self, code: &'static str, at: usize, message: impl Into<String>) {
        self.errors.push(Error { code, at, message: message.into() });
    }

    fn defines(&self, k: u8) -> bool {
        match self.notation {
            Notation::Ir | Notation::Abnf => k == EQUALS,
            Notation::Ebnf => k == EQUALS || k == DEFINE,
            Notation::Peg => k == ARROW,
        }
    }

    /// whether token `j` is a name followed by the notation's `=`: the start of a rule
    fn starts_rule(&self, j: usize) -> bool {
        self.kind(j) == ID && self.defines(self.kind(j + 1))
    }

    /// Report what was found where something else was expected, then stop the rule. With `gap`
    /// it is reported right after the last token, where the rule was cut short.
    fn fail(&mut self, gap: bool) -> Stop {
        if self.k() == ERR {
            return self.bad_characters();
        }
        let at = if gap { if self.i == 0 { 0 } else { self.end(self.i - 1) } } else { self.start(self.i) };
        let found = self.txt(self.i).chars().take(24).collect::<String>();
        self.err("UNEXPECTED", at, format!("unexpected `{found}`"));
        Stop
    }

    /// text no token rule matched: an unclosed string or comment, or stray characters
    fn bad_characters(&mut self) -> Stop {
        let at = self.start(self.i);
        let text = self.txt(self.i);
        let q = text.chars().next();
        let code = if q == Some('"') || (q == Some('\'') && self.notation != Notation::Abnf) {
            "UNCLOSED_STRING"
        } else if self.text[self.toks[self.i].s as usize..].starts_with("/*") {
            "UNCLOSED_COMMENT"
        } else {
            "UNEXPECTED_CHARACTER"
        };
        self.err(code, at, format!("unexpected character `{}`", text.chars().take(24).collect::<String>()));
        Stop
    }

    fn expect(&mut self, kind: u8) -> R<usize> {
        if self.k() != kind {
            return Err(self.fail(false));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// Skip to where the next rule can start: past the next `;`, or at a name followed by `=`
    /// (the rule before it lacks its `;`), or the end.
    fn recover(&mut self) {
        loop {
            let k = self.k();
            if k == EOF || self.starts_rule(self.i) {
                return;
            }
            self.i += 1;
            if k == SEMI {
                return;
            }
        }
    }

    fn header_word(&self) -> &'static str {
        match self.notation {
            Notation::Ir => "railroad-beta",
            Notation::Ebnf => "railroad-ebnf-beta",
            Notation::Abnf => "railroad-abnf-beta",
            Notation::Peg => "railroad-peg-beta",
        }
    }

    fn header(&mut self) {
        let k = self.k();
        if k == HEADER {
            self.i += 1;
            return;
        }
        let word = self.header_word();
        let at = self.start(self.i);
        if k == EOF || cook(self.txt(self.i)).to_lowercase().starts_with(word) {
            // a header in another case, or glued to more text: skip it
            if k != EOF {
                self.i += 1;
            }
            self.err("UNEXPECTED", at, format!("expected `{word}`"));
            return;
        }
        if !self.starts_rule(self.i) && !TEXT.contains(&k) {
            self.i += 1;
        }
        self.err("UNEXPECTED", at, format!("expected `{word}`"));
    }

    fn header_statements(&mut self) {
        loop {
            let k = self.k();
            if !TEXT.contains(&k) {
                return;
            }
            let image = cook(self.txt(self.i));
            self.i += 1;
            let abnf = self.notation == Notation::Abnf;
            match k {
                TITLE => self.title = title_value(abnf, &image),
                ACC_TITLE => self.acc_title = acc_title_value(&image),
                _ => self.acc_descr = acc_descr_value(&image),
            }
        }
    }

    fn rule_list(&mut self) {
        loop {
            let k = self.k();
            if k == EOF {
                return;
            }
            let before = self.i;
            let r = if k != ID { Err(self.fail(false)) } else { self.rule() };
            if r.is_err() {
                self.recover();
            }
            // never stall: a failure that recovery could not move past skips one token
            if self.i == before && self.k() != EOF {
                self.i += 1;
            }
        }
    }

    /// `NAME <define> <definition> ';'`
    fn rule(&mut self) -> R<()> {
        let n = self.i;
        self.i += 1;
        let name = self.txt(n).to_string();
        if !self.defines(self.k()) {
            return Err(self.fail(false));
        }
        self.i += 1;
        let draft = match self.notation {
            Notation::Ir => self.ir_expression()?,
            Notation::Ebnf => self.eb_choice()?,
            Notation::Abnf => self.ab_alternation()?,
            Notation::Peg => self.pg_choice()?,
        };
        if self.k() != SEMI && (self.starts_rule(self.i) || self.k() == EOF) {
            // the rule ends (the next rule starts, or the text) without its `;`
            return Err(self.fail(true));
        }
        self.expect(SEMI)?;
        let count = self.named.entry(name.clone()).or_insert(0);
        *count += 1;
        let count = *count;
        let ast_id = if count == 1 { format!("rule:{name}") } else { format!("rule:{name}@{count}") };
        let definition = build(draft, format!("{ast_id}/0"));
        self.rules.push(Rule { name, ast_id, definition });
        Ok(())
    }

    /// `d`, unless its tree is deeper than `maxDepth` levels
    fn deep(&mut self, d: Draft) -> R<Draft> {
        if d.height as usize <= self.max_depth {
            return Ok(d);
        }
        let at = self.prep.source(d.s as usize);
        self.err("DEPTH_LIMIT", at, format!("expressions are nested {} deep here, over the limit of {}", d.height, self.max_depth));
        Err(Stop)
    }

    /// read a nested expression (a group's or a call's contents)
    fn nested<T>(&mut self, at: usize, read: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        self.nest += 1;
        let guard = self.max_depth.max(NESTING_GUARD);
        let r = if self.nest > guard {
            self.err("DEPTH_LIMIT", at, "groups are nested too deep");
            Err(Stop)
        } else {
            read(self)
        };
        self.nest -= 1;
        r
    }

    /// Where an element should start: the current token, unless it starts the next rule (which
    /// cut this one short), or the text ends. Then report the missing element where it goes.
    fn start_element(&mut self) -> R<()> {
        if self.starts_rule(self.i) || self.k() == EOF {
            return Err(self.fail(true));
        }
        Ok(())
    }

    fn ir_expression(&mut self) -> R<Draft> {
        self.start_element()?;
        let k = self.k();
        if !IR_EXPRESSION.contains(&k) {
            return Err(self.fail(false));
        }
        let kw = self.i;
        self.i += 1;
        self.expect(LPAREN)?;
        let at = self.start(kw);
        let s = self.tok_start(kw);
        if IR_LEAVES.contains(&k) {
            let st = self.expect(STRING)?;
            self.expect(RPAREN)?;
            let image = self.txt(st).to_string();
            return Ok(match k {
                KW_TERMINAL => leaf(Ty::Terminal, display(&image, decode_escaped), s),
                KW_NONTERMINAL => leaf(Ty::Nonterminal, display(&image, decode_escaped), s),
                _ => leaf(Ty::Special, decode_escaped(&cook(&image)), s),
            });
        }
        if IR_WRAPS.contains(&k) {
            let inner = self.nested(at, |p| p.ir_expression())?;
            self.expect(RPAREN)?;
            let d = match k {
                KW_OPTIONAL => optional(inner, s),
                KW_ONE_OR_MORE => repetition(inner, 1.0, f64::INFINITY, s),
                _ => repetition(inner, 0.0, f64::INFINITY, s),
            };
            return self.deep(d);
        }
        debug_assert!(IR_LISTS.contains(&k));
        let items = self.nested(at, |p| p.ir_list())?;
        self.expect(RPAREN)?;
        let d = if k == KW_SEQUENCE { sequence(items, Some(s)) } else { choice(items, Some(s)) };
        self.deep(d)
    }

    fn ir_list(&mut self) -> R<Vec<Draft>> {
        let mut items = vec![self.ir_expression()?];
        while self.k() == COMMA {
            self.i += 1;
            items.push(self.ir_expression()?);
        }
        Ok(items)
    }

    /// a primary: a string, a name, a notation's own atom, or a group
    fn primary_atom(&mut self, want: &[u8], extra: impl Fn(&mut Self, u8, usize, u32) -> Option<Draft>) -> R<Draft> {
        self.start_element()?;
        let k = self.k();
        let j = self.i;
        let s = self.tok_start(j);
        let abnf = self.notation == Notation::Abnf;
        if k == STRING {
            self.i += 1;
            let image = self.txt(j).to_string();
            return Ok(leaf(Ty::Terminal, display(&image, |c| string_value(abnf, c)), s));
        }
        if k == ID {
            self.i += 1;
            return Ok(leaf(Ty::Nonterminal, self.txt(j).to_string(), s));
        }
        if let Some(d) = extra(self, k, j, s) {
            return Ok(d);
        }
        let closer = match k {
            LPAREN => RPAREN,
            LBRACKET => RBRACKET,
            LBRACE => RBRACE,
            _ => 0,
        };
        if closer == 0 || !want.contains(&k) {
            return Err(self.fail(false));
        }
        self.i += 1;
        let at = self.start(j);
        let inner = self.nested(at, |p| match p.notation {
            Notation::Ebnf => p.eb_choice(),
            Notation::Abnf => p.ab_alternation(),
            _ => p.pg_choice(),
        })?;
        self.expect(closer)?;
        if k == LPAREN {
            return Ok(inner);
        }
        let d = if k == LBRACKET { optional(inner, s) } else { repetition(inner, 0.0, f64::INFINITY, s) };
        self.deep(d)
    }

    fn quantified(&mut self, inner: Draft, op: u8, s: u32) -> R<Draft> {
        let d = match op {
            QUESTION => optional(inner, s),
            PLUS => repetition(inner, 1.0, f64::INFINITY, s),
            _ => repetition(inner, 0.0, f64::INFINITY, s),
        };
        self.deep(d)
    }

    fn eb_choice(&mut self) -> R<Draft> {
        let mut items = vec![self.eb_sequence()?];
        while self.k() == PIPE {
            self.i += 1;
            items.push(self.eb_sequence()?);
        }
        let d = choice(items, None);
        self.deep(d)
    }

    fn eb_sequence(&mut self) -> R<Draft> {
        let mut items = vec![self.eb_term()?];
        loop {
            let k = self.k();
            if k == COMMA {
                self.i += 1;
                items.push(self.eb_term()?);
            } else if EB_PRIMARY.contains(&k) && !self.starts_rule(self.i) {
                items.push(self.eb_term()?);
            } else {
                break;
            }
        }
        let d = sequence(items, None);
        self.deep(d)
    }

    fn eb_term(&mut self) -> R<Draft> {
        let start = self.tok_start(self.i);
        let mut d = self.eb_primary()?;
        loop {
            let k = self.k();
            if !EB_POSTFIX.contains(&k) {
                return Ok(d);
            }
            let op = self.i;
            self.i += 1;
            if k == MINUS {
                let except = self.eb_primary()?;
                let dash = leaf(Ty::Terminal, "-".into(), self.tok_start(op));
                let s = sequence(vec![d, dash, except], Some(start));
                d = self.deep(s)?;
            } else {
                d = self.quantified(d, k, start)?;
            }
        }
    }

    fn eb_primary(&mut self) -> R<Draft> {
        self.primary_atom(&EB_PRIMARY, |p, k, j, s| {
            if k != SPECIAL {
                return None;
            }
            p.i += 1;
            let raw = cook(p.txt(j));
            let mut it = raw.chars();
            it.next();
            it.next_back();
            Some(leaf(Ty::Special, js_trim(it.as_str()).to_string(), s))
        })
    }

    fn ab_alternation(&mut self) -> R<Draft> {
        let mut items = vec![self.ab_concatenation()?];
        while self.k() == SLASH {
            self.i += 1;
            items.push(self.ab_concatenation()?);
        }
        let d = choice(items, None);
        self.deep(d)
    }

    fn ab_concatenation(&mut self) -> R<Draft> {
        let mut items = vec![self.ab_element()?];
        while AB_ELEMENT.contains(&self.k()) && !self.starts_rule(self.i) {
            items.push(self.ab_element()?);
        }
        let d = sequence(items, None);
        self.deep(d)
    }

    fn ab_element(&mut self) -> R<Draft> {
        self.start_element()?;
        if !AB_REPEATS.contains(&self.k()) {
            return self.ab_primary();
        }
        let r = self.i;
        self.i += 1;
        let inner = self.ab_primary()?;
        let (min, max) = repeat_bounds(self.txt(r));
        let s = self.tok_start(r);
        let d = if min == 0.0 && max == 1.0 { optional(inner, s) } else { repetition(inner, min, max, s) };
        self.deep(d)
    }

    fn ab_primary(&mut self) -> R<Draft> {
        // the groups here are `( )` and `[ ]` only
        let want = &AB_PRIMARY;
        self.primary_atom(want, |p, k, j, s| {
            if k != NUMVAL {
                return None;
            }
            p.i += 1;
            Some(leaf(Ty::Terminal, p.txt(j).to_string(), s))
        })
    }

    fn pg_choice(&mut self) -> R<Draft> {
        let mut items = vec![self.pg_sequence()?];
        while self.k() == SLASH {
            self.i += 1;
            items.push(self.pg_sequence()?);
        }
        let d = choice(items, None);
        self.deep(d)
    }

    fn pg_sequence(&mut self) -> R<Draft> {
        let mut items = vec![self.pg_prefix()?];
        while PG_PREFIX.contains(&self.k()) && !self.starts_rule(self.i) {
            items.push(self.pg_prefix()?);
        }
        let d = sequence(items, None);
        self.deep(d)
    }

    fn pg_prefix(&mut self) -> R<Draft> {
        self.start_element()?;
        let k = self.k();
        if !PG_PREDICATES.contains(&k) {
            return self.pg_suffix();
        }
        let op = self.i;
        self.i += 1;
        let inner = self.pg_suffix()?;
        let label = match inner.ty {
            Ty::Terminal => format!("\"{}\"", inner.text),
            Ty::Nonterminal | Ty::Special => inner.text.clone(),
            _ => "(...)".to_string(),
        };
        let text = format!("{}{label}", if k == AMP { '&' } else { '!' });
        let mut d = leaf(Ty::Special, text, self.tok_start(op));
        d.literal = true;
        Ok(d)
    }

    fn pg_suffix(&mut self) -> R<Draft> {
        let start = self.tok_start(self.i);
        let inner = self.pg_primary()?;
        let k = self.k();
        if !PG_SUFFIX.contains(&k) {
            return Ok(inner);
        }
        self.i += 1;
        self.quantified(inner, k, start)
    }

    fn pg_primary(&mut self) -> R<Draft> {
        self.primary_atom(&PG_PRIMARY, |p, k, _j, s| {
            if k != DOT {
                return None;
            }
            p.i += 1;
            let mut d = leaf(Ty::Special, ".".into(), s);
            d.literal = true;
            Some(d)
        })
    }
}

/// the diagnostics of a parse with their lines
pub(crate) fn diagnostics(src: &str, errors: Vec<(&'static str, usize, String)>) -> Vec<Diagnostic> {
    if errors.is_empty() {
        return vec![];
    }
    let b = src.as_bytes();
    let mut starts = vec![0usize];
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'\r' && b.get(i + 1) == Some(&b'\n') {
            i += 1;
        }
        if c == b'\n' || c == b'\r' {
            starts.push(i + 1);
        }
        i += 1;
    }
    errors
        .into_iter()
        .map(|(code, at, message)| {
            let at = at.min(src.len());
            let line = starts.partition_point(|&s| s <= at);
            Diagnostic { code, line, message }
        })
        .collect()
}

pub(crate) fn document(notation: Notation, parsed: Parsed, fm_title: Option<String>) -> Document {
    let title = if parsed.title.is_empty() { fm_title.filter(|t| !t.is_empty()) } else { Some(parsed.title) };
    Document { notation: notation.name(), rules: parsed.rules, title, acc_title: parsed.acc_title, acc_descr: parsed.acc_descr }
}
