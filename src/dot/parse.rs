use super::{Attrs, Edge, Graph, Node, Subgraph, Value};
use std::collections::HashMap;

const MAX_DEPTH: usize = 500;
const MAX_EDGES: usize = 1_000_000;

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Id(String),
    Quoted(String),
    Html(String),
    Arrow(bool),
    Punct(u8),
    Plus,
    Eof,
    Bad(String),
}

struct Lexer<'a> {
    src: &'a [u8],
    at: usize,
    line: usize,
}

fn is_name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 0x80
}

fn text(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(chunk.invalid().iter().map(|b| char::from(*b)));
    }
    out
}

impl Lexer<'_> {
    fn peek(&self, ahead: usize) -> u8 {
        self.src.get(self.at + ahead).copied().unwrap_or(0)
    }

    fn skip_blank(&mut self) -> Parsed<()> {
        loop {
            match self.peek(0) {
                b' ' | b'\t' | b'\r' | 0x0c | 0x0b => self.at += 1,
                b'\n' => {
                    self.at += 1;
                    self.line += 1;
                }
                b'#' => self.skip_line(),
                b'/' if self.peek(1) == b'/' => self.skip_line(),
                b'/' if self.peek(1) == b'*' => {
                    let rest = &self.src[self.at + 2..];
                    let end = rest.windows(2).position(|w| w == b"*/").ok_or("unterminated comment")?;
                    self.line += rest[..end].iter().filter(|c| **c == b'\n').count();
                    self.at += end + 4;
                }
                _ => return Ok(()),
            }
        }
    }

    fn skip_line(&mut self) {
        while self.at < self.src.len() && self.peek(0) != b'\n' {
            self.at += 1;
        }
    }

    fn next(&mut self) -> Token {
        if let Err(e) = self.skip_blank() {
            return Token::Bad(e);
        }
        if self.at >= self.src.len() {
            return Token::Eof;
        }
        let start = self.at;
        let c = self.peek(0);
        match c {
            b'{' | b'}' | b'[' | b']' | b'=' | b';' | b',' | b':' => {
                self.at += 1;
                Token::Punct(c)
            }
            b'+' => {
                self.at += 1;
                Token::Plus
            }
            b'-' if self.peek(1) == b'>' || self.peek(1) == b'-' => {
                self.at += 2;
                Token::Arrow(self.src[self.at - 1] == b'>')
            }
            b'"' => self.quoted(),
            b'<' => self.html(),
            b'-' | b'.' | b'0'..=b'9' => self.number(),
            c if is_name_start(c) => {
                while is_name_start(self.peek(0)) || self.peek(0).is_ascii_digit() {
                    self.at += 1;
                }
                Token::Id(text(&self.src[start..self.at]))
            }
            _ => Token::Bad(format!("unexpected character `{}`", c.escape_ascii())),
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while self.peek(0).is_ascii_digit() {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Token {
        let start = self.at;
        if self.peek(0) == b'-' {
            self.at += 1;
        }
        let whole = self.digits();
        let mut fraction = 0;
        if self.peek(0) == b'.' && (whole > 0 || self.peek(1).is_ascii_digit()) {
            self.at += 1;
            fraction = self.digits();
        }
        if whole == 0 && fraction == 0 {
            return Token::Bad(format!("unexpected character `{}`", self.src[start].escape_ascii()));
        }
        Token::Id(text(&self.src[start..self.at]))
    }

    fn quoted(&mut self) -> Token {
        self.at += 1;
        let mut out = Vec::new();
        while self.at < self.src.len() {
            let c = self.peek(0);
            self.at += 1;
            match (c, self.peek(0)) {
                (b'"', _) => return Token::Quoted(text(&out)),
                (b'\\', b'"') => {
                    out.push(b'"');
                    self.at += 1;
                }
                (b'\\', b'\\') => {
                    out.extend_from_slice(b"\\\\");
                    self.at += 1;
                }
                (b'\\', b'\n') => {
                    self.at += 1;
                    self.line += 1;
                }
                _ => {
                    self.line += usize::from(c == b'\n');
                    out.push(c);
                }
            }
        }
        Token::Bad("unterminated string".into())
    }

    fn html(&mut self) -> Token {
        self.at += 1;
        let start = self.at;
        let mut depth = 1usize;
        while self.at < self.src.len() {
            match self.peek(0) {
                b'<' => depth += 1,
                b'>' => depth -= 1,
                b'\n' => self.line += 1,
                _ => {}
            }
            self.at += 1;
            if depth == 0 {
                return Token::Html(text(&self.src[start..self.at - 1]));
            }
        }
        Token::Bad("unterminated HTML string".into())
    }
}

fn is_keyword(word: &str) -> bool {
    ["node", "edge", "graph", "digraph", "subgraph", "strict"].iter().any(|k| word.eq_ignore_ascii_case(k))
}

#[derive(Default)]
struct Scope {
    parent: Option<usize>,
    node_defaults: Attrs,
    edge_defaults: Attrs,
}

struct Endpoint {
    nodes: Vec<(usize, Option<String>)>,
}

struct Parser<'a> {
    lex: Lexer<'a>,
    token: Token,
    graph: Graph,
    scopes: Vec<Scope>,
    node_ids: HashMap<String, usize>,
    subgraph_ids: HashMap<(usize, String), usize>,
    edge_ids: HashMap<(usize, usize, Option<String>), usize>,
}

type Parsed<T> = std::result::Result<T, String>;

impl Parser<'_> {
    fn bump(&mut self) -> Token {
        std::mem::replace(&mut self.token, self.lex.next())
    }

    fn fail<T>(&self, wanted: &str) -> Parsed<T> {
        let found = match &self.token {
            Token::Bad(why) => why.clone(),
            Token::Eof => format!("expected {wanted}, found the end of the file"),
            Token::Id(t) | Token::Quoted(t) | Token::Html(t) => format!("expected {wanted}, found `{}`", t.chars().take(30).collect::<String>()),
            Token::Arrow(directed) => format!("expected {wanted}, found `{}`", if *directed { "->" } else { "--" }),
            Token::Punct(c) => format!("expected {wanted}, found `{}`", *c as char),
            Token::Plus => format!("expected {wanted}, found `+`"),
        };
        Err(format!("line {}: {found}", self.lex.line))
    }

    fn eat(&mut self, c: u8) -> bool {
        let found = self.token == Token::Punct(c);
        if found {
            self.bump();
        }
        found
    }

    fn expect(&mut self, c: u8) -> Parsed<()> {
        if self.eat(c) {
            Ok(())
        } else {
            self.fail(&format!("`{}`", c as char))
        }
    }

    fn keyword(&self, word: &str) -> bool {
        matches!(&self.token, Token::Id(t) if t.eq_ignore_ascii_case(word))
    }

    fn at_id(&self) -> bool {
        match &self.token {
            Token::Id(t) => !is_keyword(t),
            Token::Quoted(_) | Token::Html(_) => true,
            _ => false,
        }
    }

    fn id(&mut self) -> Parsed<Value> {
        if !self.at_id() {
            return self.fail("a name");
        }
        let mut value = match self.bump() {
            Token::Id(text) => return Ok(Value { text, html: false }),
            Token::Quoted(text) => Value { text, html: false },
            Token::Html(text) => Value { text, html: true },
            _ => return self.fail("a name"),
        };
        while self.token == Token::Plus {
            self.bump();
            match &self.token {
                Token::Quoted(more) | Token::Html(more) => value.text.push_str(more),
                _ => return self.fail("a quoted string after `+`"),
            }
            self.bump();
        }
        Ok(value)
    }

    fn header(&mut self) -> Parsed<()> {
        if self.keyword("strict") {
            self.bump();
            self.graph.strict = true;
        }
        if self.keyword("digraph") {
            self.graph.directed = true;
        } else if !self.keyword("graph") {
            return self.fail("`graph` or `digraph`");
        }
        self.bump();
        if self.at_id() {
            self.graph.name = Some(self.id()?.text);
        }
        if self.token != Token::Punct(b'{') {
            return self.fail("`{`");
        }
        Ok(())
    }

    fn body(&mut self, scope: usize, depth: usize) -> Parsed<()> {
        if depth > MAX_DEPTH {
            return Err(format!("line {}: subgraphs nest more than {MAX_DEPTH} deep", self.lex.line));
        }
        self.expect(b'{')?;
        loop {
            if self.token == Token::Punct(b'}') {
                return Ok(());
            }
            self.statement(scope, depth)?;
            self.eat(b';');
        }
    }

    fn statement(&mut self, scope: usize, depth: usize) -> Parsed<()> {
        if self.keyword("graph") || self.keyword("node") || self.keyword("edge") {
            return self.defaults(scope);
        }
        if self.keyword("subgraph") || self.token == Token::Punct(b'{') {
            let first = self.subgraph(scope, depth)?;
            if matches!(self.token, Token::Arrow(_)) {
                return self.edges(scope, depth, first);
            }
            self.attr_lists()?;
            return Ok(());
        }
        let name = self.id()?;
        if self.eat(b'=') {
            let value = self.id()?;
            self.graph_attrs_mut(scope).set(&name.text, value);
            return Ok(());
        }
        let first = self.node_list(scope, name.text)?;
        if matches!(self.token, Token::Arrow(_)) {
            return self.edges(scope, depth, first);
        }
        let attrs = self.attr_lists()?;
        for (node, _) in first.nodes {
            for (key, value) in attrs.iter() {
                self.graph.nodes[node].attrs.set(key, value.clone());
            }
        }
        Ok(())
    }

    fn defaults(&mut self, scope: usize) -> Parsed<()> {
        let kind = match self.bump() {
            Token::Id(word) => word.to_ascii_lowercase(),
            _ => return self.fail("`graph`, `node` or `edge`"),
        };
        if self.token != Token::Punct(b'[') {
            return self.fail("`[`");
        }
        let attrs = self.attr_lists()?;
        for (key, value) in attrs.iter() {
            let target = match kind.as_str() {
                "node" => &mut self.scopes[scope].node_defaults,
                "edge" => &mut self.scopes[scope].edge_defaults,
                _ => self.graph_attrs_mut(scope),
            };
            target.set(key, value.clone());
        }
        Ok(())
    }

    fn attr_lists(&mut self) -> Parsed<Attrs> {
        let mut attrs = Attrs::default();
        while self.eat(b'[') {
            while !self.eat(b']') {
                let key = self.id()?;
                self.expect(b'=')?;
                let value = self.id()?;
                attrs.set(&key.text, value);
                if !self.eat(b';') {
                    self.eat(b',');
                }
            }
        }
        Ok(attrs)
    }

    fn graph_attrs_mut(&mut self, scope: usize) -> &mut Attrs {
        match scope {
            0 => &mut self.graph.attrs,
            n => &mut self.graph.subgraphs[n - 1].attrs,
        }
    }

    fn subgraph(&mut self, parent: usize, depth: usize) -> Parsed<Endpoint> {
        let mut name = None;
        if self.keyword("subgraph") {
            self.bump();
            if self.at_id() {
                name = Some(self.id()?.text);
            }
        }
        if self.token != Token::Punct(b'{') {
            return self.fail("`{`");
        }
        let existing = name.as_ref().and_then(|n| self.subgraph_ids.get(&(parent, n.clone()))).copied();
        let scope = match existing {
            Some(scope) => scope,
            None => {
                let attrs = self.graph_attrs_mut(parent).clone();
                self.graph.subgraphs.push(Subgraph { name: name.clone(), attrs, nodes: Default::default(), parent: parent.checked_sub(1) });
                self.scopes.push(Scope { parent: Some(parent), ..Default::default() });
                let scope = self.scopes.len() - 1;
                if let Some(name) = name {
                    self.subgraph_ids.insert((parent, name), scope);
                }
                scope
            }
        };
        self.body(scope, depth + 1)?;
        self.expect(b'}')?;
        Ok(Endpoint { nodes: self.graph.subgraphs[scope - 1].nodes.iter().map(|n| (*n, None)).collect() })
    }

    fn inherited(&self, mut scope: usize, pick: fn(&Scope) -> &Attrs) -> Attrs {
        let mut chain = vec![scope];
        while let Some(parent) = self.scopes[scope].parent {
            chain.push(parent);
            scope = parent;
        }
        let mut attrs = Attrs::default();
        for scope in chain.into_iter().rev() {
            for (key, value) in pick(&self.scopes[scope]).iter() {
                attrs.set(key, value.clone());
            }
        }
        attrs
    }

    fn node(&mut self, scope: usize, name: String) -> usize {
        let id = match self.node_ids.get(&name) {
            Some(id) => *id,
            None => {
                let attrs = self.inherited(scope, |s| &s.node_defaults);
                self.graph.nodes.push(Node { name: name.clone(), attrs });
                self.node_ids.insert(name, self.graph.nodes.len() - 1);
                self.graph.nodes.len() - 1
            }
        };
        let mut at = scope;
        while at > 0 {
            let subgraph = &mut self.graph.subgraphs[at - 1];
            if !subgraph.nodes.insert(id) {
                break;
            }
            at = subgraph.parent.map_or(0, |p| p + 1);
        }
        id
    }

    fn port(&mut self) -> Parsed<Option<String>> {
        if !self.eat(b':') {
            return Ok(None);
        }
        let mut port = self.id()?.text;
        if self.eat(b':') {
            let compass = self.id()?.text;
            port = format!("{port}:{compass}");
        }
        Ok(Some(port))
    }

    fn node_list(&mut self, scope: usize, first: String) -> Parsed<Endpoint> {
        let mut nodes = vec![];
        let mut name = first;
        loop {
            let port = self.port()?;
            nodes.push((self.node(scope, name), port));
            if !self.eat(b',') {
                return Ok(Endpoint { nodes });
            }
            name = self.id()?.text;
        }
    }

    fn edges(&mut self, scope: usize, depth: usize, first: Endpoint) -> Parsed<()> {
        let mut chain = vec![first];
        while let Token::Arrow(directed) = self.token {
            if directed != self.graph.directed {
                return self.fail(if self.graph.directed { "`->` in a digraph" } else { "`--` in a graph" });
            }
            self.bump();
            let next = if self.keyword("subgraph") || self.token == Token::Punct(b'{') {
                self.subgraph(scope, depth)?
            } else {
                let name = self.id()?.text;
                self.node_list(scope, name)?
            };
            chain.push(next);
        }
        let mut attrs = self.attr_lists()?;
        let key = attrs.take("key").map(|v| v.text);
        let defaults = self.inherited(scope, |s| &s.edge_defaults);
        for pair in chain.windows(2) {
            for (tail, tail_port) in &pair[0].nodes {
                for (head, head_port) in &pair[1].nodes {
                    self.edge((*tail, tail_port), (*head, head_port), &key, &defaults, &attrs)?;
                }
            }
        }
        Ok(())
    }

    fn edge(&mut self, tail: (usize, &Option<String>), head: (usize, &Option<String>), key: &Option<String>, defaults: &Attrs, attrs: &Attrs) -> Parsed<()> {
        let ends = if self.graph.directed || tail.0 <= head.0 { (tail.0, head.0) } else { (head.0, tail.0) };
        let identity = (self.graph.strict || key.is_some()).then(|| (ends.0, ends.1, if self.graph.strict { None } else { key.clone() }));
        let existing = identity.as_ref().and_then(|id| self.edge_ids.get(id)).copied();
        let at = match existing {
            Some(at) => at,
            None => {
                if self.graph.edges.len() >= MAX_EDGES {
                    return Err(format!("line {}: more than {MAX_EDGES} edges", self.lex.line));
                }
                let mut fresh = defaults.clone();
                fresh.take("key");
                self.graph.edges.push(Edge { tail: tail.0, head: head.0, attrs: fresh });
                if let Some(id) = identity {
                    self.edge_ids.insert(id, self.graph.edges.len() - 1);
                }
                self.graph.edges.len() - 1
            }
        };
        let edge = &mut self.graph.edges[at];
        let reversed = edge.tail != tail.0;
        let (near, far) = if reversed { (head.1, tail.1) } else { (tail.1, head.1) };
        for (name, port) in [("tailport", near), ("headport", far)] {
            if let Some(port) = port.as_ref().filter(|p| !p.is_empty()) {
                edge.attrs.set(name, Value { text: port.clone(), html: false });
            }
        }
        for (key, value) in attrs.iter() {
            edge.attrs.set(key, value.clone());
        }
        Ok(())
    }
}

pub(super) fn parse(src: &[u8]) -> Parsed<Graph> {
    let mut lex = Lexer { src, at: 0, line: 1 };
    let token = lex.next();
    let mut parser = Parser { lex, token, graph: Graph::default(), scopes: vec![Scope::default()], node_ids: Default::default(), subgraph_ids: Default::default(), edge_ids: Default::default() };
    if parser.token == Token::Eof {
        return Err("the file holds no graph".into());
    }
    parser.header()?;
    parser.body(0, 0)?;
    Ok(parser.graph)
}
