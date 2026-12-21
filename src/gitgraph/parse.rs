//! The gitGraph parser and model builder: recursive descent over the lexer's tokens, the grammar
//! of Mermaid's `gitGraph.langium` (with `common.langium`), each statement handed to the model
//! builder (Mermaid's `GitGraphState`: `commit`, `branch`, `merge`, `cherryPick`, `checkout`) as
//! it is read. It stops at the first problem: Mermaid rejects the same texts.
//!
//! ```text
//!     GitGraph: NEWLINE* ("gitGraph" | "gitGraph" ":" | "gitGraph:" | "gitGraph" Direction ":")
//!               (NEWLINE | TitleAndAccessibilities | Statement)*
//!     Commit: "commit" ("id:" STRING | "msg:"? STRING | "tag:" STRING | "type:" CommitType)* EOL
//!     Branch: "branch" (REFERENCE | STRING) ("order:" INT)? EOL
//!     Merge: "merge" (REFERENCE | STRING) ("id:" STRING | "tag:" STRING | "type:" CommitType)* EOL
//!     Checkout: ("checkout" | "switch") (REFERENCE | STRING) EOL
//!     CherryPicking: "cherry-pick" ("id:" STRING | "tag:" STRING | "parent:" STRING)* EOL
//!     EOL: NEWLINE+ | EOF
//! ```

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use super::lex::{K, Tok};
use super::model::{Branch, Commit, Document};
use crate::shared::yaml::is_js_space;
use crate::shared::entities::known_entity;

type R<T> = Result<T, String>;

/// what the parse takes from outside the text: the config's `mainBranchName` and
/// `mainBranchOrder`, and the cap on commits and branches
pub(crate) struct Options {
    pub main_branch: String,
    pub main_order: f64,
    pub max_nodes: usize,
}

/// A token's text as Mermaid's lexer read it: `#name;` is `&name;` (`#name;` again where the name
/// is no entity) and `#123;` is `&#123;`.
fn cook(s: &str) -> Cow<'_, str> {
    if !s.contains('#') {
        return Cow::Borrowed(s);
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 8);
    let mut i = 0;
    let mut done = 0;
    while let Some(p) = b[i..].iter().position(|&c| c == b'#') {
        let at = i + p;
        let mut j = at + 1;
        while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
            j += 1;
        }
        if j > at + 1 && j < b.len() && b[j] == b';' {
            let name = &s[at + 1..j];
            out.push_str(&s[done..at]);
            if name.bytes().all(|c| c.is_ascii_digit()) {
                out.push_str("&#");
                out.push_str(name);
                out.push(';');
            } else if known_entity(name) {
                out.push('&');
                out.push_str(name);
                out.push(';');
            } else {
                out.push('#');
                out.push_str(name);
                out.push(';');
            }
            done = j + 1;
            i = j + 1;
        } else {
            i = at + 1;
        }
    }
    out.push_str(&s[done..]);
    Cow::Owned(out)
}

/// a `"…"` or `'…'` string without its quotes, `\x` unescaped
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

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `[\t ]{2,}` as one space (a lone blank stays as it is)
fn squeeze(t: &str) -> String {
    let cs: Vec<char> = t.chars().collect();
    let mut out = String::with_capacity(t.len());
    let mut i = 0;
    while i < cs.len() {
        if is_blank(cs[i]) {
            let mut j = i;
            while j < cs.len() && is_blank(cs[j]) {
                j += 1;
            }
            if j - i >= 2 { out.push(' ') } else { out.push(cs[i]) }
            i = j;
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

/// `match.trim().replace(/[\t ]{2,}/gm, ' ')`
fn one_line(text: &str) -> String {
    squeeze(text.trim_matches(is_js_space))
}

/// `title …`: the text after the keyword
fn title_value(image: &str) -> String {
    let at = image.find("title").unwrap_or(0) + 5;
    one_line(&image[at..])
}

/// `accTitle: …`: the text after the colon
fn acc_title_value(image: &str) -> String {
    let k = image.find("accTitle").unwrap_or(0);
    let colon = image[k..].find(':').map_or(0, |c| k + c);
    one_line(&image[colon + 1..])
}

/// `accDescr: …` as a title, or `accDescr { … }`: each line trimmed, blank lines dropped, blank
/// runs as one space
fn acc_descr_value(image: &str) -> String {
    let mut j = image.find("accDescr").unwrap_or(0) + 8;
    let b = image.as_bytes();
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
        j += 1;
    }
    if b.get(j) == Some(&b':') {
        return one_line(&image[j + 1..]);
    }
    let open = image[j..].find('{').map_or(image.len(), |x| j + x);
    let close = image.rfind('}').unwrap_or(image.len());
    let body = if open + 1 <= close { &image[open + 1..close] } else { "" };
    let t = drop_line_ends(&drop_line_starts(body));
    let t = squeeze(&t);
    // `[\n\r]{2,}` as one line feed
    let mut out = String::with_capacity(t.len());
    let mut run = 0;
    for c in t.chars() {
        if c == '\n' || c == '\r' {
            run += 1;
            if run == 1 {
                out.push(c);
            } else if run == 2 {
                out.pop();
                out.push('\n');
            }
        } else {
            run = 0;
            out.push(c);
        }
    }
    out
}

/// `.replace(/^\s*/gm, '')`: the whitespace at each line start goes, and a run of it takes the
/// empty lines after it along
fn drop_line_starts(text: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let n = cs.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    loop {
        while i < n && is_js_space(cs[i]) {
            i += 1;
        }
        let from = i;
        while i < n && !is_line_end(cs[i]) {
            i += 1;
        }
        if i >= n {
            out.extend(&cs[from..]);
            return out;
        }
        i += 1;
        out.extend(&cs[from..i]);
    }
}

/// `.replace(/\s+$/gm, '')`: in each whitespace run, the part before its last line end goes (all
/// of it at the end of the text); a run with no line end after its first character stays
fn drop_line_ends(text: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let n = cs.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < n {
        let from = i;
        while i < n && !is_js_space(cs[i]) {
            i += 1;
        }
        out.extend(&cs[from..i]);
        let a = i;
        while i < n && is_js_space(cs[i]) {
            i += 1;
        }
        if i == n {
            break;
        }
        let mut last = a;
        let mut k = i;
        while k > a + 1 {
            k -= 1;
            if is_line_end(cs[k]) {
                last = k;
                break;
            }
        }
        out.extend(&cs[last..i]);
    }
    out
}

struct BranchRec {
    name: String,
    order: f64,
    head: Option<String>,
}

/// the 32-bit golden-ratio constant of the reference implementation's `nextId`
const GOLDEN: u32 = 0x9e37_79b1;

struct Builder {
    commits: Vec<Commit>,
    by_id: HashMap<String, usize>,
    branches: Vec<BranchRec>,
    branch_ix: HashMap<String, usize>,
    /// the id of the commit checked out
    head: Option<String>,
    current: String,
    main: String,
    seq: u32,
    items: usize,
    max_nodes: usize,
    written: HashSet<String>,
}

struct Pick {
    id: Option<String>,
    parent: Option<String>,
    tags: Option<Vec<String>>,
}

impl Builder {
    fn new(o: &Options, written: HashSet<String>) -> Self {
        let mut b = Builder {
            commits: Vec::new(),
            by_id: HashMap::new(),
            branches: vec![BranchRec { name: o.main_branch.clone(), order: o.main_order, head: None }],
            branch_ix: HashMap::new(),
            head: None,
            current: o.main_branch.clone(),
            main: o.main_branch.clone(),
            seq: 0,
            items: 1,
            max_nodes: o.max_nodes,
            written,
        };
        b.branch_ix.insert(o.main_branch.clone(), 0);
        b
    }

    /// the reference implementation's `nextId`: `<seq>-` and seven hex digits of a multiplicative
    /// hash of the sequence number; an id already in use, or written anywhere in the text, moves
    /// to the next salt
    fn next_id(&self) -> String {
        let mut salt = u64::from(self.seq) + 1;
        loop {
            let h = (salt as u32).wrapping_mul(GOLDEN);
            let id = format!("{}-{:07x}", self.seq, h >> 4);
            if !self.by_id.contains_key(&id) && !self.written.contains(&id) {
                return id;
            }
            salt += u64::from(GOLDEN);
        }
    }

    fn check_nodes(&mut self) -> R<()> {
        self.items += 1;
        if self.items > self.max_nodes {
            return Err(format!("The diagram has more than {} commits and branches, the limit.", self.max_nodes));
        }
        Ok(())
    }

    fn add(&mut self, c: Commit) -> R<()> {
        self.head = Some(c.id.clone());
        let id = c.id.clone();
        match self.by_id.get(&id) {
            Some(&ix) => self.commits[ix] = c,
            None => {
                self.by_id.insert(id.clone(), self.commits.len());
                self.commits.push(c);
            }
        }
        let cur = self.branch_ix[&self.current];
        self.branches[cur].head = Some(id);
        self.check_nodes()
    }

    fn head_of(&self, branch: &str) -> Option<&Commit> {
        let ix = *self.branch_ix.get(branch)?;
        let id = self.branches[ix].head.as_ref()?;
        self.by_id.get(id).map(|&i| &self.commits[i])
    }

    fn commit(&mut self, id: Option<String>, message: String, ty: &'static str, tags: Vec<String>) -> R<()> {
        let given = id.unwrap_or_default();
        let custom = !given.is_empty();
        let id = if custom { given } else { self.next_id() };
        let c = Commit {
            id,
            custom_id: custom,
            message,
            seq: self.seq,
            r#type: ty,
            custom_type: None,
            tags,
            parents: self.head.iter().cloned().collect(),
            branch: self.current.clone(),
        };
        self.seq += 1;
        self.add(c)
    }

    fn branch(&mut self, name: String, order: f64) -> R<()> {
        if self.branch_ix.contains_key(&name) {
            return Err(format!("The branch `{name}` already exists."));
        }
        self.branch_ix.insert(name.clone(), self.branches.len());
        self.branches.push(BranchRec { name: name.clone(), order, head: self.head.clone() });
        self.check_nodes()?;
        self.switch_to(name);
        Ok(())
    }

    fn checkout(&mut self, name: String) -> R<()> {
        if !self.branch_ix.contains_key(&name) {
            return Err(format!("There is no branch `{name}` to check out yet."));
        }
        self.switch_to(name);
        Ok(())
    }

    fn switch_to(&mut self, name: String) {
        self.head = self.head_of(&name).map(|c| c.id.clone());
        self.current = name;
    }

    /// `merge`: its seven checks in order, then the merge commit
    fn merge(&mut self, other: String, id: Option<String>, ty: Option<&'static str>, tags: Vec<String>) -> R<()> {
        let current = self.current.clone();
        let custom = id.clone().unwrap_or_default();
        let current_commit = self.head_of(&current).map(|c| (c.id.clone(), c.branch.clone()));
        let other_head = self.branch_ix.get(&other).and_then(|&i| self.branches[i].head.clone());
        let other_commit = other_head.as_ref().and_then(|h| self.by_id.get(h)).map(|&i| self.commits[i].id.clone());
        if let (Some((_, branch)), Some(_)) = (&current_commit, &other_commit) {
            if *branch == other {
                return Err(format!("Cannot merge `{other}` here: the head of the current branch `{current}` is a commit of `{other}`."));
            }
        }
        if current == other {
            return Err(format!("Cannot merge `{other}` into itself: it is the current branch."));
        }
        let Some((current_id, _)) = current_commit else {
            return Err(format!("Cannot merge into `{current}`: the current branch has no commits yet."));
        };
        if !self.branch_ix.contains_key(&other) {
            return Err(format!("There is no branch `{other}` to merge."));
        }
        let Some(other_id) = other_commit else {
            return Err(format!("Cannot merge `{other}`: it has no commits yet."));
        };
        if current_id == other_id {
            return Err(format!("Cannot merge `{other}` into `{current}`: both branches end at the same commit."));
        }
        if id.is_some() && !custom.is_empty() && self.by_id.contains_key(&custom) {
            return Err(format!("The commit id `{custom}` is already used, and a merge needs an id of its own."));
        }
        let parents = match &self.head {
            Some(h) => vec![h.clone(), other_head.unwrap_or_default()],
            None => Vec::new(),
        };
        let has_custom = !custom.is_empty();
        let cid = if has_custom { custom } else { self.next_id() };
        let c = Commit {
            id: cid,
            custom_id: has_custom,
            message: format!("merged branch {other} into {current}"),
            seq: self.seq,
            r#type: "MERGE",
            custom_type: ty,
            tags,
            parents,
            branch: current,
        };
        self.seq += 1;
        self.add(c)
    }

    fn cherry_pick(&mut self, p: Pick) -> R<()> {
        let current = self.current.clone();
        let source_id = p.id.clone().unwrap_or_default();
        let source = if source_id.is_empty() { None } else { self.by_id.get(&source_id).map(|&i| self.commits[i].clone()) };
        let Some(source) = source else {
            return Err(if source_id.is_empty() {
                "A cherry-pick needs the id of the commit to copy.".to_string()
            } else {
                format!("There is no commit `{source_id}` to cherry-pick.")
            });
        };
        let parent = p.parent.clone().unwrap_or_default();
        if p.parent.is_some() && !parent.is_empty() && !source.parents.contains(&parent) {
            return Err(format!("`{parent}` is not a parent of `{}`.", source.id));
        }
        if source.r#type == "MERGE" && parent.is_empty() {
            return Err(format!("`{}` is a merge commit: say which of its parents to follow with `parent:`.", source.id));
        }
        if source.branch == current {
            return Err(format!("`{}` is already on the current branch `{current}`.", source.id));
        }
        if self.head_of(&current).is_none() {
            return Err(format!("Cannot cherry-pick onto `{current}`: the current branch has no commits yet."));
        }
        let tag = format!("cherry-pick:{}{}", source.id, if source.r#type == "MERGE" { format!("|parent:{parent}") } else { String::new() });
        let parents = match &self.head {
            Some(h) => vec![h.clone(), source.id.clone()],
            None => Vec::new(),
        };
        let c = Commit {
            id: self.next_id(),
            custom_id: false,
            message: format!("cherry-picked {} into {current}", source.message),
            seq: self.seq,
            r#type: "CHERRY_PICK",
            custom_type: None,
            tags: match p.tags {
                Some(t) => t.into_iter().filter(|x| !x.is_empty()).collect(),
                None => vec![tag],
            },
            parents,
            branch: current,
        };
        self.seq += 1;
        self.add(c)
    }

    fn finish(self, direction: &'static str, texts: Texts, fm_title: Option<String>) -> Document {
        let mut branches: Vec<Branch> = self.branches.into_iter().map(|b| Branch { name: b.name, order: b.order, head: b.head }).collect();
        // `a.order - b.order`: a stable sort, NaN (Infinity - Infinity) as equal
        branches.sort_by(|a, b| (a.order - b.order).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut commits = self.commits;
        commits.sort_by_key(|c| c.seq);
        let title = if texts.title.is_empty() { fm_title.filter(|t| !t.is_empty()) } else { Some(texts.title) };
        Document {
            direction,
            commits,
            branches,
            main_branch: self.main,
            current_branch: self.current,
            head: self.head,
            title,
            acc_title: texts.acc_title,
            acc_descr: texts.acc_descr,
        }
    }
}

#[derive(Default)]
struct Texts {
    title: String,
    acc_title: String,
    acc_descr: String,
}

struct Parser<'a> {
    text: &'a str,
    toks: &'a [Tok],
    i: usize,
}

fn kind_name(k: K) -> &'static str {
    match k {
        K::Eof => "the end of the text",
        K::Newline => "a line break",
        _ => "this",
    }
}

impl Parser<'_> {
    fn k(&self) -> K {
        self.toks[self.i].k
    }

    fn raw(&self, j: usize) -> Cow<'_, str> {
        let t = self.toks[j];
        cook(&self.text[t.s as usize..t.e as usize])
    }

    fn fail<T>(&self, want: &str) -> R<T> {
        let t = self.toks[self.i];
        let found = if matches!(t.k, K::Eof | K::Newline) { kind_name(t.k).to_string() } else { format!("`{}`", &self.text[t.s as usize..t.e as usize]) };
        Err(format!("Expected {want}, found {found}."))
    }

    fn expect_string(&mut self, after: &str) -> R<String> {
        if self.k() != K::Str {
            return self.fail(&format!("a quoted text after `{after}`"));
        }
        let v = string_value(&self.raw(self.i));
        self.i += 1;
        Ok(v)
    }

    /// `REFERENCE | STRING`: a branch name
    fn name(&mut self) -> R<String> {
        match self.k() {
            K::Reference => {
                let v = self.raw(self.i).into_owned();
                self.i += 1;
                Ok(v)
            }
            K::Str => {
                let v = string_value(&self.raw(self.i));
                self.i += 1;
                Ok(v)
            }
            _ => self.fail("a branch name"),
        }
    }

    fn commit_type(&mut self) -> R<&'static str> {
        let t = match self.k() {
            K::Normal => "NORMAL",
            K::Reverse => "REVERSE",
            K::Highlight => "HIGHLIGHT",
            _ => return self.fail("a commit type `NORMAL`, `REVERSE` or `HIGHLIGHT`"),
        };
        self.i += 1;
        Ok(t)
    }

    /// `EOL: NEWLINE+ | EOF` (the statement loop takes the line breaks after the first)
    fn eol(&mut self) -> R<()> {
        match self.k() {
            K::Eof => Ok(()),
            K::Newline => {
                self.i += 1;
                Ok(())
            }
            _ => self.fail("a line break"),
        }
    }

    /// every `id:` value a `commit` or `merge` writes, which derived ids keep clear of
    fn written_ids(&self) -> HashSet<String> {
        let mut ids = HashSet::new();
        let mut statement: Option<K> = None;
        for j in 0..self.toks.len().saturating_sub(1) {
            let k = self.toks[j].k;
            match k {
                K::Newline => statement = None,
                K::Commit | K::Branch | K::Merge | K::Checkout | K::Switch | K::CherryPick => statement = Some(k),
                K::Id if self.toks[j + 1].k == K::Str && matches!(statement, Some(K::Commit | K::Merge)) => {
                    ids.insert(string_value(&self.raw(j + 1)));
                }
                _ => {}
            }
        }
        ids
    }
}

pub(crate) fn parse(text: &str, toks: &[Tok], o: &Options, fm_title: Option<String>) -> R<Document> {
    let mut p = Parser { text, toks, i: 0 };
    let written = p.written_ids();
    let mut b = Builder::new(o, written);
    // header
    while p.k() == K::Newline {
        p.i += 1;
    }
    let head = p.k();
    if head != K::GitGraph && head != K::GitGraphColon {
        return p.fail("`gitGraph`");
    }
    p.i += 1;
    let mut direction = "LR";
    if head == K::GitGraph {
        match p.k() {
            K::Colon => p.i += 1,
            K::Lr | K::Tb | K::Bt => {
                direction = match p.k() {
                    K::Lr => "LR",
                    K::Tb => "TB",
                    _ => "BT",
                };
                p.i += 1;
                if p.k() != K::Colon {
                    return p.fail("`:` after the direction");
                }
                p.i += 1;
            }
            _ => {}
        }
    }
    let mut texts = Texts::default();
    loop {
        match p.k() {
            K::Eof => break,
            K::Newline => p.i += 1,
            K::Commit => {
                p.i += 1;
                let (mut id, mut msg, mut ty, mut tags) = (None, String::new(), "NORMAL", Vec::new());
                loop {
                    match p.k() {
                        K::Id => {
                            p.i += 1;
                            id = Some(p.expect_string("id:")?);
                        }
                        K::Msg => {
                            p.i += 1;
                            msg = p.expect_string("msg:")?;
                        }
                        K::Str => msg = p.expect_string("msg:")?,
                        K::Tag => {
                            p.i += 1;
                            tags.push(p.expect_string("tag:")?);
                        }
                        K::Type => {
                            p.i += 1;
                            ty = p.commit_type()?;
                        }
                        _ => break,
                    }
                }
                p.eol()?;
                b.commit(id, msg, ty, tags)?;
            }
            K::Branch => {
                p.i += 1;
                let name = p.name()?;
                let mut order = 0.0;
                if p.k() == K::Order {
                    p.i += 1;
                    if p.k() != K::Int {
                        return p.fail("a whole number after `order:`");
                    }
                    order = p.raw(p.i).parse::<f64>().unwrap_or(f64::INFINITY);
                    p.i += 1;
                }
                p.eol()?;
                b.branch(name, order)?;
            }
            K::Merge => {
                p.i += 1;
                let branch = p.name()?;
                let (mut id, mut ty, mut tags) = (None, None, Vec::new());
                loop {
                    match p.k() {
                        K::Id => {
                            p.i += 1;
                            id = Some(p.expect_string("id:")?);
                        }
                        K::Tag => {
                            p.i += 1;
                            tags.push(p.expect_string("tag:")?);
                        }
                        K::Type => {
                            p.i += 1;
                            ty = Some(p.commit_type()?);
                        }
                        _ => break,
                    }
                }
                p.eol()?;
                b.merge(branch, id, ty, tags)?;
            }
            K::Checkout | K::Switch => {
                p.i += 1;
                let name = p.name()?;
                p.eol()?;
                b.checkout(name)?;
            }
            K::CherryPick => {
                p.i += 1;
                let mut pick = Pick { id: None, parent: None, tags: None };
                loop {
                    match p.k() {
                        K::Id => {
                            p.i += 1;
                            pick.id = Some(p.expect_string("id:")?);
                        }
                        K::Parent => {
                            p.i += 1;
                            pick.parent = Some(p.expect_string("parent:")?);
                        }
                        K::Tag => {
                            p.i += 1;
                            let t = p.expect_string("tag:")?;
                            pick.tags.get_or_insert_with(Vec::new).push(t);
                        }
                        _ => break,
                    }
                }
                p.eol()?;
                b.cherry_pick(pick)?;
            }
            K::Title | K::AccTitle | K::AccDescr => {
                let k = p.k();
                let image = p.raw(p.i).into_owned();
                p.i += 1;
                p.eol()?;
                match k {
                    K::Title => texts.title = title_value(&image),
                    K::AccTitle => texts.acc_title = acc_title_value(&image),
                    _ => texts.acc_descr = acc_descr_value(&image),
                }
            }
            _ => return p.fail("a statement such as `commit`, `branch`, `checkout`, `merge` or `cherry-pick`"),
        }
    }
    Ok(b.finish(direction, texts, fm_title))
}
