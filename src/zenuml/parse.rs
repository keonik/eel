//! The ZenUML parser: recursive descent over the lexer's tokens, the rules of Mermaid 13's
//! `diagram-zenuml` parser, building the model in the same order (so the ids of the AST are the
//! same). Mermaid recovers from a problem and goes on, reporting every one; any problem rejects
//! the diagram, so this parser stops at the first.

use super::lex::{K, Tok};
use super::model::*;
use crate::shared::yaml::is_js_space;

type R<T> = Result<T, String>;

const MAX_PARTICIPANT_WIDTH: f64 = 2000.0;

fn fail<T>(m: String) -> R<T> {
    Err(m)
}

fn trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

fn stmt_end(k: K) -> bool {
    matches!(k, K::Newline | K::Semi | K::RBrace | K::Eof | K::ZenComment)
}

fn method_name_allowed(k: K) -> bool {
    matches!(k, K::Ident | K::String | K::As | K::Group | K::New | K::Return | K::If | K::Else | K::While | K::For | K::ForEach | K::Loop | K::Opt | K::Par | K::Try | K::Catch | K::Finally | K::Critical | K::Section | K::Ref | K::Modifier | K::Literal | K::Header)
}

/// a `"..."` token's text; None when the string is not closed
fn decode_string(raw: &str) -> (String, bool) {
    let b = raw.as_bytes();
    let odd = {
        let mut slashes = 0;
        let mut i = b.len() as isize - 2;
        while i >= 1 && b[i as usize] == b'\\' {
            slashes += 1;
            i -= 1;
        }
        slashes % 2 == 1
    };
    if b.len() < 2 || !raw.ends_with('"') || odd {
        return (raw.get(1..).unwrap_or("").to_string(), true);
    }
    let body = &raw[1..raw.len() - 1];
    if !body.contains(['\\', '"']) {
        return (body.to_string(), false);
    }
    let mut out = String::with_capacity(body.len());
    let mut it = body.chars().peekable();
    while let Some(c) = it.next() {
        match (c, it.peek().copied()) {
            ('\\', Some(n)) => {
                out.push(match n {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    o => o,
                });
                it.next();
            }
            ('"', Some('"')) => {
                out.push('"');
                it.next();
            }
            (c, _) => out.push(c),
        }
    }
    (out, false)
}

fn decode_comment(raw: &str) -> String {
    let body = raw.strip_prefix("//").unwrap_or(raw);
    body.strip_prefix(' ').unwrap_or(body).to_string()
}

fn decode_divider(raw: &str) -> String {
    let mut t = trim(raw);
    t = t.strip_prefix("==").unwrap_or(t);
    t = t.strip_suffix("==").unwrap_or(t);
    trim(t).to_string()
}

fn annotator_kind(name: &str) -> PKind {
    let lower = name.to_lowercase();
    match lower.as_str() {
        "actor" => PKind::Std("actor"),
        "boundary" => PKind::Std("boundary"),
        "control" => PKind::Std("control"),
        "entity" => PKind::Std("entity"),
        "database" => PKind::Std("database"),
        "collections" => PKind::Std("collections"),
        "queue" => PKind::Std("queue"),
        "starter" => PKind::Std("starter"),
        "cloud" => PKind::Std("cloud"),
        "__proto__" => PKind::EmptyObject,
        w if super::lex::is_object_property(w) => PKind::Missing,
        _ => PKind::Std("participant"),
    }
}

/// `accTitle: ...`: the text after the colon as one line
fn acc_title_value(image: &str) -> String {
    let at = image.find("accTitle").unwrap_or(0);
    let from = image[at..].find(':').map_or(0, |p| at + p) + 1;
    crate::info::one_line(&image[from..])
}

#[derive(Clone, Default)]
struct Assign {
    assignee: Option<String>,
    assignee_type: Option<String>,
}

#[derive(Clone)]
struct Ctx {
    caller: Option<String>,
    parent_caller: Option<String>,
    depth: usize,
}

pub struct Parser<'a> {
    src: &'a str,
    toks: &'a [Tok],
    pos: usize,
    b: Builder,
    pending: Vec<String>,
}

struct Name {
    name: String,
}

impl<'a> Parser<'a> {
    pub fn new(src: &'a str, toks: &'a [Tok]) -> Self {
        Parser { src, toks, pos: 0, b: Builder::default(), pending: Vec::new() }
    }

    fn k(&self) -> K {
        self.toks[self.pos].k
    }

    fn at(&self, k: K) -> bool {
        self.k() == k
    }

    fn text(&self) -> &'a str {
        let t = self.toks[self.pos];
        &self.src[t.s..t.e]
    }

    fn next(&mut self) {
        self.pos = (self.pos + 1).min(self.toks.len() - 1);
    }

    fn eat(&mut self, k: K) -> bool {
        if self.at(k) {
            self.next();
            true
        } else {
            false
        }
    }

    fn peek_kind(&self, offset: usize) -> K {
        self.toks[(self.pos + offset).min(self.toks.len() - 1)].k
    }

    fn found(&self) -> String {
        match self.k() {
            K::Eof => "the end of the text".into(),
            K::Newline => "a line break".into(),
            k => {
                let t = trim(self.text());
                let line = t.split('\n').next().unwrap_or("");
                let _ = k;
                format!("`{}`", line.chars().take(24).collect::<String>())
            }
        }
    }

    fn take_comment(&mut self) -> Option<String> {
        if self.pending.is_empty() {
            return None;
        }
        let joined = self.pending.join("\n");
        self.pending.clear();
        Some(joined)
    }

    fn skip_separators(&mut self, collect: bool) {
        loop {
            match self.k() {
                K::Newline | K::Semi | K::Wrapper => self.next(),
                K::ZenComment => {
                    if collect {
                        self.pending.push(decode_comment(self.text()));
                    }
                    self.next();
                }
                _ => break,
            }
        }
    }

    fn skip_newlines(&mut self) {
        while self.at(K::Newline) || self.at(K::Wrapper) {
            self.next();
        }
    }

    fn read_string_token(&mut self) -> R<Name> {
        let (value, unclosed) = decode_string(self.text());
        if unclosed {
            return fail("Unclosed string literal; add a closing `\"` before the end of the line.".into());
        }
        self.next();
        Ok(Name { name: value })
    }

    fn read_name(&mut self, what: &str) -> R<Name> {
        if self.at(K::Ident) {
            let name = self.text().to_string();
            self.next();
            return Ok(Name { name });
        }
        if self.at(K::String) {
            return self.read_string_token();
        }
        fail(format!("Expected {what}, got {}.", self.found()))
    }

    fn read_method_name(&mut self) -> R<String> {
        if !method_name_allowed(self.k()) {
            return fail(format!("Expected a method name after `.`, got {}.", self.found()));
        }
        if self.at(K::String) {
            return Ok(self.read_string_token()?.name);
        }
        let name = self.text().to_string();
        self.next();
        Ok(name)
    }

    /// `( ... )` as the text between the parentheses, trimmed; returns the text
    fn read_paren_text(&mut self, what: &str) -> R<String> {
        if !self.at(K::LParen) {
            return fail(format!("Expected `(` for {what}, got {}.", self.found()));
        }
        let open_end = self.toks[self.pos].e;
        self.next();
        let mut depth = 1;
        while !self.at(K::Eof) && depth > 0 {
            if self.at(K::LParen) {
                depth += 1;
            } else if self.at(K::RParen) {
                depth -= 1;
                if depth == 0 {
                    let close_start = self.toks[self.pos].s;
                    self.next();
                    return Ok(trim(&self.src[open_end..close_start]).to_string());
                }
            } else if self.at(K::String) && decode_string(self.text()).1 {
                return fail("Unclosed string literal; add a closing `\"` before the end of the line.".into());
            }
            self.next();
        }
        fail(format!("Unclosed `(` in {what}; expected `)`."))
    }

    fn read_async_label(&mut self) -> String {
        if !self.at(K::Colon) {
            return String::new();
        }
        self.next();
        if self.at(K::AsyncText) {
            let label = trim(self.text()).to_string();
            self.next();
            return label;
        }
        String::new()
    }

    fn assert_stmt_end(&self, what: &str) -> R<()> {
        if stmt_end(self.k()) {
            Ok(())
        } else {
            fail(format!("Unexpected {} after {what}.", self.found()))
        }
    }

    pub fn parse(mut self, front_matter_title: Option<String>) -> R<Document> {
        // the header
        while matches!(self.k(), K::Newline | K::ZenComment | K::Wrapper) {
            self.next();
        }
        if !self.at(K::Header) {
            return fail(format!("Expected `zenuml` to start the diagram, got {}.", self.found()));
        }
        self.next();
        if !matches!(self.k(), K::Newline | K::Semi | K::Eof | K::ZenComment) {
            return fail(format!("Expected a line break after `zenuml`, got {}.", self.found()));
        }
        let mut stmts = Vec::new();
        self.parse_statements(&Ctx { caller: None, parent_caller: None, depth: 0 }, &mut stmts, false)?;
        Ok(self.b.build(stmts, front_matter_title))
    }

    fn parse_statements(&mut self, ctx: &Ctx, out: &mut Vec<Stmt>, stop_at_rbrace: bool) -> R<()> {
        loop {
            self.skip_separators(true);
            if self.at(K::Eof) {
                break;
            }
            if self.at(K::RBrace) {
                if stop_at_rbrace {
                    break;
                }
                return fail("Unexpected `}` with no matching `{`.".into());
            }
            self.dispatch(ctx, out)?;
        }
        self.pending.clear();
        Ok(())
    }

    fn dispatch(&mut self, ctx: &Ctx, out: &mut Vec<Stmt>) -> R<()> {
        match self.k() {
            K::Title => self.parse_title(),
            K::AccTitle => {
                self.pending.clear();
                let text = acc_title_value(self.text());
                self.next();
                self.b.acc_title = Some(text);
                self.b.stmt_ast_id();
                Ok(())
            }
            K::AccDescr => self.parse_acc_descr(),
            K::Divider => self.parse_divider(out),
            K::Group => self.parse_group(ctx.depth),
            K::If => self.parse_if(ctx, out),
            K::While | K::For | K::ForEach | K::Loop => self.parse_single_section(ctx, out, true),
            K::Opt | K::Par | K::Critical | K::Section => self.parse_single_section(ctx, out, false),
            K::Try => self.parse_try(ctx, out),
            K::Ref => self.parse_ref(out),
            K::Return => self.parse_return(ctx, out),
            K::New => self.parse_create(ctx, Assign::default(), out),
            K::Annotator => self.parse_annotator_statement(out),
            K::Stereotype => self.parse_participant_decl(None).map(|_| ()),
            K::Modifier => self.parse_modifier_statement(ctx, out),
            K::Ident | K::String => self.parse_ident_or_string_statement(ctx, out),
            _ => fail(format!("Unexpected {}.", self.found())),
        }
    }

    fn parse_block(&mut self, caller: Option<String>, parent: Option<String>, depth: usize) -> R<Vec<Stmt>> {
        if !self.at(K::LBrace) {
            return fail(format!("Expected `{{` to open a block, got {}.", self.found()));
        }
        self.next();
        if depth + 1 > MAX_DEPTH {
            return fail(format!("The diagram is nested {} deep here, over the limit of {MAX_DEPTH}.", depth + 1));
        }
        let mut stmts = Vec::new();
        self.parse_statements(&Ctx { caller, parent_caller: parent, depth: depth + 1 }, &mut stmts, true)?;
        if self.at(K::RBrace) {
            self.next();
            return Ok(stmts);
        }
        fail("Unclosed `{` block; expected `}`.".into())
    }

    fn parse_title(&mut self) -> R<()> {
        self.pending.clear();
        self.next();
        let mut text = String::new();
        if self.at(K::TitleText) {
            text = trim(self.text()).to_string();
            self.next();
        }
        self.b.title = Some(text);
        self.b.stmt_ast_id();
        Ok(())
    }

    fn parse_acc_descr(&mut self) -> R<()> {
        self.pending.clear();
        let raw = self.text();
        self.next();
        if raw.strip_prefix("accDescr").is_some_and(|r| r.trim_start_matches([' ', '\t']).starts_with('{')) && !raw.trim_end_matches(is_js_space).ends_with('}') {
            return fail("Unclosed `accDescr {` block: expected a closing `}`.".into());
        }
        self.b.acc_descr = Some(crate::info::acc_descr_value(raw));
        self.b.stmt_ast_id();
        Ok(())
    }

    fn parse_divider(&mut self, out: &mut Vec<Stmt>) -> R<()> {
        let comment = self.take_comment();
        let label = decode_divider(self.text());
        self.next();
        let ast = self.b.divider_ast_id();
        out.push(Stmt::Divider { ast, label, comment });
        Ok(())
    }

    fn parse_starter_call(&mut self) -> R<()> {
        self.pending.clear();
        self.next(); // @Starter
        self.next(); // (
        let target = self.read_name("a starter participant name")?;
        if self.at(K::RParen) {
            self.next();
        } else {
            return fail(format!("Expected `)` after starter participant, got {}.", self.found()));
        }
        self.b.set_starter(&target.name)?;
        Ok(())
    }

    fn parse_participant_decl(&mut self, group_id: Option<&str>) -> R<String> {
        self.pending.clear();
        // annotators and stereotypes before the name
        let mut kind = PKind::Std("participant");
        let (mut annotator, mut stereotype, mut is_starter) = (None, None, false);
        while self.at(K::Annotator) || self.at(K::Stereotype) {
            let t = self.text();
            if self.at(K::Stereotype) {
                stereotype = Some(trim(&t[2..t.len() - 2]).to_string());
            } else {
                let raw = &t[1..];
                let mapped = annotator_kind(raw);
                if mapped == PKind::Std("starter") {
                    is_starter = true;
                    if kind.is_participant() {
                        kind = PKind::Std("starter");
                    }
                } else {
                    kind = mapped;
                    annotator = Some(raw.to_string());
                }
            }
            self.next();
        }
        let name = self.read_name("a participant name")?;
        let alias = if self.eat(K::As) { Some(self.read_alias()?) } else { None };
        let (mut color, mut width) = (None, None);
        while self.at(K::Color) || self.at(K::Number) {
            if self.at(K::Color) {
                color = Some(self.text().to_string());
            } else {
                let raw: f64 = self.text().parse().unwrap_or(f64::NAN);
                if raw.is_finite() && raw > 0.0 && raw <= MAX_PARTICIPANT_WIDTH {
                    width = Some(raw);
                }
            }
            self.next();
        }
        self.assert_stmt_end("participant declaration")?;
        self.b.declare(Decl { id: name.name.clone(), label: alias, kind: Some(kind), annotator, stereotype, color, width, group_id: group_id.map(String::from), is_starter })?;
        Ok(name.name)
    }

    fn read_alias(&mut self) -> R<String> {
        if self.at(K::String) {
            return Ok(self.read_string_token()?.name);
        }
        if !self.at(K::Ident) {
            return fail(format!("Expected a participant alias after `as`, got {}.", self.found()));
        }
        let start = self.toks[self.pos].s;
        let mut end = self.toks[self.pos].e;
        self.next();
        while self.at(K::Ident) {
            end = self.toks[self.pos].e;
            self.next();
        }
        Ok(trim(&self.src[start..end]).to_string())
    }

    fn parse_group(&mut self, depth: usize) -> R<()> {
        self.pending.clear();
        self.next(); // group
        let (mut label, mut color): (Option<String>, Option<String>) = (None, None);
        while self.at(K::Ident) || self.at(K::String) || self.at(K::Color) {
            if self.at(K::Color) {
                color = Some(self.text().to_string());
                self.next();
            } else {
                let read = self.read_name("a group name")?;
                label = Some(match label {
                    None => read.name,
                    Some(l) => format!("{l} {}", read.name),
                });
            }
        }
        self.skip_newlines();
        if !self.at(K::LBrace) {
            return fail(format!("Expected `{{` to open `group`, got {}.", self.found()));
        }
        self.next();
        let id = self.b.group_ast_id();
        if depth + 1 > MAX_DEPTH {
            return fail(format!("The diagram is nested {} deep here, over the limit of {MAX_DEPTH}.", depth + 1));
        }
        let mut participants = Vec::new();
        loop {
            self.skip_separators(false);
            if self.at(K::Eof) || self.at(K::RBrace) {
                break;
            }
            participants.push(self.parse_participant_decl(Some(&id))?);
        }
        if !self.at(K::RBrace) {
            return fail("Unclosed `group` block; expected `}`.".into());
        }
        self.next();
        self.b.add_group(Group { id: id.clone(), label, color, participants, ast: id });
        Ok(())
    }

    fn parse_annotator_statement(&mut self, out: &mut Vec<Stmt>) -> R<()> {
        let lower = self.text().to_lowercase();
        if lower == "@return" || lower == "@reply" {
            return self.parse_annotated_return(out);
        }
        if lower == "@starter" && self.peek_kind(1) == K::LParen {
            return self.parse_starter_call();
        }
        self.parse_participant_decl(None).map(|_| ())
    }

    fn skip_optional_await(&mut self) {
        if self.at(K::Modifier) && self.text() == "await" {
            self.next();
        }
    }

    fn parse_modifier_statement(&mut self, ctx: &Ctx, out: &mut Vec<Stmt>) -> R<()> {
        let word = self.text();
        self.next();
        if word == "await" {
            return self.parse_call_rhs(ctx, Assign::default(), out);
        }
        let first = self.read_name("a variable name")?;
        let mut assignee = first.name.clone();
        let mut assignee_type = None;
        if self.at(K::Ident) && self.peek_kind(1) == K::Equals {
            assignee_type = Some(first.name);
            assignee = self.text().to_string();
            self.next();
        }
        if !self.eat(K::Equals) {
            return fail(format!("Expected `=` in variable assignment, got {}.", self.found()));
        }
        self.skip_optional_await();
        self.parse_call_rhs(ctx, Assign { assignee: Some(assignee), assignee_type }, out)
    }

    fn parse_ident_or_string_statement(&mut self, ctx: &Ctx, out: &mut Vec<Stmt>) -> R<()> {
        let k1 = self.peek_kind(1);
        match k1 {
            K::Arrow => return self.parse_arrow_statement(ctx, out),
            K::ReturnArrow => return self.parse_return_arrow(out),
            K::Dot => return self.parse_sync_call(ctx, Assign::default(), out),
            K::LParen => return self.parse_self_sync_call(ctx, Assign::default(), out),
            K::Equals => {
                let assignee = self.read_name("a variable name")?.name;
                self.next();
                self.skip_optional_await();
                return self.parse_call_rhs(ctx, Assign { assignee: Some(assignee), assignee_type: None }, out);
            }
            _ => {}
        }
        if self.at(K::Ident) && k1 == K::Ident && self.peek_kind(2) == K::Equals {
            let assignee_type = self.text().to_string();
            self.next();
            let assignee = self.text().to_string();
            self.next();
            self.next();
            self.skip_optional_await();
            return self.parse_call_rhs(ctx, Assign { assignee: Some(assignee), assignee_type: Some(assignee_type) }, out);
        }
        self.parse_participant_decl(None).map(|_| ())
    }

    fn parse_call_rhs(&mut self, ctx: &Ctx, assign: Assign, out: &mut Vec<Stmt>) -> R<()> {
        if self.at(K::New) {
            return self.parse_create(ctx, assign, out);
        }
        if self.at(K::Ident) || self.at(K::String) {
            match self.peek_kind(1) {
                K::Arrow => return self.parse_arrow_call_rhs(ctx, assign, out),
                K::Dot => return self.parse_sync_call(ctx, assign, out),
                K::LParen => return self.parse_self_sync_call(ctx, assign, out),
                _ => {}
            }
        }
        fail(format!("Expected a method call or `new` expression, got {}.", self.found()))
    }

    fn parse_arrow_call_rhs(&mut self, ctx: &Ctx, assign: Assign, out: &mut Vec<Stmt>) -> R<()> {
        let sender = self.read_name("a sender participant")?;
        self.b.ref_participant(&sender.name)?;
        self.next();
        let ctx = Ctx { caller: Some(sender.name), ..ctx.clone() };
        if self.at(K::New) {
            return self.parse_create(&ctx, assign, out);
        }
        self.parse_sync_call(&ctx, assign, out)
    }

    /// `target` and its async label after an arrow: (to, label, message id)
    fn read_arrow_target(&mut self, sender: &str, what: &str) -> R<(String, String, String)> {
        let target = self.read_name(what)?;
        self.b.ref_participant(&target.name)?;
        let label = self.read_async_label();
        let ast = self.b.message_ast_id(sender, &target.name)?;
        Ok((target.name, label, ast))
    }

    fn parse_arrow_statement(&mut self, ctx: &Ctx, out: &mut Vec<Stmt>) -> R<()> {
        let sender = self.read_name("a sender participant")?;
        self.b.ref_participant(&sender.name)?;
        self.next();
        let call_ctx = Ctx { caller: Some(sender.name.clone()), ..ctx.clone() };
        if self.at(K::New) {
            return self.parse_create(&call_ctx, Assign::default(), out);
        }
        if (self.at(K::Ident) || self.at(K::String)) && self.peek_kind(1) == K::Dot {
            return self.parse_sync_call(&call_ctx, Assign::default(), out);
        }
        let comment = self.take_comment();
        let (to, label, ast) = self.read_arrow_target(&sender.name, "a target participant after `->`")?;
        out.push(Stmt::Async { ast, from: sender.name, to, label, comment });
        Ok(())
    }

    fn parse_return_arrow(&mut self, out: &mut Vec<Stmt>) -> R<()> {
        let comment = self.take_comment();
        let sender = self.read_name("a sender participant")?;
        self.b.ref_participant(&sender.name)?;
        self.next();
        let (to, label, ast) = self.read_arrow_target(&sender.name, "a target participant after `-->`")?;
        out.push(Stmt::Return { ast, from: sender.name, to, label, explicit_arrow: Some(true), comment });
        Ok(())
    }

    fn parse_annotated_return(&mut self, out: &mut Vec<Stmt>) -> R<()> {
        self.next();
        self.skip_separators(true);
        let comment = self.take_comment();
        let sender = self.read_name("a sender participant after `@return`")?;
        self.b.ref_participant(&sender.name)?;
        if !self.eat(K::Arrow) && !self.eat(K::ReturnArrow) {
            return fail(format!("Expected `->` or `-->` in `@return` message, got {}.", self.found()));
        }
        let (to, label, ast) = self.read_arrow_target(&sender.name, "a target participant")?;
        out.push(Stmt::Return { ast, from: sender.name, to, label, explicit_arrow: Some(true), comment });
        Ok(())
    }

    fn parse_return(&mut self, ctx: &Ctx, out: &mut Vec<Stmt>) -> R<()> {
        let comment = self.take_comment();
        self.next();
        let expr_start = self.toks[self.pos].s;
        let mut expr_end = expr_start;
        while !stmt_end(self.k()) {
            if self.at(K::String) && decode_string(self.text()).1 {
                return fail("Unclosed string literal; add a closing `\"` before the end of the line.".into());
            }
            expr_end = self.toks[self.pos].e;
            self.next();
        }
        let label = if expr_end > expr_start { trim(&self.src[expr_start..expr_end]).to_string() } else { String::new() };
        let from = match &ctx.caller {
            Some(c) => c.clone(),
            None => self.b.top_level_caller(),
        };
        let to = ctx.parent_caller.clone().unwrap_or_else(|| from.clone());
        let ast = self.b.message_ast_id(&from, &to)?;
        out.push(Stmt::Return { ast, from, to, label, explicit_arrow: None, comment });
        Ok(())
    }

    fn read_optional_paren_args(&mut self, what: &str) -> R<Option<String>> {
        if self.at(K::LParen) {
            Ok(Some(self.read_paren_text(what)?))
        } else {
            Ok(None)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_call(&mut self, create: bool, from: String, to: String, method: String, args: Option<String>, assign: Assign, comment: Option<String>, depth: usize, out: &mut Vec<Stmt>) -> R<()> {
        let ast = self.b.message_ast_id(&from, &to)?;
        if create {
            self.b.mark_created(&to, &ast);
        }
        let statements = if self.at(K::LBrace) { self.parse_block(Some(to.clone()), Some(from.clone()), depth)? } else { Vec::new() };
        let Assign { assignee, assignee_type, .. } = assign;
        out.push(if create {
            Stmt::Create { ast, from, to, args, assignee, assignee_type, comment, statements }
        } else {
            Stmt::Sync { ast, from, to, method, args, assignee, assignee_type, comment, statements }
        });
        Ok(())
    }

    fn parse_sync_call(&mut self, ctx: &Ctx, assign: Assign, out: &mut Vec<Stmt>) -> R<()> {
        let comment = self.take_comment();
        let target = self.read_name("a target participant")?;
        self.b.ref_participant(&target.name)?;
        if !self.eat(K::Dot) {
            return fail(format!("Expected `.` before method name, got {}.", self.found()));
        }
        let method = self.read_method_name()?;
        let args = self.read_optional_paren_args("method arguments")?;
        let from = match &ctx.caller {
            Some(c) => c.clone(),
            None => self.b.top_level_caller(),
        };
        self.finish_call(false, from, target.name, method, args, assign, comment, ctx.depth, out)
    }

    fn parse_self_sync_call(&mut self, ctx: &Ctx, assign: Assign, out: &mut Vec<Stmt>) -> R<()> {
        let comment = self.take_comment();
        let method = self.read_method_name()?;
        let args = self.read_paren_text("method arguments")?;
        let active = match &ctx.caller {
            Some(c) => c.clone(),
            None => self.b.top_level_caller(),
        };
        self.finish_call(false, active.clone(), active, method, Some(args), assign, comment, ctx.depth, out)
    }

    fn parse_create(&mut self, ctx: &Ctx, assign: Assign, out: &mut Vec<Stmt>) -> R<()> {
        let comment = self.take_comment();
        self.next(); // new
        let target = self.read_name("a participant name after `new`")?;
        self.b.ref_participant(&target.name)?;
        let args = self.read_optional_paren_args("constructor arguments")?;
        let from = match &ctx.caller {
            Some(c) => c.clone(),
            None => self.b.top_level_caller(),
        };
        self.finish_call(true, from, target.name, String::new(), args, assign, comment, ctx.depth, out)
    }

    fn section(&mut self, kind: &str, label: Option<String>, statements: Vec<Stmt>) -> Section {
        let ast = self.b.stmt_ast_id();
        Section { kind: kind.to_string(), label, statements, ast }
    }

    fn parse_if(&mut self, ctx: &Ctx, out: &mut Vec<Stmt>) -> R<()> {
        let comment = self.take_comment();
        self.next();
        let cond = if self.at(K::LParen) { Some(self.read_paren_text("`if` condition")?) } else { None };
        self.skip_newlines();
        let first = self.parse_block(ctx.caller.clone(), ctx.parent_caller.clone(), ctx.depth)?;
        let mut sections = vec![self.section("if", cond.clone(), first)];
        loop {
            self.skip_newlines();
            if !self.at(K::Else) {
                break;
            }
            self.next();
            let is_else_if = self.eat(K::If);
            let kind = if is_else_if { "else if" } else { "else" };
            let label = if is_else_if && self.at(K::LParen) { Some(self.read_paren_text("`else if` condition")?) } else { None };
            self.skip_newlines();
            let block = self.parse_block(ctx.caller.clone(), ctx.parent_caller.clone(), ctx.depth)?;
            sections.push(self.section(kind, label, block));
            if !is_else_if {
                break;
            }
        }
        let ast = self.b.fragment_ast_id("alt");
        out.push(Stmt::Fragment { ast, fragment: "alt", label: cond, comment, sections });
        Ok(())
    }

    fn parse_single_section(&mut self, ctx: &Ctx, out: &mut Vec<Stmt>, is_loop: bool) -> R<()> {
        let comment = self.take_comment();
        let kind: &'static str = if is_loop {
            "loop"
        } else {
            match self.k() {
                K::Opt => "opt",
                K::Par => "par",
                K::Critical => "critical",
                _ => "section",
            }
        };
        let kw = self.text();
        self.next();
        // an optional label
        let label = if self.at(K::LParen) {
            Some(self.read_paren_text(&format!("`{kw}` label"))?)
        } else if self.at(K::String) {
            Some(self.read_string_token()?.name)
        } else if self.at(K::Ident) {
            let start = self.toks[self.pos].s;
            let mut end = self.toks[self.pos].e;
            self.next();
            while self.at(K::Ident) || self.at(K::Number) {
                end = self.toks[self.pos].e;
                self.next();
            }
            Some(trim(&self.src[start..end]).to_string())
        } else {
            None
        };
        self.skip_newlines();
        let block = self.parse_block(ctx.caller.clone(), ctx.parent_caller.clone(), ctx.depth)?;
        let sections = vec![self.section(kw, label.clone(), block)];
        let ast = self.b.fragment_ast_id(kind);
        out.push(Stmt::Fragment { ast, fragment: kind, label, comment, sections });
        Ok(())
    }

    fn parse_try(&mut self, ctx: &Ctx, out: &mut Vec<Stmt>) -> R<()> {
        let comment = self.take_comment();
        self.next();
        self.skip_newlines();
        let block = self.parse_block(ctx.caller.clone(), ctx.parent_caller.clone(), ctx.depth)?;
        let mut sections = vec![self.section("try", None, block)];
        loop {
            self.skip_newlines();
            if !self.at(K::Catch) {
                break;
            }
            self.next();
            let label = if self.at(K::LParen) { Some(self.read_paren_text("`catch` parameter")?) } else { None };
            self.skip_newlines();
            let block = self.parse_block(ctx.caller.clone(), ctx.parent_caller.clone(), ctx.depth)?;
            sections.push(self.section("catch", label, block));
        }
        self.skip_newlines();
        if self.at(K::Finally) {
            self.next();
            self.skip_newlines();
            let block = self.parse_block(ctx.caller.clone(), ctx.parent_caller.clone(), ctx.depth)?;
            sections.push(self.section("finally", None, block));
        }
        let ast = self.b.fragment_ast_id("try");
        out.push(Stmt::Fragment { ast, fragment: "try", label: None, comment, sections });
        Ok(())
    }

    fn parse_ref(&mut self, out: &mut Vec<Stmt>) -> R<()> {
        let comment = self.take_comment();
        self.next();
        let mut participants = Vec::new();
        if self.eat(K::LParen) {
            while !self.at(K::RParen) && !self.at(K::Eof) {
                let read = self.read_name("a participant name in `ref(...)`")?;
                self.b.ref_participant(&read.name)?;
                participants.push(read.name);
                if !self.eat(K::Comma) {
                    break;
                }
            }
            if self.at(K::RParen) {
                self.next();
            } else {
                return fail(format!("Expected `)` after `ref` participants, got {}.", self.found()));
            }
        }
        let label = if self.at(K::String) {
            self.read_string_token()?.name
        } else if stmt_end(self.k()) {
            String::new()
        } else {
            let label_start = self.toks[self.pos].s;
            let mut label_end = label_start;
            while !stmt_end(self.k()) {
                label_end = self.toks[self.pos].e;
                self.next();
            }
            trim(&self.src[label_start..label_end]).to_string()
        };
        let ast = self.b.ref_ast_id();
        out.push(Stmt::Ref { ast, participants, label, comment });
        Ok(())
    }
}
