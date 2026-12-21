//! The JSON diagram's model: what Mermaid 13's parser builds (`prepare(src).parse.model`, minus
//! its warnings and source ranges). Every value keeps its path, which is also its AST id.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Value {
    String { value: String, path: String, ast: String },
    /// the number as written (`1.0`, `1e3`): it is drawn as the author wrote it
    Number { text: String, path: String, ast: String },
    Boolean { value: bool, path: String, ast: String },
    Null { path: String, ast: String },
    Object { members: Vec<Member>, path: String, ast: String },
    Array { items: Vec<Value>, path: String, ast: String },
}

impl Value {
    pub fn path(&self) -> &str {
        match self {
            Value::String { path, .. } | Value::Number { path, .. } | Value::Boolean { path, .. } | Value::Null { path, .. } | Value::Object { path, .. } | Value::Array { path, .. } => path,
        }
    }

    pub fn ast(&self) -> &str {
        match self {
            Value::String { ast, .. } | Value::Number { ast, .. } | Value::Boolean { ast, .. } | Value::Null { ast, .. } | Value::Object { ast, .. } | Value::Array { ast, .. } => ast,
        }
    }

    /// a non-empty object or array: a summary row with a port
    pub fn nested(&self) -> bool {
        match self {
            Value::Object { members, .. } => !members.is_empty(),
            Value::Array { items, .. } => !items.is_empty(),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Member {
    pub key: String,
    pub value: Value,
}

/// `classDef name styles`: a repeat of the name adds its styles
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClassDef {
    pub name: String,
    pub styles: Vec<String>,
}

/// a value that `class` or `style` names: its classes and its own styles, in statement order
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Styled {
    pub ast: String,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Document {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<Value>,
    /// the front matter's `title`: the root box's header
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `LR` (the default), `RL`, `TB` or `BT`
    pub direction: &'static str,
    #[serde(rename = "classDefs")]
    pub class_defs: Vec<ClassDef>,
    pub styled: Vec<Styled>,
    /// the AST ids of the objects and arrays a `path@{ view: collapsed }` folds
    pub folded: Vec<String>,
    /// the AST ids of the ones `view: expanded` keeps open under `json.collapseDepth`
    pub expanded: Vec<String>,
    #[serde(rename = "accTitle")]
    pub acc_title: String,
    #[serde(rename = "accDescr")]
    pub acc_descr: String,
}

/// the document's path
pub const ROOT_PATH: &str = "$";

fn is_ident(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && (b[0].is_ascii_alphabetic() || b[0] == b'_' || b[0] == b'$') && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'$')
}

/// `JSON.stringify` of a string
pub fn json_string(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\u{8}' => o.push_str("\\b"),
            '\u{c}' => o.push_str("\\f"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// the path of key `key` of the object at `parent`
pub fn key_path(parent: &str, key: &str) -> String {
    let base = if parent == ROOT_PATH { "" } else { parent };
    // a top-level key `$` is quoted, or its path would be the document's
    if !is_ident(key) || (base.is_empty() && key == ROOT_PATH) {
        return format!("{base}[{}]", json_string(key));
    }
    if base.is_empty() {
        key.to_string()
    } else {
        format!("{base}.{key}")
    }
}

/// the path of item `index` of the array at `parent`
pub fn index_path(parent: &str, index: usize) -> String {
    format!("{parent}[{index}]")
}

/// JavaScript's `String(Number(digits))` for a run of digits
fn js_index(digits: &str) -> String {
    match digits.parse::<u64>() {
        Ok(n) if n < (1 << 53) => n.to_string(),
        _ => {
            let f: f64 = digits.parse().unwrap_or(f64::INFINITY);
            if f >= 1e21 {
                let e = format!("{f:e}");
                match e.split_once('e') {
                    Some((m, x)) => format!("{m}e+{x}"),
                    None => e,
                }
            } else {
                format!("{f:.0}")
            }
        }
    }
}

struct Step {
    path: String,
    end: usize,
}

fn bare_end(t: &str, at: usize) -> Option<usize> {
    let b = t.as_bytes();
    if at >= b.len() || !(b[at].is_ascii_alphabetic() || b[at] == b'_' || b[at] == b'$') {
        return None;
    }
    let mut j = at + 1;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'$') {
        j += 1;
    }
    Some(j)
}

/// the end of the quoted key that opens at `at`, after its closing quote
fn quoted_end(t: &str, at: usize) -> Option<usize> {
    let b = t.as_bytes();
    let mut j = at + 1;
    while j < b.len() {
        match b[j] {
            b'"' => return Some(j + 1),
            b'\\' => j += 2,
            _ => j += 1,
        }
    }
    None
}

fn segment(t: &str, i: usize, path: &str) -> Result<Step, ()> {
    let b = t.as_bytes();
    if b.get(i) == Some(&b'.') {
        let end = bare_end(t, i + 1).ok_or(())?;
        return Ok(Step { path: key_path(path, &t[i + 1..end]), end });
    }
    if b.get(i) != Some(&b'[') {
        return Err(());
    }
    if b.get(i + 1) == Some(&b'"') {
        let end = quoted_end(t, i + 1).ok_or(())?;
        if b.get(end) != Some(&b']') {
            return Err(());
        }
        let key = super::lex::read_string(&t[i + 1..end]).map_err(|_| ())?;
        return Ok(Step { path: key_path(path, &key), end: end + 1 });
    }
    // `(?:0|[1-9][0-9]*)\]`
    let mut j = i + 1;
    if b.get(j) == Some(&b'0') {
        j += 1;
    } else if b.get(j).is_some_and(|c| (b'1'..=b'9').contains(c)) {
        while b.get(j).is_some_and(|c| c.is_ascii_digit()) {
            j += 1;
        }
    } else {
        return Err(());
    }
    if b.get(j) != Some(&b']') {
        return Err(());
    }
    Ok(Step { path: format!("{path}[{}]", js_index(&t[i + 1..j])), end: j + 1 })
}

/// the path `text` names, as the model writes it, or None for a text that is no path
pub fn read_path(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let mut step;
    if text.starts_with('$') && (text.len() == 1 || b[1] == b'.' || b[1] == b'[') {
        step = Step { path: ROOT_PATH.into(), end: 1 };
    } else if !text.starts_with('[') {
        let end = bare_end(text, 0)?;
        step = Step { path: key_path(ROOT_PATH, &text[..end]), end };
    } else {
        step = Step { path: ROOT_PATH.into(), end: 0 };
    }
    while step.end < text.len() {
        step = segment(text, step.end, &step.path).ok()?;
    }
    Some(step.path)
}
