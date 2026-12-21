//! The sequence diagram parser and model builder: recursive descent over the lexer's tokens, the
//! rules of Mermaid 12's `sequenceDiagram.jison` as Mermaid 13's `diagram-sequence` ports them,
//! driving a builder that does what `SequenceDB.apply` did. It stops at the first problem:
//! Mermaid rejects the same texts (every error diagnostic it reports is an error here).

use std::borrow::Cow;
use std::collections::HashMap;

use serde_json::{Map, Value};

use super::lex::{K, Tok};
use super::model::{Document, Message, Note, Participant, SeqBox, Section, Statement};
use crate::shared::yaml::{self, is_js_space};
use super::Limits;
use crate::shared::entities::decode_placeholders;

type R<T> = Result<T, String>;

// value conversion (v12 `SequenceDB`: wrap prefixes, message text, box data, menu texts)

pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// text and its `wrap:` / `nowrap:` prefix
pub(crate) struct Wrapped {
    pub text: String,
    pub wrap: Option<bool>,
}

/// v12 `extractWrap` on trimmed text
fn parse_message(s: &str) -> Wrapped {
    let t = js_trim(s);
    let c = usize::from(t.starts_with(':'));
    let r = &t[c..];
    if r.starts_with("wrap:") {
        return Wrapped { text: js_trim(&r[5..]).to_string(), wrap: Some(true) };
    }
    if r.starts_with("nowrap:") {
        return Wrapped { text: js_trim(&r[7..]).to_string(), wrap: Some(false) };
    }
    Wrapped { text: t.to_string(), wrap: None }
}

/// a message or note text: the `:` token's text (trim, drop the `:`, parse)
fn message_text(txt: &str) -> Wrapped {
    parse_message(&js_trim(txt)[1..])
}

const SYSTEM_COLORS: &[&str] = &[
    "accentcolor", "accentcolortext", "activetext", "buttonborder", "buttonface", "buttontext", "canvas", "canvastext", "field", "fieldtext", "graytext", "highlight", "highlighttext", "linktext", "mark", "marktext", "selecteditem", "selecteditemtext", "visitedtext", "activeborder", "activecaption", "appworkspace", "background", "buttonhighlight", "buttonshadow", "captiontext", "inactiveborder", "inactivecaption", "inactivecaptiontext", "infobackground", "infotext", "menu", "menutext", "scrollbar", "threeddarkshadow", "threedface", "threedhighlight", "threedlightshadow", "threedshadow", "window", "windowframe", "windowtext",
];
const COLOR_KEYWORDS: &[&str] = &["transparent", "currentcolor", "inherit", "initial", "unset", "revert"];
const NAMED_COLORS: &str = "aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue blueviolet brown burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson cyan darkblue darkcyan darkgoldenrod darkgray darkgreen darkkhaki darkmagenta darkolivegreen darkorange darkorchid darkred darksalmon darkseagreen darkslateblue darkslategray darkturquoise darkviolet deeppink deepskyblue dimgray dodgerblue firebrick floralwhite forestgreen fuchsia gainsboro ghostwhite gold goldenrod gray green greenyellow honeydew hotpink indianred indigo ivory khaki lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral lightcyan lightgoldenrodyellow lightgray lightgreen lightpink lightsalmon lightseagreen lightskyblue lightslategray lightsteelblue lightyellow lime limegreen linen magenta maroon mediumaquamarine mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue mediumspringgreen mediumturquoise mediumvioletred midnightblue mintcream mistyrose moccasin navajowhite navy oldlace olive olivedrab orange orangered orchid palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff peru pink plum powderblue purple rebeccapurple red rosybrown royalblue saddlebrown salmon sandybrown seagreen seashell sienna silver skyblue slateblue slategray snow springgreen steelblue tan teal thistle tomato turquoise violet wheat white whitesmoke yellow yellowgreen";

fn is_named_color(word: &str) -> bool {
    let w = word.replace("grey", "gray");
    NAMED_COLORS.split(' ').any(|n| n == w)
}

/// `^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$` (case-insensitive)
fn is_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let d0 = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i > d0 {
        if i < b.len() && b[i] == b'.' {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
        }
    } else if i < b.len() && b[i] == b'.' {
        i += 1;
        let f0 = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == f0 {
            return false;
        }
    } else {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let e0 = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == e0 {
            return false;
        }
    }
    i == b.len()
}

fn is_percent(s: &str) -> bool {
    s.strip_suffix('%').is_some_and(is_number)
}

fn is_angle(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    for unit in ["deg", "grad", "rad", "turn"] {
        // the non-greedy prefix: the shortest one that leaves exactly a unit
        let _ = unit;
    }
    // shortest prefix first: `grad` before `rad`
    for unit in ["deg", "grad", "turn", "rad"] {
        if let Some(head) = l.strip_suffix(unit) {
            return is_number(head);
        }
    }
    is_number(s)
}

fn color_args(hsl: bool, body: &str) -> bool {
    let s = js_trim(body);
    if s.contains(',') {
        let a: Vec<&str> = s.split(',').map(js_trim).collect();
        if a.len() != 3 && a.len() != 4 {
            return false;
        }
        let alpha = a.get(3).is_none_or(|x| is_number(x) || is_percent(x));
        let (x, y, z) = (a[0], a[1], a[2]);
        if hsl {
            return alpha && is_angle(x) && is_percent(y) && is_percent(z);
        }
        let all_numbers = [x, y, z].iter().all(|v| is_number(v));
        return alpha && (all_numbers || [x, y, z].iter().all(|v| is_percent(v)));
    }
    let mut parts = s.split('/');
    let main = parts.next().unwrap_or("");
    let alpha = parts.next();
    if parts.next().is_some() {
        return false;
    }
    let a: Vec<&str> = js_split_ws(js_trim(main));
    if a.len() != 3 {
        return false;
    }
    let value = |x: &str| x.eq_ignore_ascii_case("none") || is_number(x) || is_percent(x);
    let alpha_ok = alpha.is_none_or(|x| value(js_trim(x)));
    if hsl {
        return alpha_ok && (a[0].eq_ignore_ascii_case("none") || is_angle(a[0])) && a[1..].iter().all(|x| value(x));
    }
    alpha_ok && a.iter().all(|x| value(x))
}

/// `s.split(/\s+/)`
fn js_split_ws(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_ws = false;
    let mut ws_start = 0;
    for (i, c) in s.char_indices() {
        if is_js_space(c) {
            if !in_ws {
                in_ws = true;
                ws_start = i;
            }
        } else if in_ws {
            out.push(&s[start..ws_start]);
            start = i;
            in_ws = false;
        }
    }
    if in_ws {
        out.push(&s[start..ws_start]);
        out.push("");
    } else {
        out.push(&s[start..]);
    }
    out
}

/// what `CSS.supports('color', c)` answers for the colours the box line can pass
pub(crate) fn is_css_color(c: &str) -> bool {
    let lower = c.to_lowercase();
    if COLOR_KEYWORDS.contains(&lower.as_str()) || SYSTEM_COLORS.contains(&lower.as_str()) {
        return true;
    }
    for (name, hsl) in [("rgba(", false), ("rgb(", false), ("hsla(", true), ("hsl(", true)] {
        if let Some(rest) = lower.strip_prefix(name) {
            if let Some(body) = rest.strip_suffix(')') {
                return color_args(hsl, body);
            }
            return false;
        }
    }
    !lower.is_empty() && lower.bytes().all(|b| b.is_ascii_lowercase()) && is_named_color(&lower)
}

struct BoxData {
    text: Option<String>,
    color: String,
    wrap: Option<bool>,
}

/// v12 `parseBoxData`: the colour first, the title after it
fn parse_box_data(s: &str) -> BoxData {
    let mut color = "transparent".to_string();
    let mut title: Option<String> = None;
    let line = !s.chars().any(|c| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'));
    if line {
        let mut split: Option<usize> = None;
        let fnl = ["rgba", "rgb", "hsla", "hsl"].iter().find(|f| s.starts_with(**f)).map(|f| f.len());
        if let Some(fl) = fnl {
            // `rgba` is tried before `rgb`: the regex alternation takes the first that matches
            let mut j = fl;
            while j < s.len() {
                let c = s[j..].chars().next().unwrap();
                if is_js_space(c) {
                    j += c.len_utf8();
                } else {
                    break;
                }
            }
            if let Some(close) = s.rfind(')') {
                if s[j..].starts_with('(') && close > j {
                    split = Some(close + 1);
                }
            }
        }
        let split = split.unwrap_or_else(|| s.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count());
        let head = &s[..split];
        let tail = &s[split..];
        if !head.is_empty() {
            color = js_trim(head).to_string();
        }
        if !tail.is_empty() {
            title = Some(js_trim(tail).to_string());
        }
    }
    if !is_css_color(&color) {
        color = "transparent".into();
        title = Some(js_trim(s).to_string());
    }
    let Some(title) = title else { return BoxData { text: None, color, wrap: None } };
    let w = parse_message(&title);
    BoxData { text: (!w.text.is_empty()).then_some(w.text), color, wrap: w.wrap }
}

/// `&equals;` and `&amp;` back to `=` and `&`
fn unescape_menu(t: &str) -> String {
    t.replace("&equals;", "=").replace("&amp;", "&")
}

fn decode_value(v: Value) -> Value {
    match v {
        Value::String(s) => Value::String(decode_placeholders(&s).into_owned()),
        Value::Array(a) => Value::Array(a.into_iter().map(decode_value).collect()),
        Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (decode_placeholders(&k).into_owned(), decode_value(v))).collect()),
        other => other,
    }
}

/// JS-style `slice(a, b)` over UTF-16 units
fn slice16(u: &[u16], a: isize, b: isize) -> String {
    let n = u.len() as isize;
    let norm = |x: isize| if x < 0 { (n + x).max(0) } else { x.min(n) };
    let (a, b) = (norm(a), norm(b));
    if a >= b {
        return String::new();
    }
    String::from_utf16_lossy(&u[a as usize..b as usize])
}

/// what `links` / `link` / `properties` carry, as v12 merged it into the participant
struct MenuData {
    links: Option<Map<String, Value>>,
    properties: Option<Map<String, Value>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Links,
    Link,
    Properties,
    Details,
}

fn menu_data(kind: Menu, written: &str) -> Option<MenuData> {
    if kind == Menu::Details {
        return Some(MenuData { links: None, properties: None });
    }
    if kind == Menu::Link {
        // `link A: label @ url`: split as v12's `addALink` did (the character before `@` is dropped)
        let u: Vec<u16> = written.encode_utf16().collect();
        let sep = u.iter().position(|&c| c == b'@' as u16).map_or(-1, |p| p as isize);
        let t = unescape_menu(written);
        let tu: Vec<u16> = t.encode_utf16().collect();
        let key = slice16(&tu, 0, sep - 1);
        let val = slice16(&tu, sep + 1, tu.len() as isize);
        let mut m = Map::new();
        m.insert(decode_placeholders(js_trim(&key)).into_owned(), Value::String(decode_placeholders(js_trim(&val)).into_owned()));
        return Some(MenuData { links: Some(m), properties: None });
    }
    let text = if kind == Menu::Links { unescape_menu(written) } else { written.to_string() };
    let value: Value = serde_json::from_str(&text).ok()?;
    let mut merged = Map::new();
    match value {
        Value::String(s) => {
            for (i, u) in s.encode_utf16().enumerate() {
                merged.insert(i.to_string(), Value::String(String::from_utf16_lossy(&[u])));
            }
        }
        Value::Array(a) => {
            for (i, v) in a.into_iter().enumerate() {
                merged.insert(i.to_string(), v);
            }
        }
        Value::Object(m) => merged = m,
        _ => {}
    }
    let Value::Object(out) = decode_value(Value::Object(merged)) else { unreachable!() };
    Some(if kind == Menu::Links { MenuData { links: Some(out), properties: None } } else { MenuData { links: None, properties: Some(out) } })
}

const KINDS: [&str; 8] = ["participant", "actor", "boundary", "control", "entity", "database", "collections", "queue"];

struct PData {
    kind: Option<&'static str>,
    alias: Option<String>,
}

/// the `@{ … }` data: YAML in braces when it is one line; `type` and `alias` are read from it
fn participant_data(text: &str) -> R<PData> {
    let t = if text.contains('\n') { format!("{text}\n") } else { format!("{{\n{text}\n}}") };
    let value = yaml::parse(&t, "").map_err(|e| format!("The participant data is not valid YAML: {e}"))?;
    let mut out = PData { kind: None, alias: None };
    let Value::Object(m) = value else { return Ok(out) };
    match m.get("type") {
        Some(Value::String(s)) if KINDS.contains(&s.as_str()) => out.kind = KINDS.iter().find(|k| **k == s).copied(),
        None | Some(Value::Null) => {}
        Some(_) => out.kind = Some("participant"),
    }
    if let Some(Value::String(a)) = m.get("alias") {
        if !a.is_empty() {
            out.alias = Some(a.clone());
        }
    }
    Ok(out)
}

fn arrow_name(k: K) -> &'static str {
    match k {
        K::SolidOpenArrow => "solid_open",
        K::DottedOpenArrow => "dotted_open",
        K::SolidArrow => "solid",
        K::SolidArrowTop => "solid_top",
        K::SolidArrowBottom => "solid_bottom",
        K::StickArrowTop => "stick_top",
        K::StickArrowBottom => "stick_bottom",
        K::SolidArrowTopDotted => "solid_top_dotted",
        K::SolidArrowBottomDotted => "solid_bottom_dotted",
        K::StickArrowTopDotted => "stick_top_dotted",
        K::StickArrowBottomDotted => "stick_bottom_dotted",
        K::SolidArrowTopReverse => "solid_arrow_top_reverse",
        K::SolidArrowBottomReverse => "solid_arrow_bottom_reverse",
        K::StickArrowTopReverse => "stick_arrow_top_reverse",
        K::StickArrowBottomReverse => "stick_arrow_bottom_reverse",
        K::SolidArrowTopReverseDotted => "solid_arrow_top_reverse_dotted",
        K::SolidArrowBottomReverseDotted => "solid_arrow_bottom_reverse_dotted",
        K::StickArrowTopReverseDotted => "stick_arrow_top_reverse_dotted",
        K::StickArrowBottomReverseDotted => "stick_arrow_bottom_reverse_dotted",
        K::BidirectionalSolidArrow => "bidirectional_solid",
        K::DottedArrow => "dotted",
        K::BidirectionalDottedArrow => "bidirectional_dotted",
        K::SolidCross => "solid_cross",
        K::DottedCross => "dotted_cross",
        K::SolidPoint => "solid_point",
        K::DottedPoint => "dotted_point",
        _ => "solid",
    }
}

fn fragment_name(k: K) -> Option<&'static str> {
    Some(match k {
        K::Loop => "loop",
        K::Alt => "alt",
        K::Opt => "opt",
        K::Par => "par",
        K::ParOver => "par_over",
        K::Critical => "critical",
        K::Break => "break",
        _ => return None,
    })
}

fn section_of(fragment: &str) -> Option<K> {
    match fragment {
        "alt" => Some(K::Else),
        "par" | "par_over" => Some(K::And),
        "critical" => Some(K::Option),
        _ => None,
    }
}

enum Frame {
    Fragment { fragment: &'static str, sections: Vec<Section> },
    Rect { color: String, statements: Vec<Statement> },
    Box,
}

struct Decl {
    id: String,
    kind: Option<&'static str>,
    description: Option<Wrapped>,
    data_alias: Option<String>,
}

pub(crate) struct Builder {
    participants: Vec<Participant>,
    index: HashMap<String, usize>,
    boxes: Vec<SeqBox>,
    current_box: Option<usize>,
    last_created: Option<String>,
    last_destroyed: Option<String>,
    active: HashMap<String, i32>,
    messages: usize,
    top: Vec<Statement>,
    frames: Vec<Frame>,
    title: Option<String>,
    acc_title: String,
    acc_descr: String,
}

impl Builder {
    fn new() -> Self {
        Builder { participants: Vec::new(), index: HashMap::new(), boxes: Vec::new(), current_box: None, last_created: None, last_destroyed: None, active: HashMap::new(), messages: 0, top: Vec::new(), frames: Vec::new(), title: None, acc_title: String::new(), acc_descr: String::new() }
    }

    /// the statement list being filled: the innermost block's current section
    fn list(&mut self) -> &mut Vec<Statement> {
        for f in self.frames.iter_mut().rev() {
            match f {
                Frame::Fragment { sections, .. } => return &mut sections.last_mut().unwrap().statements,
                Frame::Rect { statements, .. } => return statements,
                Frame::Box => {}
            }
        }
        &mut self.top
    }

    fn description(d: &Decl) -> Option<Wrapped> {
        match (&d.description, &d.data_alias) {
            (_, None) => d.description.as_ref().map(|w| Wrapped { text: w.text.clone(), wrap: w.wrap }),
            (Some(w), Some(_)) if w.text != d.id => Some(Wrapped { text: w.text.clone(), wrap: w.wrap }),
            (w, Some(alias)) => Some(Wrapped { text: alias.clone(), wrap: w.as_ref().and_then(|w| w.wrap) }),
        }
    }

    /// adds or redeclares a participant (v12 `addActor`); returns its index
    fn add(&mut self, d: &Decl, max_nodes: usize) -> R<usize> {
        let mut description = Self::description(d);
        let old = self.index.get(&d.id).copied();
        // the box it ends up in, checking that it is in one box only
        let cur = self.current_box;
        let box_index = match old {
            None => cur,
            Some(o) => {
                if let (Some(c), Some(ob)) = (cur, self.participants[o].box_index) {
                    if ob != c {
                        return Err(format!("`{}` is already in the box `{}`: a participant can be in one box only.", d.id, self.boxes[ob].label));
                    }
                }
                self.participants[o].box_index.or(cur)
            }
        };
        if let Some(o) = old {
            self.participants[o].box_index = box_index;
            if description.is_none() {
                return Ok(o);
            }
        }
        if d.kind.is_none() {
            description = None;
        }
        let at = match old {
            Some(o) => o,
            None => {
                self.participants.push(Participant { id: d.id.clone(), label: d.id.clone(), kind: "participant".into(), wrap: None, box_index: None, created_by: None, destroyed_by: None, links: None, properties: None });
                self.participants.len() - 1
            }
        };
        let p = &mut self.participants[at];
        p.links = None;
        p.properties = None;
        p.label = description.as_ref().map_or_else(|| d.id.clone(), |w| w.text.clone());
        p.kind = d.kind.unwrap_or("participant").to_string();
        p.wrap = description.as_ref().and_then(|w| w.wrap);
        p.box_index = box_index;
        if old.is_none() {
            self.index.insert(d.id.clone(), at);
            if self.participants.len() > max_nodes {
                return Err(format!("The diagram has {} participants, over the limit of {max_nodes}.", self.participants.len()));
            }
        }
        if let Some(b) = self.current_box {
            self.boxes[b].participants.push(d.id.clone());
        }
        Ok(at)
    }

    fn mention(&mut self, id: &str, max_nodes: usize) -> R<()> {
        self.add(&Decl { id: id.to_string(), kind: None, description: None, data_alias: None }, max_nodes).map(|_| ())
    }

    fn message(&mut self, m: Message, max_edges: usize) -> R<()> {
        let ord = self.messages;
        if let Some(created) = self.last_created.take() {
            if m.to == created {
                if let Some(&p) = self.index.get(&created) {
                    self.participants[p].created_by = Some(ord);
                }
            } else {
                return Err(format!("`{created}` is created here, so the next message must go to it."));
            }
        } else if let Some(destroyed) = self.last_destroyed.take() {
            if m.to == destroyed || m.from == destroyed {
                if let Some(&p) = self.index.get(&destroyed) {
                    self.participants[p].destroyed_by = Some(ord);
                }
            } else {
                return Err(format!("`{destroyed}` is destroyed here, so the next message must come from it or go to it."));
            }
        }
        self.list().push(Statement::Message(m));
        self.messages += 1;
        if self.messages > max_edges {
            return Err(format!("The diagram has {} messages, over the limit of {max_edges}.", self.messages));
        }
        Ok(())
    }

    fn activate(&mut self, id: &str) {
        *self.active.entry(id.to_string()).or_insert(0) += 1;
    }

    fn deactivate(&mut self, id: &str) -> R<()> {
        let n = self.active.get(id).copied().unwrap_or(0);
        if n < 1 {
            return Err(format!("`{id}` is not active here, so it cannot be deactivated: activate it first, with `activate {id}` or a `+` message."));
        }
        self.active.insert(id.to_string(), n - 1);
        Ok(())
    }

    fn menu(&mut self, id: &str, data: &MenuData) {
        let Some(&p) = self.index.get(id) else { return };
        let p = &mut self.participants[p];
        if let Some(l) = &data.links {
            let mut merged = p.links.take().unwrap_or_default();
            for (k, v) in l {
                merged.insert(k.clone(), v.clone());
            }
            p.links = Some(merged);
        }
        if let Some(l) = &data.properties {
            let mut merged = p.properties.take().unwrap_or_default();
            for (k, v) in l {
                merged.insert(k.clone(), v.clone());
            }
            p.properties = Some(merged);
        }
    }

    fn finish(mut self, fm_title: Option<String>) -> Document {
        if self.title.as_deref().is_none_or(str::is_empty) {
            if let Some(t) = fm_title {
                self.title = Some(t);
            }
        }
        Document { participants: self.participants, boxes: self.boxes, statements: self.top, title: self.title, acc_title: self.acc_title, acc_descr: self.acc_descr }
    }
}

pub(crate) struct Parser<'a> {
    text: &'a str,
    toks: &'a [Tok],
    i: usize,
    b: Builder,
    limits: &'a Limits,
}

pub(crate) fn parse_tokens(text: &str, toks: &[Tok], limits: &Limits, fm_title: Option<String>) -> R<Document> {
    let mut p = Parser { text, toks, i: 0, b: Builder::new(), limits };
    p.header()?;
    p.document()?;
    Ok(p.b.finish(fm_title))
}

impl<'a> Parser<'a> {
    fn k(&self) -> K {
        self.toks.get(self.i).map_or(K::Stop, |t| t.k)
    }

    fn k_at(&self, i: usize) -> K {
        self.toks.get(i).map_or(K::Stop, |t| t.k)
    }

    /// a token's text as v12 saw it (entities decoded)
    fn val(&self, i: usize) -> Cow<'a, str> {
        let t = &self.toks[i];
        decode_placeholders(&self.text[t.s as usize..t.e as usize])
    }

    /// a token's text with the placeholders kept
    fn written(&self, i: usize) -> &'a str {
        let t = &self.toks[i];
        &self.text[t.s as usize..t.e as usize]
    }

    fn line_of(&self, i: usize) -> usize {
        let at = self.toks.get(i).map_or(self.text.len(), |t| t.s as usize);
        self.text[..at].bytes().filter(|&b| b == b'\n').count() + 1
    }

    fn fail<T>(&self, want: &str) -> R<T> {
        let found = match self.toks.get(self.i) {
            None => "the end of the text".to_string(),
            Some(t) if matches!(t.k, K::Eof) => "the end of the text".to_string(),
            Some(t) if t.k.is_line_end() => "a line break".to_string(),
            Some(t) => format!("`{}`", &self.text[t.s as usize..t.e as usize]),
        };
        Err(format!("Error at line {}: Expected {want}, got {found}.", self.line_of(self.i)))
    }

    fn expect(&mut self, k: K, want: &str) -> R<usize> {
        if self.k() != k {
            return self.fail(want);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// jison's `NEWLINE` after a statement
    fn separator(&mut self) -> R<()> {
        if !self.k().is_line_end() {
            return self.fail("a line break or `;`");
        }
        self.i += 1;
        Ok(())
    }

    /// a participant id (jison `actor`: `ACTOR`, or the `link` keyword when `link_ok`)
    fn actor(&mut self, link_ok: bool) -> R<String> {
        let k = self.k();
        if k != K::Actor && !(link_ok && k == K::Link) {
            return self.fail("a participant id");
        }
        self.i += 1;
        Ok(self.val(self.i - 1).into_owned())
    }

    fn header(&mut self) -> R<()> {
        while self.k().is_line_end() {
            self.i += 1;
        }
        if self.k() != K::Sd {
            return self.fail("`sequenceDiagram`");
        }
        self.i += 1;
        Ok(())
    }

    fn document(&mut self) -> R<()> {
        loop {
            let k = self.k();
            if k == K::Stop {
                break;
            }
            let in_box = matches!(self.b.frames.last(), Some(Frame::Box));
            if k.is_line_end() || (k == K::Invalid && !in_box) {
                self.i += 1;
            } else if k == K::End {
                self.close()?;
            } else if in_box {
                self.box_line()?;
            } else if matches!(k, K::Else | K::And | K::Option) {
                self.section(k)?;
            } else {
                self.statement()?;
            }
        }
        if let Some(f) = self.b.frames.last() {
            let word = match f {
                Frame::Fragment { fragment, .. } => fragment,
                Frame::Rect { .. } => "rect",
                Frame::Box => "box",
            };
            return Err(format!("Unclosed `{word}`: the block has no `end`. Add `end` to close it."));
        }
        Ok(())
    }

    fn statement(&mut self) -> R<()> {
        let k = self.k();
        match k {
            K::Participant | K::ParticipantActor | K::Destroy => self.participant_statement(false),
            K::Create => {
                self.i += 1;
                if !matches!(self.k(), K::Participant | K::ParticipantActor | K::Destroy) {
                    return self.fail("a participant line such as `participant A`");
                }
                self.participant_statement(true)
            }
            K::Actor => self.signal(),
            K::Link if self.k_at(self.i + 1).is_arrow() || self.k_at(self.i + 1) == K::Parens => self.signal(),
            K::Note => self.note(),
            K::Links | K::Link | K::Properties | K::Details => self.menu(),
            K::Activate | K::Deactivate => self.activation(),
            K::Autonumber => self.autonumber(),
            K::Title | K::LegacyTitle | K::AccTitle | K::AccDescr | K::AccDescrMultilineValue => self.text_statement(),
            K::Loop | K::Alt | K::Opt | K::Par | K::ParOver | K::Critical | K::Break | K::Rect | K::Box => self.open(),
            _ => self.fail("a statement such as `participant` or `loop`"),
        }
    }

    fn participant_statement(&mut self, create: bool) -> R<()> {
        let kw = self.k();
        self.i += 1;
        let name = self.actor(kw == K::Destroy)?;
        let mut data: Option<String> = None;
        let mut alias: Option<Wrapped> = None;
        if kw != K::Destroy {
            if self.k() == K::ConfigStart {
                self.i += 1;
                let c = self.expect(K::ConfigContent, "the participant data")?;
                self.expect(K::ConfigEnd, "`}`")?;
                data = Some(js_trim(&self.val(c)).to_string());
            }
            if self.k() == K::As {
                self.i += 1;
                let r = self.expect(K::RestOfLine, "text")?;
                alias = Some(parse_message(&self.val(r)));
            }
        }
        self.separator()?;
        if kw == K::Destroy && !create {
            self.b.last_destroyed = Some(name);
            return Ok(());
        }
        let kind = match kw {
            K::Participant => Some("participant"),
            K::ParticipantActor => Some("actor"),
            _ => None,
        };
        let mut decl = Decl { id: name.clone(), kind, description: alias, data_alias: None };
        if let Some(d) = data {
            let pd = participant_data(&d)?;
            if pd.kind.is_some() {
                decl.kind = pd.kind;
            }
            decl.data_alias = pd.alias;
        }
        if create {
            if self.b.index.contains_key(&name) {
                return Err(format!("`{name}` already exists, so it cannot be created here: give the created participant another id and use `as` for its label."));
            }
            self.b.last_created = Some(name);
        }
        self.b.add(&decl, self.limits.max_nodes)?;
        Ok(())
    }

    fn signal(&mut self) -> R<()> {
        let from = self.actor(true)?;
        let mut central: Option<&'static str> = None;
        let mut activation: Option<&'static str> = None;
        if self.k() == K::Parens {
            self.i += 1;
            central = Some("from");
        }
        if !self.k().is_arrow() {
            return self.fail("an arrow such as `->>`");
        }
        let arrow = arrow_name(self.k());
        self.i += 1;
        let k = self.k();
        if k == K::Parens {
            self.i += 1;
            central = Some(if central.is_some() { "both" } else { "to" });
        } else if central.is_none() && (k == K::Plus || k == K::Minus) {
            self.i += 1;
            activation = Some(if k == K::Plus { "activate" } else { "deactivate" });
        }
        let to = self.actor(true)?;
        let txt = self.expect(K::Txt, "a message text such as `: Hello`")?;
        self.separator()?;
        self.b.mention(&from, self.limits.max_nodes)?;
        self.b.mention(&to, self.limits.max_nodes)?;
        let t = message_text(&self.val(txt));
        let m = Message { from: from.clone(), to: to.clone(), text: t.text, wrap: t.wrap, arrow, activation, central };
        self.b.message(m, self.limits.max_edges)?;
        match activation {
            Some("activate") => self.b.activate(&to),
            Some(_) => self.b.deactivate(&from)?,
            None => {}
        }
        Ok(())
    }

    fn note(&mut self) -> R<()> {
        self.i += 1;
        let where_ = self.k();
        let placement = match where_ {
            K::LeftOf => "left",
            K::RightOf => "right",
            K::Over => "over",
            _ => return self.fail("a note position such as `left of`"),
        };
        self.i += 1;
        let mut names = vec![self.actor(true)?];
        if where_ == K::Over && self.k() == K::Comma {
            self.i += 1;
            names.push(self.actor(true)?);
        }
        let txt = self.expect(K::Txt, "a message text such as `: Hello`")?;
        self.separator()?;
        for n in &names {
            self.b.mention(n, self.limits.max_nodes)?;
        }
        let t = message_text(&self.val(txt));
        self.b.list().push(Statement::Note(Note { placement, participants: names, text: t.text, wrap: t.wrap }));
        Ok(())
    }

    fn menu(&mut self) -> R<()> {
        let kind = match self.k() {
            K::Links => Menu::Links,
            K::Link => Menu::Link,
            K::Properties => Menu::Properties,
            _ => Menu::Details,
        };
        self.i += 1;
        let name = self.actor(true)?;
        let txt = self.expect(K::Txt, "a message text such as `: Hello`")?;
        self.separator()?;
        self.b.mention(&name, self.limits.max_nodes)?;
        // v12 worked on its entity placeholders, and decoded them at the end
        let written = message_text(self.written(txt)).text;
        if let Some(data) = menu_data(kind, &written) {
            self.b.menu(&name, &data);
        }
        Ok(())
    }

    fn activation(&mut self) -> R<()> {
        let active = self.k() == K::Activate;
        self.i += 1;
        let name = self.actor(true)?;
        self.separator()?;
        if active {
            self.b.activate(&name);
        } else {
            self.b.deactivate(&name)?;
        }
        self.b.list().push(Statement::Activation { participant: name, active });
        Ok(())
    }

    fn autonumber(&mut self) -> R<()> {
        self.i += 1;
        let mut start = None;
        let mut step = None;
        let mut visible = true;
        if self.k() == K::Off {
            self.i += 1;
            visible = false;
        } else if self.k() == K::Num {
            start = self.val(self.i).parse::<f64>().ok();
            self.i += 1;
            step = Some(1.0);
            if self.k() == K::Num {
                step = self.val(self.i).parse::<f64>().ok();
                self.i += 1;
            }
        }
        self.separator()?;
        self.b.list().push(Statement::Autonumber { start, step, visible });
        Ok(())
    }

    fn text_statement(&mut self) -> R<()> {
        let k = self.k();
        let i = self.i;
        self.i += 1;
        match k {
            K::Title | K::LegacyTitle => {
                let raw = self.val(i);
                let skip = if k == K::Title { 5 } else { 6 };
                let rest = &raw[skip..];
                let n = rest.chars().next().map_or(0, |c| c.len_utf8());
                self.b.title = Some(rest[n..].to_string());
            }
            K::AccTitle => {
                let v = self.expect(K::AccTitleValue, "text")?;
                self.b.acc_title = js_trim(&self.val(v)).to_string();
            }
            K::AccDescr => {
                let v = self.expect(K::AccDescrValue, "text")?;
                self.b.acc_descr = collapse_indent(js_trim(&self.val(v)));
            }
            _ => {
                self.b.acc_descr = collapse_indent(js_trim(&self.val(i)));
            }
        }
        Ok(())
    }

    fn open(&mut self) -> R<()> {
        let k = self.k();
        self.i += 1;
        let r = self.expect(K::RestOfLine, "text")?;
        let text = self.val(r);
        if let Some(fragment) = fragment_name(k) {
            let label = parse_message(&text);
            self.b.frames.push(Frame::Fragment { fragment, sections: vec![Section { label: label.text, wrap: label.wrap, statements: Vec::new() }] });
        } else if k == K::Rect {
            self.b.frames.push(Frame::Rect { color: parse_message(&text).text, statements: Vec::new() });
        } else {
            let d = parse_box_data(&text);
            self.b.boxes.push(SeqBox { label: d.text.unwrap_or_default(), color: (d.color != "transparent").then_some(d.color), wrap: d.wrap, participants: Vec::new() });
            self.b.current_box = Some(self.b.boxes.len() - 1);
            self.b.frames.push(Frame::Box);
        }
        if self.b.frames.len() == self.limits.max_depth.saturating_add(1) {
            return Err(format!("Blocks are nested {} deep here, over the limit of {}.", self.b.frames.len(), self.limits.max_depth));
        }
        Ok(())
    }

    fn section(&mut self, k: K) -> R<()> {
        let ok = matches!(self.b.frames.last(), Some(Frame::Fragment { fragment, .. }) if section_of(fragment) == Some(k));
        if !ok {
            return Err(format!("Error at line {}: Unexpected section keyword: it divides `alt`, `par`, `par_over` or `critical` blocks only.", self.line_of(self.i)));
        }
        self.i += 1;
        let r = self.expect(K::RestOfLine, "text")?;
        let label = parse_message(&self.val(r));
        if let Some(Frame::Fragment { sections, .. }) = self.b.frames.last_mut() {
            sections.push(Section { label: label.text, wrap: label.wrap, statements: Vec::new() });
        }
        Ok(())
    }

    fn close(&mut self) -> R<()> {
        let Some(frame) = self.b.frames.pop() else {
            return Err(format!("Error at line {}: Unexpected `end`: there is no open block (`loop`, `alt`, `box`, …) to close here.", self.line_of(self.i)));
        };
        self.i += 1;
        let st = match frame {
            Frame::Box => {
                self.b.current_box = None;
                return Ok(());
            }
            Frame::Fragment { fragment, sections } => Statement::Fragment { fragment, sections },
            Frame::Rect { color, statements } => Statement::Rect { color, statements },
        };
        self.b.list().push(st);
        Ok(())
    }

    /// the `box … end` body: participant lines and line breaks only (jison `box_section`)
    fn box_line(&mut self) -> R<()> {
        if matches!(self.k(), K::Participant | K::ParticipantActor | K::Destroy) {
            return self.participant_statement(false);
        }
        Err(format!("Error at line {}: Unclosed `box`: a box holds participant lines only, and this line comes before its `end`. Add `end` after its participants.", self.line_of(self.i)))
    }
}

/// `.replace(/\n\s+/g, '\n')`
fn collapse_indent(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.char_indices().peekable();
    while let Some((_, c)) = it.next() {
        out.push(c);
        if c == '\n' {
            while let Some(&(_, d)) = it.peek() {
                if is_js_space(d) {
                    it.next();
                } else {
                    break;
                }
            }
        }
    }
    out
}
