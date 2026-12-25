#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Word,
    Quoted,
    Str,
    Num,
    Punct,
}

#[derive(Clone, Copy, Debug)]
pub struct Tok<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub at: usize,
}

impl Tok<'_> {
    pub fn is(&self, word: &str) -> bool {
        matches!(self.kind, Kind::Word | Kind::Punct) && self.text.eq_ignore_ascii_case(word)
    }

    pub fn unquoted(&self) -> String {
        if !matches!(self.kind, Kind::Quoted | Kind::Str) {
            return self.text.to_string();
        }
        let close = match self.text.as_bytes()[0] {
            b'[' => "]",
            b'`' => "`",
            b'"' => "\"",
            b'\'' => "'",
            _ => return self.text.to_string(),
        };
        let inner = &self.text[1..self.text.len() - 1];
        inner.replace(&close.repeat(2), close)
    }
}

pub fn looks_like_mysql(src: &str) -> bool {
    !src.contains("PostgreSQL database dump")
        && ["/*!", "CREATE TABLE `", "INSERT INTO `", ") ENGINE=", "MySQL dump", "MariaDB dump"].iter().any(|m| src.contains(m))
}

pub fn line_of(src: &str, at: usize) -> usize {
    src.as_bytes()[..at.min(src.len())].iter().filter(|&&b| b == b'\n').count() + 1
}

pub struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    backslash_escapes: bool,
    delimiter: &'a str,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a str, mysql: bool) -> Self {
        let src = src.strip_prefix('\u{feff}').unwrap_or(src);
        Lexer { src, pos: 0, backslash_escapes: mysql, delimiter: ";" }
    }

    pub fn source(&self) -> &'a str {
        self.src
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn line(&mut self) -> &'a str {
        let rest = self.rest();
        let end = rest.find('\n').map_or(rest.len(), |i| i + 1);
        self.pos += end;
        rest[..end].trim_end()
    }

    fn at_line_start(&self) -> bool {
        self.src[..self.pos].bytes().rev().find(|b| !matches!(b, b' ' | b'\t' | b'\r')).is_none_or(|b| matches!(b, b'\n' | b',' | b';'))
    }

    fn unterminated(&self, what: &str) -> String {
        format!("line {}: unterminated {what}", line_of(self.src, self.pos))
    }

    fn block_comment(&mut self) -> Result<(), String> {
        let b = self.rest().as_bytes();
        let (mut i, mut depth, mut first_close) = (2, 1, None);
        while i + 1 < b.len() {
            if &b[i..i + 2] == b"*/" {
                first_close.get_or_insert(i + 2);
                depth -= 1;
                i += 2;
                if depth == 0 {
                    self.pos += i;
                    return Ok(());
                }
            } else if &b[i..i + 2] == b"/*" && !self.backslash_escapes {
                depth += 1;
                i += 2;
            } else {
                i += 1;
            }
        }
        self.pos += first_close.ok_or_else(|| self.unterminated("/* comment"))?;
        Ok(())
    }

    fn quoted_len(&self, close: u8, escapes: bool) -> Option<usize> {
        let b = self.rest().as_bytes();
        let mut i = 1;
        while i < b.len() {
            if escapes && b[i] == b'\\' {
                i += 2;
            } else if b[i] != close {
                i += 1;
            } else if b.get(i + 1) == Some(&close) {
                i += 2;
            } else {
                return Some(i + 1);
            }
        }
        None
    }

    fn dollar_quoted_len(&self) -> Result<Option<usize>, String> {
        let rest = self.rest();
        let Some(end) = rest[1..].find(|c: char| !(c.is_alphanumeric() || c == '_')) else { return Ok(None) };
        if rest.as_bytes()[end + 1] != b'$' || rest.as_bytes()[1].is_ascii_digit() {
            return Ok(None);
        }
        let tag = &rest[..end + 2];
        let close = rest[tag.len()..].find(tag).ok_or_else(|| self.unterminated("dollar-quoted string"))?;
        Ok(Some(close + 2 * tag.len()))
    }

    fn bracket_starts_a_name(&self) -> bool {
        let subscript = self.src[..self.pos].chars().next_back().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | ')' | ']'));
        !subscript && !matches!(self.rest().as_bytes().get(1), Some(b']' | b'\'' | b'0'..=b'9') | None)
    }

    fn take(&mut self, out: &mut Vec<Tok<'a>>, kind: Kind, len: usize) {
        out.push(Tok { kind, text: &self.src[self.pos..self.pos + len], at: self.pos });
        self.pos += len;
    }

    pub fn statement(&mut self, out: &mut Vec<Tok<'a>>) -> Result<bool, String> {
        out.clear();
        loop {
            let rest = self.rest();
            let Some(c) = rest.chars().next() else { return Ok(!out.is_empty()) };
            if self.delimiter != ";" && rest.starts_with(self.delimiter) {
                self.pos += self.delimiter.len();
                if out.is_empty() {
                    continue;
                }
                return Ok(true);
            }
            if rest.starts_with("--> statement-breakpoint") {
                self.line();
                if !out.is_empty() {
                    return Ok(true);
                }
            } else if c.is_whitespace() {
                self.pos += c.len_utf8();
            } else if (out.is_empty() && c == '\\') || rest.starts_with("--") || (c == '#' && self.at_line_start()) {
                self.line();
            } else if rest.starts_with("/*") {
                self.block_comment()?;
            } else if c == ';' && self.delimiter == ";" {
                self.pos += 1;
                if out.is_empty() {
                    continue;
                }
                if out[0].is("copy") && out.windows(2).any(|w| w[0].is("from") && w[1].is("stdin")) {
                    self.line();
                    while !self.rest().is_empty() && self.line() != "\\." {}
                }
                return Ok(true);
            } else if c == '\'' {
                let escapes = self.backslash_escapes || out.last().is_some_and(|t| t.is("e") && t.at + 1 == self.pos);
                let len = self.quoted_len(b'\'', escapes).ok_or_else(|| self.unterminated("string"))?;
                self.take(out, Kind::Str, len);
            } else if c == '"' || c == '`' || (c == '[' && self.bracket_starts_a_name()) {
                let close = if c == '[' { b']' } else { c as u8 };
                let len = self.quoted_len(close, false).ok_or_else(|| self.unterminated("quoted name"))?;
                self.take(out, Kind::Quoted, len);
            } else if c.is_alphabetic() || c == '_' {
                let len = rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).unwrap_or(rest.len());
                if out.is_empty() && rest[..len].eq_ignore_ascii_case("delimiter") {
                    self.pos += len;
                    self.delimiter = self.line().trim();
                    if self.delimiter.is_empty() {
                        self.delimiter = ";";
                    }
                } else {
                    self.take(out, Kind::Word, len);
                }
            } else if c.is_ascii_digit() {
                let len = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '.')).unwrap_or(rest.len());
                self.take(out, Kind::Num, len);
            } else if rest.starts_with("${") && let Some(end) = rest.find('}') {
                self.take(out, Kind::Word, end + 1);
            } else if c == '$' {
                match self.dollar_quoted_len()? {
                    Some(len) => self.take(out, Kind::Str, len),
                    None => self.take(out, Kind::Punct, 1),
                }
            } else {
                self.take(out, Kind::Punct, if rest.starts_with("::") { 2 } else { c.len_utf8() });
            }
        }
    }
}
