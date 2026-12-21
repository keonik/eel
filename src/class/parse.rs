//! The class diagram parser: recursive descent over the lexer's tokens, the rules of Mermaid
//! 12's `classDiagram.jison` (as Mermaid 13's `diagram-class` ports them one to one), driving
//! the model builder with the calls the jison actions made, in the same order. It stops at the
//! first problem: Mermaid rejects the same texts.

use std::borrow::Cow;

use super::lex::{K, Tok};
use super::model::{Builder, js_trim};
use super::Limits;
use crate::shared::entities::decode_placeholders;

type R<T> = Result<T, String>;

struct Frame {
    id: String,
    classes: Vec<String>,
    notes: Vec<String>,
    items: usize,
    need_separator: bool,
    leading_break: bool,
}

pub(crate) struct Parser<'a> {
    text: &'a str,
    toks: &'a [Tok],
    i: usize,
    pub b: Builder,
    frames: Vec<Frame>,
    need_separator: bool,
    statements: usize,
    ended: bool,
    max_depth: usize,
}

fn is_alnum(k: K) -> bool {
    matches!(k, K::UnicodeText | K::Num | K::Alpha | K::Minus)
}

fn is_name_part(k: K) -> bool {
    is_alnum(k) || k == K::BquoteStr
}

fn relation_type(k: K) -> Option<&'static str> {
    Some(match k {
        K::Aggregation => "aggregation",
        K::Extension => "extension",
        K::Composition => "composition",
        K::Dependency => "dependency",
        K::Lollipop => "lollipop",
        _ => return None,
    })
}

impl<'a> Parser<'a> {
    pub fn new(text: &'a str, toks: &'a [Tok], limits: &Limits) -> Self {
        Parser { text, toks, i: 0, b: Builder::new(), frames: Vec::new(), need_separator: false, statements: 0, ended: false, max_depth: limits.max_depth }
    }

    fn k(&self) -> K {
        self.toks.get(self.i).map_or(K::None, |t| t.k)
    }

    fn k_at(&self, i: usize) -> K {
        self.toks.get(i).map_or(K::None, |t| t.k)
    }

    fn val(&self, i: usize) -> Cow<'a, str> {
        let t = &self.toks[i];
        decode_placeholders(&self.text[t.s as usize..t.e as usize])
    }

    fn fail<T>(&self, want: &str) -> R<T> {
        let (found, at) = match self.toks.get(self.i) {
            None => ("the end of the text".to_string(), self.text.len()),
            Some(t) => {
                let k = t.k;
                let s = &self.text[t.s as usize..t.e as usize];
                let f = if matches!(k, K::Eof | K::EofInStruct) {
                    "the end of the text".to_string()
                } else if k == K::Newline {
                    "a line break".to_string()
                } else {
                    format!("`{}`", s.chars().take(30).collect::<String>())
                };
                (f, t.s as usize)
            }
        };
        let line = 1 + self.text.as_bytes()[..at.min(self.text.len())].iter().filter(|&&c| c == b'\n').count();
        Err(format!("Parse error near line {line}: expected {want}, got {found}."))
    }

    fn expect(&mut self, k: K, want: &str) -> R<usize> {
        if self.k() != k {
            return self.fail(want);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn str_value(&mut self) -> R<Cow<'a, str>> {
        let j = self.expect(K::Str, "a quoted string")?;
        Ok(self.val(j))
    }

    /// jison `className`: names joined by `.` or written together, an optional `~T~` last
    fn class_name(&mut self) -> R<String> {
        let mut raw = String::new();
        loop {
            let k = self.k();
            if is_alnum(k) {
                raw.push_str(&self.val(self.i));
                self.i += 1;
                let n = self.k();
                if n == K::Dot {
                    raw.push('.');
                    self.i += 1;
                    continue;
                }
                if n == K::GenericType {
                    raw.push('~');
                    raw.push_str(&self.val(self.i));
                    raw.push('~');
                    self.i += 1;
                    break;
                }
                if is_name_part(n) {
                    continue;
                }
                break;
            }
            if k == K::BquoteStr {
                raw.push_str(&self.val(self.i));
                self.i += 1;
                if self.k() == K::GenericType {
                    raw.push('~');
                    raw.push_str(&self.val(self.i));
                    raw.push('~');
                    self.i += 1;
                }
                break;
            }
            return self.fail("a class name");
        }
        Ok(raw)
    }

    /// jison `namespaceName`: like `class_name`, without a generic type
    fn namespace_name(&mut self) -> R<String> {
        let mut raw = String::new();
        loop {
            let k = self.k();
            if is_alnum(k) {
                raw.push_str(&self.val(self.i));
                self.i += 1;
                let n = self.k();
                if n == K::Dot {
                    raw.push('.');
                    self.i += 1;
                    continue;
                }
                if is_name_part(n) {
                    continue;
                }
                break;
            }
            if k == K::BquoteStr {
                raw.push_str(&self.val(self.i));
                self.i += 1;
                break;
            }
            return self.fail("a class name");
        }
        Ok(raw)
    }

    /// jison `alphaNumToken`: one token
    fn alnum_token(&mut self) -> R<Cow<'a, str>> {
        if !is_alnum(self.k()) {
            return self.fail("a name");
        }
        self.i += 1;
        Ok(self.val(self.i - 1))
    }

    /// jison `classLabel`: `["text"]`
    fn class_label(&mut self) -> R<Cow<'a, str>> {
        self.i += 1;
        let text = self.str_value()?;
        self.expect(K::Sqe, "`]`")?;
        Ok(text)
    }

    /// jison `stylesOpt`: styles separated by `,` (each the text of its parts, joined)
    fn styles_opt(&mut self) -> R<Vec<String>> {
        let is_part = |k: K| matches!(k, K::Alpha | K::Num | K::Colon | K::Space | K::Brkt | K::Style | K::Pct | K::Label);
        let mut out = Vec::new();
        loop {
            if !is_part(self.k()) {
                return self.fail("a style such as `fill:#f9f`");
            }
            let mut s = String::new();
            while is_part(self.k()) {
                s.push_str(&self.val(self.i));
                self.i += 1;
            }
            out.push(s);
            if self.k() != K::Comma {
                return Ok(out);
            }
            self.i += 1;
        }
    }

    /// a statement led by a class name: a relationship, `A : member`, or a bare name
    fn name_statement(&mut self) -> R<()> {
        let first = self.class_name()?;
        let k = self.k();
        if k == K::Str || matches!(k, K::Aggregation | K::Extension | K::Composition | K::Dependency | K::Lollipop | K::Line | K::DottedLine) {
            return self.relation_statement(first);
        }
        if k == K::Label {
            let j = self.i;
            self.i += 1;
            let v = self.val(j);
            let text = js_trim(v.strip_prefix(':').unwrap_or(&v));
            return self.b.add_member(&first, text);
        }
        // a bare name, which v12 ignores
        Ok(())
    }

    fn relation_statement(&mut self, first: String) -> R<()> {
        let start_label = if self.k() == K::Str {
            self.i += 1;
            Some(self.val(self.i - 1))
        } else {
            None
        };
        // jison `relation`: `[relationType] lineType [relationType]`
        let mut k = self.k();
        let mut start_type = "none";
        if let Some(t) = relation_type(k) {
            start_type = t;
            self.i += 1;
            k = self.k();
        }
        if k != K::Line && k != K::DottedLine {
            return self.fail("a relationship such as `<|--` or `-->`");
        }
        self.i += 1;
        let line = if k == K::Line { "solid" } else { "dotted" };
        let end_type = match relation_type(self.k()) {
            Some(t) => {
                self.i += 1;
                t
            }
            None => "none",
        };
        let end_label = if self.k() == K::Str {
            self.i += 1;
            Some(self.val(self.i - 1))
        } else {
            None
        };
        let second = self.class_name()?;
        let label = if self.k() == K::Label {
            self.i += 1;
            let v = self.val(self.i - 1);
            Some(js_trim(v.strip_prefix(':').unwrap_or(&v)).to_string())
        } else {
            None
        };
        self.b.add_relation(&first, &second, start_type, end_type, line, start_label.as_deref(), end_label.as_deref(), label);
        Ok(())
    }

    /// jison `classStatement`: returns the class name as written
    fn class_statement(&mut self) -> R<String> {
        self.i += 1;
        let name = self.class_name()?;
        self.b.add_class(&name);
        if self.k() == K::Sqs {
            let label = self.class_label()?;
            self.b.set_class_label(&name, &label);
        }
        match self.k() {
            K::StyleSeparator => {
                self.i += 1;
                let cls = self.alnum_token()?;
                self.b.set_css_class(&name, &cls);
                if self.k() == K::StructStart {
                    self.body(&name, true)?;
                }
            }
            K::StructStart => self.body(&name, false)?,
            K::AnnotationStart => {
                self.i += 1;
                let a = self.alnum_token()?;
                self.expect(K::AnnotationEnd, "`>>`")?;
                self.b.add_annotation(&name, &a)?;
                if self.k() == K::StructStart {
                    self.body(&name, false)?;
                }
            }
            _ => {}
        }
        Ok(name)
    }

    /// `{ MEMBER* }` (`members` must be non-empty after `:::name`)
    fn body(&mut self, name: &str, need_members: bool) -> R<()> {
        self.i += 1;
        let first = self.i;
        loop {
            match self.k() {
                K::Member => self.i += 1,
                K::StructStop => {
                    if need_members && self.i == first {
                        return self.fail("a member line");
                    }
                    break;
                }
                _ => return self.fail("a member line or `}`"),
            }
        }
        for j in first..self.i {
            let v = self.val(j);
            self.b.add_member(name, &v)?;
        }
        self.i += 1;
        Ok(())
    }

    /// `<<annotation>> Class`
    fn annotation_statement(&mut self) -> R<()> {
        self.i += 1;
        let a = self.alnum_token()?;
        self.expect(K::AnnotationEnd, "`>>`")?;
        let name = self.class_name()?;
        self.b.add_annotation(&name, &a)
    }

    /// `note for Class "text"` / `note "text"`: returns the note id
    fn note_statement(&mut self) -> R<String> {
        let for_class = self.k() == K::NoteFor;
        self.i += 1;
        let raw = if for_class { Some(self.class_name()?) } else { None };
        let text = self.str_value()?;
        Ok(self.b.add_note(&text, raw.as_deref()))
    }

    /// `callback`, `link` and `click`
    fn click_statement(&mut self) -> R<()> {
        let k = self.k();
        self.i += 1;
        let name = self.class_name()?;
        let mut tooltip: Option<Cow<str>> = None;
        match k {
            K::Callback => {
                let f = self.str_value()?;
                if self.k() == K::Str {
                    tooltip = Some(self.val(self.i));
                    self.i += 1;
                }
                self.b.set_click_event(&name, &f, None);
            }
            K::Link => {
                let url = self.str_value()?;
                return self.link(&name, &url);
            }
            _ => match self.k() {
                K::Href => {
                    self.i += 1;
                    let url = self.str_value()?;
                    return self.link(&name, &url);
                }
                K::CallbackName => {
                    let f = self.val(self.i);
                    self.i += 1;
                    let args = if self.k() == K::CallbackArgs {
                        self.i += 1;
                        Some(self.val(self.i - 1))
                    } else {
                        None
                    };
                    if self.k() == K::Str {
                        tooltip = Some(self.val(self.i));
                        self.i += 1;
                    }
                    self.b.set_click_event(&name, &f, args.as_deref());
                }
                _ => return self.fail("a callback such as `call fn()` or `href`"),
            },
        }
        if let Some(t) = tooltip {
            self.b.set_tooltip(&name, &t);
        }
        Ok(())
    }

    /// after a link's URL: `[ "tooltip" ] [ target ]`
    fn link(&mut self, name: &str, url: &str) -> R<()> {
        let mut tooltip = None;
        if self.k() == K::Str {
            tooltip = Some(self.val(self.i));
            self.i += 1;
        }
        let mut target = None;
        if self.k() == K::LinkTarget {
            target = Some(self.val(self.i));
            self.i += 1;
        }
        self.b.set_link(name, url, target.as_deref().unwrap_or("_blank"));
        if let Some(t) = tooltip {
            self.b.set_tooltip(name, &t);
        }
        Ok(())
    }

    /// one statement at the top level (jison `statement`)
    fn statement(&mut self) -> R<()> {
        let t = self.k();
        match t {
            K::Class => {
                self.class_statement()?;
            }
            K::Namespace => self.namespace_header()?,
            K::AnnotationStart => self.annotation_statement()?,
            K::NoteFor | K::Note => {
                self.note_statement()?;
            }
            K::Member => self.i += 1,
            K::Callback | K::Link | K::Click => self.click_statement()?,
            K::Style => {
                self.i += 1;
                let j = self.expect(K::Alpha, "a class name")?;
                let id = self.val(j);
                let styles = self.styles_opt()?;
                self.b.set_css_style(&id, &styles);
            }
            K::CssClass => {
                self.i += 1;
                let list = self.str_value()?;
                let j = self.expect(K::Alpha, "a style class name")?;
                let cls = self.val(j);
                self.b.set_css_class(&list, &cls);
            }
            K::ClassDef => {
                self.i += 1;
                let mut ids = Vec::new();
                loop {
                    let j = self.expect(K::Alpha, "a style class name")?;
                    ids.push(self.val(j).into_owned());
                    if self.k() != K::Comma {
                        break;
                    }
                    self.i += 1;
                }
                let styles = self.styles_opt()?;
                self.b.define_class(&ids, &styles);
            }
            K::DirTb | K::DirBt | K::DirRl | K::DirLr => {
                self.i += 1;
                self.b.set_direction(match t {
                    K::DirTb => "TB",
                    K::DirBt => "BT",
                    K::DirRl => "RL",
                    _ => "LR",
                });
            }
            K::AccTitle => {
                self.i += 1;
                let j = self.expect(K::AccTitleValue, "text")?;
                let v = self.val(j);
                self.b.set_acc_title(js_trim(&v));
            }
            K::AccDescr => {
                self.i += 1;
                let j = self.expect(K::AccDescrValue, "text")?;
                let v = self.val(j);
                self.b.set_acc_descr(js_trim(&v));
            }
            K::AccDescrMultilineValue => {
                let v = self.val(self.i);
                self.i += 1;
                self.b.set_acc_descr(js_trim(&v));
            }
            _ if is_name_part(t) => self.name_statement()?,
            _ => return self.fail("a statement such as `class`, `namespace`, `note` or a relationship"),
        }
        Ok(())
    }

    /// jison `namespaceIdentifier STRUCT_START`: opens a namespace body
    fn namespace_header(&mut self) -> R<()> {
        self.i += 1;
        let name = self.namespace_name()?;
        let label = if self.k() == K::Sqs { Some(self.class_label()?) } else { None };
        if self.k() != K::StructStart {
            return self.fail("`{`");
        }
        self.i += 1;
        let qualified = match self.frames.last() {
            Some(f) => format!("{}.{name}", f.id),
            None => name.clone(),
        };
        self.b.add_namespace(&name, label.as_deref());
        self.frames.push(Frame { id: qualified, classes: Vec::new(), notes: Vec::new(), items: 0, need_separator: false, leading_break: false });
        if self.frames.len() > self.max_depth {
            return Err(format!("Namespaces are nested {} deep here, over the limit of {}.", self.frames.len(), self.max_depth));
        }
        Ok(())
    }

    /// `}` of the innermost namespace
    fn close_frame(&mut self) {
        let Some(frame) = self.frames.pop() else { return };
        self.b.add_classes_to_namespace(&frame.id, &frame.classes, &frame.notes);
        self.b.pop_namespace();
        if let Some(outer) = self.frames.last_mut() {
            outer.items += 1;
            outer.need_separator = true;
        } else {
            self.statements += 1;
            self.need_separator = true;
        }
    }

    /// one item of the innermost namespace body (jison `classStatements`)
    fn namespace_item(&mut self) -> R<()> {
        let k = self.k();
        if matches!(k, K::EofInStruct | K::Eof | K::None) {
            return Err("Unclosed namespace: a `{` has no closing `}`.".into());
        }
        let top = self.frames.len() - 1;
        if self.frames[top].need_separator {
            if k == K::Newline {
                self.i += 1;
                self.frames[top].need_separator = false;
                return Ok(());
            }
            if k != K::StructStop {
                return self.fail("a line break or `}`");
            }
            self.frames[top].need_separator = false;
        }
        let first = self.frames[top].items == 0 && !self.frames[top].leading_break;
        match k {
            K::StructStop => {
                if self.frames[top].items == 0 {
                    return self.fail("a namespace holds at least one class, note or namespace");
                }
                self.i += 1;
                self.close_frame();
            }
            K::Newline if first => {
                self.frames[top].leading_break = true;
                self.i += 1;
            }
            K::Class => {
                self.frames[top].items += 1;
                self.frames[top].need_separator = true;
                let n = self.class_statement()?;
                self.frames[top].classes.push(n);
            }
            K::Note | K::NoteFor => {
                self.frames[top].items += 1;
                self.frames[top].need_separator = true;
                let n = self.note_statement()?;
                self.frames[top].notes.push(n);
            }
            K::Namespace => self.namespace_header()?,
            _ => return self.fail("a class, a note, a namespace or `}`"),
        }
        Ok(())
    }

    /// one step at the top level: a statement, or the separator after one
    fn top_item(&mut self) -> R<()> {
        let k = self.k();
        if self.need_separator {
            if k == K::Newline {
                self.i += 1;
                self.need_separator = false;
                return Ok(());
            }
            if k != K::Eof {
                return self.fail("a line break");
            }
            self.need_separator = false;
        }
        if k == K::Eof {
            if self.statements == 0 {
                return self.fail("a statement such as `class A`");
            }
            self.i += 1;
            self.ended = true;
            return Ok(());
        }
        if k != K::Namespace {
            self.statements += 1;
            self.need_separator = true;
        }
        self.statement()
    }

    /// `classDiagram` (or `classDiagram-v2`) and a line break
    fn header(&mut self) -> R<()> {
        if self.k() != K::ClassDiagram {
            return self.fail("`classDiagram`");
        }
        self.i += 1;
        self.expect(K::Newline, "a line break")?;
        Ok(())
    }

    pub fn document(&mut self) -> R<()> {
        self.header()?;
        while !self.ended {
            if self.i >= self.toks.len() {
                return self.fail("more text");
            }
            if self.frames.is_empty() {
                self.top_item()?;
            } else {
                self.namespace_item()?;
            }
        }
        let _ = self.k_at(0);
        Ok(())
    }
}
