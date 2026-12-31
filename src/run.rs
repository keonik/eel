//! model -> layout -> routed scene -> file. Used by the CLI.

use crate::{check, layout, layout_io, parse::Model, render, text};
use crate::clock::Instant;

/// diagrams with more relations than this do not reserve room for labels
const LABEL_ROOM_MAX_RELS: usize = 60;
/// up to this many relations a pair also gets room for its cardinality markers, both ways round
const FULL_ROOM_MAX_RELS: usize = 30;
const FONT_DATA: &[u8] = include_bytes!("../assets/Arimo.ttf");

#[derive(Default)]
pub struct Job {
    pub output: String,
    /// positions to pin: an `erd-layout` JSON file or a previous SVG
    pub layout_in: Option<String>,
    /// write the layout as JSON here too
    pub json_out: Option<String>,
    pub do_check: bool,
    /// a preset name or a theme file (see `crate::look`); unset means `paper`
    pub theme: Option<String>,
    pub lines: Option<crate::lines::Lines>,
    /// the diagram's text, so its own `theme` / `themeVariables` config applies
    pub source: Option<String>,
    /// quicker layout (one start, short polish)
    pub fast: bool,
    /// PNG zoom, default 2 (capped at 50 megapixels)
    pub scale: Option<f32>,
}

pub struct Done {
    pub summary: String,
    pub report: Option<String>,
}

/// Everything `run` and the string API need from one laid-out ER diagram.
pub struct ErDrawn<'a> {
    pub scene: render::Scene<'a>,
    pub metrics: &'a text::Metrics<'a>,
    pub svg: String,
    pub doc: layout_io::LayoutDoc,
    pub warnings: String,
    pub layout_ms: f64,
}

/// theme, layout (pinned positions from `pinned`), routing and SVG for one ER diagram; `f` gets
/// the result while the borrowed scene is alive
pub fn lay_er<T>(model: &Model, job: &Job, pinned: &std::collections::HashMap<usize, (f32, f32)>, vias: &std::collections::HashMap<String, Vec<(f32, f32)>>, mut warnings: String, f: impl for<'a> FnOnce(ErDrawn<'a>) -> Result<T, String>) -> Result<T, String> {
    let mut look = crate::look::Look::resolve(job.theme.as_deref(), job.source.as_deref(), "paper")?;
    look.lines = job.lines;
    let theme = crate::theme::Theme::from_look(look);
    let metrics = text::Metrics::new(FONT_DATA);
    let t = Instant::now();
    let boxes = render::size_boxes(model, &metrics);
    let sizes: Vec<_> = boxes.iter().map(|b| b.size).collect();
    let edges: Vec<_> = model.rels.iter().map(|r| (r.a, r.b)).collect();
    for n in &model.notes {
        warnings += &format!("note: {n}\n");
    }
    let mut pos = if !model.entities.is_empty() && pinned.len() == model.entities.len() {
        vec![(0.0, 0.0); model.entities.len()]
    } else {
        {
            // A relation's label needs room between its two tables. On big schemas that extra room
            // costs speed and adds crossings (cal.com: 3x slower), so it is for small diagrams only.
            let mut extra = std::collections::HashMap::<(usize, usize), (f32, f32)>::new();
            for r in model.rels.iter().filter(|r| model.rels.len() <= LABEL_ROOM_MAX_RELS && r.a != r.b) {
                let e = extra.entry((r.a.min(r.b), r.a.max(r.b))).or_insert((0.0, 0.0));
                let (ex, ey) = render::pair_room(r, &metrics, model.rels.len() <= FULL_ROOM_MAX_RELS);
                *e = (e.0.max(ex), e.1.max(ey));
            }
            let mut params = layout::Params { fast: job.fast, pair_extra: std::sync::Arc::new(extra), ..Default::default() };
            if theme.lines != crate::lines::Lines::Straight {
                (params.gap, params.margin) = (params.gap + 20.0, params.margin + 20.0);
            }
            layout::layout(&sizes, &edges, &params)
        }
    };
    for (&i, &p) in pinned {
        pos[i] = p;
    }
    for p in pos.iter_mut() {
        *p = ((p.0 * 10.0).round() / 10.0, (p.1 * 10.0).round() / 10.0);
    }
    let layout_ms = t.elapsed().as_secs_f64() * 1000.0;

    let mut routed = render::route_shaped(model, &pos, &boxes, theme.lines);
    let used = if vias.is_empty() { vec![] } else { render::apply_vias(model, &pos, &boxes, &mut routed, vias) };
    let scene = render::Scene { model, boxes: &boxes, pos: &pos, edges: &routed, theme: &theme };
    let doc = layout_io::doc_with(&scene, &used);
    let json = serde_json::to_string(&doc).map_err(|e| e.to_string())?;
    let svg = render::svg(&scene, &metrics, &json);
    f(ErDrawn { scene, metrics: &metrics, svg, doc, warnings, layout_ms })
}

pub fn run(model: &Model, job: &Job) -> Result<Done, String> {
    let mut warnings = String::new();
    let vias = job.layout_in.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| layout_io::vias_text(&t)).unwrap_or_default();
    let pinned = match &job.layout_in {
        Some(path) => {
            let (pinned, unknown) = layout_io::read(path, model).map_err(|e| format!("layout error: {e}"))?;
            for id in unknown {
                warnings += &format!("warning: layout names an entity that is not in the diagram: {id}\n");
            }
            pinned
        }
        None => Default::default(),
    };
    lay_er(model, job, &pinned, &vias, warnings, |d| {
        let ErDrawn { scene, metrics, svg, doc, warnings, layout_ms } = d;
        let metrics = metrics;
        if let Some(j) = &job.json_out {
            std::fs::write(j, serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?).map_err(|e| format!("{j}: {e}"))?;
        }
        let report = if job.do_check { Some(serde_json::to_string_pretty(&check::check(&scene, metrics)).map_err(|e| e.to_string())?) } else { None };

        if let Some(dir) = std::path::Path::new(&job.output).parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        if crate::excalidraw_svg::is_path(&job.output) {
            let embedded = crate::excalidraw_svg::embed(&svg, &crate::excalidraw::write(&scene, metrics));
            std::fs::write(&job.output, embedded).map_err(|e| format!("{}: {e}", job.output))?;
        } else if job.output.ends_with(".excalidraw") {
            std::fs::write(&job.output, crate::excalidraw::write(&scene, metrics)).map_err(|e| format!("{}: {e}", job.output))?;
        } else if job.output.ends_with(".tldr") {
            std::fs::write(&job.output, crate::tldraw::write(&scene)).map_err(|e| format!("{}: {e}", job.output))?;
        } else if job.output.ends_with(".drawio") {
            std::fs::write(&job.output, crate::drawio::write(&scene)).map_err(|e| format!("{}: {e}", job.output))?;
        } else if job.output.ends_with(".png") {
            write_png(&svg, job)?;
        } else {
            std::fs::write(&job.output, &svg).map_err(|e| format!("{}: {e}", job.output))?;
        }
        Ok(Done {
            summary: format!("{warnings}{} entities, {} relations | layout {:.1} ms", model.entities.len(), model.rels.len(), layout_ms),
            report,
        })
    })
}

/// without the `png` feature (the wasm build) there is no rasterizer
#[cfg(not(feature = "png"))]
pub fn write_png(_svg: &str, _job: &Job) -> Result<(), String> {
    Err("this build of eel has no PNG output (built without the `png` feature)".into())
}

/// rasterize an SVG made by this crate (it uses the bundled font only) into `job.output`
#[cfg(feature = "png")]
pub fn write_png(svg: &str, job: &Job) -> Result<(), String> {
    let mut opt = resvg::usvg::Options::default();
    opt.font_family = "Arimo".to_string();
    let fonts = resvg::usvg::FontdbResolver::new(|| {
        let mut db = resvg::usvg::fontdb::Database::new();
        db.load_font_data(FONT_DATA.to_vec());
        db
    });
    let resolvers = resvg::usvg::Resolvers { font: &fonts, ..Default::default() };
    let tree = resvg::usvg::Tree::from_str(svg, &opt, &resolvers).map_err(|e| format!("svg does not parse: {e}"))?;
    let s = tree.size();
    let zoom = (50_000_000.0f32 / (s.width() * s.height())).sqrt().min(job.scale.unwrap_or(2.0));
    let (w, h) = ((s.width() * zoom).ceil() as u32, (s.height() * zoom).ceil() as u32);
    let mut pm = resvg::tiny_skia::Pixmap::new(w, h).ok_or("pixmap too large")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(zoom, zoom), &mut pm.as_mut());
    pm.save_png(&job.output).map_err(|e| format!("{}: {e}", job.output))
}

/// a flowchart: parse, lay out, draw, write `.svg` or `.png`
pub fn run_flow(src: &str, job: &Job) -> Result<Done, String> {
    let metrics = text::Metrics::new(FONT_DATA);
    let t = Instant::now();
    let doc = crate::flowchart::parse_with(src, &crate::flowchart::Limits::NONE)?;
    let built = crate::flow::build(&doc, &metrics);
    draw_flow(&built, &metrics, Some(src), t.elapsed(), job)
}

pub fn run_dot(src: &[u8], job: &Job) -> Result<Done, String> {
    let metrics = text::Metrics::new(FONT_DATA);
    let t = Instant::now();
    let graph = crate::dot::parse(src).map_err(|e| format!("parse error: {e}"))?;
    let (built, notes) = crate::dot::built(&graph, &metrics);
    let mut done = draw_flow(&built, &metrics, None, t.elapsed(), job)?;
    done.summary = notes.into_iter().chain([done.summary]).collect::<Vec<_>>().join("\n");
    Ok(done)
}

fn draw_flow(built: &crate::flow::Built, metrics: &text::Metrics, src: Option<&str>, t_parse: std::time::Duration, job: &Job) -> Result<Done, String> {
    let format = crate::flow::Format::from_path(&job.output).unwrap_or(crate::flow::Format::Svg);
    let mut look = crate::look::Look::resolve(job.theme.as_deref(), src, "paper")?;
    look.lines = job.lines;
    // asked for a layout (to read or to write): pins, possibly none; the SVG then carries its layout
    let pins = read_pins(job)?;
    let flowed = crate::flow::render_pinned(built, &look, job.fast, metrics, format, pins.as_ref())?;
    let (svg, phases) = (flowed.out, flowed.phases);
    if let (Some(j), Some(layout)) = (&job.json_out, &flowed.layout) {
        let pretty: serde_json::Value = serde_json::from_str(layout).map_err(|e| e.to_string())?;
        std::fs::write(j, serde_json::to_string_pretty(&pretty).map_err(|e| e.to_string())?).map_err(|e| format!("{j}: {e}"))?;
    }
    if let Some(dir) = std::path::Path::new(&job.output).parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    if job.output.ends_with(".png") {
        write_png(&svg, job)?;
    } else if crate::excalidraw_svg::is_path(&job.output) {
        let scene = crate::flow::render_pinned(built, &look, job.fast, metrics, crate::flow::Format::Excalidraw, pins.as_ref())?.out;
        std::fs::write(&job.output, crate::excalidraw_svg::embed(&svg, &scene)).map_err(|e| format!("{}: {e}", job.output))?;
    } else if crate::flow::Format::from_path(&job.output).is_some() {
        std::fs::write(&job.output, &svg).map_err(|e| format!("{}: {e}", job.output))?;
    } else {
        return Err("flowcharts are written as .svg, .png, .excalidraw, .drawio or .tldr".into());
    }
    let mut summary = String::new();
    if let Some(n) = crate::pins::unknown_note(&flowed.unknown) {
        summary += &format!("warning: {n}\n");
    }
    let report = if job.do_check { Some(serde_json::to_string_pretty(&crate::flow::check_with(built, metrics, job.fast, pins.as_ref(), &look)).map_err(|e| e.to_string())?) } else { None };
    for name in &flowed.unknown_curves {
        summary += &format!("note: unknown curve `{}`; those lines are drawn as if it were not set\n", name.escape_debug());
    }
    if built.skipped > 0 {
        summary += &format!("note: {} in style lines are not drawn (fill, stroke, stroke-width, color and stroke-dasharray are)\n", built.skipped);
    }
    summary += &format!("{} nodes, {} edges | parse+build {:.1} ms, measure {:.1}, layout {:.1}, svg {:.1} ms", built.flow.nodes.len(), built.flow.edges.len(), t_parse.as_secs_f64() * 1000.0, phases.size, phases.layout, phases.svg);
    Ok(Done { summary, report })
}

/// The pins `--layout` asks for (an empty set when only `--json` asks for the layout), read from
/// a JSON layout, an eel SVG or an Excalidraw file. None when neither is asked for.
pub fn read_pins(job: &Job) -> Result<Option<crate::pins::Pins>, String> {
    match &job.layout_in {
        Some(path) => {
            let text = std::fs::read_to_string(path).map_err(|e| format!("layout error: {path}: {e}"))?;
            crate::pins::parse(&text).map(Some).map_err(|e| format!("layout error: {e}"))
        }
        None => Ok(job.json_out.as_ref().map(|_| Default::default())),
    }
}

/// a diagram type whose module draws SVG itself (class, ...): write `.svg` or `.png`
pub fn run_svg(kind: &str, rendered: Result<(String, Vec<String>, (f64, f64, f64)), String>, job: &Job) -> Result<Done, String> {
    let (svg, notes, (parse, layout, draw)) = rendered?;
    if let Some(dir) = std::path::Path::new(&job.output).parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    if job.output.ends_with(".png") {
        write_png(&svg, job)?;
    } else if job.output.ends_with(".svg") {
        std::fs::write(&job.output, &svg).map_err(|e| format!("{}: {e}", job.output))?;
    } else {
        return Err(format!("{kind} diagrams are written as .svg or .png for now"));
    }
    let mut summary = String::new();
    for n in notes {
        summary += &format!("note: {n}\n");
    }
    summary += &format!("{kind} | parse+build {parse:.1} ms, layout {layout:.1}, svg {draw:.1} ms");
    Ok(Done { summary, report: None })
}
