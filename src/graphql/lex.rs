#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    Punct(&'static str),
    Name(String),
    Int(String),
    Float(String),
    Str(String, bool),
    Eof,
}

impl Token {
    pub(super) fn describe(&self) -> String {
        match self {
            Token::Punct(p) => format!("`{p}`"),
            Token::Name(n) => format!("`{}`", n.chars().take(30).collect::<String>()),
            Token::Int(n) | Token::Float(n) => format!("number `{n}`"),
            Token::Str(..) => "a string".into(),
            Token::Eof => "the end of the document".into(),
        }
    }
}

struct Lexer<'a> {
    chars: &'a [char],
    at: usize,
    line: usize,
}

type Lexed<T> = Result<T, String>;

fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn dedent(lines: &[String]) -> String {
    let indent = |l: &str| l.len() - l.trim_start_matches([' ', '\t']).len();
    let (mut common, mut first, mut last) = (usize::MAX, None, None);
    for (i, line) in lines.iter().enumerate() {
        let spaces = indent(line);
        if spaces == line.len() {
            continue;
        }
        first.get_or_insert(i);
        last = Some(i);
        if i != 0 {
            common = common.min(spaces);
        }
    }
    let (Some(first), Some(last)) = (first, last) else { return String::new() };
    lines[first..=last]
        .iter()
        .enumerate()
        .map(|(i, l)| if i + first == 0 { l.as_str() } else { l.get(common.min(l.len())..).unwrap_or_default() })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Lexer<'_> {
    fn peek(&self, ahead: usize) -> char {
        self.chars.get(self.at + ahead).copied().unwrap_or('\0')
    }

    fn fail<T>(&self, why: &str) -> Lexed<T> {
        Err(format!("line {}: {why}", self.line))
    }

    fn newline(&mut self) {
        if self.peek(0) == '\r' && self.peek(1) == '\n' {
            self.at += 1;
        }
        self.at += 1;
        self.line += 1;
    }

    fn next(&mut self) -> Lexed<Token> {
        loop {
            if self.at >= self.chars.len() {
                return Ok(Token::Eof);
            }
            match self.peek(0) {
                '\u{feff}' | '\t' | ' ' | ',' => self.at += 1,
                '\n' | '\r' => self.newline(),
                '#' => {
                    while self.at < self.chars.len() && !matches!(self.peek(0), '\n' | '\r') {
                        self.at += 1;
                    }
                }
                _ => break,
            }
        }
        let c = self.peek(0);
        let punct = match c {
            '!' => "!",
            '$' => "$",
            '&' => "&",
            '(' => "(",
            ')' => ")",
            ':' => ":",
            '=' => "=",
            '@' => "@",
            '[' => "[",
            ']' => "]",
            '{' => "{",
            '|' => "|",
            '}' => "}",
            '.' if self.peek(1) == '.' && self.peek(2) == '.' => "...",
            _ => "",
        };
        if !punct.is_empty() {
            self.at += punct.len();
            return Ok(Token::Punct(punct));
        }
        if c == '"' {
            return if self.peek(1) == '"' && self.peek(2) == '"' { self.block_string() } else { self.string() };
        }
        if c.is_ascii_digit() || c == '-' {
            return self.number();
        }
        if is_name_start(c) {
            let start = self.at;
            while is_name_start(self.peek(0)) || self.peek(0).is_ascii_digit() {
                self.at += 1;
            }
            return Ok(Token::Name(self.chars[start..self.at].iter().collect()));
        }
        self.fail(&format!("unexpected character `{}`", c.escape_default()))
    }

    fn digits(&mut self) -> Lexed<()> {
        if !self.peek(0).is_ascii_digit() {
            return self.fail("invalid number, expected a digit");
        }
        while self.peek(0).is_ascii_digit() {
            self.at += 1;
        }
        Ok(())
    }

    fn number(&mut self) -> Lexed<Token> {
        let start = self.at;
        let mut float = false;
        if self.peek(0) == '-' {
            self.at += 1;
        }
        if self.peek(0) == '0' {
            self.at += 1;
            if self.peek(0).is_ascii_digit() {
                return self.fail("invalid number, unexpected digit after 0");
            }
        } else {
            self.digits()?;
        }
        if self.peek(0) == '.' {
            float = true;
            self.at += 1;
            self.digits()?;
        }
        if matches!(self.peek(0), 'e' | 'E') {
            float = true;
            self.at += 1;
            if matches!(self.peek(0), '+' | '-') {
                self.at += 1;
            }
            self.digits()?;
        }
        if self.peek(0) == '.' || is_name_start(self.peek(0)) {
            return self.fail("invalid number, expected a digit");
        }
        let text = self.chars[start..self.at].iter().collect();
        Ok(if float { Token::Float(text) } else { Token::Int(text) })
    }

    fn hex(&self, ahead: usize) -> Option<u32> {
        self.peek(ahead).to_digit(16)
    }

    fn hex4(&self, ahead: usize) -> Option<u32> {
        (0..4).try_fold(0, |value, i| Some(value << 4 | self.hex(ahead + i)?))
    }

    fn unicode_escape(&mut self) -> Lexed<char> {
        if self.peek(2) == '{' {
            let mut point: u32 = 0;
            for size in 3..12 {
                if self.peek(size) == '}' {
                    let Some(c) = char::from_u32(point).filter(|_| size > 3) else { break };
                    self.at += size + 1;
                    return Ok(c);
                }
                let Some(digit) = self.hex(size) else { break };
                point = point << 4 | digit;
                if point > i32::MAX as u32 {
                    break;
                }
            }
        } else if let Some(code) = self.hex4(2) {
            if let Some(c) = char::from_u32(code) {
                self.at += 6;
                return Ok(c);
            }
            if (0xd800..0xdc00).contains(&code) && self.peek(6) == '\\' && self.peek(7) == 'u' {
                if let Some(low) = self.hex4(8).filter(|low| (0xdc00..0xe000).contains(low)) {
                    if let Some(c) = char::from_u32(0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00)) {
                        self.at += 12;
                        return Ok(c);
                    }
                }
            }
        }
        self.fail("invalid Unicode escape sequence")
    }

    fn string(&mut self) -> Lexed<Token> {
        self.at += 1;
        let mut value = String::new();
        while self.at < self.chars.len() {
            match self.peek(0) {
                '"' => {
                    self.at += 1;
                    return Ok(Token::Str(value, false));
                }
                '\\' => {
                    let escaped = match self.peek(1) {
                        'u' => {
                            value.push(self.unicode_escape()?);
                            continue;
                        }
                        '"' => '"',
                        '\\' => '\\',
                        '/' => '/',
                        'b' => '\u{8}',
                        'f' => '\u{c}',
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        _ => return self.fail("invalid character escape sequence"),
                    };
                    value.push(escaped);
                    self.at += 2;
                }
                '\n' | '\r' => break,
                c => {
                    value.push(c);
                    self.at += 1;
                }
            }
        }
        self.fail("unterminated string")
    }

    fn block_string(&mut self) -> Lexed<Token> {
        self.at += 3;
        let mut lines = vec![String::new()];
        while self.at < self.chars.len() {
            let c = self.peek(0);
            if c == '"' && self.peek(1) == '"' && self.peek(2) == '"' {
                self.at += 3;
                return Ok(Token::Str(dedent(&lines), true));
            }
            if c == '\\' && self.peek(1) == '"' && self.peek(2) == '"' && self.peek(3) == '"' {
                lines.last_mut().into_iter().for_each(|l| l.push_str("\"\"\""));
                self.at += 4;
            } else if c == '\n' || c == '\r' {
                self.newline();
                lines.push(String::new());
            } else {
                lines.last_mut().into_iter().for_each(|l| l.push(c));
                self.at += 1;
            }
        }
        self.fail("unterminated string")
    }
}

pub(super) fn lex(src: &str) -> Lexed<Vec<(Token, usize)>> {
    let chars: Vec<char> = src.chars().collect();
    let mut lexer = Lexer { chars: &chars, at: 0, line: 1 };
    let mut tokens = Vec::new();
    loop {
        let token = lexer.next()?;
        let done = token == Token::Eof;
        tokens.push((token, lexer.line));
        if done {
            return Ok(tokens);
        }
    }
}
