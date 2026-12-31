use eel::{dbml, graph, graphql, parse, run, sql};

const FORMATS: [&str; 6] = ["mermaid", "sql", "json", "dbml", "dot", "graphql"];
const SQL_AS_MARKDOWN: &str = "SQL input cannot be written as .md yet; use .svg, .png or a drawing format";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut job = run::Job::default();
    let mut input = None;
    let mut output = None;
    let mut from = None;
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => output = it.next().cloned(),
            "--from" => from = Some(it.next().cloned().unwrap_or_default()),
            "--json" => job.json_out = it.next().cloned(),
            "--layout" => job.layout_in = it.next().cloned(),
            "--check" => job.do_check = true,
            "--scale" => job.scale = it.next().and_then(|v| v.parse().ok()),
            "--fast" => job.fast = true,
            "--theme" => job.theme = it.next().cloned(),
            "--lines" => match eel::lines::Lines::parse(it.next().map_or("", String::as_str)) {
                Ok(lines) => job.lines = Some(lines),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(2);
                }
            },
            _ => input = Some(a.clone()),
        }
    }
    let (Some(input), Some(output)) = (input, output) else {
        eprintln!("usage: eel <in.mmd|in.sql|migrations/|in.dbml|in.dot|in.gv|in.graphql|in.json|-> [--from mermaid|sql|json|dbml|dot|graphql] -o <out.svg|out.png|out.excalidraw|out.excalidraw.svg|out.drawio|out.tldr|out.md> [--layout layout.json|previous.svg] [--json layout.json] [--check] [--fast] [--scale N] [--theme NAME|theme.json] [--lines straight|curved|orthogonal]\nthemes: {} (or a Mermaid config file with themeVariables)", eel::look::PRESETS.join(", "));
        std::process::exit(2);
    };
    job.output = output;
    if let Some(f) = from.as_deref().filter(|f| !FORMATS.contains(f)) {
        eprintln!("unknown input format `{f}`; --from takes {}", FORMATS.join(", "));
        std::process::exit(2);
    }
    if std::path::Path::new(&input).is_dir() {
        if from.as_deref().is_some_and(|f| f != "sql") {
            eprintln!("{input} is a folder; only SQL migrations are read from one");
            std::process::exit(2);
        }
        let model = sql::parse_dir(std::path::Path::new(&input)).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(1)
        });
        if job.output.ends_with(".md") {
            eprintln!("{SQL_AS_MARKDOWN}");
            std::process::exit(1);
        }
        return draw_model(&model, &job);
    }
    let extension = std::path::Path::new(&input).extension().and_then(|e| e.to_str()).unwrap_or_default();
    if from.is_none() && extension.eq_ignore_ascii_case("sql") {
        from = Some("sql".into());
    }
    if from.is_none() && extension.eq_ignore_ascii_case("dbml") {
        from = Some("dbml".into());
    }
    if from.is_none() && ["dot", "gv"].iter().any(|e| extension.eq_ignore_ascii_case(e)) {
        from = Some("dot".into());
    }
    if from.as_deref() == Some("dot") {
        return draw_dot(&input, &job);
    }
    if from.is_none() && ["graphql", "graphqls", "gql"].iter().any(|e| extension.eq_ignore_ascii_case(e)) {
        from = Some("graphql".into());
    }
    let src = read_input(&input, from.as_deref() == Some("sql")).unwrap_or_else(|e| {
        eprintln!("{input}: {e}");
        std::process::exit(1)
    });
    // `.json` (or stdin starting with `{`) is the generic box-and-edge graph, anything else Mermaid text
    let from = from.unwrap_or_else(|| {
        if input.ends_with(".json") || (input == "-" && src.trim_start().starts_with('{')) {
            "json".into()
        } else {
            "mermaid".into()
        }
    });
    let (is_graph, is_sql) = (from == "json", from == "sql");
    let (is_dbml, is_graphql) = (from == "dbml", from == "graphql");
    if job.output.ends_with(".md") {
        let done = if is_dbml {
            Err("DBML input cannot be written as .md; use .svg, .png or a drawing format".to_string())
        } else if is_graphql {
            Err("GraphQL input cannot be written as .md; use .svg, .png or a drawing format".to_string())
        } else if is_sql {
            Err(SQL_AS_MARKDOWN.to_string())
        } else if is_graph {
            Err("a JSON graph has no Mermaid text, so it cannot be written as .md".to_string())
        } else {
            eel::flow::detect(&src).and_then(|_| eel::markdown::write(&src, &job.output))
        };
        if let Err(e) = done {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    if from == "mermaid" {
        if job.lines.is_some() {
            if let Ok(eel::flow::Kind::Class | eel::flow::Kind::State | eel::flow::Kind::Other(_)) = eel::flow::detect(&src) {
                eprintln!("note: --lines applies to flowchart and ER diagrams; this one is drawn as usual");
            }
        }
        match eel::flow::detect(&src) {
            Ok(eel::flow::Kind::Flowchart) => {
                return match run::run_flow(&src, &job) {
                    Ok(done) => {
                        if let Some(r) = done.report {
                            println!("{r}");
                        }
                        eprintln!("{}", done.summary)
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                };
            }
            Ok(eel::flow::Kind::Class) => {
                let theme = job.theme.clone().unwrap_or_else(|| "paper".into());
                let pins = read_pins(&job);
                if job.json_out.is_some() {
                    write_layout(&job, eel::class::render_with(&src, &theme, job.fast, pins.as_ref()).ok().and_then(|r| r.layout));
                }
                if let Some(f) = eel::scene::ExportFormat::from_path(&job.output) {
                    return export("class", eel::class::scene_with(&src, &theme, job.fast, pins.as_ref()), f, &job);
                }
                let r = eel::class::render_with(&src, &theme, job.fast, pins.as_ref()).map(|r| (r.svg, r.notes, r.phases));
                let r = with_scene(r, &job, || eel::class::scene_with(&src, &theme, job.fast, pins.as_ref()));
                let report = job.do_check.then(|| eel::class::check(&src, job.fast, pins.as_ref()).and_then(|c| serde_json::to_string_pretty(&c).map_err(|e| e.to_string())));
                return match run::run_svg("class", r, &job) {
                    Ok(done) => {
                        match report {
                            Some(Ok(r)) => println!("{r}"),
                            Some(Err(e)) => eprintln!("check: {e}"),
                            None => {}
                        }
                        eprintln!("{}", done.summary)
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                };
            }
            Ok(eel::flow::Kind::State) => {
                let theme = job.theme.clone().unwrap_or_else(|| "paper".into());
                let pins = read_pins(&job);
                if job.json_out.is_some() {
                    write_layout(&job, eel::state::render_with(&src, &theme, job.fast, pins.as_ref()).ok().and_then(|r| r.layout));
                }
                if let Some(f) = eel::scene::ExportFormat::from_path(&job.output) {
                    return export("state", eel::state::scene_with(&src, &theme, job.fast, pins.as_ref()), f, &job);
                }
                let r = eel::state::render_with(&src, &theme, job.fast, pins.as_ref()).map(|r| (r.svg, r.notes, r.phases));
                let r = with_scene(r, &job, || eel::state::scene_with(&src, &theme, job.fast, pins.as_ref()));
                let report = job.do_check.then(|| eel::state::check(&src, job.fast, pins.as_ref()).and_then(|c| serde_json::to_string_pretty(&c).map_err(|e| e.to_string())));
                return match run::run_svg("state", r, &job) {
                    Ok(done) => {
                        match report {
                            Some(Ok(r)) => println!("{r}"),
                            Some(Err(e)) => eprintln!("check: {e}"),
                            None => {}
                        }
                        eprintln!("{}", done.summary)
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                };
            }
            Ok(eel::flow::Kind::Other(name)) => {
                let theme = job.theme.clone().unwrap_or_else(|| "paper".into());
                if eel::excalidraw_svg::is_path(&job.output) {
                    eprintln!("{name} diagrams have no Excalidraw export, so {} cannot be written; use .svg or .png", job.output);
                    std::process::exit(1);
                }
                return match run::run_svg(name, eel::diagrams::render(name, &src, &theme, job.fast), &job) {
                    Ok(done) => eprintln!("{}", done.summary),
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                };
            }
            Ok(eel::flow::Kind::Er) => {}
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    let parsed = if is_graph {
        graph::parse(&src)
    } else if is_sql {
        sql::parse(&src)
    } else if is_dbml {
        dbml::read(&src)
    } else if is_graphql {
        graphql::read(&src)
    } else {
        parse::parse(&src)
    };
    let model = parsed.unwrap_or_else(|e| {
        eprintln!("parse error: {e}");
        std::process::exit(1)
    });
    if from == "mermaid" {
        job.source = Some(src.clone());
    }
    draw_model(&model, &job);
}

fn draw_model(model: &eel::parse::Model, job: &run::Job) {
    match run::run(model, job) {
        Ok(done) => {
            if let Some(r) = done.report {
                println!("{r}");
            }
            eprintln!("{}", done.summary);
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

fn draw_dot(input: &str, job: &run::Job) {
    if job.output.ends_with(".md") {
        eprintln!("DOT input cannot be written as .md; use .svg, .png or a drawing format");
        std::process::exit(1);
    }
    let src = read_bytes(input).unwrap_or_else(|e| {
        eprintln!("{input}: {e}");
        std::process::exit(1)
    });
    match run::run_dot(&src, job) {
        Ok(done) => {
            if let Some(r) = done.report {
                println!("{r}");
            }
            eprintln!("{}", done.summary);
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

fn read_bytes(input: &str) -> std::io::Result<Vec<u8>> {
    if input == "-" {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut bytes)?;
        return Ok(bytes);
    }
    std::fs::read(input)
}

fn read_input(input: &str, any_bytes: bool) -> std::io::Result<String> {
    let bytes = read_bytes(input)?;
    match String::from_utf8(bytes) {
        Ok(text) => Ok(text),
        Err(e) if any_bytes => Ok(String::from_utf8_lossy(e.as_bytes()).into_owned()),
        Err(_) => Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "stream did not contain valid UTF-8")),
    }
}

/// a class or state diagram as a file for another drawing tool (`.excalidraw`, `.drawio`, `.tldr`)
fn export(kind: &str, scene: Result<(eel::scene::Scene, Vec<String>), String>, format: eel::scene::ExportFormat, job: &run::Job) {
    let done = scene.and_then(|(scene, notes)| {
        if let Some(dir) = std::path::Path::new(&job.output).parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&job.output, eel::scene_export::write(&scene, format)).map_err(|e| format!("{}: {e}", job.output))?;
        Ok((scene.items.len(), notes))
    });
    match done {
        Ok((shapes, notes)) => {
            for n in notes {
                eprintln!("note: {n}");
            }
            eprintln!("{kind} | {shapes} shapes");
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

/// the pins `--layout` names, or (when it is not given) none; a bad file ends the run
fn read_pins(job: &run::Job) -> Option<eel::pins::Pins> {
    run::read_pins(job).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    })
}

/// `--json`: the layout as a file
fn write_layout(job: &run::Job, layout: Option<String>) {
    let (Some(path), Some(layout)) = (&job.json_out, layout) else { return };
    let pretty = serde_json::from_str::<serde_json::Value>(&layout).ok().and_then(|v| serde_json::to_string_pretty(&v).ok()).unwrap_or(layout);
    if let Err(e) = std::fs::write(path, pretty) {
        eprintln!("{path}: {e}");
        std::process::exit(1);
    }
}

type Rendered = Result<(String, Vec<String>, (f64, f64, f64)), String>;

/// for `-o x.excalidraw.svg`: the rendered SVG with the diagram's Excalidraw scene embedded
fn with_scene(r: Rendered, job: &run::Job, scene: impl FnOnce() -> Result<(eel::scene::Scene, Vec<String>), String>) -> Rendered {
    if !eel::excalidraw_svg::is_path(&job.output) {
        return r;
    }
    let (svg, notes, phases) = r?;
    let json = eel::scene_export::write(&scene()?.0, eel::scene::ExportFormat::Excalidraw);
    Ok((eel::excalidraw_svg::embed(&svg, &json), notes, phases))
}
