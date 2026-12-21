//! The use case parser: recursive descent over the lexer's tokens, a port of Mermaid 13's
//! (itself v12's Chevrotain grammar rule for rule), and the model builder it drives
//! (`build.rs`). It stops at the first error: Mermaid rejects the same texts.

use super::build::{
    ArrowT, BoundaryDraft, Builder, ElementDraft, Endpoint, JsonDraft, Label, Prop, PropValue, RelDraft, RelType, Shape,
};
use super::lex::{K, Tok};
use super::model::{generated_id, Document};
use crate::shared::yaml::is_js_space;

type R<T> = Result<T, String>;

pub(crate) struct Parser<'a> {
    text: &'a str,
    toks: &'a [Tok],
    i: usize,
    b: Builder,
    label_run: Vec<i32>,
}

struct Name {
    id: String,
    label: Label,
    start: usize,
    generated: bool,
    shape: Option<Shape>,
}

struct Item {
    id: String,
    label: Label,
    start: usize,
    generated: bool,
    shape: Option<Shape>,
    metadata: Option<Vec<Prop>>,
    stereotype: Option<String>,
    classes: Vec<String>,
    explicit: bool,
}

struct Arrow {
    ty: RelType,
    arrow: ArrowT,
    label: Option<Label>,
    minlen: usize,
}

struct Tail {
    edge_id: Option<(String, usize)>,
    arrow: Arrow,
    target: Item,
}

const PLANTUML: [&str; 5] = ["allowmixing", "newpage", "package", "rectangle", "skinparam"];

fn is_name(k: K) -> bool {
    matches!(k, K::Identifier | K::PlainString | K::MarkdownString)
}
fn is_arrow(k: K) -> bool {
    matches!(k, K::DependencyArrow | K::Generalization | K::ForwardSolid | K::BackwardSolid | K::MarkerlessSolid | K::ForwardCircle | K::BackwardCircle | K::ForwardCross | K::BackwardCross)
}
/// what may follow a relation's source: an edge id or an arrow
fn is_relation_start(k: K) -> bool {
    k == K::Identifier || is_arrow(k)
}
/// v12's `isLabelToken`: a `LABEL_TEXT` token or a quoted text
fn is_label_part(k: K) -> bool {
    k.is_label_text() || matches!(k, K::PlainString | K::MarkdownString)
}
fn is_style_part(k: K) -> bool {
    k.is_word()
        || matches!(
            k,
            K::PlainString | K::Number | K::HashColor | K::CssIdentifier | K::CssEscapedComma | K::Dash | K::Dot | K::Percent | K::CssPunctuation | K::Colon | K::LParen | K::RParen | K::LBracket | K::RBracket | K::LBrace | K::RBrace | K::At | K::MarkerlessSolid
        )
}

pub(crate) fn parse_tokens(text: &str, toks: &[Tok], title: Option<String>, limits: &super::Limits) -> R<Document> {
    let mut p = Parser { text, toks, i: 0, b: Builder::default(), label_run: vec![-1; toks.len() + 1] };
    p.expect(K::Usecase)?;
    p.line_end()?;
    p.document()?;
    p.b.build(title, limits)
}

impl Parser<'_> {
    fn kind(&self, j: usize) -> K {
        self.toks.get(j).map_or(K::Eof, |t| t.kind)
    }
    fn cur(&self) -> K {
        self.kind(self.i)
    }
    fn start(&self, j: usize) -> usize {
        self.toks.get(j).map_or(self.text.len(), |t| t.s as usize)
    }
    /// token `j` as the lexer read it, without the line break appended to the text
    fn raw(&self, j: usize, trim: usize) -> &str {
        let Some(t) = self.toks.get(j) else { return "" };
        let at = t.s as usize + trim;
        let to = (t.e as usize).min(self.text.len() - 1);
        &self.text[at..to.saturating_sub(trim).max(at)]
    }
    fn raw_span(&self, a: usize, b: usize) -> &str {
        let to = (self.toks[b].e as usize).min(self.text.len() - 1);
        &self.text[self.toks[a].s as usize..to]
    }
    fn fail<T>(&self, want: &str) -> R<T> {
        Err(format!("Unexpected {:?} at offset {}: expected {want}", self.cur(), self.start(self.i)))
    }
    fn expect(&mut self, k: K) -> R<usize> {
        if self.cur() != k {
            return self.fail(&format!("{k:?}"));
        }
        self.i += 1;
        Ok(self.i - 1)
    }
    fn line_end(&mut self) -> R<()> {
        match self.cur() {
            K::Eof => Ok(()),
            K::Newline => {
                self.i += 1;
                Ok(())
            }
            _ => self.fail("the end of the line"),
        }
    }
    fn skip_newlines(&mut self) {
        while self.cur() == K::Newline {
            self.i += 1;
        }
    }
    fn comma_list<T>(&mut self, mut read: impl FnMut(&mut Self) -> R<T>) -> R<Vec<T>> {
        let mut out = vec![read(self)?];
        while self.cur() == K::Comma {
            self.i += 1;
            out.push(read(self)?);
        }
        Ok(out)
    }

    fn document(&mut self) -> R<()> {
        loop {
            match self.cur() {
                K::Eof => return Ok(()),
                K::Newline | K::Comment => self.i += 1,
                k => self.dispatch(k)?,
            }
        }
    }

    fn dispatch(&mut self, k: K) -> R<()> {
        match k {
            K::AccTitleLine => self.acc_title(),
            K::AccDescrLine | K::AccDescrBlock => self.acc_descr(),
            K::Direction => self.direction(),
            K::Actor => self.actor_statement(),
            K::SystemBoundary => self.boundary(),
            K::Note => self.note(),
            K::JsonDeclarationStart => self.json(),
            K::ClassDef => self.class_def(),
            K::Class => self.class_statement(),
            K::Style => self.style(),
            k if is_name(k) => self.named(k),
            _ => self.fail("a statement"),
        }
    }

    /// a statement that starts with a name: `Name@{ … }` or an element and its relation
    fn named(&mut self, k: K) -> R<()> {
        let s = self.i;
        let k2 = self.kind(s + 1);
        if k2 == K::MetadataStart {
            if matches!(self.kind(s + 2), K::Newline | K::Identifier | K::PlainString | K::RBrace) {
                return self.metadata_statement();
            }
            return Err("Unexpected text in the metadata".into());
        }
        if k == K::Identifier && self.raw(s, 0) == "accDescr" && k2 == K::LBrace {
            return Err("Unclosed accessible description".into());
        }
        if k == K::Identifier {
            let w = self.raw(s, 0).to_ascii_lowercase();
            if PLANTUML.contains(&w.as_str()) {
                return Err(format!("Unexpected `{w}`: it is PlantUML syntax"));
            }
        }
        let ok = match k2 {
            K::MetadataStart | K::StereotypeStart | K::ClassSeparator | K::Identifier | K::Newline | K::Eof => true,
            K::LParen | K::LBracket => k == K::Identifier,
            k2 => is_arrow(k2),
        };
        if !ok {
            return Err(format!("Unexpected {k2:?} after a name"));
        }
        self.entity_statement()
    }

    fn actor_statement(&mut self) -> R<()> {
        self.i += 1;
        let items = self.comma_list(|p| p.item(false))?;
        let tail = if items.len() == 1 && is_relation_start(self.cur()) { Some(self.relation_tail()?) } else { None };
        self.line_end()?;
        let mut it = items.into_iter();
        if let Some(tail) = tail {
            let source = it.next().unwrap();
            self.declare(&source, false, None);
            self.relation(source, true, tail);
        } else {
            for item in it {
                self.declare(&item, false, None);
            }
        }
        Ok(())
    }

    fn entity_statement(&mut self) -> R<()> {
        let mut source = self.item(true)?;
        let tail = if is_relation_start(self.cur()) { Some(self.relation_tail()?) } else { None };
        self.line_end()?;
        match tail {
            None => {
                source.shape.get_or_insert(Shape::Ellipse);
                self.declare(&source, true, None);
            }
            Some(tail) => {
                if source.explicit {
                    self.declare(&source, true, None);
                }
                self.relation(source, false, tail);
            }
        }
        Ok(())
    }

    fn relation(&mut self, source: Item, source_declares: bool, tail: Tail) {
        let target = tail.target;
        if target.explicit {
            self.declare(&target, true, None);
        }
        let end = |it: &Item, declaration: bool| Endpoint { id: it.id.clone(), label: it.label.clone(), start: it.start, generated: it.generated, declaration, classes: !it.classes.is_empty() };
        let draft = RelDraft {
            source: end(&source, source_declares || source.explicit),
            target: end(&target, target.explicit),
            explicit_id: tail.edge_id,
            ty: tail.arrow.ty,
            arrow: tail.arrow.arrow,
            label: tail.arrow.label,
            minlen: tail.arrow.minlen,
        };
        self.b.relationships.push(draft);
    }

    fn declare(&mut self, it: &Item, usecase: bool, parent: Option<(String, usize)>) {
        self.b.elements.push(ElementDraft {
            id: it.id.clone(),
            actor: !usecase,
            label: it.label.clone(),
            start: it.start,
            generated: it.generated,
            parent,
            shape: if usecase { it.shape } else { None },
            metadata: it.metadata.clone(),
            stereotype: it.stereotype.clone(),
            classes: it.classes.clone(),
        });
    }

    fn boundary(&mut self) -> R<()> {
        self.i += 1;
        let name = self.name(true)?;
        let metadata = if self.cur() == K::MetadataStart { Some(self.metadata()?) } else { None };
        let classes = if self.cur() == K::ClassSeparator { self.class_suffix()? } else { vec![] };
        if self.cur() == K::StereotypeStart || (self.cur() == K::MetadataStart && !classes.is_empty()) {
            return self.fail("a line end: a `systemBoundary` takes `@{ … }` and then `:::`");
        }
        self.line_end()?;
        self.b.boundaries.push(BoundaryDraft { id: name.id.clone(), label: name.label.clone(), start: name.start, generated: name.generated, classes });
        let parent = Some((name.id.clone(), name.start));
        loop {
            match self.cur() {
                K::Newline | K::Comment => self.i += 1,
                K::Eof => return Err("Unclosed `systemBoundary`".into()),
                K::End => {
                    self.i += 1;
                    self.line_end()?;
                    break;
                }
                K::Actor => {
                    self.i += 1;
                    let items = self.comma_list(|p| p.item(false))?;
                    self.line_end()?;
                    for it in &items {
                        self.declare(it, false, parent.clone());
                    }
                }
                k if is_name(k) => {
                    let mut it = self.item(true)?;
                    self.line_end()?;
                    it.shape.get_or_insert(Shape::Ellipse);
                    self.declare(&it, true, parent.clone());
                }
                _ => return self.fail("an actor, a use case or `end`"),
            }
        }
        // inline metadata resolves like a standalone `id@{ … }` after the body
        if let Some(m) = metadata {
            self.b.assignments.push((name.id, m));
        }
        Ok(())
    }

    fn metadata_statement(&mut self) -> R<()> {
        let j = self.i;
        self.i += 1;
        let id = if self.kind(j) == K::Identifier {
            self.raw(j, 0).to_string()
        } else {
            let q = self.quoted(j);
            generated_id(&q.0.raw)
        };
        let metadata = self.metadata()?;
        self.line_end()?;
        self.b.assignments.push((id, metadata));
        Ok(())
    }

    fn note(&mut self) -> R<()> {
        self.i += 1;
        self.expect(K::For)?;
        let t = self.expect(K::Identifier)?;
        let label = self.node_label()?;
        self.line_end()?;
        let target = self.raw(t, 0).to_string();
        self.b.notes.push((target, label));
        Ok(())
    }

    fn json(&mut self) -> R<()> {
        let decl = self.i;
        self.i += 1;
        let image = self.raw(decl, 0).to_string();
        let after = image["json".len()..].trim_start_matches([' ', '\t']);
        let id: String = after.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').map(|b| b as char).collect();
        let start = self.start(decl) + (image.len() - after.len());
        let body = self.expect(K::JsonObjectLiteral)?;
        let classes = if self.cur() == K::ClassSeparator { self.class_suffix()? } else { vec![] };
        self.line_end()?;
        let parsed = super::json::parse(self.raw(body, 0))?;
        self.b.jsons.push(JsonDraft { id, start, value: parsed, classes });
        Ok(())
    }

    fn direction(&mut self) -> R<()> {
        self.i += 1;
        let d = match self.cur() {
            K::Td | K::Tb => "TB",
            K::Bt => "BT",
            K::Lr => "LR",
            K::Rl => "RL",
            _ => return self.fail("a direction: `TB`, `TD`, `BT`, `LR` or `RL`"),
        };
        self.i += 1;
        self.line_end()?;
        self.b.direction = d;
        Ok(())
    }

    fn class_def(&mut self) -> R<()> {
        self.i += 1;
        let ids = self.comma_list(|p| p.ident())?;
        let styles = self.comma_list(|p| p.style_value())?;
        self.line_end()?;
        self.b.class_defs.push((ids, styles));
        Ok(())
    }

    fn ident(&mut self) -> R<String> {
        let j = self.expect(K::Identifier)?;
        Ok(self.raw(j, 0).to_string())
    }

    fn class_statement(&mut self) -> R<()> {
        self.i += 1;
        let targets = self.comma_list(|p| p.ident())?;
        let classes = self.comma_list(|p| p.ident())?;
        self.line_end()?;
        self.b.class_assignments.push((targets, classes));
        Ok(())
    }

    fn style(&mut self) -> R<()> {
        self.i += 1;
        let t = self.ident()?;
        let styles = self.comma_list(|p| p.style_value())?;
        self.line_end()?;
        self.b.style_assignments.push((t, styles));
        Ok(())
    }

    fn style_value(&mut self) -> R<String> {
        let first = self.i;
        if self.cur() == K::MarkerlessSolid {
            self.i += 1;
            if !self.cur().is_word() {
                return self.fail("a CSS property");
            }
            self.i += 1;
        } else if self.cur().is_word() || self.cur() == K::CssIdentifier {
            self.i += 1;
        } else {
            return self.fail("a CSS property such as `fill`");
        }
        self.expect(K::Colon)?;
        if !is_style_part(self.cur()) {
            return self.fail("a CSS value");
        }
        while is_style_part(self.cur()) {
            self.i += 1;
        }
        Ok(self.raw_span(first, self.i - 1).replace("\\,", ","))
    }

    fn acc_title(&mut self) -> R<()> {
        let j = self.i;
        self.i += 1;
        self.line_end()?;
        let image = self.raw(j, 0);
        self.b.acc_title = js_trim(&image[image.find(':').unwrap() + 1..]).to_string();
        Ok(())
    }

    fn acc_descr(&mut self) -> R<()> {
        let j = self.i;
        let line = self.cur() == K::AccDescrLine;
        self.i += 1;
        self.line_end()?;
        let image = self.raw(j, 0);
        let text = if line { &image[image.find(':').unwrap() + 1..] } else { &image[image.find('{').unwrap() + 1..image.rfind('}').unwrap()] };
        self.b.acc_descr = collapse_indent(js_trim(text));
        Ok(())
    }

    /// a quoted or Markdown token's label: the text between the quotes, and where it starts
    fn quoted(&self, j: usize) -> (Label, usize) {
        let markdown = self.kind(j) == K::MarkdownString;
        let trim = if markdown { 2 } else { 1 };
        (Label { raw: self.raw(j, trim).to_string(), markdown }, self.start(j) + trim)
    }

    fn name(&mut self, brackets: bool) -> R<Name> {
        let k = self.cur();
        if k == K::Identifier {
            let j = self.i;
            self.i += 1;
            let id = self.raw(j, 0).to_string();
            let start = self.start(j);
            let open = self.cur();
            if open == K::LParen || (brackets && open == K::LBracket) {
                self.i += 1;
                let label = self.node_label()?;
                self.expect(if open == K::LParen { K::RParen } else { K::RBracket })?;
                return Ok(Name { id, label, start, generated: false, shape: Some(if open == K::LParen { Shape::Ellipse } else { Shape::Rect }) });
            }
            return Ok(Name { label: Label { raw: id.clone(), markdown: false }, id, start, generated: false, shape: None });
        }
        if k == K::PlainString || k == K::MarkdownString {
            let (label, start) = self.quoted(self.i);
            self.i += 1;
            return Ok(Name { id: generated_id(&label.raw), label, start, generated: true, shape: None });
        }
        self.fail("a name")
    }

    fn node_label(&mut self) -> R<Label> {
        let k = self.cur();
        if k == K::PlainString || k == K::MarkdownString {
            let (l, _) = self.quoted(self.i);
            self.i += 1;
            return Ok(l);
        }
        if !k.is_label_text() {
            return self.fail("a label");
        }
        let first = self.i;
        while self.cur().is_label_text() {
            self.i += 1;
        }
        Ok(Label { raw: self.raw_span(first, self.i - 1).to_string(), markdown: false })
    }

    fn item(&mut self, entity: bool) -> R<Item> {
        let n = self.name(entity)?;
        let mut it = Item { id: n.id, label: n.label, start: n.start, generated: n.generated, shape: if entity { n.shape } else { None }, metadata: None, stereotype: None, classes: vec![], explicit: false };
        if self.cur() == K::MetadataStart {
            it.metadata = Some(self.metadata()?);
        }
        if self.cur() == K::StereotypeStart {
            it.stereotype = Some(self.stereotype()?);
        }
        if self.cur() == K::ClassSeparator {
            it.classes = self.class_suffix()?;
        }
        it.explicit = it.shape.is_some() || it.metadata.is_some() || it.stereotype.is_some();
        Ok(it)
    }

    fn metadata(&mut self) -> R<Vec<Prop>> {
        self.i += 1;
        let mut props = Vec::new();
        self.skip_newlines();
        if matches!(self.cur(), K::Identifier | K::PlainString) {
            props.push(self.property()?);
            while self.separator_ahead() {
                self.separator();
                props.push(self.property()?);
            }
            if self.cur() == K::Comma {
                self.i += 1;
            }
            self.skip_newlines();
        }
        self.expect(K::RBrace)?;
        Ok(props)
    }

    /// v12 decided with three tokens whether a separator and another property follow
    fn separator_ahead(&self) -> bool {
        let (k1, k2, k3) = (self.cur(), self.kind(self.i + 1), self.kind(self.i + 2));
        let after_comma = |k: K| matches!(k, K::Identifier | K::PlainString);
        let after_newline = |k: K| matches!(k, K::Comma | K::Identifier | K::PlainString);
        if k1 == K::Comma {
            if after_comma(k2) {
                return true;
            }
            return k2 == K::Newline && (k3 == K::Newline || after_comma(k3));
        }
        if k1 == K::Newline {
            if after_newline(k2) {
                return true;
            }
            return k2 == K::Newline && (k3 == K::Newline || after_newline(k3));
        }
        false
    }

    fn separator(&mut self) {
        if self.cur() == K::Comma {
            self.i += 1;
            self.skip_newlines();
            return;
        }
        self.skip_newlines();
        if self.cur() == K::Comma {
            self.i += 1;
        }
        self.skip_newlines();
    }

    fn property(&mut self) -> R<Prop> {
        let key_at = self.i;
        if !matches!(self.cur(), K::Identifier | K::PlainString) {
            return self.fail("a property name");
        }
        self.i += 1;
        self.expect(K::Colon)?;
        let value_at = self.i;
        let vk = self.cur();
        if !matches!(vk, K::Identifier | K::PlainString | K::True | K::False) {
            return self.fail("a property value");
        }
        self.i += 1;
        let quoted = |p: &Self, j: usize| p.kind(j) == K::PlainString;
        let value = match vk {
            K::True => PropValue::Bool(true),
            K::False => PropValue::Bool(false),
            _ => PropValue::Str(self.raw(value_at, usize::from(quoted(self, value_at))).to_string()),
        };
        Ok(Prop { key: self.raw(key_at, usize::from(quoted(self, key_at))).to_string(), value })
    }

    fn stereotype(&mut self) -> R<String> {
        self.i += 1;
        let j = self.expect(K::StereotypeText)?;
        self.expect(K::StereotypeEnd)?;
        Ok(js_trim(self.raw(j, 0)).to_string())
    }

    fn class_suffix(&mut self) -> R<Vec<String>> {
        self.i += 1;
        self.comma_list(|p| p.ident())
    }

    fn relation_tail(&mut self) -> R<Tail> {
        let mut edge_id = None;
        if self.cur() == K::Identifier && self.kind(self.i + 1) == K::At {
            edge_id = Some((self.raw(self.i, 0).to_string(), self.start(self.i)));
            self.i += 2;
        }
        let arrow = self.arrow()?;
        let target = self.item(true)?;
        Ok(Tail { edge_id, arrow, target })
    }

    fn arrow(&mut self) -> R<Arrow> {
        let j = self.i;
        let k = self.cur();
        let assoc = |arrow, minlen| Arrow { ty: RelType::Association, arrow, label: None, minlen };
        match k {
            K::DependencyArrow => {
                self.i += 1;
                self.expect(K::Colon)?;
                let ty = match self.cur() {
                    K::Include => RelType::Include,
                    K::Extend => RelType::Extend,
                    _ => return self.fail("`include` or `extend`"),
                };
                self.i += 1;
                Ok(Arrow { ty, arrow: ArrowT::Point, label: Some(Label { raw: ty.name().into(), markdown: false }), minlen: 1 })
            }
            K::Generalization => {
                self.i += 1;
                Ok(Arrow { ty: RelType::Generalization, arrow: ArrowT::Point, label: None, minlen: 1 })
            }
            K::ForwardSolid => {
                self.i += 1;
                Ok(assoc(ArrowT::Point, self.minlen(j)))
            }
            K::ForwardCircle | K::ForwardCross => {
                self.i += 1;
                Ok(assoc(if k == K::ForwardCircle { ArrowT::Circle } else { ArrowT::Cross }, 1))
            }
            K::MarkerlessSolid => self.dashes(j),
            K::BackwardSolid | K::BackwardCircle | K::BackwardCross => self.backward(j, k),
            _ => self.fail("an arrow such as `-->`"),
        }
    }

    /// `--` (`---`, …), or exactly `--` with a label closed by `-->`, `--`, `--o` or `--x`
    fn dashes(&mut self, j: usize) -> R<Arrow> {
        self.i += 1;
        let close = |k: K| matches!(k, K::ForwardSolid | K::MarkerlessSolid | K::ForwardCircle | K::ForwardCross);
        if self.raw(j, 0) != "--" || !self.label_ahead(&close) {
            return Ok(Arrow { ty: RelType::Association, arrow: ArrowT::Line, label: None, minlen: self.minlen(j) });
        }
        let label = self.node_label()?;
        let last = self.i;
        if !close(self.cur()) {
            return self.fail("the end of the arrow");
        }
        self.i += 1;
        let arrow = match self.kind(last) {
            K::ForwardSolid => ArrowT::Point,
            K::ForwardCircle => ArrowT::Circle,
            K::ForwardCross => ArrowT::Cross,
            _ => ArrowT::Line,
        };
        let minlen = if matches!(arrow, ArrowT::Point | ArrowT::Line) { self.minlen(last) } else { 1 };
        Ok(Arrow { ty: RelType::Association, arrow, label: Some(label), minlen })
    }

    /// `<--` (`<---`, …), `o--`, `x--`; exactly `<--`, `o--` or `x--` may take a label and `--`
    fn backward(&mut self, j: usize, k: K) -> R<Arrow> {
        self.i += 1;
        let arrow = match k {
            K::BackwardSolid => ArrowT::ReversedPoint,
            K::BackwardCircle => ArrowT::ReversedCircle,
            _ => ArrowT::ReversedCross,
        };
        let solid = k == K::BackwardSolid;
        if (solid && self.raw(j, 0) != "<--") || !self.label_ahead(&|k| k == K::MarkerlessSolid) {
            return Ok(Arrow { ty: RelType::Association, arrow, label: None, minlen: if solid { self.minlen(j) } else { 1 } });
        }
        let label = self.node_label()?;
        let last = self.expect(K::MarkerlessSolid)?;
        Ok(Arrow { ty: RelType::Association, arrow, label: Some(label), minlen: if solid { self.minlen(last) } else { 1 } })
    }

    /// v12's `solidMinlen`: dashes - 1, at least 1
    fn minlen(&self, j: usize) -> usize {
        let dashes = self.raw(j, 0).bytes().filter(|&b| b == b'-').count();
        (if dashes == 0 { 2 } else { dashes }).saturating_sub(1).max(1)
    }

    /// v12's `hasLabeledRight`: label tokens from the cursor on, then one of `close`
    fn label_ahead(&mut self, close: &dyn Fn(K) -> bool) -> bool {
        let j = self.i;
        if !is_label_part(self.kind(j)) {
            return false;
        }
        let e = self.label_run_end(j);
        close(self.kind(e))
    }

    /// the first token at or after `j` that is not a label part; each run is scanned once
    fn label_run_end(&mut self, j: usize) -> usize {
        let mut e = j;
        let mut stop = None;
        while is_label_part(self.kind(e)) {
            let known = self.label_run[e];
            if known >= 0 {
                stop = Some(known as usize);
                break;
            }
            e += 1;
        }
        let stop = stop.unwrap_or(e);
        for p in j..e {
            self.label_run[p] = stop as i32;
        }
        stop
    }
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// commonDb's `setAccDescription`: a line break and the blanks after it as one line break
fn collapse_indent(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        out.push(c);
        if c == '\n' {
            let mut end = i + 1;
            while let Some(&(k, n)) = it.peek() {
                if is_js_space(n) {
                    end = k + n.len_utf8();
                    it.next();
                } else {
                    break;
                }
            }
            let _ = end;
        }
    }
    out
}
