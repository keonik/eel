//! The requirement diagram parser: recursive descent over the lexer's tokens, the rules of
//! Mermaid 12's `requirementDiagram.jison` as Mermaid 13's `diagram-requirement` ports them,
//! driving the model builder with the calls the jison actions made. It stops at the first
//! problem: Mermaid rejects the same texts.

use std::borrow::Cow;

use super::lex::{K, Tok};
use super::model::{Builder, Element, R, Requirement, js_trim};
use crate::shared::entities::decode_placeholders;

fn is_req_kind(k: K) -> bool {
    matches!(k, K::Requirement | K::FunctionalRequirement | K::InterfaceRequirement | K::PerformanceRequirement | K::PhysicalRequirement | K::DesignConstraint)
}

fn req_kind_name(k: K) -> &'static str {
    match k {
        K::Requirement => "Requirement",
        K::FunctionalRequirement => "Functional Requirement",
        K::InterfaceRequirement => "Interface Requirement",
        K::PerformanceRequirement => "Performance Requirement",
        K::PhysicalRequirement => "Physical Requirement",
        _ => "Design Constraint",
    }
}

fn is_direction(k: K) -> bool {
    matches!(k, K::DirTb | K::DirBt | K::DirRl | K::DirLr)
}

fn is_name(k: K) -> bool {
    matches!(k, K::UnqString | K::Quote)
}

fn is_id_item(k: K) -> bool {
    matches!(k, K::Alpha | K::UnqString | K::Quote)
}

fn is_style_part(k: K) -> bool {
    matches!(k, K::Alpha | K::Colon | K::Brkt | K::Minus | K::Semicolon)
}

fn is_newline(k: K) -> bool {
    matches!(k, K::Newline | K::NewlineAfterBlank)
}

fn is_rel(k: K) -> bool {
    matches!(k, K::Contains | K::Copies | K::Derives | K::Satisfies | K::Verifies | K::Refines | K::Traces)
}

fn is_req_field(k: K) -> bool {
    matches!(k, K::Id | K::Text | K::Risk | K::VerifyMethod)
}

fn is_el_field(k: K) -> bool {
    matches!(k, K::Type | K::DocRef)
}

/// the statements other than boxes and relations
fn is_other_statement(k: K) -> bool {
    matches!(k, K::Style | K::ClassDef | K::Class | K::AccTitle | K::AccDescr | K::AccDescrOpen) || is_direction(k)
}

/// what ends a box's body early
fn ends_body(k: K) -> bool {
    is_req_kind(k) || k == K::Element || is_other_statement(k) || matches!(k, K::Eof | K::End)
}

fn is_boundary(k: K) -> bool {
    matches!(k, K::End | K::Newline | K::NewlineAfterBlank | K::StyleEnd | K::Eof)
}

struct Text {
    text: String,
    quoted: bool,
}

pub(crate) struct Parser<'a> {
    text: &'a str,
    toks: &'a [Tok],
    i: usize,
    pub b: Builder,
    ended: bool,
}

impl<'a> Parser<'a> {
    pub fn new(text: &'a str, toks: &'a [Tok], max_nodes: usize, max_edges: usize) -> Self {
        Parser { text, toks, i: 0, b: Builder::new(max_nodes, max_edges), ended: false }
    }

    fn kind(&self) -> K {
        self.toks[self.i].k
    }

    fn peek(&self) -> K {
        self.toks.get(self.i + 1).map_or(K::End, |t| t.k)
    }

    fn next(&mut self) {
        if self.i + 1 < self.toks.len() {
            self.i += 1;
        }
    }

    fn tok_text(&self, i: usize) -> Cow<'a, str> {
        let t = self.toks[i];
        decode_placeholders(&self.text[t.s as usize..t.e as usize])
    }

    fn fail<T>(&self, want: &str) -> R<T> {
        let t = self.toks[self.i];
        let found = match t.k {
            K::End | K::Eof => "the end of the text".to_string(),
            K::Newline | K::NewlineAfterBlank | K::StyleEnd => "a line break".to_string(),
            _ => format!("`{}`", self.text.get(t.s as usize..t.e as usize).unwrap_or("")),
        };
        Err(format!("Expected {want}, got {found}."))
    }

    /// skip what jison never returned to its parser: the end of a style line, an empty
    /// `accDescr {}` and, unless `newlines`, a line break after blanks
    fn skip_soft(&mut self, newlines: bool) {
        loop {
            let k = self.kind();
            if k == K::StyleEnd || (k == K::NewlineAfterBlank && !newlines) {
                self.next();
            } else if k == K::AccDescrOpen && self.peek() == K::AccDescrClose {
                self.next();
                self.next();
            } else {
                return;
            }
        }
    }

    fn is(&mut self, f: impl Fn(K) -> bool) -> bool {
        self.skip_soft(false);
        f(self.kind())
    }

    fn take(&mut self, f: impl Fn(K) -> bool, want: &str) -> R<usize> {
        if !self.is(f) {
            return self.fail(want);
        }
        Ok(self.consume())
    }

    fn consume(&mut self) -> usize {
        let j = self.i;
        self.next();
        j
    }

    fn newline(&mut self) -> R<()> {
        self.skip_soft(true);
        if is_newline(self.kind()) {
            self.next();
            return Ok(());
        }
        self.fail("a line break")
    }

    fn at_line_end(&self) -> bool {
        is_boundary(self.kind())
    }

    pub fn document(&mut self) -> R<()> {
        self.header()?;
        loop {
            let k = self.kind();
            if k == K::End {
                break;
            }
            if matches!(k, K::NewlineAfterBlank | K::StyleEnd | K::Newline) {
                self.next();
                continue;
            }
            if k == K::Eof {
                self.ended = true;
                self.next();
                continue;
            }
            self.stmt()?;
        }
        if !self.ended {
            return Err("Unexpected end of the text.".into());
        }
        Ok(())
    }

    fn header(&mut self) -> R<()> {
        if !self.is(|k| k == K::Rd) {
            return self.fail("`requirementDiagram`");
        }
        self.consume();
        if is_newline(self.kind()) {
            self.next();
            return Ok(());
        }
        self.newline()
    }

    fn stmt(&mut self) -> R<()> {
        let k = self.kind();
        if is_req_kind(k) {
            return self.boxed(false);
        }
        if k == K::Element {
            return self.boxed(true);
        }
        if is_name(k) {
            return self.name_statement();
        }
        if k == K::AccTitle || k == K::AccDescr {
            return self.accessible(k);
        }
        if k == K::AccDescrOpen {
            return self.acc_descr_block();
        }
        if is_direction(k) {
            return self.direction();
        }
        if k == K::Style || k == K::ClassDef {
            return self.style_statement(k);
        }
        if k == K::Class {
            return self.class_statement();
        }
        self.fail("a statement")
    }

    fn name(&mut self) -> R<Text> {
        if !self.is(is_name) {
            return self.fail("a name");
        }
        if self.kind() == K::UnqString {
            let j = self.consume();
            return Ok(Text { text: self.tok_text(j).into_owned(), quoted: false });
        }
        self.quoted()
    }

    fn quoted(&mut self) -> R<Text> {
        self.consume();
        if self.kind() == K::Quote {
            return self.fail("a quoted name or text that is not empty");
        }
        if self.kind() != K::QString {
            return Err("Unclosed string.".into());
        }
        let v = self.consume();
        if self.kind() != K::Quote {
            return Err("Unclosed string.".into());
        }
        self.consume();
        Ok(Text { text: self.tok_text(v).into_owned(), quoted: true })
    }

    fn id_list(&mut self, what: &str) -> R<Vec<Text>> {
        let mut out = vec![self.id_item(what)?];
        while self.is(|k| k == K::Comma) {
            self.consume();
            out.push(self.id_item(what)?);
        }
        Ok(out)
    }

    fn id_item(&mut self, what: &str) -> R<Text> {
        if !self.is(is_id_item) {
            return self.fail(what);
        }
        if self.kind() == K::Alpha {
            let j = self.consume();
            return Ok(Text { text: self.tok_text(j).into_owned(), quoted: false });
        }
        self.name()
    }

    fn boxed(&mut self, element: bool) -> R<()> {
        let kw = self.consume();
        let kind = self.toks[kw].k;
        let name = self.name()?;
        let mut class_names = None;
        if self.is(|k| k == K::StyleSeparator) {
            self.consume();
            class_names = Some(self.id_list("a class name")?);
        }
        if !self.is(|k| k == K::StructStart) {
            return self.fail("`{` or `:::`");
        }
        let body = self.body(element)?;
        let mut markdown: Vec<&'static str> = if markdown_string(&name) { vec!["name"] } else { vec![] };
        markdown.extend(body.markdown.iter().copied());
        let nm = name.text.clone();
        if element {
            self.b.add_element(Element { name: nm.clone(), r#type: body.f[4].clone(), doc_ref: body.f[5].clone(), markdown, ..Default::default() })?;
        } else {
            let risk = match body.f[2].as_str() {
                "Low" => "Low",
                "Medium" => "Medium",
                "High" => "High",
                _ => "",
            };
            let vm = match body.f[3].as_str() {
                "Analysis" => "Analysis",
                "Demonstration" => "Demonstration",
                "Inspection" => "Inspection",
                "Test" => "Test",
                _ => "",
            };
            self.b.add_requirement(Requirement { kind: req_kind_name(kind), requirement_id: body.f[0].clone(), text: body.f[1].clone(), risk, verify_method: vm, name: nm.clone(), markdown, ..Default::default() })?;
        }
        if let Some(cn) = class_names {
            self.b.set_class(&[nm], &cn.into_iter().map(|t| t.text).collect::<Vec<_>>());
        }
        Ok(())
    }

    /// `{`, a line break, then `key: value` lines up to `}`
    fn body(&mut self, element: bool) -> R<Body> {
        self.consume();
        let mut body = Body { f: Default::default(), seen: [false; 6], markdown: vec![] };
        if self.kind() == K::StructStop {
            return self.fail("a line break");
        }
        self.newline()?;
        loop {
            let k = self.kind();
            if is_newline(k) || k == K::StyleEnd {
                self.next();
                continue;
            }
            if k == K::AccDescrOpen && self.peek() == K::AccDescrClose {
                self.skip_soft(true);
                continue;
            }
            if k == K::StructStop {
                self.consume();
                return Ok(body);
            }
            if ends_body(k) {
                return Err("Unclosed block: no `}`.".into());
            }
            let (own, other): (fn(K) -> bool, fn(K) -> bool) = if element { (is_el_field, is_req_field) } else { (is_req_field, is_el_field) };
            if other(k) || !own(k) {
                return self.fail("a field");
            }
            let key = self.consume();
            self.take(|k| k == K::ColonSep, "`:`")?;
            let kk = self.toks[key].k;
            let (slot, value, md) = match kk {
                K::Risk => {
                    let v = self.take(|k| matches!(k, K::LowRisk | K::MedRisk | K::HighRisk), "a risk")?;
                    (2, match self.toks[v].k { K::LowRisk => "Low", K::MedRisk => "Medium", _ => "High" }.to_string(), None)
                }
                K::VerifyMethod => {
                    let v = self.take(|k| matches!(k, K::VerifyAnalysis | K::VerifyDemonstration | K::VerifyInspection | K::VerifyTest), "a method")?;
                    (3, match self.toks[v].k { K::VerifyAnalysis => "Analysis", K::VerifyDemonstration => "Demonstration", K::VerifyInspection => "Inspection", _ => "Test" }.to_string(), None)
                }
                _ => {
                    let v = self.name()?;
                    let (slot, mdn) = match kk {
                        K::Id => (0, "requirementId"),
                        K::Text => (1, "text"),
                        K::Type => (4, "type"),
                        _ => (5, "docRef"),
                    };
                    let md = markdown_string(&v).then_some(mdn);
                    (slot, v.text, md)
                }
            };
            if !body.seen[slot] {
                body.seen[slot] = true;
                body.f[slot] = value;
                if let Some(m) = md {
                    body.markdown.push(m);
                }
            }
            self.newline()?;
        }
    }

    fn name_statement(&mut self) -> R<()> {
        let a = self.name()?;
        if self.is(|k| k == K::StyleSeparator) {
            self.consume();
            let cn = self.id_list("a class name")?;
            self.b.set_class(&[a.text], &cn.into_iter().map(|t| t.text).collect::<Vec<_>>());
            return Ok(());
        }
        if !self.is(|k| k == K::Line || k == K::EndArrowL) {
            return self.fail("`-` or `<-`");
        }
        let left = self.kind() == K::EndArrowL;
        self.consume();
        let rel = self.take(is_rel, "a relationship")?;
        self.take(|k| k == if left { K::Line } else { K::EndArrowR }, if left { "`-`" } else { "`->`" })?;
        let b = self.name()?;
        let (src, dst) = if left { (b.text, a.text) } else { (a.text, b.text) };
        let kind = match self.toks[rel].k {
            K::Contains => "contains",
            K::Copies => "copies",
            K::Derives => "derives",
            K::Satisfies => "satisfies",
            K::Verifies => "verifies",
            K::Refines => "refines",
            _ => "traces",
        };
        self.b.add_relationship(kind, src, dst)
    }

    fn accessible(&mut self, k: K) -> R<()> {
        let title = k == K::AccTitle;
        self.consume();
        let v = self.consume();
        let t = self.toks[v];
        if t.s == t.e && t.s as usize >= self.text.len() - 1 {
            return Err("The accessible text is missing.".into());
        }
        let s = self.tok_text(v);
        let s = js_trim(&s).to_string();
        if title { self.b.set_acc_title(&s) } else { self.b.set_acc_descr(&s) }
        Ok(())
    }

    fn acc_descr_block(&mut self) -> R<()> {
        self.consume();
        let mut value = None;
        if self.kind() == K::AccDescrMultilineValue {
            value = Some(self.consume());
        }
        if self.kind() != K::AccDescrClose {
            return Err("Unclosed description.".into());
        }
        self.consume();
        if let Some(v) = value {
            let s = self.tok_text(v);
            let s = js_trim(&s).to_string();
            self.b.set_acc_descr(&s);
        }
        Ok(())
    }

    fn direction(&mut self) -> R<()> {
        let d = self.consume();
        self.b.set_direction(match self.toks[d].k {
            K::DirTb => "TB",
            K::DirBt => "BT",
            K::DirRl => "RL",
            _ => "LR",
        });
        if self.at_line_end() {
            return Ok(());
        }
        Err("A direction statement ends its line.".into())
    }

    fn style(&mut self) -> R<String> {
        let j = self.take(is_style_part, "a style")?;
        let mut s = self.tok_text(j).into_owned();
        while self.is(is_style_part) {
            let j = self.consume();
            s.push_str(&self.tok_text(j));
        }
        Ok(s)
    }

    fn styles(&mut self) -> R<Vec<String>> {
        let mut out = vec![self.style()?];
        while self.is(|k| k == K::Comma) {
            self.consume();
            out.push(self.style()?);
        }
        Ok(out)
    }

    fn style_statement(&mut self, k: K) -> R<()> {
        let style = k == K::Style;
        self.consume();
        let ids = self.id_list(if style { "a name" } else { "a class name" })?;
        let styles = self.styles()?;
        let ids: Vec<String> = ids.into_iter().map(|t| t.text).collect();
        if style {
            self.b.set_css_style(&ids, &styles);
        } else {
            self.b.define_class(&ids, &styles);
        }
        Ok(())
    }

    fn class_statement(&mut self) -> R<()> {
        self.consume();
        let ids = self.id_list("a name")?;
        let cn = self.id_list("a class name")?;
        self.b.set_class(&ids.into_iter().map(|t| t.text).collect::<Vec<_>>(), &cn.into_iter().map(|t| t.text).collect::<Vec<_>>());
        Ok(())
    }
}

struct Body {
    /// requirementId, text, risk, verifyMethod, type, docRef
    f: [String; 6],
    seen: [bool; 6],
    markdown: Vec<&'static str>,
}

/// a quoted text that is one pair of backticks with none inside
fn markdown_string(t: &Text) -> bool {
    t.quoted && t.text.len() >= 2 && t.text.starts_with('`') && t.text.ends_with('`') && !t.text[1..t.text.len() - 1].contains('`')
}
