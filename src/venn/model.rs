//! What a venn diagram holds once parsed: the model Mermaid 13's `diagram-venn` builds
//! (`VennModel`, minus AST ids, warnings and source ranges).

use serde::ser::{Serialize, SerializeMap, Serializer};

/// A `set` (one id) or a `union` (two or more).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Subset {
    /// the member ids, sorted (UTF-16 order, as `Array.prototype.sort`)
    pub sets: Vec<String>,
    /// as written, or `10 / n²` for `n` ids written
    #[serde(serialize_with = "js_number")]
    pub size: f64,
    #[serde(rename = "defaultSize", skip_serializing_if = "std::ops::Not::not")]
    pub default_size: bool,
    /// the `[label]`, when written and not empty
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// the text drawn for it was written as a markdown string
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
}

/// A `text` statement or an indented `text` line.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct TextNode {
    /// the sets of the area it sits in, sorted
    pub sets: Vec<String>,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
}

/// `key: value` pairs in first-written order, each key with its last value (a JS object).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Properties(pub Vec<(String, String)>);

impl Properties {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

impl Serialize for Properties {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            m.serialize_entry(k, v)?;
        }
        m.end()
    }
}

/// A `style` statement.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Style {
    /// the target ids, sorted
    pub targets: Vec<String>,
    pub properties: Properties,
}

/// A parsed venn diagram.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub subsets: Vec<Subset>,
    pub text_nodes: Vec<TextNode>,
    pub styles: Vec<Style>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub title_markdown: bool,
}

/// JS default sort order: by UTF-16 code unit
pub(crate) fn cmp_utf16(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// a number as `JSON.stringify` writes it: whole numbers without `.0`, non-finite as null
fn js_number<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 9e15 { s.serialize_i64(*v as i64) } else if v.is_finite() { s.serialize_f64(*v) } else { s.serialize_none() }
}
