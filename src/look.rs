//! Themes: one resolved set of colours (a [`Look`]) that every diagram type draws with.
//!
//! A look comes from three layers, each overriding the one before:
//!
//! 1. a preset (`--theme midnight`) or a theme file (`--theme brand.json`)
//! 2. the theme file's `themeVariables`
//! 3. the diagram's own `config` (front matter or `%%{init: …}%%`): `theme` and `themeVariables`
//!
//! The variables use Mermaid's names (`primaryColor`, `lineColor`, `background`, …), so a company's
//! existing Mermaid config (`mmdc -c config.json`) works as a eel theme file unchanged. Anything
//! a theme leaves out is derived from what it does set: give `base` one brand colour and you get a
//! whole, legible theme. Derived colours are checked against WCAG contrast and nudged until text
//! reads; colours you set yourself are used as given.

use serde_json::{Map, Value};

/// the presets, in the order `--help` lists them
pub const PRESETS: [&str; 11] = ["paper", "midnight", "blueprint", "sage", "ember", "mono", "base", "default", "forest", "dark", "neutral"];

/// how ER tables and class boxes pick their colour
#[derive(Clone, Debug, PartialEq)]
pub enum Accents {
    /// one colour for every box: the node colours
    None,
    /// a colour per box, picked from this list by a hash of the box's name
    List(Vec<String>),
    /// a hue per box from a hash of its name (Mermaid's `default` ER look)
    Hue,
    /// [`Accents::Hue`] on a dark background
    DarkHue,
}

#[derive(Clone, Debug)]
pub struct Look {
    pub dark: bool,
    /// canvas
    pub bg: String,
    /// text on the canvas: titles, edge labels, cluster titles
    pub text: String,
    /// edges and their markers
    pub line: String,
    pub node_fill: String,
    pub node_stroke: String,
    /// text inside nodes
    pub node_text: String,
    /// the box behind edge labels
    pub label_bg: String,
    pub cluster_fill: String,
    pub cluster_stroke: String,
    pub cluster_text: String,
    pub note_fill: String,
    pub note_stroke: String,
    pub note_text: String,
    /// ER attribute rows: odd rows (the body) and the alternating stripe
    pub row_odd: String,
    pub row_even: String,
    /// text in ER tables and class boxes (which sit on rows, not on the node colour)
    pub row_text: String,
    /// ER table header when boxes are not accented
    pub header: String,
    /// the PK / FK / UK marks, when a theme pins them
    pub mark: Option<String>,
    pub accents: Accents,
    /// accents for ER tables when they differ from class boxes (Mermaid's default hues tables)
    pub entity_accents: Accents,
    /// the SVG `font-family` (text is measured with Arimo, which is always the fallback)
    pub font: String,
    pub lines: Option<crate::lines::Lines>,
    pub curve: Option<String>,
}

/// a resolved box colour: header/fill, outline, stripe and mark, all legible with `ink`
pub struct BoxTone {
    pub fill: String,
    pub stroke: String,
    pub stripe: String,
    pub mark: String,
}

fn preset(name: &str) -> Option<&'static [(&'static str, &'static str)]> {
    // a preset lists only what it pins; everything else is derived (see `Look::from_vars`)
    Some(match name {
        // white canvas, white cards, slate ink; a colour per table
        "paper" => &[
            ("background", "#ffffff"),
            ("primaryColor", "#ffffff"),
            ("primaryBorderColor", "#c5ccd8"),
            ("primaryTextColor", "#18202f"),
            ("textColor", "#18202f"),
            ("lineColor", "#6b7589"),
            ("clusterBkg", "#f6f8fb"),
            ("clusterBorder", "#dce1ea"),
            ("attributeBackgroundColorEven", "#f8f9fb"),
            ("accents", "#4f63e0 #0e9384 #dc6a2c #9b4dd1 #c99400 #d6407a #2a8fd0 #5f8a1c"),
        ],
        // deep navy, raised cards, bright accents
        "midnight" => &[
            ("darkMode", "true"),
            ("background", "#0d1220"),
            ("primaryColor", "#161e33"),
            ("primaryBorderColor", "#36426a"),
            ("primaryTextColor", "#e6eaf4"),
            ("textColor", "#e6eaf4"),
            ("lineColor", "#8794b4"),
            ("edgeLabelBackground", "#1b2440"),
            ("clusterBkg", "#111a2d"),
            ("clusterBorder", "#29345a"),
            ("attributeBackgroundColorOdd", "#161e33"),
            ("attributeBackgroundColorEven", "#1a2340"),
            ("noteBkgColor", "#3a3420"),
            ("noteBorderColor", "#c9a43a"),
            ("noteTextColor", "#f5ecc8"),
            ("accents", "#7c95ff #34d3b0 #ff9f5a #cf8bff #f2cc4d #ff79a6 #5ac3ff #a6d65a"),
        ],
        // drafting-table blue, white linework, one colour throughout
        "blueprint" => &[
            ("darkMode", "true"),
            ("background", "#0f3a66"),
            ("primaryColor", "#134576"),
            ("primaryBorderColor", "#b7d4f2"),
            ("primaryTextColor", "#f2f8ff"),
            ("textColor", "#f2f8ff"),
            ("lineColor", "#d6e7fa"),
            ("edgeLabelBackground", "#0f3a66"),
            ("clusterBkg", "#11406f"),
            ("clusterBorder", "#6d9ccc"),
            ("attributeBackgroundColorOdd", "#134576"),
            ("attributeBackgroundColorEven", "#174c80"),
            ("attributeHeaderColor", "#18508a"),
            ("noteBkgColor", "#18508a"),
            ("noteBorderColor", "#f2f8ff"),
            ("noteTextColor", "#f2f8ff"),
            ("accents", "none"),
        ],
        // warm paper, botanical greens and clays
        "sage" => &[
            ("background", "#f7f6f1"),
            ("primaryColor", "#ffffff"),
            ("primaryBorderColor", "#a9b9a4"),
            ("primaryTextColor", "#1f2a20"),
            ("textColor", "#1f2a20"),
            ("lineColor", "#5d6e5a"),
            ("edgeLabelBackground", "#f7f6f1"),
            ("clusterBkg", "#eef0e7"),
            ("clusterBorder", "#cbd3c1"),
            ("attributeBackgroundColorOdd", "#ffffff"),
            ("attributeBackgroundColorEven", "#f8f8f3"),
            ("accents", "#4b7d5a #b46d3a #5b72a3 #96587f #9a8526 #3a8a8a"),
        ],
        // warm cream, tangerine outlines, sunset accents
        "ember" => &[
            ("background", "#fffaf4"),
            ("primaryColor", "#fff0e3"),
            ("primaryBorderColor", "#ee8a4f"),
            ("primaryTextColor", "#3a1d10"),
            ("textColor", "#3a1d10"),
            ("lineColor", "#8a5844"),
            ("edgeLabelBackground", "#fffaf4"),
            ("clusterBkg", "#fff4ea"),
            ("clusterBorder", "#f3c7a6"),
            ("attributeBackgroundColorOdd", "#ffffff"),
            ("attributeBackgroundColorEven", "#fff8f1"),
            ("accents", "#e2580c #d1336b #d99200 #a63cc4 #c2410c #2f8f83"),
        ],
        // black on white, made for print and for diffs
        "mono" => &[
            ("background", "#ffffff"),
            ("primaryColor", "#ffffff"),
            ("primaryBorderColor", "#111111"),
            ("primaryTextColor", "#111111"),
            ("textColor", "#111111"),
            ("lineColor", "#111111"),
            ("clusterBkg", "#ffffff"),
            ("clusterBorder", "#111111"),
            ("attributeBackgroundColorEven", "#f3f3f3"),
            ("attributeHeaderColor", "#e6e6e6"),
            ("noteBkgColor", "#ffffff"),
            ("noteBorderColor", "#111111"),
            ("noteTextColor", "#111111"),
            ("accents", "none"),
        ],
        // everything derived: the starting point for a brand theme
        "base" => &[],
        // Mermaid 13's four themes, kept so `theme: forest` still means what it did
        "default" => &[
            ("background", "#ffffff"),
            ("primaryColor", "#f0f1fe"),
            ("primaryBorderColor", "#6a6fdc"),
            ("primaryTextColor", "#1f2240"),
            ("textColor", "#1f2240"),
            ("lineColor", "#1f2240"),
            ("edgeLabelBackground", "#ffffff"),
            ("clusterBkg", "#f9f9fb"),
            ("clusterBorder", "#bdbccc"),
            ("attributeBackgroundColorOdd", "#ffffff"),
            ("noteBkgColor", "#fff5ad"),
            ("noteBorderColor", "#facc15"),
            ("noteTextColor", "#28253d"),
            ("accents", "#e879f9 #2dd4bf #fb923c #22d3ee #4ade80 #a78bfa #f87171"),
            ("entityAccents", "hue"),
        ],
        "forest" => &[
            ("background", "#ffffff"),
            ("primaryColor", "#cde498"),
            ("primaryBorderColor", "#13540c"),
            ("primaryTextColor", "#000000"),
            ("textColor", "#000000"),
            ("lineColor", "#000000"),
            ("edgeLabelBackground", "#e8e8e8"),
            ("clusterBkg", "#cdffb2"),
            ("clusterBorder", "#6eaa49"),
            ("attributeBackgroundColorOdd", "#ffffff"),
            ("attributeBackgroundColorEven", "#f4f9e9"),
            ("noteBkgColor", "#fff5ad"),
            ("noteBorderColor", "#aaaa33"),
            ("noteTextColor", "#000000"),
            ("accents", "none"),
        ],
        "dark" => &[
            ("darkMode", "true"),
            ("background", "#1a1b3a"),
            ("primaryColor", "#23254a"),
            ("primaryBorderColor", "#7a7eff"),
            ("primaryTextColor", "#e8e9f7"),
            ("textColor", "#e8e9f7"),
            ("lineColor", "#e8e9f7"),
            ("edgeLabelBackground", "#34375e"),
            ("clusterBkg", "#1e1a2e"),
            ("clusterBorder", "#bdbccc"),
            ("attributeBackgroundColorOdd", "#23254a"),
            ("attributeBackgroundColorEven", "#2c2f5c"),
            ("noteBkgColor", "#4a4420"),
            ("noteBorderColor", "#c9a227"),
            ("noteTextColor", "#f3ecc0"),
            ("accents", "none"),
            ("entityAccents", "hue-dark"),
        ],
        "neutral" => &[
            ("background", "#ffffff"),
            ("primaryColor", "#eeeeee"),
            ("primaryBorderColor", "#999999"),
            ("primaryTextColor", "#333333"),
            ("textColor", "#333333"),
            ("lineColor", "#666666"),
            ("edgeLabelBackground", "#ffffff"),
            ("clusterBkg", "#fcfcfc"),
            ("clusterBorder", "#707070"),
            ("attributeBackgroundColorOdd", "#ffffff"),
            ("attributeBackgroundColorEven", "#f4f4f4"),
            ("attributeMarkColor", "#555555"),
            ("noteBkgColor", "#fff5ad"),
            ("noteBorderColor", "#aaaa33"),
            ("noteTextColor", "#333333"),
            ("accents", "none"),
        ],
        _ => return None,
    })
}

/// the theme variables eel reads (Mermaid's names, plus `accents`, `entityAccents`,
/// `attributeHeaderColor` and `attributeMarkColor`)
pub const VARIABLES: [&str; 27] = [
    "darkMode", "background", "primaryColor", "mainBkg", "primaryBorderColor", "nodeBorder", "primaryTextColor", "nodeTextColor", "textColor", "titleColor",
    "lineColor", "edgeLabelBackground", "secondaryColor", "tertiaryColor", "clusterBkg", "clusterBorder", "noteBkgColor", "noteBorderColor", "noteTextColor",
    "attributeBackgroundColorOdd", "attributeBackgroundColorEven", "attributeHeaderColor", "attributeMarkColor", "accents", "entityAccents", "fontFamily", "fontSize",
];

impl Look {
    /// a preset by name (the same as [`Look::preset`]; kept for the renderers' old name)
    pub fn by_name(name: &str) -> Result<Look, String> {
        Look::preset(name)
    }

    /// a preset by name
    pub fn preset(name: &str) -> Result<Look, String> {
        Look::resolve(Some(name), None, name)
    }

    /// The look for a diagram: `spec` is a preset name or a theme file (`.json`), `src` the
    /// diagram's text (its `config` may set `theme` and `themeVariables`), `fallback` the preset
    /// used when neither names one.
    pub fn resolve(spec: Option<&str>, src: Option<&str>, fallback: &str) -> Result<Look, String> {
        let mut name = fallback.to_string();
        let mut vars = Map::new();
        let mut curve = None;
        if let Some(spec) = spec {
            if is_file(spec) {
                let text = std::fs::read_to_string(spec).map_err(|e| format!("theme file {spec}: {e}"))?;
                let v: Value = serde_json::from_str(&text).map_err(|e| format!("theme file {spec}: {e}"))?;
                let (n, tv) = theme_of(&v);
                name = n.unwrap_or_else(|| "base".into());
                merge(&mut vars, tv);
                curve = crate::lines::config_curve(std::slice::from_ref(&v), false);
                let dir = std::path::Path::new(spec).parent().unwrap_or(std::path::Path::new("."));
                let tokens = load_tokens(&v, dir)?;
                for (k, val) in vars.iter_mut() {
                    *val = substitute(val, &tokens).map_err(|e| format!("theme file {spec}: themeVariables.{k}: {e}"))?;
                }
            } else {
                name = spec.to_string();
            }
        }
        if let Some(src) = src {
            if src.contains("theme") {
                for c in crate::flowchart::configs(src) {
                    let (n, tv) = theme_of(&c);
                    if let Some(n) = n {
                        if preset(&n).is_some() {
                            name = n;
                        }
                    }
                    merge(&mut vars, tv);
                }
            }
        }
        let base = preset(&name).ok_or_else(|| format!("unknown theme `{name}`; use one of: {}, or a theme file (.json)", PRESETS.join(", ")))?;
        let mut all = Map::new();
        for (k, v) in base {
            all.insert((*k).into(), Value::String((*v).into()));
        }
        for (k, v) in vars {
            all.insert(k, v);
        }
        let mut look = Look::from_vars(&all)?;
        look.curve = curve;
        Ok(look)
    }

    /// derive every colour from the variables that are set
    pub fn from_vars(v: &Map<String, Value>) -> Result<Look, String> {
        let get = |k: &str| -> Result<Option<String>, String> {
            match v.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
                Some(Value::String(s)) => parse_color(s).map(Some).ok_or_else(|| format!("themeVariables.{k}: `{s}` is not a colour (use #rgb, #rrggbb, rgb(), hsl() or a CSS name)")),
                Some(other) => Err(format!("themeVariables.{k}: expected a colour string, got {other}")),
            }
        };
        let first = |keys: &[&str]| -> Result<Option<String>, String> {
            for k in keys {
                if let Some(c) = get(k)? {
                    return Ok(Some(c));
                }
            }
            Ok(None)
        };
        let accent_list = |k: &str| -> Result<Option<Accents>, String> {
            let list: Vec<String> = match v.get(k) {
                None | Some(Value::Null) => return Ok(None),
                Some(Value::String(s)) => match s.trim() {
                    "none" | "" => return Ok(Some(Accents::None)),
                    "hue" => return Ok(Some(Accents::Hue)),
                    "hue-dark" => return Ok(Some(Accents::DarkHue)),
                    s => s.split(|c: char| c.is_whitespace() || c == ',').filter(|x| !x.is_empty()).map(String::from).collect(),
                },
                Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(String::from).ok_or_else(|| format!("themeVariables.{k}: every accent must be a colour string"))).collect::<Result<_, _>>()?,
                Some(other) => return Err(format!("themeVariables.{k}: expected a list of colours, got {other}")),
            };
            let parsed: Vec<String> = list.iter().map(|s| parse_color(s).ok_or_else(|| format!("themeVariables.{k}: `{s}` is not a colour"))).collect::<Result<_, _>>()?;
            Ok(Some(if parsed.is_empty() { Accents::None } else { Accents::List(parsed) }))
        };

        let brand = first(&["primaryColor", "mainBkg"])?;
        let explicit_dark = match v.get("darkMode") {
            Some(Value::Bool(b)) => Some(*b),
            Some(Value::String(s)) => Some(s == "true"),
            _ => None,
        };
        let bg = match get("background")? {
            Some(b) => b,
            None if explicit_dark == Some(true) => "#10131c".into(),
            None => "#ffffff".into(),
        };
        let dark = explicit_dark.unwrap_or_else(|| lum(&bg) < 0.18);
        // a brand hue for the neutrals, so greys lean toward the brand instead of reading as dead
        let hue_of = brand.as_deref().map(to_hsl).filter(|h| h.1 > 0.08).map(|h| h.0);
        let tint = |s: f32, l: f32| match hue_of {
            Some(h) => from_hsl(h, s, l),
            None => from_hsl(220.0, s * 0.6, l),
        };

        let node_fill = match &brand {
            Some(b) => b.clone(),
            None if dark => mix(&tint(0.5, 0.6), &bg, 0.12),
            None => "#ffffff".into(),
        };
        let text = match first(&["textColor"])? {
            Some(t) => t,
            None => readable(&if dark { tint(0.25, 0.92) } else { tint(0.3, 0.13) }, &bg, 7.0),
        };
        let node_text = match first(&["primaryTextColor", "nodeTextColor"])? {
            Some(t) => t,
            None => readable(&text, &node_fill, 7.0),
        };
        let node_stroke = match first(&["primaryBorderColor", "nodeBorder"])? {
            Some(s) => s,
            None => border(&node_fill, &bg, dark),
        };
        let line = match get("lineColor")? {
            Some(l) => l,
            None => readable(&mix(&text, &bg, 0.3), &bg, 4.5),
        };
        let label_bg = get("edgeLabelBackground")?.unwrap_or_else(|| bg.clone());
        let tertiary = get("tertiaryColor")?;
        let cluster_fill = match first(&["clusterBkg"])? {
            Some(c) => c,
            None => match &tertiary {
                Some(t) => t.clone(),
                None => mix(&node_stroke, &bg, if dark { 0.1 } else { 0.06 }),
            },
        };
        let cluster_stroke = match get("clusterBorder")? {
            Some(c) => c,
            None => mix(&node_stroke, &cluster_fill, 0.55),
        };
        let cluster_text = match get("titleColor")? {
            Some(c) => c,
            None => readable(&text, &cluster_fill, 7.0),
        };
        let note_fill = get("noteBkgColor")?.unwrap_or_else(|| if dark { "#3d3620".into() } else { "#fff6c7".into() });
        let note_stroke = get("noteBorderColor")?.unwrap_or_else(|| if dark { "#c9a43a".into() } else { "#e4b93a".into() });
        let note_text = match get("noteTextColor")? {
            Some(c) => c,
            None => readable(&text, &note_fill, 7.0),
        };
        let row_odd = match get("attributeBackgroundColorOdd")? {
            Some(c) => c,
            None if dark && contrast(&text, &node_fill) >= 7.0 => node_fill.clone(),
            None if dark => keep_legible(&mix(&node_fill, &bg, 0.25), &bg, &text),
            None => "#ffffff".into(),
        };
        let row_text = if contrast(&node_text, &row_odd) >= 7.0 { node_text.clone() } else { readable(&text, &row_odd, 7.0) };
        let row_even = match get("attributeBackgroundColorEven")? {
            Some(c) => c,
            None => keep_legible(&mix(&node_stroke, &row_odd, if dark { 0.1 } else { 0.07 }), &row_odd, &row_text),
        };
        let header = match get("attributeHeaderColor")? {
            Some(c) => c,
            None if !same(&node_fill, &row_odd) && contrast(&row_text, &node_fill) >= 7.0 => node_fill.clone(),
            // a bold brand fill: tables get a tint of it, so one ink reads on header and rows
            None if !same(&node_fill, &row_odd) => keep_legible(&mix(&node_fill, &row_odd, if dark { 0.35 } else { 0.18 }), &row_odd, &row_text),
            None => keep_legible(&mix(&node_stroke, &row_odd, if dark { 0.22 } else { 0.16 }), &row_odd, &row_text),
        };
        let mark = get("attributeMarkColor")?;
        let accents = accent_list("accents")?.unwrap_or(Accents::None);
        let entity_accents = accent_list("entityAccents")?.unwrap_or_else(|| accents.clone());
        let font = match v.get("fontFamily").and_then(Value::as_str).map(str::trim).filter(|f| !f.is_empty()) {
            Some(f) if f.to_ascii_lowercase().contains("arimo") => xml_attr(f),
            Some(f) => format!("{}, Arimo, sans-serif", xml_attr(f.trim_end_matches(',').trim_end_matches(", sans-serif"))),
            None => "Arimo, Arial, sans-serif".into(),
        };
        Ok(Look {
            dark,
            bg,
            text,
            line,
            node_fill,
            node_stroke,
            node_text,
            label_bg,
            cluster_fill,
            cluster_stroke,
            cluster_text,
            note_fill,
            note_stroke,
            note_text,
            row_odd,
            row_even,
            row_text,
            header,
            mark,
            accents,
            entity_accents,
            font,
            lines: None,
            curve: None,
        })
    }

    /// The `index`th colour of a categorical series (pie slices, chart lines, git branches, …):
    /// the theme's `accents` when it has them, otherwise a built-in set that reads on this
    /// theme's canvas. Cycles. Pair it with [`Look::series_fill`] for text that sits on it.
    pub fn series(&self, index: usize) -> String {
        const LIGHT: [&str; 10] = ["#4f63e0", "#0e9384", "#dc6a2c", "#9b4dd1", "#c99400", "#d6407a", "#2a8fd0", "#5f8a1c", "#b4442f", "#6b7589"];
        const DARK: [&str; 10] = ["#7c95ff", "#34d3b0", "#ff9f5a", "#cf8bff", "#f2cc4d", "#ff79a6", "#5ac3ff", "#a6d65a", "#ff8a73", "#a3adc2"];
        match &self.accents {
            Accents::List(l) if !l.is_empty() => l[index % l.len()].clone(),
            _ => (if self.dark { DARK } else { LIGHT })[index % 10].to_string(),
        }
    }

    /// text colour for something drawn in `fill` (a series colour, say): black or white,
    /// whichever reads better
    pub fn on(&self, fill: &str) -> String {
        if contrast("#ffffff", fill) >= contrast("#111111", fill) { "#ffffff".into() } else { "#111111".into() }
    }

    /// the colour the `index`th box, named `name`, gets from `accents` (class boxes use `accents`,
    /// ER tables `entity_accents`): its fill or header, outline, stripe and mark. A list is dealt
    /// out in diagram order, so neighbours rarely match; hues come from the name. `ink` is the
    /// text that must read on the fill and stripe.
    pub fn box_tone(&self, accents: &Accents, name: &str, index: usize, ink: &str) -> BoxTone {
        let base = &self.row_odd;
        let mark_on = |stroke: &str, stripe: &str| match &self.mark {
            Some(m) => m.clone(),
            None => readable(stroke, stripe, 4.5),
        };
        match accents {
            Accents::List(list) if !list.is_empty() => {
                let a = &list[index % list.len()];
                let fill = keep_legible(&mix(a, base, if self.dark { 0.3 } else { 0.14 }), base, ink);
                let stripe = keep_legible(&mix(a, base, if self.dark { 0.1 } else { 0.045 }), base, ink);
                let stroke = if self.dark { a.clone() } else { readable(a, &self.bg, 2.2) };
                BoxTone { mark: mark_on(&stroke, &stripe), fill, stroke, stripe }
            }
            Accents::Hue => {
                let h = crate::render::hue(name);
                BoxTone { stroke: crate::render::hsl(h, 60.0, 48.0), fill: crate::render::hsl(h, 62.0, 90.0), stripe: crate::render::hsl(h, 60.0, 97.0), mark: crate::render::hsl(h, 70.0, 26.0) }
            }
            Accents::DarkHue => {
                let h = crate::render::hue(name);
                BoxTone { stroke: crate::render::hsl(h, 70.0, 65.0), fill: crate::render::hsl(h, 32.0, 22.0), stripe: self.row_even.clone(), mark: crate::render::hsl(h, 80.0, 76.0) }
            }
            _ => BoxTone { mark: mark_on(&self.node_stroke, &self.row_even), fill: self.header.clone(), stroke: self.node_stroke.clone(), stripe: self.row_even.clone() },
        }
    }
}

/// the design tokens a theme file names in `tokens`: CSS custom properties (`--brand-600: #…`)
/// from `.css` files, and W3C / Style Dictionary JSON (`{"color": {"brand": {"$value": "#…"}}}`,
/// read as `color.brand`). Later files win.
fn load_tokens(theme: &Value, dir: &std::path::Path) -> Result<std::collections::HashMap<String, String>, String> {
    let mut out = std::collections::HashMap::new();
    let files: Vec<&str> = match theme.get("tokens") {
        None | Some(Value::Null) => return Ok(out),
        Some(Value::String(s)) => vec![s.as_str()],
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        Some(other) => return Err(format!("`tokens` must be a file or a list of files, got {other}")),
    };
    for f in files {
        let path = dir.join(f);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("tokens {}: {e}", path.display()))?;
        if f.ends_with(".css") || f.ends_with(".scss") {
            css_tokens(&text, &mut out);
        } else {
            let v: Value = serde_json::from_str(&text).map_err(|e| format!("tokens {}: {e}", path.display()))?;
            json_tokens(&v, String::new(), &mut out);
        }
    }
    Ok(out)
}

/// `--name: value;` pairs, wherever they are declared (later declarations win, as in a cascade
/// with no selectors; put the light theme's variables last if a file has several)
fn css_tokens(css: &str, out: &mut std::collections::HashMap<String, String>) {
    // drop comments first, so a commented-out token does not count
    let mut text = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        text.push_str(&rest[..i]);
        rest = rest[i + 2..].find("*/").map_or("", |j| &rest[i + 2 + j + 2..]);
    }
    text.push_str(rest);
    let mut at = 0;
    while let Some(i) = text[at..].find("--") {
        let start = at + i + 2;
        let name_end = text[start..].find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_')).map_or(text.len(), |j| start + j);
        at = name_end;
        let after = text[name_end..].trim_start();
        let Some(value) = after.strip_prefix(':') else { continue };
        let end = value.find([';', '}']).unwrap_or(value.len());
        out.insert(format!("--{}", &text[start..name_end]), value[..end].trim().to_string());
    }
}

fn json_tokens(v: &Value, path: String, out: &mut std::collections::HashMap<String, String>) {
    let Value::Object(m) = v else { return };
    if let Some(val) = m.get("$value").or_else(|| m.get("value").filter(|x| !x.is_object())) {
        if let Some(s) = val.as_str() {
            out.insert(path, s.to_string());
        }
        return;
    }
    for (k, child) in m {
        if k.starts_with('$') {
            continue;
        }
        json_tokens(child, if path.is_empty() { k.clone() } else { format!("{path}.{k}") }, out);
    }
}

/// a theme variable with its token references (`var(--brand-600)`, `var(--x, #fff)`,
/// `{color.brand.600}`) replaced by their values
fn substitute(v: &Value, tokens: &std::collections::HashMap<String, String>) -> Result<Value, String> {
    fn one(s: &str, tokens: &std::collections::HashMap<String, String>, depth: u32) -> Result<String, String> {
        let s = s.trim();
        if depth > 16 {
            return Err(format!("`{s}`: tokens refer to each other in a loop"));
        }
        if let Some(inner) = s.strip_prefix("var(").and_then(|r| r.strip_suffix(')')) {
            let (name, fallback) = match inner.split_once(',') {
                Some((n, f)) => (n.trim(), Some(f.trim())),
                None => (inner.trim(), None),
            };
            return match (tokens.get(name), fallback) {
                (Some(t), _) => one(t, tokens, depth + 1),
                (None, Some(f)) => one(f, tokens, depth + 1),
                (None, None) => Err(format!("no token `{name}` in the theme's `tokens` files")),
            };
        }
        if let Some(name) = s.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
            return match tokens.get(name.trim()) {
                Some(t) => one(t, tokens, depth + 1),
                None => Err(format!("no token `{name}` in the theme's `tokens` files")),
            };
        }
        Ok(s.to_string())
    }
    Ok(match v {
        Value::String(s) => Value::String(one(s, tokens, 0)?),
        Value::Array(a) => Value::Array(a.iter().map(|x| substitute(x, tokens)).collect::<Result<_, _>>()?),
        other => other.clone(),
    })
}

/// a theme file is a path; on wasm there is no file system, so every spec is a preset name
fn is_file(spec: &str) -> bool {
    !cfg!(target_arch = "wasm32") && (spec.ends_with(".json") || spec.contains('/') || spec.contains('\\'))
}

/// `theme` and `themeVariables` from a Mermaid config object
fn theme_of(v: &Value) -> (Option<String>, Option<&Map<String, Value>>) {
    let name = v.get("theme").and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    (name, v.get("themeVariables").and_then(Value::as_object))
}

fn merge(into: &mut Map<String, Value>, from: Option<&Map<String, Value>>) {
    if let Some(from) = from {
        for (k, v) in from {
            into.insert(k.clone(), v.clone());
        }
    }
}

fn xml_attr(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '"' | '<' | '>' | '&')).collect()
}

fn rgb(c: &str) -> [f32; 3] {
    let c = c.trim_start_matches('#');
    let v = |i: usize| u8::from_str_radix(&c[i * 2..i * 2 + 2], 16).unwrap_or(0) as f32 / 255.0;
    [v(0), v(1), v(2)]
}

fn hex(c: [f32; 3]) -> String {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// WCAG relative luminance
pub fn lum(c: &str) -> f32 {
    let l = rgb(c).map(|c| if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) });
    0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]
}

pub fn contrast(a: &str, b: &str) -> f32 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `a` over `b` at opacity `t`
pub fn mix(a: &str, b: &str, t: f32) -> String {
    let (x, y) = (rgb(a), rgb(b));
    hex([0, 1, 2].map(|i| x[i] * t + y[i] * (1.0 - t)))
}

fn to_hsl(c: &str) -> (f32, f32, f32) {
    let [r, g, b] = rgb(c);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    if mx - mn < 1e-6 {
        return (0.0, 0.0, l);
    }
    let d = mx - mn;
    let s = if l > 0.5 { d / (2.0 - mx - mn) } else { d / (mx + mn) };
    let h = if mx == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> String {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    hex([r + m, g + m, b + m])
}

/// `fg`, moved toward black or white (whichever `bg` is not) until it reaches `min`:1 on `bg`
pub fn readable(fg: &str, bg: &str, min: f32) -> String {
    if contrast(fg, bg) >= min {
        return fg.to_string();
    }
    let toward = if lum(bg) > 0.18 { "#000000" } else { "#ffffff" };
    for i in 1..=20 {
        let c = mix(toward, fg, i as f32 / 20.0);
        if contrast(&c, bg) >= min {
            return c;
        }
    }
    toward.to_string()
}

/// a fill that keeps `ink` at 7:1; if the tint is too strong, it is pulled back toward `base`
fn keep_legible(fill: &str, base: &str, ink: &str) -> String {
    if contrast(ink, fill) >= 7.0 || contrast(ink, base) < 7.0 {
        return fill.to_string();
    }
    for i in 1..=10 {
        let c = mix(base, fill, i as f32 / 10.0);
        if contrast(ink, &c) >= 7.0 {
            return c;
        }
    }
    base.to_string()
}

/// an outline for `fill` that stands out from both the fill and the canvas
fn border(fill: &str, bg: &str, dark: bool) -> String {
    let (h, s, l) = to_hsl(fill);
    let c = if s < 0.08 || l > 0.94 {
        // a white or grey card: a soft neutral outline, tinted toward the fill's hue
        if dark { from_hsl(h, s.min(0.3), (l + 0.22).min(0.6)) } else { from_hsl(if s < 0.02 { 220.0 } else { h }, 0.16, 0.8) }
    } else if dark {
        from_hsl(h, (s * 0.9).min(0.9), (l + 0.28).min(0.78))
    } else {
        from_hsl(h, (s * 0.85).min(0.85), (l - 0.28).max(0.18))
    };
    if contrast(&c, bg) < 1.5 { readable(&c, bg, 1.5) } else { c }
}

/// `#rgb`, `#rrggbb`, `#rrggbbaa` (alpha dropped), `rgb(…)`, `hsl(…)` or a common CSS name, as `#rrggbb`
pub fn parse_color(s: &str) -> Option<String> {
    let s = s.trim();
    let lower = s.to_ascii_lowercase();
    if let Some(h) = lower.strip_prefix('#') {
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return match h.len() {
            3 | 4 => Some(format!("#{0}{0}{1}{1}{2}{2}", &h[0..1], &h[1..2], &h[2..3])),
            6 | 8 => Some(format!("#{}", &h[..6])),
            _ => None,
        };
    }
    let args = |prefix: &str| -> Option<Vec<f32>> {
        let inner = lower.strip_prefix(prefix)?.trim_start_matches('a').trim().strip_prefix('(')?.strip_suffix(')')?;
        inner.split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|x| !x.is_empty()).take(3).map(|x| x.trim_end_matches(['%', 'g', 'd', 'e']).parse::<f32>().ok()).collect()
    };
    if let Some(a) = args("rgb") {
        return (a.len() == 3).then(|| hex([a[0] / 255.0, a[1] / 255.0, a[2] / 255.0]));
    }
    if let Some(a) = args("hsl") {
        return (a.len() == 3).then(|| from_hsl(a[0], a[1] / 100.0, a[2] / 100.0));
    }
    let named = match lower.as_str() {
        "white" => "#ffffff",
        "black" => "#000000",
        "red" => "#ff0000",
        "green" => "#008000",
        "blue" => "#0000ff",
        "yellow" => "#ffff00",
        "orange" => "#ffa500",
        "purple" => "#800080",
        "gray" | "grey" => "#808080",
        "lightgray" | "lightgrey" => "#d3d3d3",
        "darkgray" | "darkgrey" => "#a9a9a9",
        "navy" => "#000080",
        "teal" => "#008080",
        "transparent" => return None,
        _ => return None,
    };
    Some(named.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> Map<String, Value> {
        pairs.iter().map(|(k, v)| ((*k).to_string(), Value::String((*v).into()))).collect()
    }

    /// Text must read on every surface it can land on, in every preset, for any table name, and
    /// for brand themes built from a single colour.
    #[test]
    fn every_look_is_legible() {
        let mut looks: Vec<(String, Look)> = PRESETS.iter().map(|n| (n.to_string(), Look::preset(n).unwrap())).collect();
        for brand in ["#0057ff", "#ff5a1f", "#00a86b", "#7c3aed", "#111111", "#ffd400", "#e6007e", "#0b1f3a"] {
            for bg in [None, Some("#0b0f19")] {
                let mut v = vars(&[("primaryColor", brand)]);
                if let Some(b) = bg {
                    v.insert("background".into(), Value::String(b.into()));
                }
                looks.push((format!("base {brand} on {bg:?}"), Look::from_vars(&v).unwrap()));
            }
        }
        for (name, l) in &looks {
            for (what, fg, bg, min) in [
                ("text on canvas", &l.text, &l.bg, 7.0),
                ("text on edge label", &l.text, &l.label_bg, 4.5),
                ("node text on node", &l.node_text, &l.node_fill, 4.5),
                ("cluster title on cluster", &l.cluster_text, &l.cluster_fill, 4.5),
                ("note text on note", &l.note_text, &l.note_fill, 4.5),
                ("line on canvas", &l.line, &l.bg, 3.0),
                ("row text on rows", &l.row_text, &l.row_odd, 7.0),
                ("row text on stripes", &l.row_text, &l.row_even, 7.0),
                ("row text on header", &l.row_text, &l.header, 7.0),
            ] {
                let c = contrast(fg, bg);
                assert!(c >= min, "{name}: {what} is {c:.2}:1 ({fg} on {bg}), needs {min}");
            }
            for accents in [&l.accents, &l.entity_accents] {
                for i in 0..300 {
                    let t = l.box_tone(accents, &format!("table_{i}"), i, &l.row_text);
                    for (what, fg, bg, min) in [("ink on header", &l.row_text, &t.fill, 7.0), ("ink on stripe", &l.row_text, &t.stripe, 7.0), ("mark on stripe", &t.mark, &t.stripe, 4.5), ("outline on canvas", &t.stroke, &l.bg, 1.4)] {
                        let c = contrast(fg, bg);
                        assert!(c >= min, "{name}/{i}: {what} is {c:.2}:1 ({fg} on {bg}), needs {min}");
                    }
                }
            }
        }
    }

    #[test]
    fn diagram_config_overrides_the_preset() {
        let src = "---\nconfig:\n  theme: midnight\n  themeVariables:\n    lineColor: '#ff0000'\n---\nflowchart LR\n  a --> b\n";
        let l = Look::resolve(Some("paper"), Some(src), "paper").unwrap();
        assert!(l.dark);
        assert_eq!(l.line, "#ff0000");
        let src = "%%{init: {'theme':'base', 'themeVariables': {'primaryColor':'#0057ff'}}}%%\nflowchart LR\n  a --> b\n";
        let l = Look::resolve(None, Some(src), "paper").unwrap();
        assert_eq!(l.node_fill, "#0057ff");
        assert!(contrast(&l.node_text, &l.node_fill) >= 4.5);
    }

    #[test]
    fn theme_files_read_design_tokens() {
        let dir = std::env::temp_dir().join(format!("eel-tokens-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("brand.css"), ":root {\n  /* --brand-600: #000000; */\n  --brand-600: #1d4ed8;\n  --surface: var(--white);\n  --white: #ffffff;\n}\n").unwrap();
        std::fs::write(dir.join("tokens.json"), r##"{"color": {"accent": {"teal": {"$value": "#0d9488", "$type": "color"}, "alias": {"$value": "{color.accent.teal}"}}}}"##).unwrap();
        std::fs::write(dir.join("theme.json"), r##"{"theme": "base", "tokens": ["brand.css", "tokens.json"], "themeVariables": {"primaryColor": "var(--brand-600)", "background": "var(--surface)", "lineColor": "var(--missing, #334155)", "accents": ["{color.accent.alias}", "var(--brand-600)"]}}"##).unwrap();
        let l = Look::resolve(Some(dir.join("theme.json").to_str().unwrap()), None, "paper").unwrap();
        assert_eq!((l.node_fill.as_str(), l.bg.as_str(), l.line.as_str()), ("#1d4ed8", "#ffffff", "#334155"));
        assert_eq!(l.accents, Accents::List(vec!["#0d9488".into(), "#1d4ed8".into()]));
        std::fs::write(dir.join("bad.json"), r##"{"tokens": "brand.css", "themeVariables": {"primaryColor": "var(--nope)"}}"##).unwrap();
        let e = Look::resolve(Some(dir.join("bad.json").to_str().unwrap()), None, "paper").unwrap_err();
        assert!(e.contains("--nope"), "{e}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn series_cycle_and_read() {
        for n in ["paper", "midnight", "blueprint", "mono"] {
            let l = Look::preset(n).unwrap();
            assert_ne!(l.series(0), l.series(1));
            assert_eq!(l.series(0), l.series(2520));
            for i in 0..10 {
                let c = l.series(i);
                assert!(contrast(&c, &l.bg) >= 1.8 || matches!(l.accents, Accents::None), "{n}/{i}: {c} on {}", l.bg);
                assert!(contrast(&l.on(&c), &c) >= 3.0);
            }
        }
    }

    #[test]
    fn colours_parse() {
        assert_eq!(parse_color("#ABC").as_deref(), Some("#aabbcc"));
        assert_eq!(parse_color("rgb(255, 0, 0)").as_deref(), Some("#ff0000"));
        assert_eq!(parse_color("hsl(120 100% 25%)").as_deref(), Some("#008000"));
        assert_eq!(parse_color("#12345678").as_deref(), Some("#123456"));
        assert!(parse_color("nope").is_none());
    }

    #[test]
    fn unknown_theme_lists_the_choices() {
        let e = Look::preset("solarized").err().unwrap();
        assert!(e.contains("midnight") && e.contains("forest"));
    }
}
