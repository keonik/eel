//! Mermaid `flowchart` / `graph` text to a model, without a browser: a port of Mermaid 13's own
//! flowchart front end (its lexer, its recursive-descent parser and its model builder, which do
//! what Mermaid 12's jison grammar and `FlowDB` did), tested against Mermaid's parser on Mermaid's
//! own test corpus (`tests/conformance_flowchart.rs`).
//!
//! ```
//! let doc = eel::flowchart::parse("flowchart LR\n  A[Start] -->|go| B{Ok?}\n  B --> C((Done))").unwrap();
//! assert_eq!(doc.direction, "LR");
//! assert_eq!(doc.vertices.len(), 3);
//! assert_eq!(doc.edges[0].text, "go");
//! assert_eq!(doc.edges[0].r#type, "arrow_point");
//! ```
//!
//! [`parse`] returns the same accept/reject decision and the same model as Mermaid's `prepare()`
//! (a [`Document`] serialized with `serde` is the JSON Mermaid builds, minus AST ids, warnings
//! and source ranges). The error is a message, not Mermaid's wording.
//!
//! ## Values the model holds
//!
//! * `Vertex::type` (the shape): `square` `round` `stadium` `subroutine` `cylinder` `circle`
//!   `doublecircle` `diamond` `hexagon` `odd` `ellipse` `trapezoid` `inv_trapezoid` `lean_right`
//!   `lean_left` from the brackets (`[ ] ( ) ([ ]) [[ ]] [( )] (( )) ((( ))) { } {{ }} > ]
//!   (- -) [/ \] [\ /] [/ /] [\ \]`); `rect` for `[|field:value|text]`; `embed` for an embedded
//!   `mermaid id { … }` block; or any name `@{ shape: name }` accepts, lowercase and without `_`
//!   (`rect`, `rounded`, `diam`, `hex`, `fork`, `cyl`, `doc`, … and their aliases, see
//!   [`shape_names`]). A bare id has none.
//! * `Edge::type`: `arrow_point` (`-->`), `arrow_open` (`---`), `arrow_cross` (`--x`),
//!   `arrow_circle` (`--o`), the same with `double_` in front (`<-->`, `x--x`, `o--o`), and
//!   `INVALID` when the two ends of `<-- text -->` do not agree.
//! * `Edge::stroke`: `normal` (`--`), `thick` (`==`), `dotted` (`-.-`), `invisible` (`~~~`), and
//!   `INVALID`.
//! * `LabelType`: `text`, `string` (written in quotes) or `markdown` (`` "`…`" ``).
//!
//! ## What differs from Mermaid
//!
//! * Errors are one message at the first problem; Mermaid reports every problem it can recover
//!   from. Both reject the same texts.
//! * Of the settings Mermaid reads from the front matter's `config:` or an `init` directive,
//!   only `flowchart.inheritDir` is applied (the others do not change the model). The front
//!   matter's YAML is validated, and its `title` is read.
//! * Links and callbacks carry no source `range`.
//! * The body of an embedded `mermaid id { … }` block is another diagram's text: it is found (and
//!   returned in [`Document::embeds`]) but not parsed, where Mermaid parses it with that
//!   diagram's own parser, so a block with a broken body is accepted here.
//! * Two quirks of Mermaid's own position mapping are not copied: a `%%{…}%%` directive between
//!   the `@` and the `{` of shape data makes Mermaid read the directive as YAML (it rejects the
//!   text), and its scan for `%%` comment lines is order dependent where `%%%{…}%%` or
//!   `%%%%{…}%%` starts a line below a blank line.

mod json;
mod lex;
mod model;
mod parse;
mod prep;

pub(crate) use prep::configs;
pub use model::{Callback, Class, Document, Edge, Embed, LabelType, Limits, Link, Pin, Subgraph, Vertex, shape_names};

/// Parse a Mermaid `flowchart` / `graph` (also `flowchart-elk` and `swimlane-beta`), with
/// Mermaid's default [`Limits`] (50,000 characters, 5,000 edges, 10,000 nodes, 100 levels of
/// subgraphs). Use [`parse_with`] and [`Limits::NONE`] for larger diagrams.
pub fn parse(src: &str) -> Result<Document, String> {
    parse_with(src, &Limits::MERMAID)
}

/// [`parse`] with other limits.
pub fn parse_with(src: &str, limits: &Limits) -> Result<Document, String> {
    // the text's length in UTF-16 units: no more than its length in bytes
    if src.len() > limits.max_source_length {
        let n = src.encode_utf16().count();
        if n > limits.max_source_length {
            return Err(format!("The diagram text is {n} characters long, over the limit of {}.", limits.max_source_length));
        }
    }
    let prepared = prep::prepare(src)?;
    let toks = lex::lex(&prepared.text)?;
    let mut builder = model::Builder::new(*limits, prepared.inherit_dir);
    builder.reserve(toks.len());
    let mut parser = parse::Parser::new(&prepared.text, &toks, builder, limits.max_depth);
    let keyword = parser.header()?;
    let swimlane = keyword == "swimlane-beta" && prepared.swimlane;
    parser.document()?;
    let mut doc = parser.b.into_document(prepared.title, swimlane);
    if src.contains("curve") {
        doc.config_curve = crate::lines::config_curve(&prep::configs(src), keyword == "swimlane-beta");
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_chain() {
        let d = parse("graph TD\n  A[Start] --> B{Ok?}\n  B -- yes --> C((Done))\n  B -.->|no| A\n").unwrap();
        assert_eq!(d.direction, "TB");
        let ids: Vec<_> = d.vertices.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, ["A", "B", "C"]);
        assert_eq!(d.vertices[0].r#type, Some("square"));
        assert_eq!(d.vertices[1].r#type, Some("diamond"));
        assert_eq!(d.vertices[2].r#type, Some("circle"));
        assert_eq!(d.edges.len(), 3);
        assert_eq!(d.edges[1].text, "yes");
        assert_eq!(d.edges[2].stroke, "dotted");
        assert_eq!(d.edges[2].id, "L_B_A_0");
    }

    #[test]
    fn subgraphs_styles_and_shape_data() {
        let src = "flowchart LR\n  subgraph one [First]\n    direction TB\n    A --> B\n  end\n  style A fill:#f9f,stroke:#333\n  classDef hot fill:#f96\n  class B hot\n  C@{ shape: hex, label: \"Hex\" }\n  one --> C\n";
        let d = parse(src).unwrap();
        assert_eq!(d.subgraphs.len(), 1);
        assert_eq!(d.subgraphs[0].id, "one");
        assert_eq!(d.subgraphs[0].title, "First");
        assert_eq!(d.subgraphs[0].nodes, ["B", "A"]);
        assert_eq!(d.subgraphs[0].dir.as_deref(), Some("TB"));
        assert_eq!(d.vertices[0].styles, ["fill:#f9f", "stroke:#333"]);
        assert_eq!(d.vertices[1].classes, ["hot"]);
        let c = d.vertices.iter().find(|v| v.id == "C").unwrap();
        assert_eq!((c.r#type, c.text.as_str()), (Some("hex"), "Hex"));
    }

    #[test]
    fn rejects_what_mermaid_rejects() {
        assert!(parse("A --> B").is_err());
        assert!(parse("flowchart TD\n  A -> B").is_err());
        assert!(parse("flowchart TD\n  subgraph x\n  A").is_err());
        assert!(parse("flowchart TD\n  A --> B\n  linkStyle 3 stroke:red").is_err());
        assert!(parse("flowchart TD\n  A@{ shape: blob }").is_err());
    }

    #[test]
    fn embedded_blocks() {
        let d = parse("flowchart LR\n  user --> blk\n  mermaid blk[\"Checkout\"] {\n    sequenceDiagram\n      A->>B: pay\n  }\n").unwrap();
        assert_eq!(d.embeds.len(), 1);
        assert_eq!(d.embeds[0].id, "blk");
        assert_eq!(d.embeds[0].title.as_deref(), Some("Checkout"));
        assert!(d.embeds[0].body.contains("sequenceDiagram"));
        let v = d.vertices.iter().find(|v| v.id == "blk").unwrap();
        assert_eq!((v.r#type, v.text.as_str()), (Some("embed"), "Checkout"));
    }

    #[test]
    fn json_is_mermaid_json() {
        let d = parse("graph LR\nA-->B").unwrap();
        let v = serde_json::to_value(&d).unwrap();
        assert_eq!(v["edges"][0]["id"], "L_A_B_0");
        assert_eq!(v["edges"][0]["type"], "arrow_point");
        assert_eq!(v["vertices"][0]["labelType"], "text");
    }
}
