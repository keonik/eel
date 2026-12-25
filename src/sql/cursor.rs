use super::{DEFAULT_SCHEMAS, Name};
use super::lex::{Kind, Tok};

pub struct Cursor<'t, 'a> {
    pub toks: &'t [Tok<'a>],
    pub i: usize,
}

impl<'t, 'a> Cursor<'t, 'a> {
    pub fn new(toks: &'t [Tok<'a>]) -> Self {
        Cursor { toks, i: 0 }
    }

    pub fn peek(&self) -> Option<Tok<'a>> {
        self.toks.get(self.i).copied()
    }

    pub fn peek_is(&self, ahead: usize, word: &str) -> bool {
        self.toks.get(self.i + ahead).is_some_and(|t| t.is(word))
    }

    pub fn done(&self) -> bool {
        self.i >= self.toks.len()
    }

    pub fn eat(&mut self, words: &[&str]) -> bool {
        let all = words.iter().enumerate().all(|(n, w)| self.peek_is(n, w));
        if all {
            self.i += words.len();
        }
        all
    }

    pub fn ident(&mut self) -> Option<String> {
        let t = self.peek().filter(|t| matches!(t.kind, Kind::Word | Kind::Quoted | Kind::Str))?;
        self.i += 1;
        Some(t.unquoted())
    }

    pub fn name(&mut self) -> Option<Name> {
        let mut parts = vec![self.ident()?];
        while self.eat(&["."]) {
            parts.push(self.ident()?);
        }
        let name = parts.pop()?;
        Some(Name { schema: parts.pop().unwrap_or_default(), name })
    }

    pub fn group(&mut self) -> Option<&'t [Tok<'a>]> {
        if !self.peek_is(0, "(") {
            return None;
        }
        let (start, mut depth) = (self.i + 1, 0);
        while let Some(t) = self.peek() {
            self.i += 1;
            if t.is("(") {
                depth += 1;
            } else if t.is(")") {
                depth -= 1;
                if depth == 0 {
                    return Some(&self.toks[start..self.i - 1]);
                }
            }
        }
        None
    }

    pub fn skip_one(&mut self) {
        if self.group().is_none() {
            self.i += 1;
        }
    }

    pub fn column_list(&mut self) -> Vec<String> {
        while !self.done() && !self.peek_is(0, "(") {
            self.i += 1;
        }
        let Some(inner) = self.group() else { return vec![] };
        split_commas(inner).filter_map(|part| Cursor::new(part).ident()).collect()
    }
}

pub fn split_commas<'t, 'a>(toks: &'t [Tok<'a>]) -> impl Iterator<Item = &'t [Tok<'a>]> {
    let mut depth = 0i32;
    toks.split(move |t| {
        if t.is("(") {
            depth += 1;
        } else if t.is(")") {
            depth -= 1;
        }
        depth == 0 && t.is(",")
    })
    .filter(|part| !part.is_empty())
}

pub fn plain_columns(toks: &[Tok]) -> Option<Vec<String>> {
    split_commas(toks)
        .map(|part| {
            let expression = part.get(1).is_some_and(|t| t.is("(")) && part.get(2).is_none_or(|t| t.kind != Kind::Num);
            Cursor::new(part).ident().filter(|_| !expression)
        })
        .collect()
}

pub fn ends_type(c: &Cursor) -> bool {
    const WORDS: [&str; 17] = ["not", "null", "default", "primary", "unique", "references", "check", "constraint", "collate", "generated", "as", "auto_increment", "autoincrement", "comment", "key", "on", "charset"];
    WORDS.iter().any(|w| c.peek_is(0, w)) || (c.peek_is(0, "character") && c.peek_is(1, "set"))
}

pub fn type_text(toks: &[Tok]) -> String {
    let mut out = String::new();
    let mut glue = true;
    for (i, t) in toks.iter().enumerate() {
        let default_schema = DEFAULT_SCHEMAS.iter().any(|s| t.unquoted().eq_ignore_ascii_case(s));
        if default_schema && toks.get(i + 1).is_some_and(|n| n.is(".")) || t.is(".") && out.is_empty() {
            continue;
        }
        let tight = ["(", ")", "[", "]", ",", "."].iter().any(|p| t.is(p));
        if !glue && !tight {
            out.push(' ');
        }
        if t.kind == Kind::Quoted {
            out.push_str(&t.unquoted());
        } else {
            out.push_str(t.text);
        }
        glue = ["(", "[", ".", ","].iter().any(|p| t.is(p));
    }
    out
}

pub fn strings(toks: &[Tok]) -> Vec<String> {
    toks.iter().filter(|t| t.kind == Kind::Str).map(Tok::unquoted).collect()
}

pub fn is_index(c: &Cursor) -> bool {
    if c.peek_is(0, "check") || c.peek_is(0, "like") || c.peek_is(0, "exclude") && (c.peek_is(1, "using") || c.peek_is(1, "(")) {
        return true;
    }
    if !["key", "index", "fulltext", "spatial", "period"].iter().any(|w| c.peek_is(0, w)) {
        return false;
    }
    let mut rest = &c.toks[c.i + 1..];
    if rest.first().is_some_and(|t| t.is("key") || t.is("index")) {
        rest = &rest[1..];
    }
    let Some(open) = rest.iter().take(4).position(|t| t.is("(")) else { return false };
    if open > 1 && !rest[open - 2].is("using") {
        return false;
    }
    rest.get(open + 1).is_some_and(|t| matches!(t.kind, Kind::Word | Kind::Quoted | Kind::Punct))
}
