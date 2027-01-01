//! The diagram types beyond ER, flowchart, class and state: one table that says how to
//! recognise each by its header line and how to draw it, so the command line and the library
//! share one list. Adding a type is one `entry!` line.

/// what every renderer returns to the command line: the SVG, what it left out, and the
/// milliseconds spent parsing, laying out and drawing
pub type Out = Result<(String, Vec<String>, (f64, f64, f64)), String>;

struct Entry {
    name: &'static str,
    /// does this header line (the first line after front matter, comments and directives) start it?
    matches: fn(&str) -> bool,
    render: fn(&str, &str, bool) -> Out,
}

/// `first` starts with the word `w`, which ends there (Mermaid's detectors are `^\s*w(\s|$)`)
pub fn word(first: &str, w: &str) -> bool {
    first.strip_prefix(w).is_some_and(|rest| rest.chars().next().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')))
}

macro_rules! entry {
    ($name:literal, $module:ident, $matches:expr) => {
        Entry { name: $name, matches: $matches, render: |s, t, f| crate::$module::render(s, t, f).map(|r| (r.svg, r.notes, r.phases)) }
    };
}

static TABLE: &[Entry] = &[
    entry!("c4", c4, |h| ["C4Context", "C4Container", "C4Component", "C4Dynamic", "C4Deployment"].iter().any(|w| word(h, w))),
    entry!("c4beta", c4beta, |h| word(h, "c4-beta")),
    entry!("requirement", requirement, |h| word(h, "requirementDiagram") || word(h, "requirement")),
    entry!("sequence", sequence, |h| word(h, "sequenceDiagram")),
    entry!("gitgraph", gitgraph, |h| h.starts_with("gitGraph")),
    entry!("info", info, |h| word(h, "info")),
    entry!("json", jsondiagram, |h| word(h, "json") || word(h, "json-beta")),
    entry!("yaml", yamldiagram, |h| word(h, "yaml") || word(h, "yaml-beta")),
    entry!("zenuml", zenuml, |h| word(h, "zenuml")),
    entry!("architecture", architecture, |h| h.starts_with("architecture")),
    entry!("eventmodeling", eventmodeling, |h| h.starts_with("eventmodeling")),
    entry!("agentflow", agentflow, |h| word(h, "agentflow") || word(h, "agentflow-beta")),
    entry!("mindmap", mindmap, |h| h.starts_with("mindmap")),
    entry!("treemap", treemap, |h| h.starts_with("treemap")),
    entry!("treeview", treeview, |h| h.starts_with("treeView-beta") || word(h, "treeView")),
    entry!("journey", journey, |h| h.starts_with("journey")),
    entry!("timeline", timeline, |h| h.starts_with("timeline")),
    entry!("kanban", kanban, |h| h.starts_with("kanban")),
    entry!("pie", pie, |h| word(h, "pie")),
    entry!("quadrant", quadrant, |h| h.starts_with("quadrantChart")),
    entry!("xychart", xychart, |h| h.starts_with("xychart")),
    entry!("radar", radar, |h| word(h.trim_end_matches(':'), "radar-beta") || word(h, "radar") || h.starts_with("radar:") || h.starts_with("radar-beta:")),
    entry!("sankey", sankey, |h| h.starts_with("sankey")),
    entry!("packet", packet, |h| h.starts_with("packet")),
    entry!("block", block, |h| h.starts_with("block")),
    entry!("gantt", gantt, |h| h.starts_with("gantt")),
    entry!("venn", venn, |h| h.starts_with("venn-beta") || word(h, "venn")),
    entry!("ishikawa", ishikawa, |h| {
        h.to_ascii_lowercase().strip_prefix("ishikawa").is_some_and(|r| r.chars().next().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_')))
    }),
    entry!("wardley", wardley, |h| {
        let l = h.to_ascii_lowercase();
        l.starts_with("wardley-beta") || word(&l, "wardley")
    }),
    entry!("railroad", railroad, |h| {
        let l = h.to_ascii_lowercase();
        ["railroad", "railroad-ebnf", "railroad-abnf", "railroad-peg"].iter().any(|w| word(&l, w) || l.starts_with(&format!("{w}-beta")))
    }),
    entry!("cynefin", cynefin, |h| ["cynefin-beta", "cynefin"].iter().any(|w| h.strip_prefix(w).is_some_and(|r| r.chars().next().is_none_or(|c| c.is_whitespace() || c == ':')))),
    entry!("usecase", usecase, |h| word(h, "usecase-beta") || word(h, "usecase")),
];

/// the name of the diagram type whose header is `first`
pub fn detect(first: &str) -> Option<&'static str> {
    TABLE.iter().find(|e| (e.matches)(first)).map(|e| e.name)
}

/// draw a diagram of the type `detect` named
pub fn render(name: &str, src: &str, theme: &str, fast: bool) -> Out {
    match TABLE.iter().find(|e| e.name == name) {
        Some(e) => (e.render)(src, theme, fast),
        None => Err(format!("no renderer for `{name}`")),
    }
}

/// every type in the table, for messages
pub fn names() -> Vec<&'static str> {
    TABLE.iter().map(|e| e.name).collect()
}
