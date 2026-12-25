mod draw;
mod parse;

pub use draw::built;

use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Value {
    pub text: String,
    pub html: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Attrs(Vec<(String, Value)>);

impl Attrs {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn text(&self, key: &str) -> &str {
        self.get(key).map_or("", |v| &v.text)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v))
    }

    fn set(&mut self, key: &str, value: Value) {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value,
            None => self.0.push((key.to_string(), value)),
        }
    }

    fn take(&mut self, key: &str) -> Option<Value> {
        let at = self.0.iter().position(|(k, _)| k == key)?;
        Some(self.0.remove(at).1)
    }
}

#[derive(Debug, Clone)]
pub struct Node {
    pub name: String,
    pub attrs: Attrs,
}

#[derive(Debug, Clone)]
pub struct Edge {
    pub tail: usize,
    pub head: usize,
    pub attrs: Attrs,
}

#[derive(Debug, Clone)]
pub struct Subgraph {
    pub name: Option<String>,
    pub attrs: Attrs,
    pub nodes: std::collections::BTreeSet<usize>,
    pub parent: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct Graph {
    pub name: Option<String>,
    pub directed: bool,
    pub strict: bool,
    pub attrs: Attrs,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub subgraphs: Vec<Subgraph>,
}

pub fn parse(src: &[u8]) -> Result<Graph, String> {
    parse::parse(src)
}

impl Graph {
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::{Map, Value as Json, json};
        let attrs = |a: &Attrs, keeps_empty_label: bool| -> Map<String, Json> {
            a.iter()
                .filter(|(k, v)| !v.text.is_empty() || (keeps_empty_label && *k == "label"))
                .map(|(k, v)| (k.to_string(), Json::String(v.text.clone())))
                .collect()
        };
        let nodes: Vec<Json> = self
            .nodes
            .iter()
            .map(|n| {
                let mut a = attrs(&n.attrs, true);
                if a.get("label").and_then(Json::as_str) == Some("\\N") {
                    a.remove("label");
                }
                json!({"name": n.name, "attrs": a})
            })
            .collect();
        let edges: Vec<Json> = self.edges.iter().map(|e| json!({"tail": self.nodes[e.tail].name, "head": self.nodes[e.head].name, "attrs": attrs(&e.attrs, false)})).collect();
        let subgraphs: Vec<Json> = self
            .subgraphs
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let mut members: Vec<&str> = s.nodes.iter().map(|n| self.nodes[*n].name.as_str()).collect();
                members.sort_unstable();
                let children: Vec<usize> = (i + 1..self.subgraphs.len()).filter(|c| self.subgraphs[*c].parent == Some(i)).collect();
                json!({"name": s.name, "attrs": attrs(&s.attrs, false), "nodes": members, "children": children})
            })
            .collect();
        json!({"name": self.name, "directed": self.directed, "strict": self.strict, "attrs": attrs(&self.attrs, false), "nodes": nodes, "edges": edges, "subgraphs": subgraphs})
    }
}
