//! Mermaid `venn-beta` text to a model, without a browser: a port of Mermaid 13's own venn front
//! end (`diagram-venn`: the lexer that keeps the rules and start conditions of Mermaid 12's
//! jison lexer, the recursive-descent parser, and the model builder), tested against Mermaid's
//! parser on Mermaid's own corpus (`tests/conformance_venn.rs`).
//!
//! ```
//! let doc = eel::venn::parse("venn-beta\n  set A:20\n  set B\n  union A,B:3").unwrap();
//! assert_eq!(doc.subsets.len(), 3);
//! assert_eq!(doc.subsets[1].size, 10.0);
//! ```
//!
//! [`parse`] returns the same accept/reject decision and the same model as Mermaid's `prepare()`
//! (a [`Document`] serialized with `serde` is the JSON Mermaid builds, minus AST ids, warnings
//! and source ranges). The error is a message, not Mermaid's wording.
//!
//! [`render`] draws the diagram as SVG: the circle solver of Mermaid's venn layout (a port of
//! venn.js' constrained multidimensional scaling, then its Nelder-Mead / conjugate gradient
//! refinement) places the sets, and the overlaps and texts follow.
//!
//! ## What differs from Mermaid
//!
//! * Errors are one message at the first problem; Mermaid reports every problem it can recover
//!   from. Both reject the same texts.
//! * Only the front matter's `title` and the theme settings are read; other `config:` keys are not.

use crate::shared::prep::{self, Opts};

mod draw;
mod layout;
mod lex;
mod model;
mod parse;
mod solve;

pub use draw::{Rendered, render};
pub use model::{Document, Properties, Style, Subset, TextNode};

/// The limits Mermaid puts on a diagram: the text's length in UTF-16 units, and sets, unions
/// and text nodes together.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_source_length: usize,
    pub max_nodes: usize,
}

impl Limits {
    /// Mermaid's defaults: 50,000 characters, 10,000 nodes.
    pub const MERMAID: Limits = Limits { max_source_length: 50_000, max_nodes: 10_000 };
    /// no limits
    pub const NONE: Limits = Limits { max_source_length: usize::MAX, max_nodes: usize::MAX };
}

/// Parse a Mermaid `venn-beta` diagram, with Mermaid's default [`Limits`].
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
    if !detect(&prepared.text) {
        return Err("No diagram type detected: a venn diagram starts with `venn-beta`".into());
    }
    let toks = lex::lex(&prepared.text);
    let mut parser = parse::Parser::new(&prepared.text, &toks, limits);
    parser.document()?;
    Ok(parser.finish(prepared.title))
}

/// Mermaid's detector: the text, after whitespace and `%%` comment lines, starts with `venn-beta`
/// (case-sensitive, no word boundary)
fn detect(text: &str) -> bool {
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches(crate::shared::yaml::is_js_space);
        if rest.starts_with("%%") {
            match rest.find('\n') {
                Some(p) => rest = &rest[p..],
                None => return false,
            }
        } else {
            return rest.starts_with("venn-beta") || crate::diagrams::word(rest, "venn");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_unions_text_style() {
        let d = parse("venn-beta\n title Hi\n set A[\"Alpha\"]:20\n  text a1[\"x\"]\n set B\n union B,A\n style A fill: #f00, color: red\n").unwrap();
        assert_eq!(d.title.as_deref(), Some("Hi"));
        assert_eq!(d.subsets.len(), 3);
        assert_eq!(d.subsets[2].sets, ["A", "B"]);
        assert_eq!(d.subsets[2].size, 2.5);
        assert_eq!(d.text_nodes[0].sets, ["A"]);
        assert_eq!(d.styles[0].properties.get("fill"), Some("#f00"));
    }

    #[test]
    fn rejects_what_mermaid_rejects() {
        assert!(parse("venn-beta\n union A,B").is_err());
        assert!(parse("venn-beta\n set A\n union A").is_err());
        assert!(parse("vennDiagram\n set A").is_err());
        assert!(parse("venn-alpha\n set A").is_err());
        assert!(parse("venn-beta\n set A B").is_err());
        assert!(parse("graph TD\n A-->B").is_err());
    }
}
