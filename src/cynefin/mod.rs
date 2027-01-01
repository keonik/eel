//! Mermaid `cynefin-beta` text to a model, without a browser: a port of Mermaid 13's own cynefin
//! front end (`diagram-cynefin`: the lexer that keeps the token rules and order of Mermaid 12's
//! Chevrotain lexer, the recursive-descent parser of `cynefin.langium`, and the model builder),
//! tested against Mermaid's parser on Mermaid's own corpus (`tests/conformance_cynefin.rs`).
//!
//! ```
//! let d = eel::cynefin::parse("cynefin-beta\n  complex\n    \"Probe\"\n  clear\n  complex --> clear : \"settled\"").unwrap();
//! assert_eq!(d.domains.len(), 2);
//! assert_eq!(d.transitions[0].label.as_deref(), Some("settled"));
//! ```
//!
//! [`parse`] returns the same accept/reject decision and the same model as Mermaid's `prepare()`
//! (a [`Document`] serialized with `serde` is the JSON Mermaid builds, minus AST ids and
//! warnings). The error is a message, not Mermaid's wording.
//!
//! [`render`] draws the Cynefin framework as SVG.
//!
//! ## What differs from Mermaid
//!
//! * Errors are one message at the first problem; Mermaid reports every problem it can recover
//!   from. Both reject the same texts.
//! * Only the front matter's `title` and the theme and `cynefin` settings are read.

use crate::shared::prep::{self, Opts};

mod draw;
mod label;
mod lex;
mod model;
mod parse;

pub use draw::{Rendered, render};
pub use model::{DOMAIN_NAMES, Document, Domain, Item, Transition};

/// The limits Mermaid puts on a diagram: the text's length in UTF-16 units, items and
/// transitions.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_source_length: usize,
    pub max_nodes: usize,
    pub max_edges: usize,
}

impl Limits {
    /// Mermaid's defaults: 50,000 characters, 10,000 items, 5,000 transitions.
    pub const MERMAID: Limits = Limits { max_source_length: 50_000, max_nodes: 10_000, max_edges: 5_000 };
    /// no limits
    pub const NONE: Limits = Limits { max_source_length: usize::MAX, max_nodes: usize::MAX, max_edges: usize::MAX };
}

/// Parse a Mermaid `cynefin-beta` diagram, with Mermaid's default [`Limits`].
pub fn parse(src: &str) -> Result<Document, String> {
    parse_with(src, &Limits::MERMAID)
}

/// [`parse`] with other limits.
pub fn parse_with(src: &str, limits: &Limits) -> Result<Document, String> {
    if src.len() > limits.max_source_length {
        let n = src.encode_utf16().count();
        if n > limits.max_source_length {
            return Err(format!("The diagram text is {n} characters long, over the limit of {}.", limits.max_source_length));
        }
    }
    let prepared = prep::prepare(src, Opts::STANDARD)?;
    if !crate::shared::prep::detects_v12(src, detect) {
        return Err("No diagram type detected: a cynefin diagram starts with `cynefin-beta`".into());
    }
    let toks = lex::lex(&prepared.text);
    let mut parser = parse::Parser::new(&prepared.text, toks, limits)?;
    parser.document()?;
    Ok(parser.finish(prepared.title))
}

/// Mermaid's detector, `/^\s*cynefin-beta(?:[\s:]|$)/` (case-sensitive), on the text from the
/// diagram's start; a header followed by `%%` counts when a line break follows somewhere
fn detect(text: &str) -> bool {
    let rest = text.trim_start_matches(crate::shared::yaml::is_js_space);
    let Some(after) = rest.strip_prefix("cynefin-beta").or_else(|| rest.strip_prefix("cynefin")) else { return false };
    match after.chars().next() {
        None | Some(':') => true,
        Some(c) if crate::shared::yaml::is_js_space(c) => true,
        _ => after.starts_with("%%") && after.contains('\n'),
    }
}
