//! The venn parser: recursive descent over the lexer's tokens, the rules of Mermaid 12's
//! `venn.jison` as Mermaid 13's `diagram-venn` ports them. It stops at the first problem:
//! Mermaid rejects the same texts.


use super::lex::{K, Tok};
use super::model::{Document, Properties, Style, Subset, TextNode, cmp_utf16};
use crate::shared::yaml::is_js_space;
use super::Limits;
use crate::shared::entities::decode_placeholders;

type R<T> = Result<T, String>;

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// whether `s` is wrapped in one pair of `"` (after trimming)
fn quoted(t: &str) -> bool {
    t.len() >= 2 && t.starts_with('"') && t.ends_with('"')
}

/// v12's `normalizeText`: trimmed, then one pair of surrounding `"` removed
fn normalize_text(s: &str) -> String {
    let t = js_trim(s);
    if quoted(t) { t[1..t.len() - 1].to_string() } else { t.to_string() }
}

/// `/^(["'])`[^`]*`\1$/`
fn is_markdown_string(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 4 && (b[0] == b'"' || b[0] == b'\'') && b[1] == b'`' && b[b.len() - 1] == b[0] && b[b.len() - 2] == b'`' && !s[2..s.len() - 2].contains('`')
}

pub(crate) struct Parser<'a> {
    text: &'a str,
    toks: &'a [Tok],
    i: usize,
    known: Vec<String>,
    current_sets: Option<Vec<String>>,
    title: Option<String>,
    doc: Document,
    max_nodes: usize,
}

struct Tail {
    label: Option<String>,
    markdown: bool,
    size: Option<f64>,
}

impl<'a> Parser<'a> {
    pub fn new(text: &'a str, toks: &'a [Tok], limits: &Limits) -> Self {
        Parser { text, toks, i: 0, known: Vec::new(), current_sets: None, title: None, doc: Document::default(), max_nodes: limits.max_nodes }
    }

    fn k(&self) -> K {
        self.toks.get(self.i).map_or(K::Eof, |t| t.k)
    }

    fn raw_src(&self, i: usize) -> &'a str {
        let t = &self.toks[i];
        &self.text[t.s as usize..t.e as usize]
    }

    /// a token's text as v12's parser read it
    fn raw(&self, i: usize) -> String {
        let src = decode_placeholders(self.raw_src(i));
        match self.toks[i].k {
            K::QuotedLabel => src[2..src.len() - 2].to_string(),
            K::Label => js_trim(&src[1..src.len() - 1]).to_string(),
            _ => src.into_owned(),
        }
    }

    fn fail<T>(&self, want: &str) -> R<T> {
        let found = match self.toks.get(self.i) {
            None => "the end of the text".to_string(),
            Some(t) if t.k == K::Eof => "the end of the text".to_string(),
            Some(t) if t.k == K::Newline => "a line break".to_string(),
            Some(t) if t.k == K::Error => {
                let s = &self.text[t.s as usize..t.e as usize];
                return Err(format!("Unexpected character `{s}`."));
            }
            Some(t) => format!("`{}`", self.text[t.s as usize..t.e as usize].chars().take(24).collect::<String>()),
        };
        Err(format!("Expected {want}, got {found}"))
    }

    pub fn document(&mut self) -> R<()> {
        while self.k() == K::Newline {
            self.i += 1;
        }
        if self.k() != K::Venn {
            return self.fail("`venn-beta`");
        }
        self.i += 1;
        loop {
            match self.k() {
                K::Eof => return Ok(()),
                K::Newline => self.i += 1,
                K::Title => self.title_statement(),
                K::Set => self.set_statement()?,
                K::Union => self.union_statement()?,
                K::Text => self.text_statement()?,
                K::IndentText => self.indented_text()?,
                K::Style => self.style_statement()?,
                _ => return self.fail("`set`, `union`, `text`, `style` or `title`"),
            }
        }
    }

    fn ident(&mut self, what: &str) -> R<String> {
        if !matches!(self.k(), K::Identifier | K::String) {
            return self.fail(what);
        }
        let n = normalize_text(&self.raw(self.i));
        self.i += 1;
        Ok(n)
    }

    /// the id token's text, as an id written as a markdown string
    fn ident_markdown(&self, i: usize) -> bool {
        is_markdown_string(self.raw_src(i))
    }

    fn ids(&mut self, what: &str) -> R<Vec<String>> {
        let mut out = vec![self.ident(what)?];
        while self.k() == K::Comma {
            self.i += 1;
            out.push(self.ident(what)?);
        }
        Ok(out)
    }

    /// `[ label ]`: an empty raw label is none
    fn label(&mut self) -> (Option<String>, bool) {
        if !matches!(self.k(), K::QuotedLabel | K::Label) {
            return (None, false);
        }
        let raw = self.raw(self.i);
        let src = self.raw_src(self.i);
        let mark = is_markdown_string(&src[1..src.len() - 1]);
        self.i += 1;
        if raw.is_empty() { (None, false) } else { (Some(normalize_text(&raw)), mark) }
    }

    fn tail(&mut self) -> R<Tail> {
        let (label, markdown) = self.label();
        let mut size = None;
        if self.k() == K::Colon {
            self.i += 1;
            if self.k() != K::Numeric {
                return self.fail("a size such as `10`");
            }
            size = Some(self.raw(self.i).parse::<f64>().unwrap_or(f64::NAN));
            self.i += 1;
        }
        Ok(Tail { label, markdown, size })
    }

    fn title_statement(&mut self) {
        let raw = self.raw(self.i);
        self.i += 1;
        // `substr(6)`: after `title` and one blank
        let text: String = raw.chars().skip(6).collect();
        self.title = Some(text);
    }

    fn count_check(&self) -> R<()> {
        let n = self.doc.subsets.len() + self.doc.text_nodes.len();
        if n > self.max_nodes {
            return Err(format!("The diagram has {n} sets, unions and text nodes, over the limit of {}.", self.max_nodes));
        }
        Ok(())
    }

    fn add_subset(&mut self, sets: Vec<String>, written: usize, tail: &Tail, drawn: bool) -> R<()> {
        self.current_sets = Some(sets.clone());
        self.doc.subsets.push(Subset {
            sets,
            size: tail.size.unwrap_or_else(|| 10.0 / (written as f64).powi(2)),
            default_size: tail.size.is_none(),
            label: tail.label.clone(),
            markdown: drawn,
        });
        self.count_check()
    }

    fn set_statement(&mut self) -> R<()> {
        self.i += 1;
        let at = self.i;
        let name = self.ident("a set id such as `A` or `\"A b\"`")?;
        let tail = self.tail()?;
        self.known.push(name.clone());
        let drawn = if tail.label.is_none() { self.ident_markdown(at) } else { tail.markdown };
        self.add_subset(vec![name], 1, &tail, drawn)
    }

    fn union_statement(&mut self) -> R<()> {
        self.i += 1;
        let members = self.ids("a set id such as `A` or `\"A b\"`")?;
        let tail = self.tail()?;
        let mut sets = members.clone();
        sets.sort_by(|a, b| cmp_utf16(a, b));
        self.current_sets = None;
        if members.len() < 2 {
            return Err("union requires multiple identifiers".into());
        }
        let unknown: Vec<&str> = members.iter().filter(|m| !self.known.contains(m)).map(|m| m.as_str()).collect();
        if !unknown.is_empty() {
            return Err(format!("unknown set identifier: {}", unknown.join(", ")));
        }
        let drawn = tail.markdown;
        self.add_subset(sets, members.len(), &tail, drawn)
    }

    fn text_statement(&mut self) -> R<()> {
        self.i += 1;
        let mut sets = self.ids("a set id such as `A` or `\"A b\"`")?;
        sets.sort_by(|a, b| cmp_utf16(a, b));
        self.text_tail(Some(sets))
    }

    fn indented_text(&mut self) -> R<()> {
        self.i += 1;
        if self.k() == K::IndentTextKeyword {
            self.i += 1;
        }
        let sets = self.current_sets.clone();
        self.text_tail(sets)
    }

    fn text_tail(&mut self, sets: Option<Vec<String>>) -> R<()> {
        let number = self.k() == K::Numeric;
        if !number && !matches!(self.k(), K::Identifier | K::String) {
            return self.fail("the id of the text node, such as `t1`, `\"t 1\"` or `12`");
        }
        let at = self.i;
        let name = normalize_text(&self.raw(at));
        self.i += 1;
        let (label, mark) = if number { (None, false) } else { self.label() };
        let drawn = if label.is_none() { !number && self.ident_markdown(at) } else { mark };
        let Some(sets) = sets else { return Ok(()) };
        self.doc.text_nodes.push(TextNode { sets, id: name, label, markdown: drawn });
        self.count_check()
    }

    fn style_statement(&mut self) -> R<()> {
        self.i += 1;
        let mut targets = self.ids("a set, overlap or text node id such as `A`")?;
        let mut props = Properties::default();
        loop {
            self.field(&mut props)?;
            if self.k() != K::Comma {
                break;
            }
            self.i += 1;
        }
        targets.sort_by(|a, b| cmp_utf16(a, b));
        self.doc.styles.push(Style { targets, properties: props });
        Ok(())
    }

    fn field(&mut self, props: &mut Properties) -> R<()> {
        if self.k() != K::Identifier {
            return self.fail("a style such as `fill: #f00`");
        }
        let key = self.raw(self.i);
        self.i += 1;
        if self.k() != K::Colon {
            return self.fail("`:`");
        }
        self.i += 1;
        let value = if self.k() == K::String {
            let v = normalize_text(&self.raw(self.i));
            self.i += 1;
            v
        } else if matches!(self.k(), K::Identifier | K::Numeric | K::HexColor | K::RgbColor | K::RgbaColor) {
            let mut parts = Vec::new();
            while matches!(self.k(), K::Identifier | K::Numeric | K::HexColor | K::RgbColor | K::RgbaColor) {
                parts.push(self.raw(self.i));
                self.i += 1;
            }
            normalize_text(&parts.join(" "))
        } else {
            return self.fail("a value such as `red`, `#f00`, `2px` or `\"…\"`");
        };
        // a plain JS object: `__proto__ = "text"` sets nothing; a later key replaces in place
        if key == "__proto__" {
            return Ok(());
        }
        match props.0.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => props.0.push((key, value)),
        }
        Ok(())
    }

    pub fn finish(mut self, front_title: Option<String>) -> Document {
        let in_text = self.title.as_deref().map(|w| {
            let t = js_trim(w);
            if quoted(t) { t[1..t.len() - 1].to_string() } else { w.to_string() }
        });
        match in_text {
            Some(t) if !t.is_empty() => {
                self.doc.title_markdown = is_markdown_string(js_trim(self.title.as_deref().unwrap()));
                self.doc.title = Some(t);
            }
            _ => {
                if let Some(f) = front_title.filter(|f| !f.is_empty()) {
                    self.doc.title = Some(f);
                }
            }
        }
        self.doc
    }
}
