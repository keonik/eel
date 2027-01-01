use super::{Attrs, Graph, Subgraph, Value};
use crate::flow::{Built, plain_label};
use crate::flowchart::LabelType;
use crate::flowdraw::{self, Cluster, Edge, Flow, Head, Node, Shape, Stroke, Style};
use crate::layered;
use crate::text::Metrics;

const NAMED_COLORS: &str = "aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue blueviolet brown burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson cyan darkblue darkcyan darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta darkolivegreen darkorange darkorchid darkred darksalmon darkseagreen darkslateblue darkslategray darkslategrey darkturquoise darkviolet deeppink deepskyblue dimgray dimgrey dodgerblue firebrick floralwhite forestgreen fuchsia gainsboro ghostwhite gold goldenrod gray green greenyellow grey honeydew hotpink indianred indigo ivory khaki lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral lightcyan lightgoldenrodyellow lightgray lightgreen lightgrey lightpink lightsalmon lightseagreen lightskyblue lightslategray lightslategrey lightsteelblue lightyellow lime limegreen linen magenta maroon mediumaquamarine mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue mediumspringgreen mediumturquoise mediumvioletred midnightblue mintcream mistyrose moccasin navajowhite navy oldlace olive olivedrab orange orangered orchid palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff peru pink plum powderblue purple red rosybrown royalblue saddlebrown salmon sandybrown seagreen seashell sienna silver skyblue slateblue slategray slategrey snow springgreen steelblue tan teal thistle tomato turquoise violet wheat white whitesmoke yellow yellowgreen";

fn hsv(h: f32, s: f32, v: f32) -> String {
    let (h, s, v) = ((h.rem_euclid(1.0)) * 6.0, s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    let (sector, f) = (h.floor(), h.fract());
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match sector as u32 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let byte = |x: f32| (x * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

fn color(spec: &str) -> Option<String> {
    let first = spec.split([':', ';']).next().unwrap_or_default().trim();
    let name = first.rsplit('/').next().unwrap_or_default().to_ascii_lowercase();
    if let Some(hex) = name.strip_prefix('#') {
        return (matches!(hex.len(), 3 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| name.clone());
    }
    if name == "transparent" || name == "none" || name == "invis" {
        return Some("none".into());
    }
    let parts: Vec<f32> = name.split([',', ' ']).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect();
    if parts.len() == 3 {
        return Some(hsv(parts[0], parts[1], parts[2]));
    }
    let known = |n: &str| NAMED_COLORS.split(' ').any(|c| c == n);
    if known(&name) {
        return Some(name);
    }
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let level: Option<f32> = name[base.len()..].parse().ok();
    match (base, level) {
        ("gray" | "grey", Some(n)) if n <= 100.0 => Some(hsv(0.0, 0.0, n / 100.0)),
        (_, Some(_)) if known(base) => Some(base.to_string()),
        _ => None,
    }
}

struct Names<'a> {
    node: &'a str,
    graph: &'a str,
    edge: &'a str,
    tail: &'a str,
    head: &'a str,
}

fn expand(text: &str, names: &Names) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'l' | 'r') => out.push('\n'),
            Some('N') => out.push_str(names.node),
            Some('G') => out.push_str(names.graph),
            Some('E') => out.push_str(names.edge),
            Some('T') => out.push_str(names.tail),
            Some('H') => out.push_str(names.head),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn record_fields(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    let mut in_port = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some(e @ ('{' | '}' | '|' | '<' | '>' | ' ')) => out.push(e),
                Some(e) => {
                    out.push('\\');
                    out.push(e);
                }
                None => {}
            },
            '<' => in_port = true,
            '>' => in_port = false,
            '{' | '}' => {}
            '|' => out.push('\n'),
            c if !in_port => out.push(c),
            _ => {}
        }
    }
    out
}

fn tidy(text: &str) -> String {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

fn html(text: &str) -> String {
    let flat = text.replace(['\n', '\r', '\t'], " ");
    let mut broken = String::with_capacity(flat.len());
    let mut rest = flat.as_str();
    while let Some(at) = rest.find('<') {
        let (before, tag) = rest.split_at(at);
        broken.push_str(before);
        let end = tag.find('>').map_or(tag.len(), |e| e + 1);
        let lower = tag[..end].to_ascii_lowercase();
        if lower.starts_with("</tr") || lower.starts_with("<br") || lower.starts_with("<hr") {
            broken.push_str("<br>");
        } else if lower.starts_with("</td") {
            broken.push(' ');
        } else {
            broken.push_str(&tag[..end]);
        }
        rest = &tag[end..];
    }
    broken.push_str(rest);
    tidy(&plain_label(&broken, LabelType::Text)).split('\n').map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")
}

fn label(value: &Value, names: &Names) -> String {
    if value.html { html(&value.text) } else { tidy(&expand(&value.text, names)) }
}

fn has_style(attrs: &Attrs, wanted: &str) -> bool {
    attrs.text("style").split(',').any(|s| s.trim() == wanted)
}

struct Skipped(usize);

impl Skipped {
    fn color(&mut self, attrs: &Attrs, key: &str) -> Option<String> {
        let spec = attrs.text(key);
        if spec.is_empty() {
            return None;
        }
        let found = color(spec);
        self.0 += usize::from(found.is_none());
        found
    }

    fn outline(&mut self, attrs: &Attrs) -> Style {
        let mut style = Style { stroke: self.color(attrs, "color"), color: self.color(attrs, "fontcolor"), ..Default::default() };
        if let Ok(width) = attrs.text("penwidth").parse::<f32>() {
            style.stroke_width = Some(format!("{}", width.clamp(0.0, 12.0)));
        }
        if has_style(attrs, "dashed") {
            style.dash = Some("5 4".into());
        } else if has_style(attrs, "dotted") {
            style.dash = Some("2 3".into());
        }
        style
    }
}

fn shape(attrs: &Attrs) -> Shape {
    let rounded = has_style(attrs, "rounded");
    match attrs.text("shape").to_ascii_lowercase().as_str() {
        "box" | "rect" | "rectangle" | "square" | "msquare" | "record" | "mrecord" | "folder" | "tab" | "component" | "box3d" if rounded => Shape::Round,
        "box" | "rect" | "rectangle" | "square" | "msquare" | "record" | "folder" | "tab" | "component" | "box3d" => Shape::Rect,
        "mrecord" => Shape::Round,
        "circle" | "mcircle" => Shape::Circle,
        "doublecircle" => Shape::DoubleCircle,
        "diamond" | "mdiamond" => Shape::Diamond,
        "hexagon" | "septagon" | "octagon" | "doubleoctagon" | "tripleoctagon" | "pentagon" => Shape::Hexagon,
        "parallelogram" => Shape::LeanRight,
        "trapezium" => Shape::Trapezoid,
        "invtrapezium" => Shape::InvTrapezoid,
        "cylinder" => Shape::Cylinder,
        "note" => Shape::NotchRect,
        "cds" | "rarrow" => Shape::Odd,
        "triangle" => Shape::Tri,
        "invtriangle" => Shape::FlipTri,
        "plaintext" | "plain" | "none" | "underline" => Shape::Text,
        "point" => Shape::FilledCircle,
        _ => Shape::Ellipse,
    }
}

fn head(name: &str) -> Head {
    match name {
        "none" => Head::None,
        "dot" | "odot" => Head::Circle,
        "tee" => Head::Cross,
        _ => Head::Arrow,
    }
}

fn is_cluster(s: &Subgraph) -> bool {
    s.name.as_ref().is_some_and(|n| n.starts_with("cluster")) || s.attrs.text("cluster") == "true"
}

struct Clusters {
    drawn: Vec<Cluster>,
    layout: Vec<layered::Cluster>,
    of_node: Vec<Option<usize>>,
    named: std::collections::HashMap<String, usize>,
}

fn clusters(graph: &Graph, m: &Metrics, skipped: &mut Skipped) -> Clusters {
    let found: Vec<usize> = (0..graph.subgraphs.len()).filter(|i| is_cluster(&graph.subgraphs[*i]) && !graph.subgraphs[*i].nodes.is_empty()).collect();
    let mut index = vec![None; graph.subgraphs.len()];
    for (new, old) in found.iter().enumerate() {
        index[*old] = Some(new);
    }
    let parent: Vec<Option<usize>> = found
        .iter()
        .map(|old| {
            let mut at = graph.subgraphs[*old].parent;
            while let Some(p) = at {
                if index[p].is_some() {
                    return index[p];
                }
                at = graph.subgraphs[p].parent;
            }
            None
        })
        .collect();
    let mut depth = vec![0; found.len()];
    for c in 0..found.len() {
        depth[c] = parent[c].map_or(0, |p| depth[p] + 1);
    }
    let mut deepest_first: Vec<usize> = (0..found.len()).collect();
    deepest_first.sort_by_key(|c| std::cmp::Reverse(depth[*c]));
    let mut of_node = vec![None; graph.nodes.len()];
    for c in deepest_first {
        for n in &graph.subgraphs[found[c]].nodes {
            of_node[*n].get_or_insert(c);
        }
    }
    let graph_name = graph.name.as_deref().unwrap_or_default();
    let mut out = Clusters { drawn: vec![], layout: vec![], of_node, named: Default::default() };
    for (c, old) in found.iter().enumerate() {
        let s = &graph.subgraphs[*old];
        let names = Names { node: "", graph: graph_name, edge: "", tail: "", head: "" };
        let title = s.attrs.get("label").map(|v| label(v, &names)).unwrap_or_default();
        let width = title.lines().map(|l| m.width(l, flowdraw::FONT)).fold(0.0, f32::max);
        let mut style = skipped.outline(&s.attrs);
        style.fill = skipped.color(&s.attrs, "bgcolor").or_else(|| skipped.color(&s.attrs, "fillcolor"));
        if style.fill.is_none() && has_style(&s.attrs, "filled") {
            style.fill = style.stroke.clone();
        }
        out.layout.push(layered::Cluster {
            nodes: (0..graph.nodes.len()).filter(|n| out.of_node[*n] == Some(c)).collect(),
            children: (0..found.len()).filter(|child| parent[*child] == Some(c)).collect(),
            pad: 16.0,
            title: (width + 8.0, if title.is_empty() { 0.0 } else { 22.0 }),
        });
        out.drawn.push(Cluster { title, style });
        if let Some(name) = &s.name {
            out.named.insert(name.clone(), c);
        }
    }
    out
}

pub fn built(graph: &Graph, m: &Metrics) -> (Built, Vec<String>) {
    let mut skipped = Skipped(0);
    let graph_name = graph.name.as_deref().unwrap_or_default();
    let nodes: Vec<Node> = graph
        .nodes
        .iter()
        .map(|n| {
            let names = Names { node: &n.name, graph: graph_name, edge: "", tail: "", head: "" };
            let kind = n.attrs.text("shape").to_ascii_lowercase();
            let is_record = kind == "record" || kind == "mrecord";
            let mut text = match n.attrs.get("label") {
                None => n.name.clone(),
                Some(v) if is_record && !v.html => tidy(&expand(&record_fields(&v.text), &names)),
                Some(v) => label(v, &names),
            };
            let mut style = skipped.outline(&n.attrs);
            if has_style(&n.attrs, "filled") {
                style.fill = skipped.color(&n.attrs, "fillcolor").or_else(|| style.stroke.clone()).or_else(|| Some("lightgrey".into()));
            }
            let shape = shape(&n.attrs);
            if shape == Shape::FilledCircle {
                text.clear();
            }
            if has_style(&n.attrs, "invis") {
                style.stroke = Some("none".into());
                style.fill = Some("none".into());
                text.clear();
            }
            Node { id: n.name.clone(), label: text, shape, style }
        })
        .collect();

    let groups = clusters(graph, m, &mut skipped);
    let compound = graph.attrs.text("compound") == "true";
    let arrow = if graph.directed { "->" } else { "--" };
    let edges: Vec<Edge> = graph
        .edges
        .iter()
        .map(|e| {
            let (tail, to) = (graph.nodes[e.tail].name.as_str(), graph.nodes[e.head].name.as_str());
            let joined = format!("{tail}{arrow}{to}");
            let names = Names { node: "", graph: graph_name, edge: &joined, tail, head: to };
            let dir = e.attrs.text("dir");
            let dir = match dir {
                "" if graph.directed => "forward",
                "" => "none",
                d => d,
            };
            let end = |wanted: bool, key: &str| match e.attrs.text(key) {
                _ if !wanted => Head::None,
                "" => Head::Arrow,
                name => head(name),
            };
            let thick = has_style(&e.attrs, "bold") || e.attrs.text("penwidth").parse::<f32>().is_ok_and(|w| w >= 2.0);
            let stroke = if has_style(&e.attrs, "invis") {
                Stroke::Invisible
            } else if has_style(&e.attrs, "dashed") || has_style(&e.attrs, "dotted") {
                Stroke::Dotted
            } else if thick {
                Stroke::Thick
            } else {
                Stroke::Normal
            };
            let cluster_at = |key: &str| if compound { groups.named.get(e.attrs.text(key)).copied() } else { None };
            let mut style = skipped.outline(&e.attrs);
            style.dash = None;
            style.stroke_width = None;
            Edge {
                from: e.tail,
                to: e.head,
                stroke,
                start: end(dir == "back" || dir == "both", "arrowtail"),
                end: end(dir == "forward" || dir == "both", "arrowhead"),
                label: e.attrs.get("label").or_else(|| e.attrs.get("xlabel")).map(|v| label(v, &names)).unwrap_or_default(),
                style,
                from_cluster: cluster_at("ltail"),
                to_cluster: cluster_at("lhead"),
                curve: None,
                min_len: e.attrs.text("minlen").parse::<u32>().unwrap_or(1).clamp(1, 20),
            }
        })
        .collect();

    let direction = match graph.attrs.text("rankdir").to_ascii_uppercase().as_str() {
        "LR" => layered::Direction::LR,
        "RL" => layered::Direction::RL,
        "BT" => layered::Direction::BT,
        _ => layered::Direction::TB,
    };
    let mut notes = vec![];
    let ranked = graph.subgraphs.iter().filter(|s| !s.attrs.text("rank").is_empty()).count();
    if ranked > 0 {
        notes.push(format!("note: {ranked} rank constraints are not applied"));
    }
    if graph.nodes.iter().any(|n| n.attrs.get("label").is_some_and(|v| v.html)) {
        notes.push("note: HTML labels are drawn as plain text".to_string());
    }
    if skipped.0 > 0 {
        notes.push(format!("note: {} colors are not known and use the theme's", skipped.0));
    }
    (Built { flow: Flow { nodes, edges, clusters: groups.drawn }, direction, clusters: groups.layout, skipped: 0, default_curve: None, config_curve: None }, notes)
}
