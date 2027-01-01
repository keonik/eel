//! String in, string out: the same renderers the command line uses, with no files, threads or
//! clocks involved. This is what the WebAssembly build exposes (see `wasm.rs`), and it works the
//! same natively, so it is tested natively.
//!
//! `theme` is a preset name (`look::PRESETS`); an empty string means `paper`. Theme files are not
//! read here. Errors are eel's own messages, with line numbers where the parser has them.

use crate::lines::Lines;
use crate::{flow, run, scene, scene_export, text};

const FONT_DATA: &[u8] = include_bytes!("../assets/Arimo.ttf");

fn preset(theme: &str) -> Result<String, String> {
    let t = theme.trim();
    if t.is_empty() {
        return Ok("paper".into());
    }
    if crate::look::PRESETS.contains(&t) {
        Ok(t.to_string())
    } else {
        Err(format!("unknown theme `{t}`; use one of: {}", crate::look::PRESETS.join(", ")))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options<'a> {
    pub theme: &'a str,
    pub lines: &'a str,
    pub layout: Option<&'a str>,
}

impl Options<'_> {
    fn resolve(&self) -> Result<(String, Option<Lines>), String> {
        let lines = if self.lines.is_empty() { None } else { Some(Lines::parse(self.lines)?) };
        Ok((preset(self.theme)?, lines))
    }
}

pub fn render_svg_with_options(src: &str, o: &Options) -> Result<String, String> {
    let (theme, lines) = o.resolve()?;
    Ok(draw(src, &theme, lines, false, o.layout)?.0)
}

pub fn to_excalidraw_with_options(src: &str, o: &Options) -> Result<String, String> {
    let (theme, lines) = o.resolve()?;
    Ok(draw(src, &theme, lines, true, o.layout)?.1.unwrap_or_default())
}

pub fn to_excalidraw_svg_with_options(src: &str, o: &Options) -> Result<String, String> {
    let (theme, lines) = o.resolve()?;
    let (svg, json) = draw(src, &theme, lines, true, o.layout)?;
    Ok(crate::excalidraw_svg::embed(&svg, &json.unwrap_or_default()))
}

/// the diagram as SVG
pub fn render_svg(src: &str, theme: &str) -> Result<String, String> {
    let theme = preset(theme)?;
    Ok(draw(src, &theme, None, false, None)?.0)
}

/// the diagram as SVG with some boxes kept where `layout` puts them and every line routed around
/// them again: what the page calls after a box is dragged.
///
/// `layout` is the text of an eel layout (JSON, or an SVG eel wrote) or of an Excalidraw scene
/// (`.excalidraw`, or an `.excalidraw.svg`) in which boxes were moved; boxes it does not name are
/// laid out as usual. Flowchart, class, state and ER diagrams take it; other types are an error.
/// An empty `layout` pins nothing, and the SVG then carries its layout in `<metadata
/// id="eel-layout">` (ER diagrams always do), which is the text to pass back next time.
pub fn render_svg_with_layout(src: &str, theme: &str, layout: &str) -> Result<String, String> {
    let theme = preset(theme)?;
    Ok(draw(src, &theme, None, false, Some(layout))?.0)
}

/// the diagram as an Excalidraw scene (the contents of a `.excalidraw` file)
pub fn to_excalidraw(src: &str) -> Result<String, String> {
    Ok(draw(src, "paper", None, true, None)?.1.unwrap_or_default())
}

/// [`to_excalidraw`] with boxes kept where `layout` puts them (see [`render_svg_with_layout`])
pub fn to_excalidraw_with_layout(src: &str, layout: &str) -> Result<String, String> {
    Ok(draw(src, "paper", None, true, Some(layout))?.1.unwrap_or_default())
}

/// the diagram as SVG with its Excalidraw scene embedded (a `.excalidraw.svg` file)
pub fn to_excalidraw_svg(src: &str, theme: &str) -> Result<String, String> {
    let theme = preset(theme)?;
    let (svg, json) = draw(src, &theme, None, true, None)?;
    Ok(crate::excalidraw_svg::embed(&svg, &json.unwrap_or_default()))
}

/// [`to_excalidraw_svg`] with boxes kept where `layout` puts them (see [`render_svg_with_layout`])
pub fn to_excalidraw_svg_with_layout(src: &str, theme: &str, layout: &str) -> Result<String, String> {
    let theme = preset(theme)?;
    let (svg, json) = draw(src, &theme, None, true, Some(layout))?;
    Ok(crate::excalidraw_svg::embed(&svg, &json.unwrap_or_default()))
}

/// `(svg, excalidraw scene)`; the scene is built only when `want_scene`
fn draw(src: &str, theme: &str, lines: Option<Lines>, want_scene: bool, layout: Option<&str>) -> Result<(String, Option<String>), String> {
    let excal = scene::ExportFormat::Excalidraw;
    // ER diagrams read their layout in their own way (see `layout_io`)
    let pins = || -> Result<Option<crate::pins::Pins>, String> {
        match layout {
            Some(text) if !text.trim().is_empty() => Ok(Some(crate::pins::parse(text).map_err(|e| format!("layout error: {e}"))?)),
            Some(_) => Ok(Some(Default::default())),
            None => Ok(None),
        }
    };
    match flow::detect(src)? {
        flow::Kind::Flowchart => {
            let pins = pins()?;
            let metrics = text::Metrics::new(FONT_DATA);
            let doc = crate::flowchart::parse_with(src, &crate::flowchart::Limits::NONE)?;
            let built = flow::build(&doc, &metrics);
            let mut look = crate::look::Look::resolve(Some(theme), Some(src), "paper")?;
            look.lines = lines;
            let svg = flow::render_pinned(&built, &look, false, &metrics, flow::Format::Svg, pins.as_ref())?.out;
            let json = if want_scene { Some(flow::render_pinned(&built, &look, false, &metrics, flow::Format::Excalidraw, pins.as_ref())?.out) } else { None };
            Ok((svg, json))
        }
        flow::Kind::Class => {
            let pins = pins()?;
            let svg = crate::class::render_with(src, theme, false, pins.as_ref())?.svg;
            let json = if want_scene { Some(scene_export::write(&crate::class::scene_with(src, theme, false, pins.as_ref())?.0, excal)) } else { None };
            Ok((svg, json))
        }
        flow::Kind::State => {
            let pins = pins()?;
            let svg = crate::state::render_with(src, theme, false, pins.as_ref())?.svg;
            let json = if want_scene { Some(scene_export::write(&crate::state::scene_with(src, theme, false, pins.as_ref())?.0, excal)) } else { None };
            Ok((svg, json))
        }
        flow::Kind::Other(name) => {
            if layout.is_some() {
                return Err(format!("{name} diagrams cannot be given a layout; only flowchart, class, state and ER diagrams can"));
            }
            if want_scene {
                return Err(format!("{name} diagrams have no Excalidraw export; render them as SVG"));
            }
            Ok((crate::diagrams::render(name, src, theme, false)?.0, None))
        }
        flow::Kind::Er => {
            let model = crate::parse::parse(src).map_err(|e| format!("parse error: {e}"))?;
            let pinned = match layout {
                Some(text) if !text.trim().is_empty() => crate::layout_io::read_text(text, &model).map_err(|e| format!("layout error: {e}"))?.0,
                _ => Default::default(),
            };
            let job = run::Job { theme: Some(theme.to_string()), source: Some(src.to_string()), lines, ..Default::default() };
            let vias = layout.map(crate::layout_io::vias_text).unwrap_or_default();
            run::lay_er(&model, &job, &pinned, &vias, String::new(), |d| {
                let json = want_scene.then(|| crate::excalidraw::write(&d.scene, d.metrics));
                Ok((d.svg, json))
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOW: &str = "flowchart LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C[Done]\n";
    const ER: &str = "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  CUSTOMER { int id PK }\n";

    #[test]
    fn renders_flowchart_and_er() {
        assert!(render_svg(FLOW, "").unwrap().starts_with("<svg"));
        assert!(render_svg(ER, "dark").unwrap().contains("CUSTOMER"));
    }

    #[test]
    fn excalidraw_outputs() {
        for src in [FLOW, ER] {
            assert!(to_excalidraw(src).unwrap().contains("\"elements\""));
            let s = to_excalidraw_svg(src, "paper").unwrap();
            assert_eq!(crate::excalidraw_svg::extract(&s).unwrap(), to_excalidraw(src).unwrap());
        }
    }

    #[test]
    fn errors_are_messages() {
        assert!(render_svg(FLOW, "nope").unwrap_err().contains("unknown theme"));
        assert!(render_svg("erDiagram\n A ||--o{ B\n  ???", "").is_err());
        assert!(render_svg("", "").is_err());
        assert!(render_svg(FLOW, "theme.json").is_err());
    }
}
