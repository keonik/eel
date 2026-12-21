//! The state diagram parser: recursive descent over the lexer's tokens, a port of Mermaid 13's
//! (`diagram-state` `parser.ts`), which follows the grammar of Mermaid 12's `stateDiagram.jison`
//! (`grammar/state.ebnf` there is the normative form). It accepts and rejects what Mermaid does;
//! unlike Mermaid it stops at the first error.

use std::borrow::Cow;

use super::lex::{K, Tok};
use super::model::{BlockRec, Builder, Desc, Embed, FxMap, Item, StateItem, Ty, js_trim};
use crate::shared::yaml;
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

/// v12's `trimColon`: a description without its `:`
fn trim_colon(s: &str) -> String {
    match s.strip_prefix(':') {
        Some(r) => js_trim(r).to_string(),
        None => js_trim(s).to_string(),
    }
}

/// `/^`[^`]*`$/` on the trimmed description of `state "`…`" as X`
fn markdown_string(descr: &str) -> bool {
    let t = js_trim(descr);
    t.len() >= 2 && t.starts_with('`') && t.ends_with('`') && !t[1..t.len() - 1].contains('`')
}

/// `/\n\s+/g` → `\n`
fn collapse_newline_blanks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        out.push(c);
        if c == '\n' {
            let mut any = false;
            while let Some(&d) = it.peek() {
                if yaml::is_js_space(d) {
                    any = true;
                    it.next();
                } else {
                    break;
                }
            }
            let _ = any;
        }
    }
    out
}

pub(crate) struct Parser<'a> {
    text: &'a str,
    toks: &'a [Tok],
    i: usize,
    has_hash: bool,
    pub b: Builder,
    region_count: FxMap<String, usize>,
    dividers: usize,
    max_depth: usize,
    pub blocks: Vec<BlockRec>,
    block_map: FxMap<String, usize>,
    pub embeds: Vec<Embed>,
    folds: Vec<String>,
}

fn dir_name(k: K) -> &'static str {
    match k {
        K::DirTB => "TB",
        K::DirBT => "BT",
        K::DirRL => "RL",
        _ => "LR",
    }
}

impl<'a> Parser<'a> {
    pub fn new(text: &'a str, toks: &'a [Tok], b: Builder, max_depth: usize) -> Parser<'a> {
        Parser { text, toks, i: 0, has_hash: text.contains('#'), b, region_count: FxMap::default(), dividers: 0, max_depth, blocks: Vec::new(), block_map: FxMap::default(), embeds: Vec::new(), folds: Vec::new() }
    }

    fn k(&self) -> Option<K> {
        self.toks.get(self.i).map(|t| t.k)
    }

    fn raw(&self, j: usize) -> &'a str {
        let t = &self.toks[j];
        &self.text[t.a as usize..t.b as usize]
    }

    /// the token's text as Mermaid's parser saw it
    fn text(&self, j: usize) -> Cow<'a, str> {
        let r = self.raw(j);
        if self.has_hash { cook(r) } else { Cow::Borrowed(r) }
    }

    fn fail<T>(&self, want: &str) -> R<T> {
        match self.toks.get(self.i) {
            None => Err(format!("Expected {want}, got the end of the text.")),
            Some(t) => {
                let r = &self.text[t.a as usize..t.b as usize];
                let r: String = r.chars().take(20).collect();
                Err(format!("Expected {want}, got `{}` ({:?}).", r.trim(), t.k))
            }
        }
    }

    fn expect(&mut self, want: &[K], what: &str) -> R<usize> {
        match self.k() {
            Some(k) if want.contains(&k) => {
                self.i += 1;
                Ok(self.i - 1)
            }
            _ => self.fail(what),
        }
    }

    pub fn header(&mut self) -> R<()> {
        while matches!(self.k(), Some(K::Newline) | Some(K::EndOfInput)) {
            self.i += 1;
        }
        if self.k() != Some(K::Sd) {
            return self.fail("`stateDiagram` or `stateDiagram-v2`");
        }
        // Mermaid's detector is case-sensitive, though its lexer is not
        if !self.raw(self.i).starts_with("stateDiagram") {
            return Err("No diagram type detected: the text starts with the wrong case.".into());
        }
        self.i += 1;
        Ok(())
    }

    /// `document`: statements and line breaks, to the end (or the `}` of a composite)
    pub fn document(&mut self, depth: usize, items: &mut Vec<Item>) -> R<()> {
        loop {
            match self.k() {
                Some(K::Newline) | Some(K::EndOfInput) => {
                    self.i += 1;
                    continue;
                }
                None => return Ok(()),
                Some(K::StructStop) if depth > 0 => return Ok(()),
                _ => {}
            }
            self.statement(depth, items)?;
        }
    }

    fn statement(&mut self, depth: usize, items: &mut Vec<Item>) -> R<()> {
        let from = self.i;
        let Some(k) = self.k() else { return Ok(()) };
        match k {
            K::Id | K::EdgeState => self.state_or_transition(items),
            K::ClassDef => {
                self.i += 1;
                let j = self.expect(&[K::ClassDefId], "a class name")?;
                let id = js_trim(&self.text(j)).to_string();
                let j = self.expect(&[K::ClassDefStyleOpts], "styles")?;
                let classes = js_trim(&self.text(j)).to_string();
                items.push(Item::ClassDef { id, classes });
                Ok(())
            }
            K::Style => {
                self.i += 1;
                let j = self.expect(&[K::StyleIds], "state ids")?;
                let id = js_trim(&self.text(j)).to_string();
                let j = self.expect(&[K::StyleDefStyleOpts], "styles")?;
                let style_class = js_trim(&self.text(j)).to_string();
                items.push(Item::Style { id, style_class });
                Ok(())
            }
            K::Class => {
                self.i += 1;
                let j = self.expect(&[K::ClassEntityIds], "state ids")?;
                let id = js_trim(&self.text(j)).to_string();
                let j = self.expect(&[K::StyleClass], "a class name")?;
                let style_class = js_trim(&self.text(j)).to_string();
                items.push(Item::ApplyClass { id, style_class });
                Ok(())
            }
            K::CompositeState => {
                self.i += 1;
                let name = js_trim(&self.text(from)).to_string();
                if self.k() == Some(K::StructStart) {
                    return self.composite(depth, items, name, None);
                }
                // `state X` alone: the action returns the name, which is ignored
                items.push(Item::Noop);
                Ok(())
            }
            K::StateDescr => self.described_state(depth, items),
            K::MultiWordState => Err("A state name must be a single word.".into()),
            K::Click => self.click(items),
            K::Embed => self.embed(items),
            _ => {
                if self.simple_statement(k, items)? {
                    return Ok(());
                }
                self.fail("a statement")
            }
        }
    }

    /// the statements with no state name to parse: pseudo-states, `--`, notes, keywords
    fn simple_statement(&mut self, k: K, items: &mut Vec<Item>) -> R<bool> {
        let from = self.i;
        match k {
            K::Fork | K::Join | K::Choice => {
                self.i += 1;
                let ty = match k {
                    K::Fork => Ty::Fork,
                    K::Join => Ty::Join,
                    _ => Ty::Choice,
                };
                items.push(Item::State(StateItem::new(self.text(from).into_owned(), ty)));
            }
            K::Concurrent => {
                self.i += 1;
                self.dividers += 1;
                items.push(Item::State(StateItem::new(format!("divider-id-{}", self.dividers), Ty::Divider)));
            }
            K::Note => self.note(items)?,
            K::DirTB | K::DirBT | K::DirRL | K::DirLR => {
                self.i += 1;
                items.push(Item::Dir(dir_name(k)));
            }
            K::AccTitle => {
                self.i += 1;
                let j = self.expect(&[K::AccTitleValue], "a title")?;
                self.b.acc_title = js_trim(&self.text(j)).trim_start_matches(yaml::is_js_space).to_string();
                items.push(Item::Noop);
            }
            K::AccDescr => {
                self.i += 1;
                let j = self.expect(&[K::AccDescrValue], "a description")?;
                self.b.acc_descr = collapse_newline_blanks(js_trim(&self.text(j)));
                items.push(Item::Noop);
            }
            K::AccDescrMultilineValue => {
                self.i += 1;
                self.b.acc_descr = collapse_newline_blanks(js_trim(&self.text(from)));
                items.push(Item::Noop);
            }
            K::HideEmpty => {
                self.i += 1;
                items.push(Item::Noop);
            }
            K::Scale => {
                self.i += 1;
                self.expect(&[K::Width], "a width such as `200`")?;
                items.push(Item::Noop);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// `idStatement`: `A`, `[*]`, `A:::cls`
    fn id_statement(&mut self) -> R<StateItem> {
        let j = self.expect(&[K::Id, K::EdgeState], "a state such as `A` or `[*]`")?;
        let mut item = StateItem::new(js_trim(&self.text(j)).to_string(), Ty::Default);
        if self.k() == Some(K::StyleSeparator) {
            self.i += 1;
            let c = self.expect(&[K::Id], "a class name")?;
            item.classes = vec![js_trim(&self.text(c)).to_string()];
        }
        Ok(item)
    }

    fn state_or_transition(&mut self, items: &mut Vec<Item>) -> R<()> {
        let mut item = self.id_statement()?;
        match self.k() {
            Some(K::EmbedFold) => return self.fold(item.id),
            Some(K::Descr) => {
                let d = self.i;
                self.i += 1;
                let desc = trim_colon(&self.text(d));
                if !desc.is_empty() {
                    item.desc = Some(Desc::S(desc));
                }
                items.push(Item::State(item));
                return Ok(());
            }
            Some(K::Arrow) => {}
            _ => {
                items.push(Item::State(item));
                return Ok(());
            }
        }
        self.i += 1;
        let item2 = self.id_statement()?;
        let mut desc = None;
        if self.k() == Some(K::Descr) {
            let d = self.i;
            self.i += 1;
            desc = Some(trim_colon(&self.text(d)));
        }
        items.push(Item::Relation { s1: item, s2: item2, desc });
        Ok(())
    }

    /// `state "…" as X`, optionally with a body
    fn described_state(&mut self, depth: usize, items: &mut Vec<Item>) -> R<()> {
        let from = self.i;
        self.i += 1;
        let descr = self.text(from).into_owned();
        self.expect(&[K::As], "`as` and a state id")?;
        let j = self.expect(&[K::Id], "a state id")?;
        let raw = self.text(j).into_owned();
        if self.k() == Some(K::StructStart) {
            return self.composite(depth, items, js_trim(&raw).to_string(), Some(descr));
        }
        let mut id = raw.clone();
        let mut desc = Desc::S(js_trim(&descr).to_string());
        if raw.contains(':') {
            let mut parts = raw.split(':');
            id = parts.next().unwrap_or("").to_string();
            desc = Desc::A(vec![js_trim(&descr).to_string(), parts.next().unwrap_or("").to_string()]);
        }
        let mut item = StateItem::new(id, Ty::Default);
        item.markdown = markdown_string(&descr);
        item.desc = match desc {
            Desc::S(s) if s.is_empty() => None,
            d => Some(d),
        };
        items.push(Item::State(item));
        Ok(())
    }

    /// `… { document }`: the `{` is the current token
    fn composite(&mut self, depth: usize, items: &mut Vec<Item>, name: String, descr: Option<String>) -> R<()> {
        self.i += 1;
        let depth = depth + 1;
        if depth > self.max_depth {
            return Err(format!("Composite states are nested {depth} deep here, over the limit of {}.", self.max_depth));
        }
        let mut body = Vec::new();
        self.document(depth, &mut body)?;
        if self.k() == Some(K::StructStop) {
            self.i += 1;
        } else {
            return Err(format!("Unclosed composite state: the `{{` of `{name}` has no closing `}}`."));
        }
        // `--` splits the statements into regions, unless the last region is empty
        let last = body.iter().rposition(|s| matches!(s, Item::State(s) if s.ty == Ty::Divider));
        let mut tail_region = None;
        if let Some(last) = last {
            if last != body.len() - 1 {
                let mut k = self.region_count.get(&name).copied().unwrap_or(0);
                for s in body.iter_mut() {
                    if let Item::State(s) = s {
                        if s.ty == Ty::Divider {
                            k += 1;
                            s.region = Some(k);
                        }
                    }
                }
                k += 1;
                tail_region = Some(k);
                self.region_count.insert(name.clone(), k);
            }
        }
        let mut item = StateItem::new(name, Ty::Default);
        if let Some(d) = &descr {
            item.markdown = markdown_string(d);
            if !d.is_empty() {
                item.desc = Some(Desc::S(d.clone()));
            }
        }
        item.doc = Some(body);
        item.tail_region = tail_region;
        items.push(Item::State(item));
        Ok(())
    }

    /// `note left of A : …`, `note right of A … end note`, `note "…" as N`
    fn note(&mut self, items: &mut Vec<Item>) -> R<()> {
        self.i += 1;
        match self.k() {
            Some(K::NoteText) => {
                // a floating note: accepted, and nothing is drawn
                self.i += 1;
                self.expect(&[K::As], "`as` and a state id")?;
                self.expect(&[K::Id], "a state id")?;
                items.push(Item::Noop);
                return Ok(());
            }
            Some(K::LeftOf) | Some(K::RightOf) => {}
            _ => return self.fail("`left of` or `right of`"),
        }
        let position = js_trim(&self.text(self.i)).to_string();
        self.i += 1;
        let j = self.expect(&[K::Id], "a state id")?;
        let target = js_trim(&self.text(j)).to_string();
        let t = self.expect(&[K::NoteText], "note text")?;
        let text = js_trim(&self.text(t)).to_string();
        let mut item = StateItem::new(target, Ty::Undefined);
        item.note = Some((position, text));
        items.push(Item::State(item));
        Ok(())
    }

    /// `mermaid id["Title"] {` body `}`: a state with the block's id, and the block in the result
    fn embed(&mut self, items: &mut Vec<Item>) -> R<()> {
        self.i += 1;
        let j = self.expect(&[K::EmbedId], "a block id")?;
        let name = js_trim(&self.text(j)).to_string();
        let mut title: Option<String> = None;
        if self.k() == Some(K::EmbedTitle) {
            let t = self.text(self.i).into_owned();
            self.i += 1;
            let inner = js_trim(&t[1..t.len() - 1]);
            // `replace(/^"(.*)"$/s, '$1')`
            let inner = if inner.len() >= 2 && inner.starts_with('"') && inner.ends_with('"') { &inner[1..inner.len() - 1] } else { inner };
            title = Some(inner.to_string());
        }
        self.expect(&[K::EmbedOpen], "`{` at the end of the line")?;
        let body = self.expect(&[K::EmbedBody], "a block body")?;
        if self.k() != Some(K::EmbedEnd) {
            return Err(format!("Unclosed block: the `mermaid {name}` block has no closing `}}`."));
        }
        self.i += 1;
        let title = title.filter(|t| !t.is_empty());
        self.blocks.push(BlockRec { title: title.clone(), folded: false });
        let bi = self.blocks.len() - 1;
        self.block_map.entry(name.clone()).or_insert(bi);
        self.embeds.push(Embed { id: name.clone(), title, body: self.raw(body).to_string(), folded: false });
        let mut item = StateItem::new(name, Ty::Default);
        item.embed = Some(bi);
        items.push(Item::State(item));
        Ok(())
    }

    /// `id@{ view: collapsed }`: folds block `id`, checked once all is read
    fn fold(&mut self, id: String) -> R<()> {
        let k = self.i;
        self.i += 1;
        let data = self.text(k);
        if !data.ends_with('}') {
            return Err("Unclosed `@{`: add `}` at the end of the line to close it.".into());
        }
        if !is_collapsed_view(&data) {
            return Err("`@{ … }` in a state diagram takes only `view: collapsed`, which folds a `mermaid` block.".into());
        }
        self.folds.push(id);
        Ok(())
    }

    pub fn apply_folds(&mut self) -> R<()> {
        for id in std::mem::take(&mut self.folds) {
            match self.embeds.iter().position(|b| b.id == id) {
                None => return Err(format!("`@{{ view: collapsed }}` folds a `mermaid` block, and `{id}` is not one.")),
                Some(i) => {
                    self.embeds[i].folded = true;
                    if let Some(&bi) = self.block_map.get(&id) {
                        self.blocks[bi].folded = true;
                    }
                }
            }
        }
        Ok(())
    }

    /// `click A "url" "tooltip"` / `click A href "url"`, then a line break
    fn click(&mut self, items: &mut Vec<Item>) -> R<()> {
        self.i += 1;
        let j = self.expect(&[K::Id, K::EdgeState], "a state such as `A` or `[*]`")?;
        let name = js_trim(&self.text(j)).to_string();
        let (url, tooltip);
        if self.k() == Some(K::Href) {
            self.i += 1;
            let u = self.expect(&[K::Str], "a quoted string")?;
            url = self.text(u).into_owned();
            tooltip = String::new();
        } else if self.k() == Some(K::Str) {
            let u = self.expect(&[K::Str], "a quoted string")?;
            url = self.text(u).into_owned();
            let t = self.expect(&[K::Str], "a quoted string")?;
            tooltip = self.text(t).into_owned();
        } else {
            return self.fail("a quoted string or `href`");
        }
        self.expect(&[K::Newline, K::EndOfInput], "a line break")?;
        items.push(Item::Click { id: name, url, tooltip });
        Ok(())
    }
}

/// whether `data` (`@{ … }` as written) is closed and holds exactly `view: collapsed`
fn is_collapsed_view(data: &str) -> bool {
    if !data.starts_with("@{") || !data.ends_with('}') {
        return false;
    }
    match yaml::parse(&data[1..], "") {
        Ok(serde_json::Value::Object(m)) => m.len() == 1 && m.get("view").is_some_and(|v| v == "collapsed"),
        _ => false,
    }
}
