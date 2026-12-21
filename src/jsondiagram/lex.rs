//! The JSON diagram lexer: the token rules of Mermaid 13's `diagram-json` lexer, in its two modes.
//! Outside the JSON value a line break is a token, blanks are skipped, and a `%%` comment or a
//! `%%{...}%%` directive is trivia. Inside `{...}` or `[...]` all white space is skipped and a `%%`
//! is no token: JSON has no comments. It lexes the source as written. The lexer is loose where
//! the parser is exact: a string runs to its closing quote or the end of its line, a number is a
//! run of number characters and a name a run of letters.

use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum K {
    Header,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Colon,
    Comma,
    String,
    Number,
    True,
    False,
    Null,
    Direction,
    DirectionValue,
    ClassDef,
    Class,
    Style,
    ClassNames,
    Paths,
    Path,
    ClassName,
    Styles,
    FoldPath,
    FoldData,
    AccTitle,
    AccDescr,
    Newline,
    /// text no rule matched
    Error,
    Eof,
}

#[derive(Clone, Copy, Debug)]
pub struct Tok {
    pub k: K,
    pub s: usize,
    pub e: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    ClassDef,
    Class,
    Style,
    Styles,
    ClassName,
    Fold,
    FoldEnd,
}

pub(crate) fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

fn is_json_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

pub(crate) fn is_number_char(c: u8) -> bool {
    c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.' | b'E' | b'e')
}

pub(crate) fn is_gap(c: u8) -> bool {
    is_blank(c) || c == b'\n' || c == b'\r'
}

pub fn is_word_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_'
}

fn is_path_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$' | b'.' | b'[' | b']')
}

pub(crate) fn line_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i] != b'\n' && b[i] != b'\r' {
        i += 1;
    }
    i
}

pub(crate) fn newline_at(b: &[u8], i: usize) -> usize {
    match b.get(i) {
        Some(b'\n') => 1,
        Some(b'\r') => 1 + usize::from(b.get(i + 1) == Some(&b'\n')),
        _ => 0,
    }
}

pub(crate) fn char_len(s: &str, i: usize) -> usize {
    s[i..].chars().next().map_or(1, |c| c.len_utf8())
}

/// the end of the double-quoted string that opens at `i`: after its closing quote, or the line end
pub(crate) fn quoted_string_end(b: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\n' | b'\r' => return j,
            b'"' => return j + 1,
            b'\\' => {
                if matches!(b.get(j + 1), Some(b'\n' | b'\r')) {
                    return j + 1;
                }
                j += 2;
            }
            _ => j += 1,
        }
    }
    b.len()
}

/// where the path at `i` ends when `@{` follows it right away; None when no fold starts at `i`
pub(crate) fn fold_path_end(b: &[u8], i: usize) -> Option<usize> {
    let mut j = i;
    while j < b.len() {
        if b[j] == b'"' {
            j = quoted_string_end(b, j);
        } else if is_path_char(b[j]) {
            j += 1;
        } else {
            break;
        }
    }
    (j > i && b.get(j) == Some(&b'@') && b.get(j + 1) == Some(&b'{')).then_some(j)
}

/// where a `%%` comment starts on the line of `i`, from `i`; or the end of the line
pub(crate) fn comment_or_line_end(b: &[u8], i: usize) -> usize {
    let stop = line_end(b, i);
    let index_before = |c: u8, from: usize| b[from.min(stop)..stop].iter().position(|&x| x == c).map_or(stop, |p| from.min(stop) + p);
    let mut j = index_before(b'%', i);
    while j < stop && b.get(j + 1) != Some(&b'%') {
        j = index_before(b'%', j + 1);
    }
    j
}

pub(crate) fn styles_end(b: &[u8], i: usize) -> usize {
    let mut end = comment_or_line_end(b, i);
    while end > i && is_blank(b[end - 1]) {
        end -= 1;
    }
    end
}

pub(crate) fn word_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && !is_gap(b[i]) {
        i += 1;
    }
    i
}

/// the end of the path at `i`: the next blank or line break outside a quoted key
pub(crate) fn path_end(b: &[u8], i: usize) -> usize {
    let mut j = i;
    while j < b.len() {
        if is_gap(b[j]) {
            break;
        }
        j = if b[j] == b'"' { quoted_string_end(b, j) } else { j + 1 };
    }
    j
}

/// where the `accTitle` or `accDescr` whose keyword ends at `i` ends: `: ...` runs to a `%%`
/// comment or the end of the line, `accDescr { ... }` to its `}`, or the end of the text when it
/// is not closed. None when neither form follows the keyword.
pub(crate) fn accessibility_end(b: &[u8], i: usize, descr: bool) -> Option<usize> {
    let mut j = i;
    while j < b.len() && is_blank(b[j]) {
        j += 1;
    }
    match b.get(j) {
        Some(b':') => Some(comment_or_line_end(b, j + 1)),
        Some(b'{') if descr => Some(b[j..].iter().position(|&c| c == b'}').map_or(b.len(), |p| j + p + 1)),
        _ => None,
    }
}

struct Lexer<'a> {
    src: &'a str,
    b: &'a [u8],
    out: Vec<Tok>,
    depth: usize,
    mode: Option<Mode>,
    directives: &'a HashMap<usize, usize>,
}

impl<'a> Lexer<'a> {
    fn push(&mut self, k: K, s: usize, e: usize) -> usize {
        self.out.push(Tok { k, s, e });
        e
    }

    /// read the token at `i`; the end of what was read
    fn scan(&mut self, i: usize) -> usize {
        let c = self.b[i];
        if self.mode.is_some() {
            return self.statement_token(i, c);
        }
        let inside = self.depth > 0;
        let space = |c: u8| if inside { is_json_space(c) } else { is_blank(c) };
        if space(c) {
            let mut j = i;
            while j < self.b.len() && space(self.b[j]) {
                j += 1;
            }
            return j;
        }
        if inside {
            return self.value(i, c);
        }
        if let Some(e) = self.outside(i, c) {
            return e;
        }
        if let Some(e) = fold_path_end(self.b, i) {
            self.mode = Some(Mode::Fold);
            return self.push(K::FoldPath, i, e);
        }
        self.value(i, c)
    }

    fn statement_token(&mut self, i: usize, c: u8) -> usize {
        let b = self.b;
        let nl = newline_at(b, i);
        if nl > 0 {
            self.mode = None;
            return self.push(K::Newline, i, i + nl);
        }
        if is_blank(c) {
            let mut j = i;
            while j < b.len() && is_blank(b[j]) {
                j += 1;
            }
            return j;
        }
        // a `%%` after a blank ends the statement: the rest of the line is a comment
        if c == b'%' && b.get(i + 1) == Some(&b'%') {
            return line_end(b, i);
        }
        let mode = self.mode.unwrap();
        match mode {
            Mode::Fold | Mode::FoldEnd => {
                if mode == Mode::FoldEnd {
                    return self.push(K::Error, i, word_end(b, i));
                }
                self.mode = Some(Mode::FoldEnd);
                let stop = line_end(b, i);
                let close = b[i..stop].iter().position(|&x| x == b'}').map(|p| i + p);
                let e = close.map_or(stop, |p| p + 1);
                self.push(K::FoldData, i, e)
            }
            Mode::Styles => {
                let e = styles_end(b, i);
                self.push(K::Styles, i, e)
            }
            Mode::ClassDef => {
                self.mode = Some(Mode::Styles);
                self.push(K::ClassNames, i, word_end(b, i))
            }
            Mode::Class => {
                self.mode = Some(Mode::ClassName);
                self.push(K::Paths, i, path_end(b, i))
            }
            Mode::Style => {
                self.mode = Some(Mode::Styles);
                self.push(K::Path, i, path_end(b, i))
            }
            Mode::ClassName => {
                self.mode = None;
                self.push(K::ClassName, i, word_end(b, i))
            }
        }
    }

    /// a token only the text outside the JSON value has: a line break, a comment, a directive
    fn outside(&mut self, i: usize, c: u8) -> Option<usize> {
        let b = self.b;
        let nl = newline_at(b, i);
        if nl > 0 {
            return Some(self.push(K::Newline, i, i + nl));
        }
        if c != b'%' || b.get(i + 1) != Some(&b'%') {
            return None;
        }
        // directive or comment: trivia, no token
        Some(match self.directives.get(&i) {
            Some(&e) => e,
            None => line_end(b, i),
        })
    }

    fn value(&mut self, i: usize, c: u8) -> usize {
        let b = self.b;
        match c {
            b'"' => self.push(K::String, i, quoted_string_end(b, i)),
            b'{' | b'[' | b'}' | b']' | b':' | b',' => {
                let k = match c {
                    b'{' => K::LBrace,
                    b'}' => K::RBrace,
                    b'[' => K::LBracket,
                    b']' => K::RBracket,
                    b':' => K::Colon,
                    _ => K::Comma,
                };
                if k == K::LBrace || k == K::LBracket {
                    self.depth += 1;
                } else if (k == K::RBrace || k == K::RBracket) && self.depth > 0 {
                    self.depth -= 1;
                }
                self.push(k, i, i + 1)
            }
            c if c.is_ascii_digit() || c == b'-' => {
                let mut j = i;
                while j < b.len() && is_number_char(b[j]) {
                    j += 1;
                }
                self.push(K::Number, i, j)
            }
            c if c.is_ascii_alphabetic() => self.word(i),
            _ => {
                let e = i + char_len(self.src, i);
                self.push(K::Error, i, e)
            }
        }
    }

    fn word(&mut self, i: usize) -> usize {
        let b = self.b;
        let mut end = i;
        while end < b.len() && is_word_char(b[end]) {
            end += 1;
        }
        let k = match &self.src[i..end] {
            "json" | "json-beta" => K::Header,
            "true" => K::True,
            "false" => K::False,
            "null" => K::Null,
            "direction" => K::Direction,
            "TB" | "TD" | "BT" | "LR" | "RL" => K::DirectionValue,
            "classDef" => K::ClassDef,
            "class" => K::Class,
            "style" => K::Style,
            "accTitle" => K::AccTitle,
            "accDescr" => K::AccDescr,
            _ => return self.push(K::Error, i, end),
        };
        // inside the JSON value only `true`, `false` and `null` are words
        if self.depth > 0 && !matches!(k, K::True | K::False | K::Null) {
            return self.push(K::Error, i, end);
        }
        if k == K::AccTitle || k == K::AccDescr {
            return match accessibility_end(b, end, k == K::AccDescr) {
                Some(e) => self.push(k, i, e),
                None => self.push(K::Error, i, end),
            };
        }
        self.push(k, i, end);
        self.mode = match k {
            K::ClassDef => Some(Mode::ClassDef),
            K::Class => Some(Mode::Class),
            K::Style => Some(Mode::Style),
            _ => None,
        };
        end
    }
}

/// the tokens of `src[from..]`; `directives` maps the start of each `%%{...}%%` to its end. The
/// last token is `Eof`.
pub fn lex(src: &str, from: usize, directives: &HashMap<usize, usize>) -> Vec<Tok> {
    let mut l = Lexer { src, b: src.as_bytes(), out: Vec::with_capacity((src.len() - from) / 4 + 8), depth: 0, mode: None, directives };
    let mut i = from;
    while i < src.len() {
        let e = l.scan(i);
        debug_assert!(e > i);
        i = e.max(i + 1);
    }
    l.out.push(Tok { k: K::Eof, s: src.len(), e: src.len() });
    l.out
}

// strings and numbers as RFC 8259 defines them

/// the text of the string token `image` (quotes included), escapes decoded, or None for a string
/// RFC 8259 does not allow
pub fn read_string(image: &str) -> Result<String, ()> {
    let b = image.as_bytes();
    let last = b.len().wrapping_sub(1);
    let mut units: Vec<u16> = Vec::new();
    let mut j = 1;
    let mut plain = true;
    while j < b.len() {
        let c = b[j];
        if c == b'"' && j == last {
            if plain {
                return Ok(image[1..j].to_string());
            }
            return Ok(String::from_utf16_lossy(&units));
        }
        if c < 0x20 {
            return Err(());
        }
        if c != b'\\' {
            if !plain {
                // copy one char as UTF-16
                let ch = image[j..].chars().next().ok_or(())?;
                let mut buf = [0u16; 2];
                units.extend_from_slice(ch.encode_utf16(&mut buf));
                j += ch.len_utf8();
            } else {
                j += 1;
            }
            continue;
        }
        if plain {
            units.extend(image[1..j].encode_utf16());
            plain = false;
        }
        let e = b.get(j + 1).copied().ok_or(())?;
        let ch = match e {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let hex = image.get(j + 2..j + 6).ok_or(())?;
                if !hex.bytes().all(|x| x.is_ascii_hexdigit()) {
                    return Err(());
                }
                units.push(u16::from_str_radix(hex, 16).map_err(|_| ())?);
                j += 6;
                continue;
            }
            _ => return Err(()),
        };
        units.push(ch as u16);
        j += 2;
    }
    Err(())
}

/// a number of RFC 8259: no leading zeros, digits on both sides of a point, no `+` in front
pub fn number_ok(t: &str) -> bool {
    let b = t.as_bytes();
    let mut i = 0;
    if b.get(i) == Some(&b'-') {
        i += 1;
    }
    match b.get(i) {
        Some(b'0') => i += 1,
        Some(c) if (b'1'..=b'9').contains(c) => {
            while b.get(i).is_some_and(|c| c.is_ascii_digit()) {
                i += 1;
            }
        }
        _ => return false,
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
        let s = i;
        while b.get(i).is_some_and(|c| c.is_ascii_digit()) {
            i += 1;
        }
        if i == s {
            return false;
        }
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let s = i;
        while b.get(i).is_some_and(|c| c.is_ascii_digit()) {
            i += 1;
        }
        if i == s {
            return false;
        }
    }
    i == b.len()
}
