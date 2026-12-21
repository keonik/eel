//! The architecture parser: a port of `diagram-architecture`'s recursive-descent parser and the
//! model builder that does what Mermaid 12's `ArchitectureDB` did (every group, then every
//! service, junction, edge and alignment, each in source order, through the same checks).
//! Mermaid reports every problem it can recover from; this stops at the first, which rejects the
//! same texts.
//!
//! ```text
//! Architecture: NEWLINE* ("architecture" | "architecture-beta") (NEWLINE | Statement)* EOF
//! Group:     "group" ID ARCH_ICON? ARCH_TITLE? ("in" ID)? EOL
//! Service:   "service" ID (STRING | ARCH_ICON)? ARCH_TITLE? ("in" ID)? EOL
//! Junction:  "junction" ID ("in" ID)? EOL
//! Edge:      ID ARROW_GROUP? ":" DIRECTION ARROW_INTO? ("--" | "-" ARCH_TITLE "-")
//!            ARROW_INTO? DIRECTION ":" ID ARROW_GROUP? EOL
//! Alignment: "align" ("row" | "column") ID ID+ EOL
//! Text:      (ACC_DESCR | ACC_TITLE | TITLE) EOL
//! ```

use std::collections::HashMap;

use super::Limits;
use crate::shared::entities::decode_placeholders;
use super::lex::{K, Tok};
use super::model::{Alignment, Document, Edge, Group, Junction, Service};
use crate::shared::yaml::is_js_space;

pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

type R<T> = Result<T, String>;

struct Text {
    value: String,
    markdown: bool,
}

struct Decl {
    id: String,
    icon: Option<String>,
    icon_text: Option<Text>,
    label: Option<Text>,
    parent: Option<String>,
}

struct End {
    id: String,
    side: char,
    into: bool,
    group: bool,
}

struct EdgeNode {
    lhs: End,
    rhs: End,
    label: Option<Text>,
}

struct Align {
    direction: &'static str,
    members: Vec<String>,
}

pub(crate) struct Parser<'a> {
    text: &'a str,
    toks: &'a [Tok],
    i: usize,
    groups: Vec<Decl>,
    services: Vec<Decl>,
    junctions: Vec<Decl>,
    edges: Vec<EdgeNode>,
    aligns: Vec<Align>,
    title: String,
    acc_title: String,
    acc_descr: String,
    limits: Limits,
}

/// ARCH_TITLE, `[…]`: the brackets off and trimmed; then, when it starts and ends with the same
/// quote, those off and `\"`, `\'` unescaped; trimmed again.
fn label_value(image: &str) -> String {
    let mut r = js_trim(&image[1..image.len() - 1]);
    let unquoted;
    if (r.starts_with('"') && r.ends_with('"')) || (r.starts_with('\'') && r.ends_with('\'')) {
        // a lone quote starts and ends with itself: JS `slice(1, -1)` of it is empty
        let inner = if r.len() >= 2 { &r[1..r.len() - 1] } else { "" };
        unquoted = inner.replace("\\\"", "\"").replace("\\'", "'");
        r = &unquoted;
    }
    js_trim(r).to_string()
}

/// the text between the quotes of a STRING with each `\x` read (control escapes as JS)
fn string_value(image: &str) -> String {
    let body = &image[1..image.len() - 1];
    if !body.contains('\\') {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len());
    let mut it = body.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            // a `\` that is the last character inside the quotes is dropped
            None => {}
            Some('b') => out.push('\u{8}'),
            Some('f') => out.push('\u{c}'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('v') => out.push('\u{b}'),
            Some('0') => out.push('\0'),
            Some(e) => out.push(e),
        }
    }
    out
}

/// `/^"`[^`]*`"$/`
fn is_md(s: &str) -> bool {
    s.len() >= 4 && s.starts_with("\"`") && s.ends_with("`\"") && !s[2..s.len() - 2].contains('`')
}

fn is_markdown_string(image: &str) -> bool {
    is_md(js_trim(image)) || is_md(js_trim(&image[1..image.len() - 1]))
}

/// `text.trim()` with blank runs of two or more as one space
fn one_line(text: &str) -> String {
    let t = js_trim(text);
    collapse_blanks(t)
}

fn collapse_blanks(t: &str) -> String {
    squeeze(t, |c| c == ' ' || c == '\t', ' ')
}

/// each run of two or more characters of the set becomes `rep`; a run of one is kept
fn squeeze(s: &str, in_set: impl Fn(char) -> bool, rep: char) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = 0;
    let mut first = ' ';
    for c in s.chars() {
        if in_set(c) {
            if run == 0 {
                first = c;
            }
            run += 1;
            continue;
        }
        match run {
            0 => {}
            1 => out.push(first),
            _ => out.push(rep),
        }
        run = 0;
        out.push(c);
    }
    match run {
        0 => {}
        1 => out.push(first),
        _ => out.push(rep),
    }
    out
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `.replace(/^\s*/gm, '')`
fn drop_line_starts(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches(is_js_space);
        match rest.find(is_line_end) {
            None => {
                out.push_str(rest);
                return out;
            }
            Some(p) => {
                let c = rest[p..].chars().next().unwrap();
                out.push_str(&rest[..p + c.len_utf8()]);
                rest = &rest[p + c.len_utf8()..];
            }
        }
    }
}

/// `.replace(/\s+$/gm, '')`
fn drop_line_ends(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len();
    let mut i = 0;
    while i < n {
        let from = i;
        while i < n && !is_js_space(chars[i].1) {
            i += 1;
        }
        out.push_str(&text[chars[from].0..if i < n { chars[i].0 } else { text.len() }]);
        if i >= n {
            break;
        }
        let a = i;
        while i < n && is_js_space(chars[i].1) {
            i += 1;
        }
        if i == n {
            break;
        }
        // the part of the run before its last line end (after its first character) goes
        let mut last = a;
        let mut k = i;
        while k > a + 1 {
            k -= 1;
            if is_line_end(chars[k].1) {
                last = k;
                break;
            }
        }
        out.push_str(&text[chars[last].0..chars[i].0]);
    }
    out
}

/// `title …`: the text after the keyword
fn title_value(image: &str) -> String {
    let at = image.find("title").unwrap_or(0) + 5;
    one_line(&image[at..])
}

fn acc_title_value(image: &str) -> String {
    let at = image.find("accTitle").unwrap_or(0);
    let c = image[at..].find(':').map_or(0, |p| p + at);
    one_line(&image[c + 1..])
}

fn acc_descr_value(image: &str) -> String {
    let mut j = image.find("accDescr").unwrap_or(0) + 8;
    while matches!(image.as_bytes().get(j), Some(b' ' | b'\t')) {
        j += 1;
    }
    if image.as_bytes().get(j) == Some(&b':') {
        return one_line(&image[j + 1..]);
    }
    let open = image[j..].find('{').map_or(j, |p| p + j);
    let close = image.rfind('}').unwrap_or(image.len());
    let body = if open + 1 <= close { &image[open + 1..close] } else { "" };
    let s = drop_line_ends(&drop_line_starts(body));
    // /[\t ]{2,}/g -> ' ', then /[\n\r]{2,}/g -> '\n'
    let s = collapse_blanks(&s);
    squeeze(&s, |c| c == '\n' || c == '\r', '\n')
}

impl<'a> Parser<'a> {
    pub fn new(text: &'a str, toks: &'a [Tok], limits: &Limits) -> Self {
        Parser {
            text,
            toks,
            i: 0,
            groups: vec![],
            services: vec![],
            junctions: vec![],
            edges: vec![],
            aligns: vec![],
            title: String::new(),
            acc_title: String::new(),
            acc_descr: String::new(),
            limits: *limits,
        }
    }

    fn kind(&self) -> K {
        self.toks[self.i].kind
    }

    fn raw(&self, j: usize) -> &'a str {
        let t = &self.toks[j];
        &self.text[t.s..t.e]
    }

    fn fail<T>(&self, want: &str) -> R<T> {
        let t = &self.toks[self.i];
        let got = if t.kind == K::Eof {
            "the end of the text".to_string()
        } else if t.kind == K::Newline {
            "a line break".to_string()
        } else {
            format!("`{}`", self.raw(self.i))
        };
        Err(format!("Expected {want}, got {got}."))
    }

    fn accept(&mut self, kind: K) -> Option<usize> {
        if self.kind() == kind {
            self.i += 1;
            Some(self.i - 1)
        } else {
            None
        }
    }

    fn expect(&mut self, kind: K, want: &str) -> R<usize> {
        match self.accept(kind) {
            Some(j) => Ok(j),
            None => self.fail(want),
        }
    }

    fn name(&mut self) -> R<String> {
        let j = self.expect(K::Id, "an id such as `db`")?;
        Ok(self.raw(j).to_string())
    }

    fn eol(&mut self) -> R<()> {
        match self.kind() {
            K::Eof => Ok(()),
            K::Newline => {
                self.i += 1;
                Ok(())
            }
            _ => self.fail("a line break"),
        }
    }

    pub fn document(&mut self) -> R<()> {
        while self.kind() == K::Newline {
            self.i += 1;
        }
        if !matches!(self.kind(), K::Architecture | K::ArchitectureBeta) {
            return self.fail("`architecture` or `architecture-beta`");
        }
        self.i += 1;
        loop {
            match self.kind() {
                K::Eof => return Ok(()),
                K::Newline => self.i += 1,
                K::Title | K::AccTitle | K::AccDescr => self.text_statement()?,
                K::Group => self.declaration(K::Group)?,
                K::Service => self.declaration(K::Service)?,
                K::Junction => self.declaration(K::Junction)?,
                K::Align => self.alignment()?,
                K::Id => self.edge()?,
                _ => return self.fail("a statement"),
            }
        }
    }

    fn label_text(&mut self, j: usize) -> Text {
        let raw = &*decode_placeholders(self.raw(j));
        Text { value: label_value(raw), markdown: is_markdown_string(raw) }
    }

    /// `group`, `service` and `junction`: id, optional icon / text icon and label, optional `in`
    fn declaration(&mut self, what: K) -> R<()> {
        self.i += 1;
        let id = self.name()?;
        let mut d = Decl { id, icon: None, icon_text: None, label: None, parent: None };
        if what == K::Service {
            if let Some(j) = self.accept(K::Str) {
                let raw = &*decode_placeholders(self.raw(j));
                d.icon_text = Some(Text { value: string_value(raw), markdown: is_markdown_string(raw) });
            } else if let Some(j) = self.accept(K::Icon) {
                let raw = self.raw(j);
                d.icon = Some(raw[1..raw.len() - 1].to_string());
            }
        } else if what == K::Group {
            if let Some(j) = self.accept(K::Icon) {
                let raw = self.raw(j);
                d.icon = Some(raw[1..raw.len() - 1].to_string());
            }
        }
        if what != K::Junction {
            if let Some(j) = self.accept(K::Label) {
                d.label = Some(self.label_text(j));
            }
        }
        if self.accept(K::In).is_some() {
            d.parent = Some(self.name()?);
        }
        self.eol()?;
        match what {
            K::Group => self.groups.push(d),
            K::Service => self.services.push(d),
            _ => self.junctions.push(d),
        }
        Ok(())
    }

    fn side(&mut self) -> R<char> {
        let j = self.expect(K::Direction, "a side, `L`, `R`, `T` or `B`")?;
        Ok(self.raw(j).chars().next().unwrap())
    }

    fn edge(&mut self) -> R<()> {
        let lhs_id = self.name()?;
        let lhs_group = self.accept(K::ArrowGroup).is_some();
        self.expect(K::Colon, "`:`")?;
        let lhs_side = self.side()?;
        let lhs_into = self.accept(K::ArrowInto).is_some();
        let mut label = None;
        if self.accept(K::DashDash).is_none() {
            self.expect(K::Dash, "`--` or a label such as `-[label]-`")?;
            let j = self.expect(K::Label, "a label such as `[Database]`")?;
            label = Some(self.label_text(j));
            self.expect(K::Dash, "`-`")?;
        }
        let rhs_into = self.accept(K::ArrowInto).is_some();
        let rhs_side = self.side()?;
        self.expect(K::Colon, "`:`")?;
        let rhs_id = self.name()?;
        let rhs_group = self.accept(K::ArrowGroup).is_some();
        self.eol()?;
        self.edges.push(EdgeNode {
            lhs: End { id: lhs_id, side: lhs_side, into: lhs_into, group: lhs_group },
            rhs: End { id: rhs_id, side: rhs_side, into: rhs_into, group: rhs_group },
            label,
        });
        Ok(())
    }

    fn alignment(&mut self) -> R<()> {
        self.i += 1;
        let direction = match self.kind() {
            K::Row => "row",
            K::Column => "column",
            _ => return self.fail("`row` or `column`"),
        };
        self.i += 1;
        let mut members = vec![self.name()?, self.name()?];
        while self.kind() == K::Id {
            members.push(self.name()?);
        }
        self.eol()?;
        self.aligns.push(Align { direction, members });
        Ok(())
    }

    fn text_statement(&mut self) -> R<()> {
        let k = self.kind();
        let image = &*decode_placeholders(self.raw(self.i));
        self.i += 1;
        self.eol()?;
        match k {
            K::Title => self.title = title_value(image),
            K::AccTitle => self.acc_title = acc_title_value(image),
            _ => self.acc_descr = acc_descr_value(image),
        }
        Ok(())
    }

    /// The model, as `ArchitectureDB` built it, through its checks.
    pub fn finish(&self, front_title: Option<String>) -> R<Document> {
        #[derive(PartialEq, Clone, Copy)]
        enum Is {
            Node,
            Group,
        }
        let mut ids: HashMap<&str, Is> = HashMap::new();
        let mut node_parent: HashMap<&str, &str> = HashMap::new();
        let mut group_depth: HashMap<&str, usize> = HashMap::new();
        let mut max_depth = 0usize;
        let mut doc = Document {
            groups: Vec::with_capacity(self.groups.len()),
            services: Vec::with_capacity(self.services.len()),
            junctions: Vec::with_capacity(self.junctions.len()),
            edges: Vec::with_capacity(self.edges.len()),
            alignments: Vec::with_capacity(self.aligns.len()),
            title: None,
            acc_title: self.acc_title.clone(),
            acc_descr: self.acc_descr.clone(),
        };
        fn add<'b>(kind: &str, d: &'b Decl, is: Is, ids: &mut HashMap<&'b str, Is>) -> R<()> {
            if ids.contains_key(d.id.as_str()) {
                return Err(format!("The {kind} id [{}] is already in use by another node", d.id));
            }
            if let Some(p) = &d.parent {
                if *p == d.id {
                    return Err(format!("The {kind} [{}] cannot be placed within itself", d.id));
                }
                match ids.get(p.as_str()) {
                    None => return Err(format!("The {kind} [{}]'s parent does not exist.", d.id)),
                    Some(Is::Node) => return Err(format!("The {kind} [{}]'s parent is not a group", d.id)),
                    Some(Is::Group) => {}
                }
            }
            ids.insert(d.id.as_str(), is);
            Ok(())
        }
        let title = |l: &Option<Text>| (l.as_ref().map(|t| t.value.clone()), l.as_ref().is_some_and(|t| t.markdown));
        for g in &self.groups {
            add("group", g, Is::Group, &mut ids)?;
            let depth = g.parent.as_deref().map_or(0, |p| group_depth[p] + 1);
            group_depth.insert(g.id.as_str(), depth);
            max_depth = max_depth.max(depth);
            let (title, title_markdown) = title(&g.label);
            doc.groups.push(Group { id: g.id.clone(), icon: g.icon.clone(), title, title_markdown, parent: g.parent.clone() });
        }
        for s in &self.services {
            add("service", s, Is::Node, &mut ids)?;
            if let Some(p) = &s.parent {
                node_parent.insert(s.id.as_str(), p.as_str());
                max_depth = max_depth.max(group_depth[p.as_str()] + 1);
            }
            let (title, title_markdown) = title(&s.label);
            doc.services.push(Service {
                id: s.id.clone(),
                icon: s.icon.clone(),
                icon_text: s.icon_text.as_ref().map(|t| t.value.clone()),
                icon_text_markdown: s.icon_text.as_ref().is_some_and(|t| t.markdown),
                title,
                title_markdown,
                parent: s.parent.clone(),
            });
        }
        for j in &self.junctions {
            add("junction", j, Is::Node, &mut ids)?;
            if let Some(p) = &j.parent {
                node_parent.insert(j.id.as_str(), p.as_str());
                max_depth = max_depth.max(group_depth[p.as_str()] + 1);
            }
            doc.junctions.push(Junction { id: j.id.clone(), parent: j.parent.clone() });
        }
        for e in &self.edges {
            for (side, id) in [("left", &e.lhs.id), ("right", &e.rhs.id)] {
                if !ids.contains_key(id.as_str()) {
                    return Err(format!("The {side}-hand id [{id}] does not yet exist."));
                }
            }
            for (side, id) in [("left", &e.lhs.id), ("right", &e.rhs.id)] {
                if ids[id.as_str()] == Is::Group {
                    return Err(format!("The {side}-hand id [{id}] is a group."));
                }
            }
            let a = node_parent.get(e.lhs.id.as_str());
            let b = node_parent.get(e.rhs.id.as_str());
            if a.is_some() && a == b {
                for (side, end) in [("left", &e.lhs), ("right", &e.rhs)] {
                    if end.group {
                        return Err(format!("The {side}-hand id [{}] is modified to traverse the group boundary, but the edge does not pass through two groups.", end.id));
                    }
                }
            }
            // `{group}` on an end in no group is ignored
            let flag = |end: &End| end.group && node_parent.contains_key(end.id.as_str());
            let (title, title_markdown) = title(&e.label);
            doc.edges.push(Edge {
                lhs_id: e.lhs.id.clone(),
                lhs_dir: e.lhs.side,
                lhs_into: e.lhs.into,
                lhs_group: flag(&e.lhs),
                rhs_id: e.rhs.id.clone(),
                rhs_dir: e.rhs.side,
                rhs_into: e.rhs.into,
                rhs_group: flag(&e.rhs),
                title,
                title_markdown,
            });
        }
        for a in &self.aligns {
            let mut seen: Vec<&str> = Vec::with_capacity(a.members.len());
            for m in &a.members {
                if ids.get(m.as_str()) != Some(&Is::Node) {
                    return Err(format!("align {} references [{m}], which is not a service or junction", a.direction));
                }
                if seen.contains(&m.as_str()) {
                    return Err(format!("align {} lists [{m}] more than once", a.direction));
                }
                seen.push(m);
            }
            doc.alignments.push(Alignment { direction: a.direction, members: a.members.clone() });
        }
        let l = &self.limits;
        let nodes = doc.groups.len() + doc.services.len() + doc.junctions.len();
        if nodes > l.max_nodes {
            return Err(format!("The diagram has {nodes} groups, services and junctions, over the limit of {}.", l.max_nodes));
        }
        if doc.edges.len() > l.max_edges {
            return Err(format!("The diagram has {} edges, over the limit of {}.", doc.edges.len(), l.max_edges));
        }
        if max_depth > l.max_depth {
            return Err(format!("The diagram is nested {max_depth} deep, over the limit of {}.", l.max_depth));
        }
        doc.title = if self.title.is_empty() { front_title.filter(|t| !t.is_empty()) } else { Some(self.title.clone()) };
        Ok(doc)
    }
}
