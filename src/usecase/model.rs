//! The use case diagram model. Serialized with `serde`, a [`Document`] is the JSON Mermaid 13's
//! `prepare()` builds for a `usecase-beta` diagram (minus AST ids and warnings).

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use crate::shared::entities::{PH_OPEN, PH_CLOSE};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Actor {
    pub id: String,
    pub label: String,
    pub label_type: &'static str,
    /// `normal`, `hollow`, `awesome` or `icon`
    pub r#type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub business: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stereotype: Option<String>,
    /// the system boundary it was declared in
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UseCase {
    pub id: String,
    pub label: String,
    pub label_type: &'static str,
    /// `ellipse`, or `rect` for `Id[label]`
    pub shape: &'static str,
    pub business: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stereotype: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Boundary {
    pub id: String,
    pub label: String,
    pub label_type: &'static str,
    /// `rect` or `package`
    pub r#type: &'static str,
    pub members: Vec<String>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Relationship {
    pub id: String,
    pub explicit_id: bool,
    pub source: String,
    pub target: String,
    /// `association`, `include`, `extend` or `generalization`
    pub r#type: &'static str,
    /// `point`, `reversedPoint`, `line`, `circle`, `cross`, `reversedCircle` or `reversedCross`
    pub arrow_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_type: Option<&'static str>,
    pub minlen: usize,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
    pub animate: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub target: String,
    pub label: String,
    pub label_type: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JsonRow {
    pub key: String,
    pub accessible_key: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JsonTable {
    pub id: String,
    pub value: Value,
    pub property_order: BTreeMap<String, Vec<String>>,
    pub rows: Vec<JsonRow>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ClassDef {
    pub id: String,
    pub styles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub actors: Vec<Actor>,
    pub use_cases: Vec<UseCase>,
    pub boundaries: Vec<Boundary>,
    pub relationships: Vec<Relationship>,
    pub notes: Vec<Note>,
    pub json_tables: Vec<JsonTable>,
    pub class_defs: Vec<ClassDef>,
    /// `TB`, `BT`, `LR` (the default) or `RL`
    pub direction: &'static str,
    pub acc_title: String,
    pub acc_descr: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

// text as Mermaid draws it

/// the HTML named references Mermaid decodes (`core/text/entities.ts`)
fn named(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "nbsp" => '\u{a0}',
        "shy" => '\u{ad}',
        "copy" => '©',
        "reg" => '®',
        "deg" => '°',
        "plusmn" => '±',
        "times" => '×',
        "divide" => '÷',
        "middot" => '·',
        "sect" => '§',
        "para" => '¶',
        "pound" => '£',
        "yen" => '¥',
        "cent" => '¢',
        "laquo" => '«',
        "raquo" => '»',
        "apos" => '\'',
        "trade" => '™',
        "bull" => '•',
        "hellip" => '…',
        "ndash" => '–',
        "mdash" => '—',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "euro" => '€',
        "larr" => '←',
        "rarr" => '→',
        "uarr" => '↑',
        "darr" => '↓',
        "harr" => '↔',
        "rArr" => '⇒',
        "lArr" => '⇐',
        "hArr" => '⇔',
        "ne" => '≠',
        "le" => '≤',
        "ge" => '≥',
        "infin" => '∞',
        "check" => '✓',
        "hearts" => '♥',
        "colon" => ':',
        "semi" => ';',
        "vert" | "verbar" => '|',
        "lpar" => '(',
        "rpar" => ')',
        "lsqb" => '[',
        "rsqb" => ']',
        "lcub" => '{',
        "rcub" => '}',
        "num" => '#',
        "excl" => '!',
        "quest" => '?',
        "commat" => '@',
        "equals" => '=',
        "plus" => '+',
        "comma" => ',',
        "period" => '.',
        "sol" => '/',
        "bsol" => '\\',
        "grave" => '`',
        "lowbar" => '_',
        "percnt" => '%',
        "dollar" => '$',
        "ast" => '*',
        _ => return None,
    })
}

/// `raw` with each entity placeholder as the character its code stands for; a code Mermaid
/// cannot decode is as the author wrote it (`#name;`, or `&#123;`)
pub(crate) fn shown(raw: &str) -> Cow<'_, str> {
    if !raw.contains(PH_OPEN) {
        return Cow::Borrowed(raw);
    }
    let b = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut from = 0;
    let mut i = 0;
    while let Some(p) = raw[i..].find(PH_OPEN) {
        let at = i + p;
        let after = at + PH_OPEN.len();
        let numeric = raw[after..].starts_with('°');
        let name_at = after + if numeric { '°'.len_utf8() } else { 0 };
        let mut close = name_at;
        while close < b.len() && (b[close].is_ascii_alphanumeric() || b[close] == b'_') {
            close += 1;
        }
        if close == name_at || !raw[close..].starts_with(PH_CLOSE) {
            i = at + PH_OPEN.len();
            continue;
        }
        out.push_str(&raw[from..at]);
        let name = &raw[name_at..close];
        if numeric {
            // `&#123;`, or `&#x7b;` when the author wrote the placeholder
            let hex = name.strip_prefix(['x', 'X']).filter(|h| !h.is_empty() && h.bytes().all(|d| d.is_ascii_hexdigit()));
            let code = if name.bytes().all(|d| d.is_ascii_digit()) {
                Some(name.bytes().fold(0u64, |a, d| a.saturating_mul(10).saturating_add((d - b'0') as u64)))
            } else {
                hex.map(|h| h.bytes().fold(0u64, |a, d| a.saturating_mul(16).saturating_add((d as char).to_digit(16).unwrap() as u64)))
            };
            match code {
                Some(code) => out.push(if code > 0 && code <= 0x10ffff && !(0xd800..=0xdfff).contains(&code) { char::from_u32(code as u32).unwrap_or('\u{fffd}') } else { '\u{fffd}' }),
                None => {
                    out.push_str("&#");
                    out.push_str(name);
                    out.push(';');
                }
            }
        } else if let Some(ch) = named(name) {
            out.push(ch);
        } else {
            out.push('#');
            out.push_str(name);
            out.push(';');
        }
        from = close + PH_CLOSE.len();
        i = from;
    }
    out.push_str(&raw[from..]);
    Cow::Owned(out)
}

/// v12's `generateId`: a quoted name's id is its label with every non-word character (every
/// UTF-16 unit of one) as `_`
pub(crate) fn generated_id(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    for c in label.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else {
            for _ in 0..c.len_utf16() {
                out.push('_');
            }
        }
    }
    out
}
