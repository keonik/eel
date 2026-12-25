use super::lex::{Kind, Token};

#[derive(Debug, Clone)]
pub(super) enum Node {
    Ident(String),
    Quoted(String),
    Str(String),
    Num(String),
    Color(String),
    Func(String),
    Wildcard,
    Empty,
    Prefix(String, Box<Node>),
    Infix(String, Box<Node>, Box<Node>),
    Call(Box<Node>, Box<Node>),
    Index(Box<Node>, Vec<Attr>),
    Tuple(Vec<Node>),
    List(Vec<Attr>),
    Block(Vec<Stmt>),
    Comma(Vec<Node>),
    Words(Vec<String>),
}

#[derive(Debug, Clone)]
pub(super) struct Attr {
    pub name: Node,
    pub value: Option<Node>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub(super) enum Stmt {
    Element(Box<Element>),
    Line(Line),
}

#[derive(Debug, Clone)]
pub(super) struct Line {
    pub callee: Node,
    pub args: Vec<Node>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub(super) struct Element {
    pub kind: String,
    pub target: Option<String>,
    pub name: Option<Node>,
    pub alias: Option<Node>,
    pub settings: Option<Vec<Attr>>,
    pub body: Body,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub(super) enum Body {
    Block(Vec<Stmt>),
    Line(Box<Line>),
}

const MAX_DEPTH: usize = 64;

#[derive(PartialEq, Clone, Copy)]
enum Context {
    Block,
    Group,
    List,
}

const PREFIX_POWER: u8 = 15;
const CALL_POWER: u8 = 14;

fn infix_power(op: &str) -> Option<u8> {
    Some(match op {
        "." => 16,
        "/" | "%" => 11,
        "+" | "-" | "-?" | "?-" | "?-?" => 9,
        "=" => 2,
        "==" | "!=" => 4,
        "<" | "<=" | ">" | ">=" | "<>" | "?>" | ">?" | "?<" | "<?" | "?>?" | "?<?" | "?<>" | "<>?" | "?<>?" | "->" | "<-" => 7,
        _ => return None,
    })
}

fn is_prefix(op: &str) -> bool {
    !matches!(op, "." | "/" | "%" | "=" | "==" | "!=" | "<=" | ">=" | "&" | "|" | "?")
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    contexts: Vec<Context>,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.at]
    }

    fn peek_kind(&self, ahead: usize) -> Kind {
        self.tokens.get(self.at + ahead).map_or(Kind::Eof, |t| t.kind)
    }

    fn kind(&self) -> Kind {
        self.peek().kind
    }

    fn advance(&mut self) -> Token {
        let t = self.tokens[self.at].clone();
        if t.kind != Kind::Eof {
            self.at += 1;
        }
        t
    }

    fn previous(&self) -> Option<&Token> {
        self.at.checked_sub(1).map(|i| &self.tokens[i])
    }

    fn newline_before(&self) -> bool {
        self.previous().is_some_and(|t| t.newline_after)
    }

    fn eat(&mut self, kind: Kind) -> bool {
        let found = self.kind() == kind;
        if found {
            self.advance();
        }
        found
    }

    fn error(&self, what: &str) -> String {
        let t = self.peek();
        let found = if t.kind == Kind::Eof { "the end of the file".to_string() } else { format!("`{}`", t.text) };
        format!("{what}, found {found} (line {})", t.line)
    }

    fn expect(&mut self, kind: Kind, what: &str) -> Result<Token, String> {
        if self.kind() == kind { Ok(self.advance()) } else { Err(self.error(&format!("expected {what}"))) }
    }

    fn is_word(&self, word: &str) -> bool {
        self.kind() == Kind::Ident && self.peek().text.eq_ignore_ascii_case(word)
    }

    fn element(&mut self) -> Result<Element, String> {
        let line = self.peek().line;
        let kind = self.expect(Kind::Ident, "an element such as `Table`")?.text;
        let target = if kind.eq_ignore_ascii_case("metadata") { Some(self.expect(Kind::Ident, "a metadata target kind")?.text.to_ascii_lowercase()) } else { None };
        let header_ends = |p: &Parser| matches!(p.kind(), Kind::Colon | Kind::LBrace | Kind::LBracket);
        let name = if header_ends(self) { None } else { Some(self.expression(0)?) };
        let mut alias = None;
        if self.is_word("as") {
            self.advance();
            if header_ends(self) {
                return Err(self.error("expected an alias"));
            }
            alias = Some(self.expression(0)?);
        }
        let settings = if self.kind() == Kind::LBracket { Some(self.list()?) } else { None };
        let body = if self.eat(Kind::Colon) {
            match self.statement()? {
                Stmt::Line(l) => Body::Line(Box::new(l)),
                Stmt::Element(_) => return Err(format!("a `:` body cannot be an element (line {line})")),
            }
        } else if self.kind() == Kind::LBrace {
            Body::Block(self.block()?)
        } else {
            return Err(self.error("expected `{` or `:`"));
        };
        Ok(Element { kind: kind.to_ascii_lowercase(), target, name, alias, settings, body, line })
    }

    fn block(&mut self) -> Result<Vec<Stmt>, String> {
        self.expect(Kind::LBrace, "`{`")?;
        self.contexts.push(Context::Block);
        let mut body = Vec::new();
        while !matches!(self.kind(), Kind::Eof | Kind::RBrace) {
            let field = self.kind() == Kind::Ident && self.peek_kind(1) == Kind::Colon;
            body.push(if field { Stmt::Element(Box::new(self.field()?)) } else { self.statement()? });
        }
        self.contexts.pop();
        self.expect(Kind::RBrace, "`}`")?;
        Ok(body)
    }

    fn field(&mut self) -> Result<Element, String> {
        let line = self.peek().line;
        let kind = self.advance().text.to_ascii_lowercase();
        self.expect(Kind::Colon, "`:`")?;
        match self.statement()? {
            Stmt::Line(l) => Ok(Element { kind, target: None, name: None, alias: None, settings: None, body: Body::Line(Box::new(l)), line }),
            Stmt::Element(_) => Err(format!("a `:` body cannot be an element (line {line})")),
        }
    }

    fn statement_ends(&self) -> bool {
        self.kind() == Kind::Eof || self.newline_before() || matches!(self.kind(), Kind::RBrace | Kind::RBracket | Kind::RParen | Kind::Comma | Kind::Colon)
    }

    fn statement(&mut self) -> Result<Stmt, String> {
        let line = self.peek().line;
        let callee = self.comma_expression()?;
        let mut args = Vec::new();
        while !self.statement_ends() {
            if !self.previous().is_some_and(|t| t.space_after) {
                return Err(self.error("expected a space"));
            }
            args.push(self.comma_expression()?);
        }
        Ok(as_element(callee, args, line))
    }

    fn comma_expression(&mut self) -> Result<Node, String> {
        let first = if self.kind() == Kind::Comma { Node::Empty } else { self.expression(0)? };
        if self.kind() != Kind::Comma {
            return Ok(first);
        }
        let stops = |p: &Parser| {
            p.kind() == Kind::Eof || p.newline_before() || matches!(p.kind(), Kind::RBrace | Kind::LBrace | Kind::RBracket | Kind::LBracket | Kind::RParen | Kind::LParen | Kind::Colon)
        };
        let mut items = vec![first];
        loop {
            self.advance();
            if stops(self) {
                items.push(Node::Empty);
                break;
            }
            items.push(if self.kind() == Kind::Comma { Node::Empty } else { self.expression(0)? });
            if stops(self) || self.kind() != Kind::Comma {
                break;
            }
        }
        Ok(Node::Comma(items))
    }

    fn expression(&mut self, min_power: u8) -> Result<Node, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error("nested too deeply"));
        }
        let result = self.operators(min_power);
        self.depth -= 1;
        result
    }

    fn operators(&mut self, min_power: u8) -> Result<Node, String> {
        let mut left = if self.kind() == Kind::Op {
            let op = self.peek().text.clone();
            if !is_prefix(&op) {
                return Err(self.error("unexpected operator"));
            }
            self.advance();
            Node::Prefix(op, Box::new(self.expression(PREFIX_POWER)?))
        } else {
            self.operand()?
        };
        for links in 0.. {
            if links > MAX_DEPTH * 4 {
                return Err(self.error("expression is too long"));
            }
            match self.kind() {
                Kind::LParen => {
                    let grouped = self.contexts.iter().any(|c| matches!(c, Context::Group | Context::List));
                    if CALL_POWER < min_power || (self.newline_before() && !grouped) {
                        break;
                    }
                    left = Node::Call(Box::new(left), Box::new(self.tuple()?));
                }
                Kind::LBracket => {
                    let spaced = self.previous().is_some_and(|t| t.space_after);
                    if spaced && !matches!(self.contexts.last(), Some(Context::Group | Context::List)) {
                        break;
                    }
                    left = Node::Index(Box::new(left), self.list()?);
                }
                Kind::Op => {
                    let op = self.peek().text.clone();
                    let Some(power) = infix_power(&op).filter(|&p| p > min_power) else { break };
                    if is_prefix(&op) && self.newline_before() && self.contexts.last() == Some(&Context::Block) {
                        break;
                    }
                    self.advance();
                    let right = if op == "." { self.operand()? } else { self.expression(power + 1)? };
                    left = Node::Infix(op, Box::new(left), Box::new(right));
                }
                _ => break,
            }
        }
        Ok(left)
    }

    fn operand(&mut self) -> Result<Node, String> {
        let node: fn(String) -> Node = match self.kind() {
            Kind::Ident => Node::Ident,
            Kind::Quoted => Node::Quoted,
            Kind::Str => Node::Str,
            Kind::Num => Node::Num,
            Kind::Color => Node::Color,
            Kind::Func => Node::Func,
            Kind::Wildcard => {
                self.advance();
                return Ok(Node::Wildcard);
            }
            Kind::LBracket => return Ok(Node::List(self.list()?)),
            Kind::LBrace => return Ok(Node::Block(self.block()?)),
            Kind::LParen => return self.tuple(),
            _ => return Err(self.error("expected a value")),
        };
        Ok(node(self.advance().text))
    }

    fn tuple(&mut self) -> Result<Node, String> {
        self.expect(Kind::LParen, "`(`")?;
        self.contexts.push(Context::Group);
        let mut items = Vec::new();
        if !matches!(self.kind(), Kind::Eof | Kind::RParen) {
            items.push(self.expression(0)?);
        }
        while !matches!(self.kind(), Kind::Eof | Kind::RParen) {
            self.expect(Kind::Comma, "`,`")?;
            items.push(self.expression(0)?);
        }
        self.contexts.pop();
        self.expect(Kind::RParen, "`)`")?;
        Ok(Node::Tuple(items))
    }

    fn list(&mut self) -> Result<Vec<Attr>, String> {
        self.expect(Kind::LBracket, "`[`")?;
        self.contexts.push(Context::List);
        let mut items = Vec::new();
        if !matches!(self.kind(), Kind::Eof | Kind::RBracket) {
            items.push(self.attribute()?);
        }
        while !matches!(self.kind(), Kind::Eof | Kind::RBracket) {
            self.expect(Kind::Comma, "`,`")?;
            items.push(self.attribute()?);
        }
        self.contexts.pop();
        self.expect(Kind::RBracket, "`]`")?;
        Ok(items)
    }

    fn attribute(&mut self) -> Result<Attr, String> {
        let line = self.peek().line;
        if matches!(self.kind(), Kind::Colon | Kind::RBracket | Kind::Comma) {
            return Err(self.error("expected a setting name"));
        }
        let name = if self.kind() == Kind::Ident { Node::Words(self.words()?) } else { self.operand()? };
        let value = if self.eat(Kind::Colon) {
            Some(if self.kind() == Kind::Ident && self.peek_kind(1) == Kind::Ident { Node::Words(self.words()?) } else { self.expression(0)? })
        } else {
            None
        };
        Ok(Attr { name, value, line })
    }

    fn words(&mut self) -> Result<Vec<String>, String> {
        let mut words = Vec::new();
        while !matches!(self.kind(), Kind::Eof | Kind::Colon | Kind::Comma | Kind::RBracket) {
            words.push(self.expect(Kind::Ident, "a word")?.text);
        }
        Ok(words)
    }
}

fn as_element(callee: Node, args: Vec<Node>, line: usize) -> Stmt {
    let (kind, head) = match &callee {
        Node::Call(inner, tuple) => match inner.as_ref() {
            Node::Ident(k) => (k.clone(), Some(tuple.as_ref().clone())),
            _ => return Stmt::Line(Line { callee, args, line }),
        },
        Node::Ident(k) => (k.clone(), None),
        _ => return Stmt::Line(Line { callee, args, line }),
    };
    let mut parts: Vec<Node> = head.into_iter().chain(args.iter().cloned()).collect();
    let Some(Node::Block(body)) = parts.pop() else { return Stmt::Line(Line { callee, args, line }) };
    let settings = match parts.last() {
        Some(Node::List(_)) => match parts.pop() {
            Some(Node::List(l)) => Some(l),
            _ => None,
        },
        _ => None,
    };
    let (name, alias) = match parts.len() {
        0 => (None, None),
        1 => (parts.pop(), None),
        3 if matches!(&parts[1], Node::Ident(w) if w.eq_ignore_ascii_case("as")) => {
            let alias = parts.pop();
            parts.pop();
            (parts.pop(), alias)
        }
        _ => return Stmt::Line(Line { callee, args, line }),
    };
    Stmt::Element(Box::new(Element { kind: kind.to_ascii_lowercase(), target: None, name, alias, settings, body: Body::Block(body), line }))
}

pub(super) fn parse(tokens: Vec<Token>) -> Result<Vec<Element>, String> {
    let mut parser = Parser { tokens, at: 0, contexts: Vec::new(), depth: 0 };
    let mut program = Vec::new();
    while parser.kind() != Kind::Eof {
        if parser.is_word("use") || parser.is_word("reuse") {
            return Err(format!("`use` imports are not supported (line {})", parser.peek().line));
        }
        program.push(parser.element()?);
    }
    Ok(program)
}
