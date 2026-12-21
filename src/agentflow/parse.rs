//! The agentflow parser: recursive descent over the lexer's tokens, a port of Mermaid 13's
//! (the flow family's `flow-parser.ts` and agentflow's `parser.ts`), which follow the grammar of
//! Mermaid 12's `agentflow.jison`: flowchart's grammar with `flow`, `global` and `connector` in
//! place of `subgraph`, three links, and a `%%` comment that is a token ending a statement. It
//! accepts and rejects what Mermaid does; unlike Mermaid it stops at the first error.

use std::borrow::Cow;

use super::lex::{K, Tok};
use super::model::{Builder, DocItem, Label, LabelType, LinkInfo, Mention, Parts, Semantic};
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
    matches!(k, K::Num | K::NodeString | K::Space | K::Minus | K::Amp | K::UnicodeText | K::Colon | K::Mult | K::Brkt | K::Style | K::LinkStyle | K::ClassDef | K::Class | K::Click | K::Graph | K::Dir | K::Flow | K::Connector | K::Global | K::End | K::Down | K::Up | K::StartLink)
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
/// jison's `separator`: a line break, `;`, the end of the text or a comment
fn is_line_end(k: K) -> bool {
    matches!(k, K::Newline | K::Semi | K::Eof | K::Comment)
}

#[derive(PartialEq, Eq)]
enum FrameKind {
    Flow,
    Global,
}

struct Frame<'a> {
    kind: FrameKind,
    id: Option<Label<'a>>,
    title: Option<Label<'a>>,
    data: Option<YamlMap>,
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
        if !is_line_end(self.k()) {
            return self.fail("a line break, `;` or a comment");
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
        self.b.add_vertex(&name, parts)?;
        Ok(Mention { name })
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
            let data = if self.k() == K::ShapeData { Some(self.shape_data()?) } else { None };
            let next = if self.k() == K::Space && self.ampersand(data.is_some())? { Some(self.styled_vertex()?) } else { None };
            if let Some(d) = data {
                let last = out.len() - 1;
                self.b.add_vertex(&out[last].name, Parts { data: Some(d), ..Parts::default() })?;
            }
            match next {
                None => return Ok(()),
                Some(n) => out.push(n),
            }
        }
    }

    /// the blanks at the cursor and a ` & ` after them: whether another node follows; after
    /// `@{ … }` only `&` and another node may follow on the line
    fn ampersand(&mut self, after_data: bool) -> R<bool> {
        loop {
            self.i += 1;
            if self.k() != K::Space {
                break;
            }
        }
        if self.k() != K::Amp {
            if after_data {
                return self.fail("`&` (after metadata `@{ … }` only `&` and another node may follow on the line)");
            }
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

    /// the `@{ … }` at the cursor (blocks back to back are one), read as Mermaid reads it: a newline
    /// in a string is `<br/>`, one line is read as `{ … }`, several as block YAML, retried once
    /// without the commas that end a line when that fails; a value that is no map is `{}`
    fn shape_data(&mut self) -> R<YamlMap> {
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
        let multiline = built.contains('\n');
        let mut result = if multiline { yaml::parse(&format!("{built}\n"), "") } else { yaml::parse(&format!("{{\n{built}\n}}"), "") };
        if result.is_err() && multiline {
            let stripped = strip_line_trailing_commas(&built);
            if stripped != built {
                if let Ok(v) = yaml::parse(&format!("{stripped}\n"), "") {
                    result = Ok(v);
                }
            }
        }
        match result {
            Err(e) => Err(format!("Invalid YAML: {e}")),
            Ok(serde_json::Value::Object(m)) => Ok(m),
            Ok(_) => Ok(YamlMap::new()),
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
            K::Connector => self.connector(),
            _ if is_id(t) => {
                let names = self.vertex_statement(self.collect)?;
                self.separator()?;
                Ok(if self.collect { Some(DocItem::Many(names)) } else { None })
            }
            _ => self.fail("a statement such as `style`, `classDef`, `class`, `click` or `subgraph`"),
        }
    }

    /// `connector id`, `connector id[title]`, each with optional metadata: its id
    fn connector(&mut self) -> R<Option<DocItem>> {
        self.i += 1;
        self.expect(K::Space, "a space")?;
        let id = self.text_no_tags()?;
        let mut title: Option<Label> = None;
        if self.k() == K::SQS {
            self.i += 1;
            title = Some(self.text()?);
            self.expect(K::SQE, "`]`")?;
        }
        let data = if self.k() == K::ShapeData { Some(self.shape_data()?) } else { None };
        if !is_line_end(self.k()) {
            return self.fail("a line break, `;` or a comment");
        }
        let sid = self.b.add_connector(&id.text, title.as_ref());
        if let Some(d) = data {
            if !sid.is_empty() {
                self.b.add_vertex(&sid, Parts { data: Some(d), ..Parts::default() })?;
            }
        }
        self.separator()?;
        Ok(Some(DocItem::One(sid)))
    }

    /// `flow`, `flow id`, `flow id[title]`, each of the named ones with optional metadata, then a
    /// separator
    fn flow_header(&mut self) -> R<()> {
        self.i += 1;
        let mut id = None;
        let mut title = None;
        let mut data = None;
        if !is_line_end(self.k()) {
            self.expect(K::Space, "a space or a line break")?;
            id = Some(self.text_no_tags()?);
            if self.k() == K::SQS {
                self.i += 1;
                title = Some(self.text()?);
                self.expect(K::SQE, "`]`")?;
            }
            if self.k() == K::ShapeData {
                data = Some(self.shape_data()?);
            }
            if !is_line_end(self.k()) {
                return self.fail("a line break, `;` or a comment");
            }
        }
        self.i += 1;
        self.open_frame(Frame { kind: FrameKind::Flow, id, title, data, list: Vec::new(), collect: false })
    }

    /// `global`, then a separator
    fn global_header(&mut self) -> R<()> {
        self.i += 1;
        self.separator()?;
        self.open_frame(Frame { kind: FrameKind::Global, id: None, title: None, data: None, list: Vec::new(), collect: false })
    }

    fn open_frame(&mut self, mut frame: Frame<'a>) -> R<()> {
        frame.list = std::mem::take(&mut self.list);
        frame.collect = self.collect;
        let kind = if frame.kind == FrameKind::Flow { "Flows" } else { "Flows" };
        self.frames.push(frame);
        self.collect = true;
        if self.frames.len() == self.max_depth.saturating_add(1) {
            return Err(format!("{kind} are nested {} deep here, over the limit of {}.", self.frames.len(), self.max_depth));
        }
        Ok(())
    }

    /// `end`: closes the innermost flow or global block
    fn close_end(&mut self) -> R<()> {
        let Some(frame) = self.frames.pop() else {
            return Err(format!("Error at line {}: Unexpected `end`: there is no open `flow` or `global` to close.", self.line_of(self.i)));
        };
        self.i += 1;
        let list = std::mem::replace(&mut self.list, frame.list);
        let mut item = None;
        match frame.kind {
            FrameKind::Global => self.b.add_global(&list),
            FrameKind::Flow => {
                // `flow id` has an empty title; `flow id[title]` the bracketed one
                let title = match (&frame.id, frame.title) {
                    (None, _) => None,
                    (Some(_), Some(t)) => Some(t),
                    (Some(_), None) => Some(Label { text: Cow::Borrowed(""), ty: LabelType::Text }),
                };
                let fid = self.b.add_flow(frame.id.as_ref().map(|l| &*l.text), &list, title.as_ref());
                // Mermaid applied the header's metadata once the flow existed, at its `end`
                if let Some(d) = frame.data {
                    self.b.add_vertex(&fid, Parts { data: Some(d), ..Parts::default() })?;
                }
                item = Some(fid);
            }
        }
        self.collect = frame.collect;
        if self.collect {
            if let Some(fid) = item {
                self.list.push(DocItem::One(fid));
            }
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
            return Err("Unclosed block: a `flow` or `global` has no `end`.".into());
        }
        self.b.finish();
        Ok(())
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
        match t {
            K::Comment => {
                self.i += 1;
                return Ok(());
            }
            K::Flow => return self.flow_header(),
            K::Global => return self.global_header(),
            _ => {}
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

    /// the header: blanks, comments, the keyword and a direction
    pub fn header(&mut self) -> R<()> {
        while matches!(self.k(), K::Space | K::Newline | K::Comment) {
            self.i += 1;
        }
        if self.k() != K::Graph {
            return self.fail("`agentflow` (or its alias `agentflow-beta`)");
        }
        self.i += 1;
        if self.k() == K::NoDir {
            self.i += 1;
            self.b.set_direction("TB");
            return Ok(());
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
        } else if !matches!(t, K::Semi | K::Newline | K::Comment) {
            return self.fail("a line break, `;` or a comment");
        }
        self.i += 1;
        Ok(())
    }
}

// v12's `stripLineTrailingCommas`: the multi-line `@{ … }` body without the commas that end its
// lines, for the one retry v12 made when the body failed as block YAML

#[derive(Default)]
struct Open {
    single: bool,
    double: bool,
    flow_depth: usize,
}

/// scans `line`, updating `open`; returns where a `#` comment starts
fn scan_line(line: &str, open: &mut Open) -> Option<usize> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let ch = b[i];
        if open.double {
            if ch == b'\\' {
                i += 1;
            } else if ch == b'"' {
                open.double = false;
            }
        } else if open.single {
            if ch == b'\'' {
                open.single = false;
            }
        } else if ch == b'"' {
            open.double = true;
        } else if ch == b'\'' {
            open.single = true;
        } else if ch == b'#' && (i == 0 || b[i - 1] == b' ' || b[i - 1] == b'\t') {
            return Some(i);
        } else if ch == b'[' || ch == b'{' {
            open.flow_depth += 1;
        } else if ch == b']' || ch == b'}' {
            open.flow_depth = open.flow_depth.saturating_sub(1);
        }
        i += 1;
    }
    None
}

/// `/:\s*[>|][\d+-]*\s*$/`
fn opens_block_scalar(code: &str) -> bool {
    let t = code.trim_end_matches(yaml::is_js_space);
    let t = t.trim_end_matches(|c: char| c.is_ascii_digit() || c == '+' || c == '-');
    let Some(t) = t.strip_suffix(['>', '|']) else { return false };
    t.trim_end_matches(yaml::is_js_space).ends_with(':')
}

fn strip_line_trailing_commas(body: &str) -> String {
    let mut open = Open::default();
    let mut block_indent: Option<usize> = None;
    let mut out: Vec<String> = Vec::new();
    for line in body.split('\n') {
        let indent = line.len() - line.trim_start_matches(yaml::is_js_space).len();
        if let Some(bi) = block_indent {
            if line.trim_matches(yaml::is_js_space).is_empty() || indent > bi {
                out.push(line.to_string());
                continue;
            }
            block_indent = None;
        }
        let comment_start = scan_line(line, &mut open);
        if open.single || open.double || open.flow_depth > 0 {
            out.push(line.to_string());
            continue;
        }
        let (code, comment) = match comment_start {
            Some(c) => (&line[..c], &line[c..]),
            None => (line, ""),
        };
        if opens_block_scalar(code) {
            block_indent = Some(indent);
            out.push(line.to_string());
            continue;
        }
        // `code.replace(/,([\t ]*)$/, '$1') + comment`
        let trimmed = code.trim_end_matches([' ', '\t']);
        let code2 = match trimmed.strip_suffix(',') {
            Some(head) => format!("{head}{}", &code[trimmed.len()..]),
            None => code.to_string(),
        };
        out.push(format!("{code2}{comment}"));
    }
    out.join("\n")
}

// agentflow's `destructLink`: `--+[x>]` and `-.+-`, or `-- text --+[x>]`

pub(crate) fn destruct_link(end: &str, start: Option<&str>) -> LinkInfo {
    let s = end.trim_matches(yaml::is_js_space);
    let mut line = &s[..s.len().saturating_sub(1)];
    let mut ty = "arrow_open";
    match s.as_bytes().last() {
        Some(b'x') => ty = "arrow_cross",
        Some(b'>') => ty = "arrow_point",
        _ => line = s,
    }
    let mut stroke = "normal";
    let mut length = line.len() as i64 - 1;
    let dots = line.bytes().filter(|&c| c == b'.').count();
    if dots > 0 {
        stroke = "dotted";
        length = dots as i64;
    }
    // `-- text -->`: the start (always `--`) gives the stroke, the end the type
    if let Some(st) = start {
        if st.trim_matches(yaml::is_js_space).contains('.') != (stroke == "dotted") {
            return LinkInfo { r#type: "INVALID", stroke: "INVALID", length: None, semantic: None, text: None, id: None };
        }
    }
    let semantic = match (ty, stroke) {
        ("arrow_point", "normal") => Some(Semantic::Sequence),
        ("arrow_cross", "normal") => Some(Semantic::Failure),
        ("arrow_open", "dotted") => Some(Semantic::Reference),
        _ => None,
    };
    LinkInfo { r#type: ty, stroke, length: Some(length.max(0) as u32), semantic, text: None, id: None }
}
