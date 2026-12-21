//! The class diagram model, and the builder the parser drives. The builder does what Mermaid's
//! `ClassDB` did with each parsed statement, in the same order, so the model matches Mermaid's.
//! Serialized with `serde`, a [`Document`] is the JSON Mermaid builds (minus AST ids, warnings
//! and source ranges).

use std::collections::HashMap;

use serde::Serialize;

use crate::shared::yaml::is_js_space;

pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// An attribute or a method.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    /// `attribute` or `method`
    pub kind: &'static str,
    /// `+`, `-`, `#`, `~` or empty
    pub visibility: String,
    /// the member's name; for an attribute, its whole text less visibility and classifier
    pub name: String,
    /// a method's parameters as written between the parentheses (trimmed)
    pub parameters: String,
    /// a method's return type (trimmed)
    pub return_type: String,
    /// `$` static (underlined), `*` abstract (italic) or empty
    pub classifier: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Class {
    /// the class name, generic type left out
    pub id: String,
    /// `class A["label"]`, else the id
    pub label: String,
    /// the label was written as a markdown string
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
    /// the generic type of `Name~T~` (`T`), or empty
    pub r#type: String,
    /// CSS classes in the order given, starting with `default`
    pub classes: Vec<String>,
    /// inline styles: `style` statements and `classDef`s applied to the class
    pub styles: Vec<String>,
    pub annotations: Vec<String>,
    pub attributes: Vec<Member>,
    pub methods: Vec<Member>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub have_callback: bool,
}

/// One end of a relationship.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct End {
    /// class (or lollipop interface) id
    pub id: String,
    /// `none`, `aggregation`, `extension`, `composition`, `dependency` or `lollipop`
    pub r#type: &'static str,
    /// the quoted label at this end, trimmed
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multiplicity: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Relation {
    pub start: End,
    pub end: End,
    /// `solid` or `dotted`
    pub line: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Namespace {
    /// qualified id (`A.B`)
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// written by the user; false for an ancestor made from a dotted id
    pub explicit: bool,
    pub classes: Vec<String>,
    pub notes: Vec<String>,
    pub children: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Note {
    /// `note0`, `note1`, …
    pub id: String,
    pub text: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
    /// `note for <class>`: the class name as written (generic type included)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

/// The interface end of a lollipop relationship (`A ()-- B`), drawn as its own node.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Interface {
    /// `interface0`, `interface1`, …
    pub id: String,
    /// the name written at the lollipop end
    pub label: String,
    /// the class at the other end
    pub class_id: String,
}

/// `classDef name styles`
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StyleClass {
    pub id: String,
    pub styles: Vec<String>,
    pub text_styles: Vec<String>,
}

/// A `callback` or `click … call` on a class that exists.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Callback {
    pub id: String,
    pub name: String,
    pub args: Vec<String>,
}

/// The parsed diagram.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    /// `TB`, `BT`, `LR` or `RL`
    pub direction: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    pub classes: Vec<Class>,
    pub relations: Vec<Relation>,
    pub namespaces: Vec<Namespace>,
    pub notes: Vec<Note>,
    pub interfaces: Vec<Interface>,
    pub style_classes: Vec<StyleClass>,
    pub callbacks: Vec<Callback>,
}

fn is_visibility(b: u8) -> bool {
    matches!(b, b'#' | b'+' | b'~' | b'-')
}

fn is_classifier(b: u8) -> bool {
    matches!(b, b'$' | b'*')
}

fn is_line_end_at(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    match b[i] {
        b'\n' | b'\r' => Some(1),
        0xE2 if b.get(i + 1) == Some(&0x80) && matches!(b.get(i + 2), Some(0xA8 | 0xA9)) => Some(3),
        _ => None,
    }
}

/// v12 kept one leading blank of a name and trimmed the rest
fn tidy_name(name: &str) -> String {
    if name.starts_with(' ') { format!(" {}", js_trim(name)) } else { js_trim(name).to_string() }
}

/// A method as v12's `/([#+~-])?(.+)\((.*)\)([\s$*])?(.*)([$*])?/` matched it, or None when that
/// regex finds no match (v12 then failed on the member).
fn method(text: &str) -> Option<Member> {
    let b = text.as_bytes();
    let mut a = 0;
    loop {
        let mut e = a;
        while e < b.len() && is_line_end_at(text, e).is_none() {
            e += 1;
        }
        // the last `)` of the line, and the last `(` before it
        let close = if e > a { b[a..e].iter().rposition(|&c| c == b')').map(|x| a + x) } else { None };
        let open = match close {
            Some(c) if c > a => b[a..c].iter().rposition(|&c| c == b'(').map(|x| a + x),
            _ => None,
        };
        if let (Some(close), Some(open)) = (close, open) {
            if open >= a + 1 {
                let first = b[a];
                let vis = if is_visibility(first) && open >= a + 2 { Some(first) } else { None };
                let mut r = close + 1;
                let mut mark = 0u8;
                if r < b.len() {
                    let sl = super::lex::space_len(b, r);
                    if sl > 0 {
                        // a blank (a line end is one too)
                        r += sl;
                    } else if is_classifier(b[r]) {
                        mark = b[r];
                        r += 1;
                    } else if let Some(l) = is_line_end_at(text, r) {
                        r += l;
                    }
                }
                let mut e2 = r;
                while e2 < b.len() && is_line_end_at(text, e2).is_none() {
                    e2 += 1;
                }
                let mut return_type = js_trim(&text[r..e2]);
                let mut classifier = if mark != 0 { (mark as char).to_string() } else { String::new() };
                if classifier.is_empty() {
                    if let Some(&last) = return_type.as_bytes().last() {
                        if is_classifier(last) {
                            classifier = (last as char).to_string();
                            return_type = &return_type[..return_type.len() - 1];
                        }
                    }
                }
                return Some(Member {
                    kind: "method",
                    visibility: vis.map(|v| (v as char).to_string()).unwrap_or_default(),
                    name: tidy_name(&text[if vis.is_some() { a + 1 } else { a }..open]),
                    parameters: js_trim(&text[open + 1..close]).to_string(),
                    return_type: return_type.to_string(),
                    classifier,
                });
            }
        }
        if e >= b.len() {
            return None;
        }
        a = e + is_line_end_at(text, e).unwrap_or(1);
        if a > b.len() {
            return None;
        }
    }
}

fn attribute(text: &str) -> Member {
    let b = text.as_bytes();
    let vis = b.first().copied().filter(|&c| is_visibility(c));
    let cl = b.last().copied().filter(|&c| is_classifier(c));
    let from = vis.is_some() as usize;
    let to = b.len() - cl.is_some() as usize;
    let name = if from <= to { &text[from..to] } else { "" };
    Member {
        kind: "attribute",
        visibility: vis.map(|v| (v as char).to_string()).unwrap_or_default(),
        name: tidy_name(name),
        parameters: String::new(),
        return_type: String::new(),
        classifier: cl.map(|c| (c as char).to_string()).unwrap_or_default(),
    }
}

pub(crate) enum MemberLine {
    Annotation(String),
    Member(Member),
    Invalid,
    Empty,
}

/// What one member line is (v12 `addMember`): an annotation (`<<name>>`), a method (a `)` after
/// the first character) or an attribute.
pub(crate) fn read_member(line: &str) -> MemberLine {
    let text = js_trim(line);
    if text.starts_with("<<") && text.ends_with(">>") && text.len() >= 4 {
        return MemberLine::Annotation(text[2..text.len() - 2].to_string());
    }
    if text.find(')').is_some_and(|i| i > 0) {
        return match method(text) {
            Some(m) => MemberLine::Member(m),
            None => MemberLine::Invalid,
        };
    }
    if text.is_empty() { MemberLine::Empty } else { MemberLine::Member(attribute(text)) }
}

/// `A~T~` -> (`A`, `T`); a `~` at index 0 does not split
pub(crate) fn split_class_name(raw: &str) -> (&str, &str) {
    match raw.find('~') {
        None | Some(0) => (raw, ""),
        Some(_) => {
            let mut parts = raw.split('~');
            let id = parts.next().unwrap_or("");
            (id, parts.next().unwrap_or(""))
        }
    }
}

/// `^`[^`]*`$`
fn is_markdown(text: &str) -> bool {
    text.len() >= 2 && text.starts_with('`') && text.ends_with('`') && !text[1..text.len() - 1].contains('`')
}

pub(crate) struct Builder {
    classes: Vec<Class>,
    class_index: HashMap<String, usize>,
    relations: Vec<Relation>,
    namespaces: Vec<Namespace>,
    ns_index: HashMap<String, usize>,
    ns_stack: Vec<String>,
    notes: Vec<Note>,
    interfaces: Vec<Interface>,
    style_classes: Vec<StyleClass>,
    callbacks: Vec<Callback>,
    direction: &'static str,
    acc_title: String,
    acc_descr: String,
}

impl Builder {
    pub fn new() -> Self {
        Builder {
            classes: Vec::new(),
            class_index: HashMap::new(),
            relations: Vec::new(),
            namespaces: Vec::new(),
            ns_index: HashMap::new(),
            ns_stack: Vec::new(),
            notes: Vec::new(),
            interfaces: Vec::new(),
            style_classes: Vec::new(),
            callbacks: Vec::new(),
            direction: "TB",
            acc_title: String::new(),
            acc_descr: String::new(),
        }
    }

    pub fn class_count(&self) -> usize {
        self.classes.len()
    }

    pub fn relation_count(&self) -> usize {
        self.relations.len()
    }

    fn class_mut(&mut self, id: &str) -> Option<&mut Class> {
        let i = *self.class_index.get(id)?;
        Some(&mut self.classes[i])
    }

    /// `addClass`: the first declaration wins
    pub fn add_class(&mut self, raw: &str) {
        let (id, ty) = split_class_name(raw);
        if self.class_index.contains_key(id) {
            return;
        }
        self.class_index.insert(id.to_string(), self.classes.len());
        self.classes.push(Class {
            id: id.to_string(),
            label: id.to_string(),
            markdown: false,
            r#type: ty.to_string(),
            classes: vec!["default".to_string()],
            styles: Vec::new(),
            annotations: Vec::new(),
            attributes: Vec::new(),
            methods: Vec::new(),
            parent: None,
            link: None,
            link_target: None,
            tooltip: None,
            have_callback: false,
        });
    }

    pub fn set_class_label(&mut self, raw: &str, label: &str) {
        let id = split_class_name(raw).0.to_string();
        if let Some(c) = self.class_mut(&id) {
            c.label = label.to_string();
            c.markdown = is_markdown(label);
        }
    }

    fn add_interface(&mut self, label: &str, class_id: &str) -> String {
        let id = format!("interface{}", self.interfaces.len());
        self.interfaces.push(Interface { id: id.clone(), label: label.to_string(), class_id: class_id.to_string() });
        id
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_relation(&mut self, from: &str, to: &str, start_type: &'static str, end_type: &'static str, line: &'static str, start_label: Option<&str>, end_label: Option<&str>, label: Option<String>) {
        let (mut from_s, mut to_s) = (from.to_string(), to.to_string());
        if start_type == "lollipop" && end_type == "none" {
            self.add_class(to);
            from_s = self.add_interface(from, to);
        } else if end_type == "lollipop" && start_type == "none" {
            self.add_class(from);
            to_s = self.add_interface(to, from);
        } else {
            self.add_class(from);
            self.add_class(to);
        }
        let start = End { id: split_class_name(&from_s).0.to_string(), r#type: start_type, multiplicity: start_label.map(|l| js_trim(l).to_string()) };
        let end = End { id: split_class_name(&to_s).0.to_string(), r#type: end_type, multiplicity: end_label.map(|l| js_trim(l).to_string()) };
        self.relations.push(Relation { start, end, line, label });
    }

    pub fn add_annotation(&mut self, raw: &str, annotation: &str) -> Result<(), String> {
        let id = split_class_name(raw).0.to_string();
        match self.class_mut(&id) {
            Some(c) => {
                c.annotations.push(annotation.to_string());
                Ok(())
            }
            None => Err(format!("Unknown class `{id}`: declare it before giving it an annotation.")),
        }
    }

    pub fn add_member(&mut self, raw: &str, line: &str) -> Result<(), String> {
        self.add_class(raw);
        let id = split_class_name(raw).0.to_string();
        let read = read_member(line);
        let Some(c) = self.class_mut(&id) else { return Ok(()) };
        match read {
            MemberLine::Empty => {}
            MemberLine::Annotation(a) => c.annotations.push(a),
            MemberLine::Invalid => return Err("Invalid method: a method needs a name before its `(`.".into()),
            MemberLine::Member(m) => {
                if m.kind == "method" {
                    c.methods.push(m);
                } else {
                    c.attributes.push(m);
                }
            }
        }
        Ok(())
    }

    pub fn add_note(&mut self, text: &str, class: Option<&str>) -> String {
        let id = format!("note{}", self.notes.len());
        self.notes.push(Note { id: id.clone(), text: text.to_string(), markdown: is_markdown(text), class: class.map(str::to_string), parent: None });
        id
    }

    pub fn set_css_class(&mut self, ids: &str, cls: &str) {
        for part in ids.split(',') {
            let digit = part.as_bytes().first().is_some_and(|b| b.is_ascii_digit());
            let lookup = if digit { format!("classId-{part}") } else { part.to_string() };
            let id = split_class_name(&lookup).0.to_string();
            if let Some(c) = self.class_mut(&id) {
                c.classes.push(cls.to_string());
            }
        }
    }

    /// `defineClass`: as in v12, the styles also go to every class whose CSS class list, as one
    /// string, contains the name (so `classDef a` reaches every class through `default`)
    pub fn define_class(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            let at = match self.style_classes.iter().position(|s| &s.id == id) {
                Some(at) => at,
                None => {
                    self.style_classes.push(StyleClass { id: id.clone(), styles: Vec::new(), text_styles: Vec::new() });
                    self.style_classes.len() - 1
                }
            };
            let sc = &mut self.style_classes[at];
            for s in styles {
                if s.contains("color") {
                    sc.text_styles.push(s.replacen("fill", "bgFill", 1));
                }
                sc.styles.push(s.clone());
            }
            for node in &mut self.classes {
                if node.classes.join(" ").contains(id.as_str()) {
                    for s in styles {
                        node.styles.extend(s.split(',').map(str::to_string));
                    }
                }
            }
        }
    }

    pub fn set_tooltip(&mut self, ids: &str, tooltip: &str) {
        for part in ids.split(',') {
            let id = split_class_name(part).0.to_string();
            if let Some(c) = self.class_mut(&id) {
                c.tooltip = Some(tooltip.to_string());
            }
        }
    }

    pub fn set_link(&mut self, ids: &str, url: &str, target: &str) {
        let trimmed = js_trim(url);
        for part in ids.split(',') {
            let digit = part.as_bytes().first().is_some_and(|b| b.is_ascii_digit());
            let lookup = if digit { format!("classId-{part}") } else { part.to_string() };
            let id = split_class_name(&lookup).0.to_string();
            if let Some(c) = self.class_mut(&id) {
                c.link = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
                c.link_target = Some(target.to_string());
            }
        }
        self.set_css_class(ids, "clickable");
    }

    pub fn set_click_event(&mut self, ids: &str, name: &str, args: Option<&str>) {
        for part in ids.split(',') {
            let id = split_class_name(part).0.to_string();
            if let Some(c) = self.class_mut(&id) {
                c.have_callback = true;
                self.callbacks.push(Callback { id: id.clone(), name: name.to_string(), args: callback_args(&id, args) });
            }
        }
        self.set_css_class(ids, "clickable");
    }

    /// `setCssStyle` (`style id …`): the id is looked up as written
    pub fn set_css_style(&mut self, id: &str, styles: &[String]) {
        if let Some(c) = self.class_mut(id) {
            for s in styles {
                c.styles.extend(s.split(',').map(str::to_string));
            }
        }
    }

    pub fn set_direction(&mut self, d: &'static str) {
        self.direction = d;
    }

    pub fn set_acc_title(&mut self, text: &str) {
        self.acc_title = text.trim_start_matches(is_js_space).to_string();
    }

    /// `text.replace(/\n\s+/g, '\n')`
    pub fn set_acc_descr(&mut self, text: &str) {
        let mut out = String::with_capacity(text.len());
        let mut it = text.char_indices().peekable();
        while let Some((_, c)) = it.next() {
            out.push(c);
            if c == '\n' {
                let mut any = false;
                while it.peek().is_some_and(|&(_, d)| is_js_space(d)) {
                    it.next();
                    any = true;
                }
                let _ = any;
            }
        }
        self.acc_descr = out;
    }

    /// `addNamespace`: the qualified id (inside another namespace, `outer.id`), with its dotted
    /// ancestors made as needed
    pub fn add_namespace(&mut self, id: &str, label: Option<&str>) {
        let qualified = match self.ns_stack.last() {
            Some(top) => format!("{top}.{id}"),
            None => id.to_string(),
        };
        self.ns_stack.push(qualified.clone());
        if let Some(&i) = self.ns_index.get(&qualified) {
            let ns = &mut self.namespaces[i];
            ns.explicit = true;
            if let Some(l) = label.filter(|l| !l.is_empty()) {
                ns.label = l.to_string();
                ns.markdown = is_markdown(l);
            }
            return;
        }
        let parts: Vec<&str> = qualified.split('.').collect();
        let mut current = String::new();
        for (i, part) in parts.iter().enumerate() {
            let parent = if i > 0 { Some(current.clone()) } else { None };
            current = if i > 0 { format!("{current}.{part}") } else { part.to_string() };
            let leaf = i == parts.len() - 1;
            match self.ns_index.get(&current).copied() {
                None => {
                    let lab = label.filter(|l| leaf && !l.is_empty());
                    self.ns_index.insert(current.clone(), self.namespaces.len());
                    self.namespaces.push(Namespace {
                        id: current.clone(),
                        label: lab.unwrap_or(part).to_string(),
                        markdown: lab.is_some_and(is_markdown),
                        parent: parent.clone(),
                        explicit: leaf,
                        classes: Vec::new(),
                        notes: Vec::new(),
                        children: Vec::new(),
                    });
                }
                Some(at) => {
                    if leaf {
                        self.namespaces[at].explicit = true;
                    }
                }
            }
            if let Some(pid) = parent {
                if let (Some(&pi), Some(&ci)) = (self.ns_index.get(&pid), self.ns_index.get(&current)) {
                    if !self.namespaces[pi].children.contains(&current) {
                        self.namespaces[pi].children.push(current.clone());
                    }
                    if self.namespaces[ci].parent.is_none() {
                        self.namespaces[ci].parent = Some(pid);
                    }
                }
            }
        }
    }

    pub fn pop_namespace(&mut self) {
        self.ns_stack.pop();
    }

    /// `addClassesToNamespace`: place classes (names as written) and notes in namespace `id`
    pub fn add_classes_to_namespace(&mut self, id: &str, class_names: &[String], note_ids: &[String]) {
        let Some(&ni) = self.ns_index.get(id) else { return };
        for raw in class_names {
            let cid = split_class_name(raw).0.to_string();
            let Some(&ci) = self.class_index.get(&cid) else { continue };
            self.classes[ci].parent = Some(id.to_string());
            if !self.namespaces[ni].classes.contains(&cid) {
                self.namespaces[ni].classes.push(cid);
            }
        }
        for nid in note_ids {
            let Some(note) = self.notes.iter_mut().find(|n| &n.id == nid) else { continue };
            note.parent = Some(id.to_string());
            if !self.namespaces[ni].notes.contains(nid) {
                self.namespaces[ni].notes.push(nid.clone());
            }
        }
    }

    pub fn finish(self, title: Option<String>) -> Document {
        Document {
            direction: self.direction,
            title,
            acc_title: self.acc_title,
            acc_descr: self.acc_descr,
            classes: self.classes,
            relations: self.relations,
            namespaces: self.namespaces,
            notes: self.notes,
            interfaces: self.interfaces,
            style_classes: self.style_classes,
            callbacks: self.callbacks,
        }
    }
}

/// The arguments of a callback as v12's `setClickFunc` passed them: `args` split at each comma
/// followed by an even number of `"` up to the end, each item trimmed and stripped of one pair
/// of surrounding quotes; `[id]` when there are no arguments.
fn callback_args(id: &str, args: Option<&str>) -> Vec<String> {
    let Some(args) = args else { return vec![id.to_string()] };
    let b = args.as_bytes();
    let mut after = b.iter().filter(|&&c| c == b'"').count() as i64;
    let mut out = Vec::new();
    let mut from = 0;
    for i in 0..=b.len() {
        let c = b.get(i).copied();
        if c == Some(b'"') {
            after -= 1;
        } else if i == b.len() || (c == Some(b',') && after % 2 == 0) {
            let item = js_trim(&args[from..i]);
            let item = if item.starts_with('"') && item.ends_with('"') { if item.len() >= 2 { &item[1..item.len() - 1] } else { "" } } else { item };
            out.push(item.to_string());
            from = i + 1;
        }
    }
    out
}
