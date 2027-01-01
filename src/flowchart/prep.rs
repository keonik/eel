//! What Mermaid does to a flowchart's text before its lexer sees it: front matter, CRLF, tag
//! quotes, `%%{}%%` directives, `%%` comment lines, the `;` dropped from `style … #…;` lines,
//! the leading blanks and the line break appended. A port of Mermaid 13's `preprocess` and
//! `source-view` (the text its lexer reads is the source with the removed spans cut out). The
//! steps are `crate::shared::prep`'s; this holds the `}` rule and what only flowcharts read.

use crate::shared::prep::{self, Opts, directive_end, front_matter, is_word_b, spaces, word_end};
use crate::shared::yaml::is_js_space;

pub(crate) struct Prepared {
    /// the text to lex, with the appended line break
    pub text: String,
    /// the front matter's `title`
    pub title: Option<String>,
    /// `flowchart.inheritDir` from the front matter's `config` or an `init` directive
    pub inherit_dir: bool,
    /// the diagram starts with `swimlane-beta`
    pub swimlane: bool,
}

/// Whether Mermaid's detector sees `swimlane-beta` where the diagram starts in `src`: after the
/// front matter, blanks, `%%` comment lines and directives (the text as written, so a directive
/// inside the word hides it).
fn swimlane_start(src: &str, body_start: usize) -> bool {
    let mut i = body_start;
    loop {
        i = spaces(src, i);
        if !src[i..].starts_with("%%") {
            break;
        }
        if src[i..].starts_with("%%{") {
            if let Some(end) = directive_end(src, i) {
                i = end;
                continue;
            }
        }
        match src[i..].find('\n') {
            Some(p) => i += p,
            None => return false,
        }
    }
    let rest = &src[i..];
    let ends_word = |n: usize| !rest.as_bytes().get(n).copied().is_some_and(is_word_b);
    (rest.starts_with("swimlane-beta") && ends_word(13)) || crate::diagrams::word(rest, "swimlane")
}

/// `}\s*\n` → `}\n`, which Mermaid's flowchart parser did before lexing
fn collapse_braces(text: String) -> String {
    let b = text.as_bytes();
    if !b.contains(&b'}') {
        return text;
    }
    let mut out: Option<String> = None;
    let mut done = 0;
    let mut i = 0;
    while let Some(p) = b[i..].iter().position(|&c| c == b'}') {
        let at = i + p;
        let end = spaces(&text, at + 1);
        // last line feed in the run
        let nl = (at + 1..end).rev().find(|&k| b[k] == b'\n');
        i = at + 1;
        if let Some(nl) = nl {
            if nl > at + 1 {
                let o = out.get_or_insert_with(|| String::with_capacity(text.len()));
                o.push_str(&text[done..at + 1]);
                o.push('\n');
                done = nl + 1;
                i = nl + 1;
            }
        }
    }
    match out {
        None => text,
        Some(mut o) => {
            o.push_str(&text[done..]);
            o
        }
    }
}

pub(crate) fn prepare(src: &str) -> Result<Prepared, String> {
    let p = prep::prepare(src, Opts::STANDARD.placeholders(false))?;
    let inherit_dir = src.contains("inheritDir") && prep::inherit_dir(src, p.body_start, p.fence_start, p.front.as_ref(), super::json::read);
    Ok(Prepared { text: collapse_braces(p.text), title: p.title, inherit_dir, swimlane: swimlane_start(src, p.body_start) })
}

/// every Mermaid config the diagram carries, in the order Mermaid applies them: the front
/// matter's `config`, then each `init` directive (above the front matter and in the body)
pub(crate) fn configs(src: &str) -> Vec<serde_json::Value> {
    let Ok((body_start, _, fm, fence_start)) = front_matter(src) else { return Vec::new() };
    let mut out: Vec<serde_json::Value> = fm.as_ref().and_then(|v| v.get("config")).cloned().into_iter().collect();
    for region in [&src[..fence_start], &src[body_start..]] {
        let mut i = 0;
        while let Some(p) = region[i..].find("%%{") {
            let at = i + p;
            i = at + 3;
            let name_start = spaces(region, at + 3);
            let name_end = word_end(region, name_start);
            if name_end == name_start || !matches!(&region[name_start..name_end], "init" | "initialize") {
                continue;
            }
            let mut a = spaces(region, name_end);
            if region.as_bytes().get(a) == Some(&b':') {
                a = spaces(region, a + 1);
            }
            let Some(close) = region[i..].find("}%%").map(|c| c + i) else { continue };
            if close <= a {
                continue;
            }
            if let Some(v) = super::json::read(region[a..close].trim_matches(is_js_space)) {
                out.push(v);
            }
        }
    }
    out
}
