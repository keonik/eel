#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Ident,
    Quoted,
    Str,
    Func,
    Color,
    Num,
    Op,
    Comma,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Semicolon,
    Colon,
    Wildcard,
    Eof,
}

#[derive(Clone, Debug)]
pub(super) struct Token {
    pub kind: Kind,
    pub text: String,
    pub line: usize,
    pub space_after: bool,
    pub newline_after: bool,
}

struct Lexer<'a> {
    src: &'a [char],
    at: usize,
    line: usize,
    tokens: Vec<Token>,
}

fn is_word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || ('\u{300}'..='\u{36F}').contains(&c)
}

fn is_word(c: char) -> bool {
    is_word_start(c) || c.is_ascii_digit()
}

const OPERATORS: [&str; 29] = [
    "?<>?", "?<>", "?<?", "?>?", "?-?", "<>?", "<=", "<>", "<?", "<-", ">=", ">?", "->", "-?", "?-", "?<", "?>", "==", "!=", "<", ">", "-", "?", "=", "!", "+", "%", ".", "/",
];

impl Lexer<'_> {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.src.get(self.at + ahead).copied()
    }

    fn starts(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(i, c)| self.peek(i) == Some(c))
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.at += 1;
        if c == '\n' {
            self.line += 1;
        }
        Some(c)
    }

    fn push(&mut self, kind: Kind, text: String, line: usize) {
        self.tokens.push(Token { kind, text, line, space_after: false, newline_after: false });
    }

    fn error(&self, what: &str) -> String {
        format!("{what} (line {})", self.line)
    }

    fn take_while(&mut self, out: &mut String, keep: impl Fn(char) -> bool) {
        while let Some(c) = self.peek(0).filter(|&c| keep(c)) {
            out.push(c);
            self.at += 1;
        }
    }

    fn quoted(&mut self, kind: Kind, stop: &str, multiline: bool, raw: bool) -> Result<(), String> {
        let line = self.line;
        let mut text = String::new();
        loop {
            if self.starts(stop) {
                self.at += stop.len();
                self.push(kind, text, line);
                return Ok(());
            }
            match self.peek(0) {
                None => return Err(self.error("unterminated string")),
                Some('\n') if !multiline => return Err(self.error("newline inside a string")),
                Some('\\') if !raw => {
                    self.at += 1;
                    self.escape(&mut text)?;
                }
                Some(_) => text.extend(self.bump()),
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Result<(), String> {
        let Some(c) = self.bump() else {
            out.push('\\');
            return Ok(());
        };
        match c {
            '\r' => {
                if self.peek(0) == Some('\n') {
                    self.bump();
                }
            }
            '\n' => {}
            't' => out.push('\t'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            '0' => out.push('\0'),
            'b' => out.push('\u{8}'),
            'v' => out.push('\u{b}'),
            'f' => out.push('\u{c}'),
            ' ' => out.push_str("\\ "),
            'u' => {
                let mut hex = String::new();
                for _ in 0..4 {
                    match self.peek(0).filter(|&c| is_word(c)) {
                        Some(c) => {
                            hex.push(c);
                            self.at += 1;
                        }
                        None => return Err(self.error("invalid unicode escape")),
                    }
                }
                let code = u32::from_str_radix(&hex, 16).unwrap_or(0);
                out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
            }
            other => out.push(other),
        }
        Ok(())
    }

    fn number_or_word(&mut self) -> Result<(), String> {
        let (line, start) = (self.line, self.at - 1);
        let mut dots = 0;
        let is_number = loop {
            let Some(c) = self.peek(0) else { break true };
            let dot = c == '.';
            dots += usize::from(dot);
            if dots > 1 {
                break false;
            }
            if c == 'e' || c == 'E' {
                let signed = matches!(self.peek(1), Some('+' | '-'));
                if !self.peek(if signed { 2 } else { 1 }).is_some_and(|c| c.is_ascii_digit()) {
                    break false;
                }
                self.at += if signed { 2 } else { 1 };
                while self.peek(0).is_some_and(|c| c.is_ascii_digit()) {
                    self.at += 1;
                }
                break !self.peek(0).is_some_and(is_word);
            }
            if !dot && !is_word(c) {
                break true;
            }
            if !dot && !c.is_ascii_digit() {
                break false;
            }
            self.at += 1;
        };
        if !is_number {
            if dots > 0 {
                return Err(self.error("invalid number"));
            }
            while self.peek(0).is_some_and(is_word) {
                self.at += 1;
            }
        }
        let text = self.src[start..self.at].iter().collect();
        self.push(if is_number { Kind::Num } else { Kind::Ident }, text, line);
        Ok(())
    }

    fn trivia(&mut self, newline: bool) {
        let Some(last) = self.tokens.last_mut() else { return };
        if newline {
            last.newline_after = true;
        } else if !last.newline_after {
            last.space_after = true;
        }
    }

    fn skip_front_matter(&mut self) {
        if !(self.starts("---\n") || self.starts("---\r")) {
            return;
        }
        let Some(closing) = (3..self.src.len()).find(|&i| self.src[i..].starts_with(&['\n', '-', '-', '-'])) else { return };
        let end = (closing + 1..self.src.len()).find(|&i| self.src[i] == '\n').unwrap_or(self.src.len());
        while self.at < end {
            self.bump();
        }
    }

    fn run(&mut self) -> Result<(), String> {
        self.skip_front_matter();
        while let Some(c) = self.peek(0) {
            let line = self.line;
            let punct = match c {
                ',' => Some(Kind::Comma),
                '(' => Some(Kind::LParen),
                ')' => Some(Kind::RParen),
                '[' => Some(Kind::LBracket),
                ']' => Some(Kind::RBracket),
                '{' => Some(Kind::LBrace),
                '}' => Some(Kind::RBrace),
                ';' => Some(Kind::Semicolon),
                ':' => Some(Kind::Colon),
                '*' => Some(Kind::Wildcard),
                _ => None,
            };
            if let Some(kind) = punct {
                self.at += 1;
                self.push(kind, c.to_string(), line);
                continue;
            }
            if self.starts("//") {
                while self.peek(0).is_some_and(|c| c != '\n') {
                    self.at += 1;
                }
                continue;
            }
            if self.starts("/*") {
                self.at += 2;
                while !self.starts("*/") {
                    self.bump().ok_or_else(|| self.error("unterminated comment"))?;
                }
                self.at += 2;
                continue;
            }
            if let Some(op) = OPERATORS.iter().find(|op| self.starts(op)) {
                self.at += op.len();
                self.push(Kind::Op, op.to_string(), line);
                continue;
            }
            self.bump();
            match c {
                ' ' | '\t' => self.trivia(false),
                '\n' => self.trivia(true),
                '\r' => {}
                '\'' if self.starts("''") => {
                    self.at += 2;
                    self.quoted(Kind::Str, "'''", true, false)?;
                }
                '\'' => self.quoted(Kind::Str, "'", false, false)?,
                '"' => self.quoted(Kind::Quoted, "\"", false, false)?,
                '`' => self.quoted(Kind::Func, "`", true, true)?,
                '#' => {
                    let mut text = String::from("#");
                    self.take_while(&mut text, is_word);
                    self.push(Kind::Color, text, line);
                }
                '&' | '|' | '~' => self.push(Kind::Op, c.to_string(), line),
                c if c.is_ascii_digit() => self.number_or_word()?,
                c if is_word_start(c) => {
                    let mut text = c.to_string();
                    self.take_while(&mut text, is_word);
                    self.push(Kind::Ident, text, line);
                }
                other => return Err(self.error(&format!("unexpected character `{other}`"))),
            }
        }
        self.push(Kind::Eof, String::new(), self.line);
        Ok(())
    }
}

pub(super) fn lex(src: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut lexer = Lexer { src: &chars, at: 0, line: 1, tokens: Vec::new() };
    lexer.run()?;
    Ok(lexer.tokens)
}
