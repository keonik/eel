//! The four railroad lexers: Mermaid 13's (which keep the token rules and their order from the
//! Chevrotain lexers of Mermaid 12), over the prepared text. The first rule that matches wins,
//! except that a longer name beats a keyword and `(*…*)`, `? … ?` and `---` beat `(`, `?` and
//! `-`; text no rule matches becomes one `ERR` token up to the next offset where a rule does.
//! Whitespace, comments, directives and YAML blocks are skipped.

use super::Notation;

pub(crate) const EOF: u8 = 0;
pub(crate) const ERR: u8 = 1;
pub(crate) const HEADER: u8 = 2;
pub(crate) const TITLE: u8 = 3;
pub(crate) const ACC_TITLE: u8 = 4;
pub(crate) const ACC_DESCR: u8 = 5;
pub(crate) const ID: u8 = 6;
pub(crate) const STRING: u8 = 7;
pub(crate) const EQUALS: u8 = 8;
pub(crate) const SEMI: u8 = 9;
pub(crate) const LPAREN: u8 = 10;
pub(crate) const RPAREN: u8 = 11;
pub(crate) const COMMA: u8 = 12;
pub(crate) const KW_NONTERMINAL: u8 = 13;
pub(crate) const KW_ZERO_OR_MORE: u8 = 14;
pub(crate) const KW_ONE_OR_MORE: u8 = 15;
pub(crate) const KW_SEQUENCE: u8 = 16;
pub(crate) const KW_OPTIONAL: u8 = 17;
pub(crate) const KW_TERMINAL: u8 = 18;
pub(crate) const KW_SPECIAL: u8 = 19;
pub(crate) const KW_CHOICE: u8 = 20;
pub(crate) const DEFINE: u8 = 21;
pub(crate) const PIPE: u8 = 22;
pub(crate) const LBRACKET: u8 = 23;
pub(crate) const RBRACKET: u8 = 24;
pub(crate) const LBRACE: u8 = 25;
pub(crate) const RBRACE: u8 = 26;
pub(crate) const QUESTION: u8 = 27;
pub(crate) const STAR: u8 = 28;
pub(crate) const PLUS: u8 = 29;
pub(crate) const MINUS: u8 = 30;
pub(crate) const SPECIAL: u8 = 31;
pub(crate) const SLASH: u8 = 32;
pub(crate) const NUMVAL: u8 = 33;
pub(crate) const REPEAT: u8 = 34;
pub(crate) const EXACT_REPEAT: u8 = 35;
pub(crate) const ARROW: u8 = 36;
pub(crate) const AMP: u8 = 37;
pub(crate) const BANG: u8 = 38;
pub(crate) const DOT: u8 = 39;
/// the rule matched and writes no token
const SKIP: u8 = 255;
const NONE: usize = usize::MAX;
const UNSET: usize = usize::MAX - 1;

#[derive(Clone, Copy)]
pub(crate) struct Tok {
    pub kind: u8,
    pub s: u32,
    pub e: u32,
}

const KEYWORDS: [(&str, u8); 8] = [
    ("nonterminal", KW_NONTERMINAL),
    ("zeroOrMore", KW_ZERO_OR_MORE),
    ("oneOrMore", KW_ONE_OR_MORE),
    ("sequence", KW_SEQUENCE),
    ("optional", KW_OPTIONAL),
    ("terminal", KW_TERMINAL),
    ("special", KW_SPECIAL),
    ("choice", KW_CHOICE),
];

/// JS `\s`
pub(crate) fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_id_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_id_part(b: u8) -> bool {
    is_word(b) || b == b'-'
}

fn is_white(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

fn is_blank(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

fn is_break(b: u8) -> bool {
    b == b'\n' || b == b'\r'
}

struct Lexer<'a> {
    s: &'a str,
    b: &'a [u8],
    /// the length of the text without the appended line break
    len: usize,
    n: usize,
    notation: Notation,
    toks: Vec<Tok>,
    kind: u8,
    // memos that keep failed scans linear
    string_fails: [usize; 2],
    comment_fails: [usize; 2],
    yaml_fails: usize,
    directive_fails: usize,
    brace_from: usize,
    brace_at: usize,
}

/// Lex the prepared text (which ends with the appended line break).
pub(crate) fn lex(text: &str, notation: Notation) -> Vec<Tok> {
    let mut lx = Lexer {
        s: text,
        b: text.as_bytes(),
        len: text.len().saturating_sub(1),
        n: text.len(),
        notation,
        toks: Vec::with_capacity(text.len() / 4 + 8),
        kind: SKIP,
        string_fails: [NONE; 2],
        comment_fails: [NONE; 2],
        yaml_fails: NONE,
        directive_fails: NONE,
        brace_from: 0,
        brace_at: UNSET,
    };
    lx.run();
    lx.toks
}

impl Lexer<'_> {
    fn at(&self, p: usize) -> u8 {
        self.b.get(p).copied().unwrap_or(0)
    }

    fn has(&self, p: usize, w: &str) -> bool {
        self.b[p.min(self.n)..].starts_with(w.as_bytes())
    }

    fn is_space_at(&self, p: usize) -> Option<usize> {
        let c = self.s.get(p..)?.chars().next()?;
        is_space(c).then(|| c.len_utf8())
    }

    fn run(&mut self) {
        let mut p = 0;
        // v12 trimmed leading blanks (after removing comment lines) before lexing
        while p < self.len {
            match self.is_space_at(p) {
                Some(l) => p += l,
                None => break,
            }
        }
        let mut error = NONE;
        while p < self.n {
            let end = self.scan(p);
            let Some(end) = end else {
                if error == NONE {
                    error = p;
                }
                p += self.s[p..].chars().next().map_or(1, char::len_utf8);
                continue;
            };
            if error != NONE {
                self.emit(ERR, error, p);
                error = NONE;
            }
            if self.kind != SKIP {
                self.emit(self.kind, p, end);
            }
            p = end;
        }
        if error != NONE {
            // unreachable: the text ends with a line break, which whitespace takes
            self.emit(ERR, error, self.n);
        }
    }

    fn emit(&mut self, kind: u8, s: usize, e: usize) {
        self.toks.push(Tok { kind, s: s as u32, e: e as u32 });
    }

    fn m(&mut self, kind: u8, end: usize) -> Option<usize> {
        self.kind = kind;
        Some(end)
    }

    /// `word(?:(?=%%)|(?!\S))`
    fn header(&mut self, beta: &str, p: usize) -> Option<usize> {
        let word = if self.has(p, beta) {
            beta
        } else {
            beta.strip_suffix("-beta").filter(|bare| self.has(p, bare) && crate::shared::prep::at_diagram_start(self.s, p))?
        };
        let q = p + word.len();
        let ok = q >= self.n || self.is_space_at(q).is_some() || (self.at(q) == b'%' && self.at(q + 1) == b'%');
        if ok { self.m(HEADER, q) } else { None }
    }

    /// `[A-Z_a-z][\w-]*` from `p`
    fn id_end(&self, p: usize) -> usize {
        let mut j = p + 1;
        while j < self.n && is_id_part(self.b[j]) {
            j += 1;
        }
        j
    }

    fn blanks(&self, mut q: usize) -> usize {
        while q < self.n && is_blank(self.b[q]) {
            q += 1;
        }
        q
    }

    fn spaces(&self, mut q: usize) -> usize {
        while q < self.n {
            match self.is_space_at(q) {
                Some(l) => q += l,
                None => break,
            }
        }
        q
    }

    fn line_end(&self, mut q: usize) -> usize {
        while q < self.n && !is_break(self.b[q]) {
            q += 1;
        }
        q
    }

    /// `[^\n\r]*?(?=%%)|[^\n\r]*`
    fn line_tail(&self, mut q: usize) -> usize {
        while q < self.n {
            let c = self.b[q];
            if is_break(c) || (c == b'%' && self.at(q + 1) == b'%') {
                break;
            }
            q += 1;
        }
        q
    }

    /// the first `}` at or after `q`, or NONE; one search serves every start before what it found
    fn brace(&mut self, q: usize) -> usize {
        let at = self.brace_at;
        if at != UNSET && q >= self.brace_from && (at == NONE || q <= at) {
            return at;
        }
        self.brace_from = q;
        self.brace_at = self.b[q.min(self.n)..].iter().position(|&c| c == b'}').map_or(NONE, |x| q + x);
        self.brace_at
    }

    fn newline(&self, q: usize) -> usize {
        match self.at(q) {
            b'\n' => 1,
            b'\r' => {
                if self.at(q + 1) == b'\n' {
                    2
                } else {
                    1
                }
            }
            _ => 0,
        }
    }

    /// `(?:\r?\n|(?!\S))` at `q`
    fn closer(&self, q: usize) -> Option<usize> {
        let nl = self.newline(q);
        if nl > 0 {
            return Some(q + nl);
        }
        (q >= self.n || self.is_space_at(q).is_some()).then_some(q)
    }

    /// ACC_DESCR, ACC_TITLE and TITLE from their keyword at `q`
    fn accessibility(&mut self, q: usize) -> Option<usize> {
        if self.has(q, "accDescr") {
            let r = q + 8;
            let colon = self.blanks(r);
            if self.at(colon) == b':' {
                let e = self.line_tail(colon + 1);
                return self.m(ACC_DESCR, e);
            }
            let b = self.spaces(r);
            if self.at(b) == b'{' {
                let close = self.brace(b + 1);
                if close != NONE {
                    return self.m(ACC_DESCR, close + 1);
                }
            }
        }
        if self.has(q, "accTitle") {
            let r = self.blanks(q + 8);
            if self.at(r) == b':' {
                let e = self.line_tail(r + 1);
                return self.m(ACC_TITLE, e);
            }
        }
        if self.has(q, "title") {
            let r = q + 5;
            let e = if is_blank(self.at(r)) { self.line_tail(r + 1) } else { r };
            return self.m(TITLE, e);
        }
        None
    }

    /// `"(?:[^"\\]|\\.)*"` or the same with `'`
    fn string(&mut self, p: usize, quote: u8) -> Option<usize> {
        let k = (quote == b'\'') as usize;
        if self.string_fails[k] != NONE && p < self.string_fails[k] {
            return None;
        }
        let mut j = p + 1;
        while j < self.n {
            let c = self.b[j];
            if c == quote {
                return self.m(STRING, j + 1);
            }
            if c == b'\\' {
                if j + 1 >= self.n {
                    break;
                }
                // `.` does not match a line terminator
                if is_break(self.b[j + 1]) || self.s[j + 1..].starts_with(['\u{2028}', '\u{2029}']) {
                    break;
                }
                j += 1 + self.s[j + 1..].chars().next().map_or(1, char::len_utf8);
            } else {
                j += 1;
            }
        }
        self.string_fails[k] = j;
        None
    }

    /// `---[\t ]*\r?\n(?:[\S\s]*?\r?\n)?---(?:\r?\n|(?!\S))`
    fn yaml(&mut self, p: usize) -> Option<usize> {
        if !self.has(p, "---") {
            return None;
        }
        let b = self.blanks(p + 3);
        let nl = self.newline(b);
        if nl == 0 {
            return None;
        }
        let body = b + nl;
        if self.yaml_fails != NONE && body >= self.yaml_fails {
            return None;
        }
        let mut k = body + 1;
        while k < self.n {
            if is_break(self.b[k - 1]) && self.has(k, "---") {
                if let Some(e) = self.closer(k + 3) {
                    return self.m(SKIP, e);
                }
            }
            k += 1;
        }
        if self.has(body, "---") {
            if let Some(e) = self.closer(body + 3) {
                return self.m(SKIP, e);
            }
        }
        self.yaml_fails = body;
        None
    }

    /// `%%{[\S\s]*?}%%(?:\r?\n|(?!\S))`
    fn directive(&mut self, p: usize) -> Option<usize> {
        if self.at(p + 2) != b'{' {
            return None;
        }
        let body = p + 3;
        if self.directive_fails != NONE && body >= self.directive_fails {
            return None;
        }
        let mut from = body;
        while let Some(x) = self.s.get(from..).and_then(|t| t.find("}%%")) {
            let k = from + x;
            if let Some(e) = self.closer(k + 3) {
                return self.m(SKIP, e);
            }
            from = k + 1;
        }
        self.directive_fails = body;
        None
    }

    /// `/* … */` (`open` `/`) or `(* … *)` (`open` `(`) at `p`
    fn comment(&mut self, p: usize, open: u8, kind: u8) -> Option<usize> {
        if self.at(p) != open || self.at(p + 1) != b'*' {
            return None;
        }
        let k = (open == b'(') as usize;
        let body = p + 2;
        if self.comment_fails[k] != NONE && body >= self.comment_fails[k] {
            return None;
        }
        let closer = if open == b'/' { "*/" } else { "*)" };
        match self.s.get(body..).and_then(|t| t.find(closer)) {
            Some(x) => self.m(kind, body + x + 2),
            None => {
                self.comment_fails[k] = body;
                None
            }
        }
    }

    /// whitespace, then (where the grammar has it) YAML, a directive or a `%%` comment
    fn hidden(&mut self, p: usize, c: u8, yaml: bool) -> Option<usize> {
        if is_white(c) {
            let mut j = p + 1;
            while j < self.n && is_white(self.b[j]) {
                j += 1;
            }
            return self.m(SKIP, j);
        }
        if yaml && c == b'-' {
            if let Some(e) = self.yaml(p) {
                return Some(e);
            }
        }
        if c == b'%' && self.at(p + 1) == b'%' {
            if let Some(e) = self.directive(p) {
                return Some(e);
            }
            let e = self.line_end(p + 2);
            return self.m(SKIP, e);
        }
        None
    }

    fn scan(&mut self, p: usize) -> Option<usize> {
        let c = self.b[p];
        match self.notation {
            Notation::Ir => self.scan_ir(p, c),
            Notation::Ebnf => self.scan_ebnf(p, c),
            Notation::Abnf => self.scan_abnf(p, c),
            Notation::Peg => self.scan_peg(p, c),
        }
    }

    fn scan_ir(&mut self, p: usize, c: u8) -> Option<usize> {
        if is_id_start(c) {
            if let Some(e) = self.header("railroad-beta", p) {
                return Some(e);
            }
            for (word, kind) in KEYWORDS {
                if !self.has(p, word) {
                    continue;
                }
                let id = self.id_end(p);
                return if id > p + word.len() { self.m(ID, id) } else { self.m(kind, p + word.len()) };
            }
        }
        match c {
            b'=' => return self.m(EQUALS, p + 1),
            b';' => return self.m(SEMI, p + 1),
            b'(' => return self.m(LPAREN, p + 1),
            b',' => return self.m(COMMA, p + 1),
            b')' => return self.m(RPAREN, p + 1),
            _ => {}
        }
        if is_id_start(c) {
            if let Some(e) = self.accessibility(p) {
                return Some(e);
            }
            let e = self.id_end(p);
            return self.m(ID, e);
        }
        if c == b'"' || c == b'\'' {
            if let Some(e) = self.string(p, c) {
                return Some(e);
            }
        }
        if let Some(e) = self.hidden(p, c, true) {
            return Some(e);
        }
        self.comment(p, b'/', SKIP)
    }

    fn scan_ebnf(&mut self, p: usize, c: u8) -> Option<usize> {
        if is_id_start(c) {
            if let Some(e) = self.header("railroad-ebnf-beta", p) {
                return Some(e);
            }
        }
        if c == b':' && self.has(p, "::=") {
            return self.m(DEFINE, p + 3);
        }
        if c == b'(' {
            if let Some(e) = self.comment(p, b'(', SKIP) {
                return Some(e);
            }
            return self.m(LPAREN, p + 1);
        }
        if c == b'?' {
            if let Some(e) = self.special(p) {
                return Some(e);
            }
            return self.m(QUESTION, p + 1);
        }
        if c == b'-' {
            if let Some(e) = self.yaml(p) {
                return Some(e);
            }
            return self.m(MINUS, p + 1);
        }
        let kind = match c {
            b'=' => EQUALS,
            b';' => SEMI,
            b'|' => PIPE,
            b',' => COMMA,
            b')' => RPAREN,
            b'[' => LBRACKET,
            b']' => RBRACKET,
            b'{' => LBRACE,
            b'}' => RBRACE,
            b'*' => STAR,
            b'+' => PLUS,
            _ => 0,
        };
        if kind != 0 {
            return self.m(kind, p + 1);
        }
        if is_id_start(c) {
            if let Some(e) = self.accessibility(p) {
                return Some(e);
            }
            let e = self.id_end(p);
            return self.m(ID, e);
        }
        if c == b'"' || c == b'\'' {
            if let Some(e) = self.string(p, c) {
                return Some(e);
            }
        }
        if let Some(e) = self.hidden(p, c, false) {
            return Some(e);
        }
        self.comment(p, b'/', SKIP)
    }

    /// `\?(?=[^?;]*[^?\s;][^?;]*\?)[^?;]*\?`: the `?` at `p` to the next `?`, with no `;` between
    /// and something other than `\s` inside
    fn special(&mut self, p: usize) -> Option<usize> {
        let mut filled = false;
        let mut j = p + 1;
        while j < self.n {
            let c = self.b[j];
            if c == b';' {
                return None;
            }
            if c == b'?' {
                return if filled { self.m(SPECIAL, j + 1) } else { None };
            }
            if !filled {
                match self.is_space_at(j) {
                    Some(l) => {
                        j += l;
                        continue;
                    }
                    None => filled = true,
                }
            }
            j += 1;
        }
        None
    }

    fn scan_abnf(&mut self, p: usize, c: u8) -> Option<usize> {
        if c.is_ascii_alphabetic() {
            if let Some(e) = self.header("railroad-abnf-beta", p) {
                return Some(e);
            }
        }
        if c == b';' {
            // ABNF_COMMENT `;[^\n\r]*` is the longer alternative
            let end = self.line_end(p + 1);
            return if end > p + 1 { self.m(SKIP, end) } else { self.m(SEMI, p + 1) };
        }
        let kind = match c {
            b'=' => EQUALS,
            b'/' => SLASH,
            b'(' => LPAREN,
            b')' => RPAREN,
            b'[' => LBRACKET,
            b']' => RBRACKET,
            _ => 0,
        };
        if kind != 0 {
            return self.m(kind, p + 1);
        }
        if c.is_ascii_alphabetic() {
            if let Some(e) = self.accessibility(p) {
                return Some(e);
            }
            let mut j = p + 1;
            while j < self.n && (self.b[j].is_ascii_alphanumeric() || self.b[j] == b'-') {
                j += 1;
            }
            return self.m(ID, j);
        }
        if c == b'"' {
            if let Some(x) = self.b[p + 1..].iter().position(|&c| c == b'"') {
                return self.m(STRING, p + 1 + x + 1);
            }
        }
        if c == b'%' {
            if let Some(e) = self.numval(p) {
                return Some(e);
            }
        }
        if c.is_ascii_digit() || c == b'*' {
            return self.repeat(p);
        }
        self.hidden(p, c, true)
    }

    fn hex(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && self.b[j].is_ascii_hexdigit() {
            j += 1;
        }
        j
    }

    /// `%[xXdDbB][0-9A-Fa-f]+(?:-[0-9A-Fa-f]+|\.[0-9A-Fa-f]+)*`
    fn numval(&mut self, p: usize) -> Option<usize> {
        if !matches!(self.at(p + 1) | 0x20, b'x' | b'd' | b'b') {
            return None;
        }
        let mut j = self.hex(p + 2);
        if j == p + 2 {
            return None;
        }
        loop {
            let c = self.at(j);
            if c != b'-' && c != b'.' {
                break;
            }
            let k = self.hex(j + 1);
            if k == j + 1 {
                break;
            }
            j = k;
        }
        self.m(NUMVAL, j)
    }

    /// `[0-9]*\*[0-9]*`, else `[0-9]+`
    fn repeat(&mut self, p: usize) -> Option<usize> {
        let mut j = p;
        while j < self.n && self.b[j].is_ascii_digit() {
            j += 1;
        }
        if self.at(j) != b'*' {
            return self.m(EXACT_REPEAT, j);
        }
        j += 1;
        while j < self.n && self.b[j].is_ascii_digit() {
            j += 1;
        }
        self.m(REPEAT, j)
    }

    fn scan_peg(&mut self, p: usize, c: u8) -> Option<usize> {
        if is_id_start(c) {
            if let Some(e) = self.header("railroad-peg-beta", p) {
                return Some(e);
            }
        }
        if c == b'<' && self.at(p + 1) == b'-' {
            return self.m(ARROW, p + 2);
        }
        let kind = match c {
            b';' => SEMI,
            b'/' => SLASH,
            b'&' => AMP,
            b'!' => BANG,
            b'?' => QUESTION,
            b'*' => STAR,
            b'+' => PLUS,
            b'(' => LPAREN,
            b')' => RPAREN,
            b'.' => DOT,
            _ => 0,
        };
        if kind != 0 {
            return self.m(kind, p + 1);
        }
        if is_id_start(c) {
            if let Some(e) = self.accessibility(p) {
                return Some(e);
            }
            let e = self.id_end(p);
            return self.m(ID, e);
        }
        if c == b'"' || c == b'\'' {
            if let Some(e) = self.string(p, c) {
                return Some(e);
            }
        }
        if let Some(e) = self.hidden(p, c, true) {
            return Some(e);
        }
        if c == b'#' {
            let e = self.line_end(p + 1);
            return self.m(SKIP, e);
        }
        None
    }
}
