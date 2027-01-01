//! Mermaid `railroad-beta` syntax diagrams (and their `railroad-ebnf-beta`, `railroad-abnf-beta`
//! and `railroad-peg-beta` notations) to a model, without a browser: a port of Mermaid 13's four
//! railroad front ends (their lexers, which keep the token rules and order of Mermaid 12's
//! Chevrotain lexers, their recursive-descent parsers with their error recovery, and the
//! mappings onto one model of seven expression kinds), tested against Mermaid's own parser on
//! Mermaid's own test corpus (`tests/conformance_railroad.rs`).
//!
//! ```
//! let doc = eel::railroad::parse("railroad-beta\nexpr = sequence(nonterminal(\"term\"), zeroOrMore(terminal(\"+\"))) ;").unwrap();
//! assert_eq!(doc.rules[0].name, "expr");
//! assert_eq!(doc.notation, "railroad");
//! ```
//!
//! [`parse`] gives the same accept/reject decision and the same model as Mermaid's `prepare()`;
//! [`parse_recovering`] also gives every error (code and line) with the rules that were read
//! around them, as Mermaid's recovery does. [`render`] draws each rule as a track.
//!
//! ## What differs from Mermaid
//!
//! * Error messages are our own wording (the codes and lines match).
//! * The front matter's YAML is validated and its `title` is read; its `config:` is not applied.
//! * Diagnostics from the front matter and `%%{init}%%` directives are one `FRONT_MATTER` error.

mod draw;
mod lex;
mod model;
mod parse;
mod prep;
mod value;

pub use draw::{Rendered, render};
pub use model::{Diagnostic, Document, Node, Rule};

/// The four notations, by the header that names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notation {
    /// `railroad-beta`: the expression calls `sequence(…)`, `terminal("…")` and so on
    Ir,
    /// `railroad-ebnf-beta`
    Ebnf,
    /// `railroad-abnf-beta`
    Abnf,
    /// `railroad-peg-beta`
    Peg,
}

impl Notation {
    /// Mermaid's name for the notation's diagram type
    pub fn name(self) -> &'static str {
        match self {
            Notation::Ir => "railroad",
            Notation::Ebnf => "railroadEbnf",
            Notation::Abnf => "railroadAbnf",
            Notation::Peg => "railroadPeg",
        }
    }
}

/// The limits Mermaid puts on a diagram: the text's length in UTF-16 units and levels of nesting.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_source_length: usize,
    pub max_depth: usize,
}

impl Limits {
    /// Mermaid's defaults: 50,000 characters, 100 levels.
    pub const MERMAID: Limits = Limits { max_source_length: 50_000, max_depth: 100 };
    /// no limits
    pub const NONE: Limits = Limits { max_source_length: usize::MAX, max_depth: usize::MAX };
}

/// What [`parse_recovering`] gives back: the model of what could be read, and every error.
#[derive(Debug)]
pub struct Recovered {
    /// absent when the text is not a railroad diagram or its front matter is broken
    pub document: Option<Document>,
    pub errors: Vec<Diagnostic>,
}

/// Parse a railroad diagram, with Mermaid's default [`Limits`].
pub fn parse(src: &str) -> Result<Document, String> {
    parse_with(src, &Limits::MERMAID)
}

/// [`parse`] with other limits.
pub fn parse_with(src: &str, limits: &Limits) -> Result<Document, String> {
    let r = parse_recovering(src, limits);
    match r.errors.first() {
        Some(e) => Err(format!("line {}: {}", e.line, e.message)),
        None => Ok(r.document.expect("a diagram without errors has a model")),
    }
}

fn diag(code: &'static str, line: usize, message: impl Into<String>) -> Diagnostic {
    Diagnostic { code, line, message: message.into() }
}

/// the notation a prepared text is written in: the one whose header it starts with, in any case
fn detect(text: &str) -> Option<Notation> {
    // whitespace and `%%` comments (a `%%{` that is no directive too) come first
    let mut text = text;
    loop {
        text = text.trim_start_matches(lex::is_space);
        if !text.starts_with("%%") {
            break;
        }
        match text.find('\n') {
            Some(e) => text = &text[e..],
            None => return None,
        }
    }
    let b = text.as_bytes();
    for (n, word) in [(Notation::Ir, "railroad-beta"), (Notation::Ebnf, "railroad-ebnf-beta"), (Notation::Abnf, "railroad-abnf-beta"), (Notation::Peg, "railroad-peg-beta")] {
        let starts = |w: &str| b.len() >= w.len() && b[..w.len()].eq_ignore_ascii_case(w.as_bytes());
        let bare = word.trim_end_matches("-beta");
        if starts(word) || (starts(bare) && b.get(bare.len()).is_none_or(|&c| !(c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))) {
            return Some(n);
        }
    }
    None
}

/// Parse a railroad diagram, keeping going after errors as Mermaid does: a rule that does not
/// parse is reported and left out, and the rules after it are still read.
pub fn parse_recovering(src: &str, limits: &Limits) -> Recovered {
    if src.len() > limits.max_source_length {
        let n = src.encode_utf16().count();
        if n > limits.max_source_length {
            return Recovered { document: None, errors: vec![diag("SOURCE_LIMIT", 1, format!("The diagram text is {n} characters long, over the limit of {}.", limits.max_source_length))] };
        }
    }
    let (prepared, fm_title) = match prep::prepare(src) {
        Ok(p) => {
            let t = p.title.clone();
            (p, t)
        }
        Err(e) => return Recovered { document: None, errors: vec![diag("FRONT_MATTER", 1, e)] },
    };
    let Some(notation) = detect(&prep::detection_text(src, prepared.body_start)) else {
        return Recovered { document: None, errors: vec![diag("NOT_RAILROAD", 1, "not a railroad diagram")] };
    };
    let parsed = parse::parse_tokens(&prepared, src.len(), notation, limits.max_depth);
    let errors = parse::diagnostics(src, std::mem::take(&mut { parsed.errors.clone() }));
    let document = parse::document(notation, parsed, fm_title);
    Recovered { document: Some(document), errors }
}
