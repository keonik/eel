//! The flowchart parser: recursive descent over the lexer's tokens, a port of Mermaid 13's
//! (`flow-parser.ts` and `parser.ts`), which follows the grammar of Mermaid 12's `flow.jison`.
//! It accepts and rejects what Mermaid does; unlike Mermaid it stops at the first error.

use std::borrow::Cow;

use super::lex::{K, Tok};
use super::model::{Builder, DocItem, Label, LabelType, LinkInfo, Mention, Parts};
use crate::shared::yaml::{self, YamlMap};
use crate::shared::entities::{LEGACY, NAMED};

type R<T> = Result<T, String>;

/// whether Mermaid decodes `&name;`
fn known_entity(name: &str) -> bool {
    // the longest `[A-Za-z][A-Za-z\d]*` prefix: what the reference's regex reads as the name
    let b = name.as_bytes();
    if b.is_empty() || !b[0].is_ascii_alphabetic() {
        return false;
    }
    let m = b.iter().position(|c| !c.is_ascii_alphanumeric()).unwrap_or(b.len());
    let head = &name[..m];
    if m == b.len() && (LEGACY.contains(&head) || NAMED.contains(&head)) {
        return true;
    }
    (2..=m).rev().any(|n| LEGACY.contains(&&head[..n]))
}

/// a token's text as Mermaid's parser saw it: `#name;` read as `&name;` (or kept when Mermaid
/// cannot decode it)
fn cook(s: &str) -> Cow<'_, str> {
    if !s.contains('#') {
        return Cow::Borrowed(s);
    }
    let b = s.as_bytes();
    let mut out: Option<String> = None;
    let mut done = 0;
    let mut i = 0;
    while let Some(p) = s[i..].find('#') {
        let at = i + p;
        let mut j = at + 1;
        while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
            j += 1;
        }
        if j > at + 1 && j < b.len() && b[j] == b';' {
            let name = &s[at + 1..j];
            let o = out.get_or_insert_with(String::new);
            o.push_str(&s[done..at]);
            if name.bytes().all(|c| c.is_ascii_digit()) {
                o.push_str("&#");
                o.push_str(name);
                o.push(';');
            } else if known_entity(name) {
                o.push('&');
                o.push_str(name);
                o.push(';');
            } else {
                o.push('#');
                o.push_str(name);
                o.push(';');
            }
            done = j + 1;
            i = j + 1;
        } else {
            i = at + 1;
        }
    }
    match out {
        None => Cow::Borrowed(s),
        Some(mut o) => {
            o.push_str(&s[done..]);
            Cow::Owned(o)
        }
    }
}

fn is_id(k: K) -> bool {
    matches!(k, K::Num | K::NodeString | K::Down | K::Minus | K::Default | K::Comma | K::Colon | K::Amp | K::Brkt | K::Mult | K::UnicodeText)
}
fn is_alphanum(k: K) -> bool {
    matches!(k, K::Num | K::UnicodeText | K::NodeString | K::Dir | K::Down | K::Minus | K::Comma | K::Colon | K::Amp | K::Brkt | K::Mult)
}
fn is_no_tags(k: K) -> bool {
    matches!(k, K::Num | K::NodeString | K::Space | K::Minus | K::Amp | K::UnicodeText | K::Colon | K::Mult | K::Brkt | K::Style | K::LinkStyle | K::ClassDef | K::Class | K::Click | K::Graph | K::Dir | K::Subgraph | K::End | K::Down | K::Up | K::StartLink)
}
fn is_style_part(k: K) -> bool {
    matches!(k, K::Num | K::NodeString | K::Colon | K::Space | K::Brkt | K::Style)
}
fn is_text_part(k: K) -> bool {
    matches!(k, K::Text | K::TagStart | K::TagEnd | K::UnicodeText)
}
fn is_edge_part(k: K) -> bool {
    matches!(k, K::EdgeText | K::UnicodeText)
}
fn is_none(_: K) -> bool {
    false
}

struct Frame<'a> {
    id: Option<Label<'a>>,
    title: Option<Label<'a>>,
    /// the title is the id (no `[…]` part)
    title_is_id: bool,
    list: Vec<DocItem>,
    collect: bool,
}

pub(crate) struct Parser<'a> {
    text: &'a str,
    toks: &'a [Tok],
    i: usize,
    pub b: Builder,
    frames: Vec<Frame<'a>>,
    list: Vec<DocItem>,
    collect: bool,
    max_depth: usize,
    /// whether the text has a `#`, so a token may hold an entity
    has_hash: bool,
    /// the nodes of the statement being read, reused
    bufs: [Vec<Mention<'a>>; 2],
}

impl<'a> Parser<'a> {
    pub fn new(text: &'a str, toks: &'a [Tok], b: Builder, max_depth: usize) -> Parser<'a> {
        Parser { text, toks, i: 0, b, frames: Vec::new(), list: Vec::new(), collect: false, max_depth, has_hash: text.contains('#'), bufs: [Vec::new(), Vec::new()] }
    }

    #[inline]
    fn kind(&self, j: usize) -> K {
        self.toks.get(j).map_or(K::Eos, |t| t.k)
    }

    #[inline]
    fn k(&self) -> K {
        self.kind(self.i)
    }

    #[inline]
    fn slice(&self, j: usize) -> &'a str {
        let t = &self.toks[j];
        &self.text[t.s as usize..t.e as usize]
    }

    /// a token's text as Mermaid's parser saw it
    fn raw(&self, j: usize) -> Cow<'a, str> {
        if self.has_hash { cook(self.slice(j)) } else { Cow::Borrowed(self.slice(j)) }
    }

    /// the concatenated text of the tokens `[from, to)`, as v12 joined the token texts
    fn run_text(&self, from: usize, to: usize) -> Cow<'a, str> {
        if to - from == 1 {
            return self.raw(from);
        }
        let contiguous = (from + 1..to).all(|j| self.toks[j].s == self.toks[j - 1].e);
        if contiguous {
            let whole = &self.text[self.toks[from].s as usize..self.toks[to - 1].e as usize];
            if !self.has_hash || !whole.contains('#') {
                return Cow::Borrowed(whole);
            }
        }
        let mut s = String::new();
        for j in from..to {
            s.push_str(&self.raw(j));
        }
        Cow::Owned(s)
    }

    fn found(&self, j: usize) -> String {
        match self.kind(j) {
            K::Eos | K::Eof => "the end of the text".into(),
            K::Newline => "a line break".into(),
            K::Space => "a space".into(),
            _ => {
                let t = self.slice(j).trim();
                let t: String = t.chars().take(24).collect();
                format!("`{t}`")
            }
        }
    }

    fn line_of(&self, j: usize) -> usize {
        let at = self.toks.get(j).map_or(self.text.len(), |t| t.s as usize);
        self.text.as_bytes()[..at.min(self.text.len())].iter().filter(|&&b| b == b'\n').count() + 1
    }

    fn fail<T>(&self, want: &str) -> R<T> {
        Err(format!("Error at line {}: Expected {want}, got {}", self.line_of(self.i), self.found(self.i)))
    }

    fn expect(&mut self, k: K, want: &str) -> R<usize> {
        if self.k() != k {
            return self.fail(want);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn separator(&mut self) -> R<()> {
        if !matches!(self.k(), K::Newline | K::Semi | K::Eof) {
            return self.fail("a line break or `;` or the end of the text");
        }
        self.i += 1;
        Ok(())
    }

    fn run(&mut self, part: fn(K) -> bool, want: &str) -> R<Cow<'a, str>> {
        if !part(self.k()) {
            return self.fail(want);
        }
        let from = self.i;
        self.i += 1;
        while part(self.k()) {
            self.i += 1;
        }
        Ok(self.run_text(from, self.i))
    }

    fn id_string(&mut self) -> R<Cow<'a, str>> {
        self.run(is_id, "a node id")
    }

    fn alpha_num(&mut self) -> R<Cow<'a, str>> {
        self.run(is_alphanum, "a node id")
    }

    /// a label: a string (one Str/MdStr token) or a first text token, then more text tokens of
    /// `part`
    fn label_run(&mut self, part: fn(K) -> bool, str_type: LabelType, want: &str) -> R<Label<'a>> {
        let from = self.i;
        let k = self.k();
        let ty = if k == K::Str {
            str_type
        } else if k == K::MdStr {
            LabelType::Markdown
        } else if part(k) {
            LabelType::Text
        } else {
            return self.fail(want);
        };
        self.i += 1;
        while part(self.k()) {
            self.i += 1;
        }
        Ok(Label { text: self.run_text(from, self.i), ty })
    }

    fn text(&mut self) -> R<Label<'a>> {
        self.label_run(is_text_part, LabelType::String, "label text")
    }

    fn edge_text(&mut self) -> R<Label<'a>> {
        self.label_run(is_edge_part, LabelType::String, "label text")
    }

    fn text_no_tags(&mut self) -> R<Label<'a>> {
        self.label_run(is_no_tags, LabelType::Text, "a node id")
    }

    /// a `"…"` value in a click statement (one Str token)
    fn expect_str(&mut self) -> R<Cow<'a, str>> {
        if self.k() != K::Str {
            return self.fail("a quoted string");
        }
        let l = self.label_run(is_none, LabelType::String, "a quoted string")?;
        Ok(l.text)
    }

    /// a node mention: an id, an optional shape with its label
    fn vertex(&mut self) -> R<Mention<'a>> {
        let name = self.id_string()?;
        let parts = self.shape()?;
        let vi = self.b.add_vertex(&name, parts)?;
        Ok(Mention { name, vi })
    }

    fn shape(&mut self) -> R<Parts<'a>> {
        let k = self.k();
        let simple = match k {
            K::SQS => Some(("square", K::SQE, "`]`")),
            K::DoubleCircleStart => Some(("doublecircle", K::DoubleCircleEnd, "`)))`")),
            K::EllipseStart => Some(("ellipse", K::EllipseEnd, "`-)`")),
            K::StadiumStart => Some(("stadium", K::StadiumEnd, "`])`")),
            K::SubroutineStart => Some(("subroutine", K::SubroutineEnd, "`]]`")),
            K::CylinderStart => Some(("cylinder", K::CylinderEnd, "`)]`")),
            K::TagEnd => Some(("odd", K::SQE, "`]`")),
            _ => None,
        };
        if let Some((name, close, what)) = simple {
            self.i += 1;
            let label = self.text()?;
            self.expect(close, what)?;
            return Ok(Parts { label: Some(label), typ: Some(name), ..Parts::default() });
        }
        match k {
            K::PS | K::DiamondStart => {
                let round = k == K::PS;
                let close = if round { K::PE } else { K::DiamondStop };
                let what = if round { "`)`" } else { "`}`" };
                self.i += 1;
                if self.k() != k {
                    let label = self.text()?;
                    self.expect(close, what)?;
                    return Ok(Parts { label: Some(label), typ: Some(if round { "round" } else { "diamond" }), ..Parts::default() });
                }
                self.i += 1;
                let label = self.text()?;
                self.expect(close, what)?;
                self.expect(close, what)?;
                Ok(Parts { label: Some(label), typ: Some(if round { "circle" } else { "hexagon" }), ..Parts::default() })
            }
            K::VertexWithPropsStart => {
                self.i += 1;
                let f = self.expect(K::NodeString, "a field name")?;
                let field = self.raw(f).into_owned();
                self.expect(K::Colon, "`:`")?;
                let v = self.expect(K::NodeString, "a value")?;
                let value = self.raw(v).into_owned();
                self.expect(K::Pipe, "`|`")?;
                let label = self.text()?;
                self.expect(K::SQE, "`]`")?;
                Ok(Parts { label: Some(label), typ: Some("rect"), props: Some((field, value)), ..Parts::default() })
            }
            K::TrapStart | K::InvTrapStart => {
                let trap = k == K::TrapStart;
                self.i += 1;
                let label = self.text()?;
                let (own, other) = if trap { (K::InvTrapEnd, K::TrapEnd) } else { (K::TrapEnd, K::InvTrapEnd) };
                if self.k() != own {
                    self.expect(other, "`\\]` or `/]`")?;
                    return Ok(Parts { label: Some(label), typ: Some(if trap { "trapezoid" } else { "inv_trapezoid" }), ..Parts::default() });
                }
                self.i += 1;
                Ok(Parts { label: Some(label), typ: Some(if trap { "lean_right" } else { "lean_left" }), ..Parts::default() })
            }
            _ => Ok(Parts::default()),
        }
    }

    fn styled_vertex(&mut self) -> R<Mention<'a>> {
        let m = self.vertex()?;
        if self.k() == K::StyleSeparator {
            self.i += 1;
            let cls = self.id_string()?;
            self.b.set_class(&m.name, &cls);
        }
        Ok(m)
    }

    /// `A`, `A@{…}`, `A & B & …`: the nodes, pushed to `out`
    fn node(&mut self, out: &mut Vec<Mention<'a>>) -> R<()> {
        let first = self.styled_vertex()?;
        out.push(first);
        loop {
            if self.k() == K::Space && self.kind(self.i + 1) == K::ShapeData {
                self.i += 1;
            }
            let data = if self.k() == K::ShapeData { Some(self.shape_data()?) } else { None };
            let next = if self.k() == K::Space && self.ampersand()? { Some(self.styled_vertex()?) } else { None };
            if let Some(d) = data {
                let last = out.len() - 1;
                self.b.add_vertex(&out[last].name, Parts { data: d, ..Parts::default() })?;
            }
            match next {
                None => return Ok(()),
                Some(n) => out.push(n),
            }
        }
    }

    /// the blanks at the cursor and a ` & ` after them: whether another node follows
    fn ampersand(&mut self) -> R<bool> {
        loop {
            self.i += 1;
            if self.k() != K::Space {
                break;
            }
        }
        if self.k() != K::Amp {
            return Ok(false);
        }
        self.i += 1;
        if self.k() != K::Space {
            return self.fail("a space");
        }
        while self.k() == K::Space {
            self.i += 1;
        }
        Ok(true)
    }

    /// the `@{ … }` at the cursor (blocks back to back are one): its YAML as a map, if it is one
    fn shape_data(&mut self) -> R<Option<YamlMap>> {
        // the first `@{`
        self.i += 1;
        let mut built = String::new();
        let mut in_string = false;
        loop {
            while self.k() == K::ShapeData {
                let raw = self.raw(self.i);
                let piece: &str = &raw;
                if piece == "\"" {
                    in_string = !in_string;
                    built.push('"');
                } else if in_string {
                    // a line break in a string is `<br/>`: /\n\s*/g
                    let mut it = piece.chars().peekable();
                    while let Some(c) = it.next() {
                        if c == '\n' {
                            built.push_str("<br/>");
                            while it.peek().is_some_and(|n| yaml::is_js_space(*n)) {
                                it.next();
                            }
                        } else {
                            built.push(c);
                        }
                    }
                } else {
                    built.push_str(piece);
                }
                self.i += 1;
            }
            if self.k() != K::ShapeDataEnd {
                return self.fail("`}`");
            }
            self.i += 1;
            if self.k() != K::ShapeData {
                break;
            }
            self.i += 1;
        }
        // several lines are block YAML, one line is read as `{ … }`
        let value = if built.contains('\n') { yaml::parse(&(built + "\n"), "") } else { yaml::parse(&format!("{{\n{built}\n}}"), "") };
        match value {
            Err(e) => Err(format!("Invalid YAML: {e}")),
            Ok(serde_json::Value::Object(m)) => Ok(Some(m)),
            Ok(_) => Ok(None),
        }
    }

    fn link(&mut self) -> R<LinkInfo> {
        let mut id: Option<String> = None;
        if self.k() == K::LinkId {
            id = Some(self.raw(self.i).into_owned());
            self.i += 1;
        }
        match self.k() {
            K::Link => {
                let raw = self.raw(self.i);
                self.i += 1;
                let mut info = destruct_link(&raw, None);
                info.id = id;
                if self.k() == K::Pipe {
                    self.i += 1;
                    let label = self.text()?;
                    info.text = Some((label.text.into_owned(), label.ty));
                    self.expect(K::Pipe, "`|`")?;
                    if self.k() == K::Space {
                        self.i += 1;
                    }
                }
                Ok(info)
            }
            K::StartLink => {
                let start = self.raw(self.i);
                self.i += 1;
                let label = self.edge_text()?;
                if self.k() != K::Link {
                    return self.fail("an arrow such as `-->`");
                }
                let end = self.raw(self.i);
                self.i += 1;
                let mut info = destruct_link(&end, Some(&start));
                info.text = Some((label.text.into_owned(), label.ty));
                info.id = id;
                Ok(info)
            }
            _ => self.fail("a link such as `-->`"),
        }
    }

    /// nodes joined by links; with `collect`, what Mermaid's grammar collects into an enclosing
    /// block (else nothing)
    fn vertex_statement(&mut self, collect: bool) -> R<Vec<String>> {
        let [mut cur, mut next] = std::mem::take(&mut self.bufs);
        cur.clear();
        self.node(&mut cur)?;
        let names = |v: &[Mention<'a>]| -> Vec<String> { v.iter().map(|m| m.name.to_string()).collect() };
        let first = if collect { names(&cur) } else { Vec::new() };
        // v12 collected `$3.concat($1)` per link, newest first: kept as parts, joined once
        let mut later: Vec<Vec<String>> = Vec::new();
        loop {
            let t = self.k();
            if t != K::Link && t != K::StartLink && t != K::LinkId {
                self.bufs = [cur, next];
                return Ok(if later.is_empty() { first } else { later.into_iter().rev().flatten().chain(first).collect() });
            }
            let info = self.link()?;
            next.clear();
            self.node(&mut next)?;
            self.b.add_link(&cur, &next, &info)?;
            if collect {
                later.push(names(&next));
            }
            std::mem::swap(&mut cur, &mut next);
        }
    }

    fn style(&mut self) -> R<Cow<'a, str>> {
        self.run(is_style_part, "a style")
    }

    fn styles_opt(&mut self) -> R<Vec<String>> {
        let mut out = vec![self.style()?.into_owned()];
        while self.k() == K::Comma {
            self.i += 1;
            out.push(self.style()?.into_owned());
        }
        Ok(out)
    }

    fn link_style(&mut self) -> R<()> {
        self.i += 1;
        self.expect(K::Space, "a space")?;
        let mut positions: Vec<String> = Vec::new();
        if self.k() == K::Default {
            positions.push(self.raw(self.i).into_owned());
            self.i += 1;
        } else {
            let n = self.expect(K::Num, "a link number such as `0`")?;
            positions.push(self.raw(n).into_owned());
            while self.k() == K::Comma {
                self.i += 1;
                let n = self.expect(K::Num, "a link number such as `0`")?;
                positions.push(self.raw(n).into_owned());
            }
        }
        self.expect(K::Space, "a space")?;
        if self.k() != K::Interpolate {
            let styles = self.styles_opt()?;
            return self.b.update_link(&positions, styles);
        }
        self.i += 1;
        self.expect(K::Space, "a space")?;
        let interpolate = self.alpha_num()?;
        if self.k() == K::Space {
            self.i += 1;
            let styles = self.styles_opt()?;
            self.b.update_link_interpolate(&positions, &interpolate)?;
            self.b.update_link(&positions, styles)
        } else {
            self.b.update_link_interpolate(&positions, &interpolate)
        }
    }

    fn click(&mut self) -> R<()> {
        let id = self.raw(self.i);
        self.i += 1;
        let k = self.k();
        let url: Cow<str>;
        if k == K::CallbackName {
            let name = self.raw(self.i);
            self.i += 1;
            let args = if self.k() == K::CallbackArgs {
                self.i += 1;
                Some(self.raw(self.i - 1))
            } else {
                None
            };
            return self.callback(&id, &name, args.as_deref());
        } else if k == K::Href {
            self.i += 1;
            url = self.expect_str()?;
        } else if k == K::Str {
            url = self.expect_str()?;
        } else {
            let name = self.alpha_num()?;
            return self.callback(&id, &name, None);
        }
        if self.k() != K::Space {
            self.b.set_link(&id, &url, None);
            return Ok(());
        }
        self.i += 1;
        if self.k() == K::LinkTarget {
            let target = self.raw(self.i);
            self.i += 1;
            self.b.set_link(&id, &url, Some(&target));
            return Ok(());
        }
        let tooltip = self.expect_str()?;
        if self.k() == K::Space {
            self.i += 1;
            let t = self.expect(K::LinkTarget, "a link target such as `_blank`")?;
            let target = self.raw(t);
            self.b.set_link(&id, &url, Some(&target));
        } else {
            self.b.set_link(&id, &url, None);
        }
        self.b.set_tooltip(&id, &tooltip);
        Ok(())
    }

    fn callback(&mut self, id: &str, name: &str, args: Option<&str>) -> R<()> {
        let mut tooltip = None;
        if self.k() == K::Space {
            self.i += 1;
            tooltip = Some(self.expect_str()?);
        }
        self.b.set_click_event(id, name, args);
        if let Some(t) = tooltip {
            self.b.set_tooltip(id, &t);
        }
        Ok(())
    }

    /// One statement; what Mermaid's grammar adds to an enclosing block's list.
    fn statement(&mut self) -> R<Option<DocItem>> {
        let t = self.k();
        match t {
            K::Style => {
                self.i += 1;
                self.expect(K::Space, "a space")?;
                let id = self.id_string()?;
                self.expect(K::Space, "a space")?;
                let styles = self.styles_opt()?;
                self.b.add_vertex(&id, Parts { styles: Some(styles), ..Parts::default() })?;
                self.separator()?;
                Ok(None)
            }
            K::LinkStyle => {
                self.link_style()?;
                self.separator()?;
                Ok(None)
            }
            K::ClassDef => {
                self.i += 1;
                self.expect(K::Space, "a space")?;
                let id = self.id_string()?;
                self.expect(K::Space, "a space")?;
                let styles = self.styles_opt()?;
                self.b.add_class(&id, &styles);
                self.separator()?;
                Ok(None)
            }
            K::Class => {
                self.i += 1;
                self.expect(K::Space, "a space")?;
                let targets = self.id_string()?;
                self.expect(K::Space, "a space")?;
                let cls = self.id_string()?;
                self.b.set_class(&targets, &cls);
                self.separator()?;
                Ok(None)
            }
            K::Click => {
                self.click()?;
                self.separator()?;
                Ok(None)
            }
            K::DirectionTB | K::DirectionBT | K::DirectionRL | K::DirectionLR | K::DirectionTD => {
                self.i += 1;
                Ok(Some(DocItem::Dir(match t {
                    K::DirectionTB => "TB",
                    K::DirectionBT => "BT",
                    K::DirectionRL => "RL",
                    K::DirectionLR => "LR",
                    _ => "TD",
                })))
            }
            K::AccTitle => {
                self.i += 1;
                let v = self.expect(K::AccTitleValue, "an accessible title")?;
                let value = self.raw(v).trim_matches(yaml::is_js_space).to_string();
                self.b.set_acc_title(&value);
                Ok(Some(DocItem::One(value)))
            }
            K::AccDescr => {
                self.i += 1;
                let v = self.expect(K::AccDescrValue, "an accessible description")?;
                let value = self.raw(v).trim_matches(yaml::is_js_space).to_string();
                self.b.set_acc_description(&value);
                Ok(Some(DocItem::One(value)))
            }
            K::AccDescrMultilineValue => {
                let value = self.raw(self.i).trim_matches(yaml::is_js_space).to_string();
                self.i += 1;
                self.b.set_acc_description(&value);
                Ok(Some(DocItem::One(value)))
            }
            K::Embed => self.embed(),
            _ if is_id(t) => {
                let names = self.vertex_statement(self.collect)?;
                self.separator()?;
                Ok(if self.collect { Some(DocItem::Many(names)) } else { None })
            }
            _ => self.fail("a statement such as `style`, `classDef`, `class`, `click` or `subgraph`"),
        }
    }

    /// `mermaid id["Title"] {` body `}` (ADR-15): a vertex with the block's id
    fn embed(&mut self) -> R<Option<DocItem>> {
        self.i += 1;
        self.expect(K::Space, "a space")?;
        let name = self.id_string()?;
        let mut title: Option<Label> = None;
        let had_title = self.k() == K::SQS;
        if self.k() == K::SQS {
            self.i += 1;
            title = Some(self.text()?);
            self.expect(K::SQE, "`]`")?;
        }
        while self.k() == K::Space {
            self.i += 1;
        }
        self.expect(K::EmbedOpen, "`{` at the end of the line")?;
        let body = self.expect(K::EmbedBody, "a block body")?;
        if self.k() != K::EmbedEnd {
            return Err(format!("Unclosed block: the `mermaid {name}` block has no closing `}}`."));
        }
        self.i += 1;
        let label = title.unwrap_or(Label { text: Cow::Borrowed(""), ty: LabelType::Text });
        let vi = self.b.add_vertex(&name, Parts { label: Some(label), typ: Some("embed"), ..Parts::default() })?;
        let title_text = match (had_title, vi) {
            (true, Some(vi)) => Some(self.b.vertices[vi].text.clone()).filter(|t| !t.is_empty()),
            _ => None,
        };
        self.b.add_embed(&name, title_text, self.slice(body))?;
        self.separator()?;
        Ok(Some(DocItem::Many(vec![name.into_owned()])))
    }

    fn subgraph_header(&mut self) -> R<()> {
        self.i += 1;
        let mut id = None;
        let mut title = None;
        let mut title_is_id = false;
        let t = self.k();
        if matches!(t, K::Newline | K::Semi | K::Eof) {
            self.i += 1;
        } else {
            self.expect(K::Space, "a space")?;
            let l = self.text_no_tags()?;
            id = Some(Label { text: l.text.clone(), ty: l.ty });
            title = Some(l);
            title_is_id = true;
            if self.k() == K::SQS {
                self.i += 1;
                title = Some(self.text()?);
                title_is_id = false;
                self.expect(K::SQE, "`]`")?;
            }
            if !matches!(self.k(), K::Newline | K::Semi | K::Eof) {
                return self.fail("a line break or `;` or the end of the text");
            }
            self.i += 1;
        }
        let outer_list = std::mem::take(&mut self.list);
        self.frames.push(Frame { id, title, title_is_id, list: outer_list, collect: self.collect });
        self.collect = true;
        if self.frames.len() == self.max_depth.saturating_add(1) {
            return Err(format!("Subgraphs are nested {} deep here, over the limit of {}.", self.frames.len(), self.max_depth));
        }
        Ok(())
    }

    /// `end`: closes the innermost subgraph
    fn close_end(&mut self) -> R<()> {
        let Some(frame) = self.frames.pop() else {
            return Err(format!("Error at line {}: Unexpected `end`: there is no open subgraph to close.", self.line_of(self.i)));
        };
        self.i += 1;
        let list = std::mem::replace(&mut self.list, frame.list);
        let sg = self.b.add_subgraph(frame.id.as_ref(), frame.title_is_id, &list, frame.title.as_ref())?;
        self.collect = frame.collect;
        if self.collect {
            self.list.push(DocItem::One(sg));
        }
        Ok(())
    }

    pub fn document(&mut self) -> R<()> {
        loop {
            let t = self.k();
            if t == K::Eos {
                break;
            }
            self.document_item(t)?;
        }
        if !self.frames.is_empty() {
            return Err("Unclosed subgraph: a subgraph has no `end`.".into());
        }
        self.b.finish()
    }

    fn document_item(&mut self, t: K) -> R<()> {
        if t == K::End {
            return self.close_end();
        }
        if matches!(t, K::Semi | K::Newline | K::Space | K::Eof) {
            if self.collect {
                let r = self.raw(self.i).into_owned();
                self.list.push(DocItem::One(r));
            }
            self.i += 1;
            return Ok(());
        }
        if t == K::Subgraph {
            return self.subgraph_header();
        }
        let item = self.statement()?;
        if self.collect {
            if let Some(item) = item {
                let empty = matches!(&item, DocItem::Many(v) if v.is_empty());
                if !empty {
                    self.list.push(item);
                }
            }
        }
        Ok(())
    }

    /// the header: blanks, the keyword and a direction; returns the keyword
    pub fn header(&mut self) -> R<&'a str> {
        while matches!(self.k(), K::Space | K::Newline) {
            self.i += 1;
        }
        if self.k() != K::Graph {
            return self.fail("`graph` or `flowchart`");
        }
        let kw = self.slice(self.i);
        self.i += 1;
        if self.k() == K::NoDir {
            self.i += 1;
            self.b.set_direction("TB");
            return Ok(kw);
        }
        let d = self.expect(K::Dir, "a direction such as `TD` or `LR`")?;
        let dir = self.raw(d);
        self.b.set_direction(&dir);
        let t = self.k();
        if t == K::Space {
            while self.k() == K::Space {
                self.i += 1;
            }
            if self.k() != K::Newline {
                return self.fail("a line break");
            }
        } else if !matches!(t, K::Semi | K::Newline) {
            return self.fail("a line break or `;`");
        }
        self.i += 1;
        Ok(kw)
    }
}

fn arrow_type(c: u8) -> &'static str {
    match c {
        b'<' => "arrow_point",
        b'x' => "arrow_cross",
        _ => "arrow_circle",
    }
}

struct Half {
    r#type: &'static str,
    stroke: &'static str,
    length: Option<u32>,
}

fn destruct_start(raw: &str) -> Half {
    let mut s = raw.trim_matches(yaml::is_js_space);
    let mut ty = "arrow_open";
    if let Some(&c) = s.as_bytes().first() {
        if matches!(c, b'<' | b'x' | b'o') {
            ty = arrow_type(c);
            s = &s[1..];
        }
    }
    let mut stroke = "normal";
    if s.contains('=') {
        stroke = "thick";
    }
    if s.contains('.') {
        stroke = "dotted";
    }
    Half { r#type: ty, stroke, length: None }
}

fn destruct_end(raw: &str) -> Half {
    let s = raw.trim_matches(yaml::is_js_space);
    let b = s.as_bytes();
    let mut line = &s[..s.len().saturating_sub(1)];
    let mut ty = "arrow_open";
    let last = b.last().copied().unwrap_or(0);
    let twin = match last {
        b'x' => Some(b'x'),
        b'>' => Some(b'<'),
        b'o' => Some(b'o'),
        _ => None,
    };
    if let Some(tw) = twin {
        ty = arrow_type(if tw == b'<' { b'<' } else { tw });
        if b.first() == Some(&tw) {
            ty = match ty {
                "arrow_point" => "double_arrow_point",
                "arrow_cross" => "double_arrow_cross",
                _ => "double_arrow_circle",
            };
            line = &line[1.min(line.len())..];
        }
    }
    let mut stroke = "normal";
    let mut length = line.len() as i64 - 1;
    if line.starts_with('=') {
        stroke = "thick";
    }
    if line.starts_with('~') {
        stroke = "invisible";
    }
    let dots = line.bytes().filter(|&c| c == b'.').count();
    if dots > 0 {
        stroke = "dotted";
        length = dots as i64;
    }
    Half { r#type: ty, stroke, length: Some(length.max(0) as u32) }
}

pub(crate) fn destruct_link(end: &str, start: Option<&str>) -> LinkInfo {
    let info = destruct_end(end);
    let Some(start) = start.filter(|s| !s.is_empty()) else {
        return LinkInfo { r#type: info.r#type, stroke: info.stroke, length: info.length, text: None, id: None };
    };
    let s = destruct_start(start);
    let invalid = LinkInfo { r#type: "INVALID", stroke: "INVALID", length: None, text: None, id: None };
    if s.stroke != info.stroke {
        return invalid;
    }
    let ty = if s.r#type == "arrow_open" {
        info.r#type
    } else {
        if s.r#type != info.r#type {
            return invalid;
        }
        match s.r#type {
            "arrow_point" => "double_arrow_point",
            "arrow_cross" => "double_arrow_cross",
            _ => "double_arrow_circle",
        }
    };
    LinkInfo { r#type: ty, stroke: s.stroke, length: info.length, text: None, id: None }
}
