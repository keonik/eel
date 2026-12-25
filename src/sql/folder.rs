use super::{Schema, lex, without_down_sections};
use crate::parse::Model;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

pub fn parse_dir(dir: &Path) -> Result<Model, String> {
    let files = in_order(dir)?;
    if files.is_empty() {
        return Err("no .sql migrations found".into());
    }
    let read = |path: &PathBuf| std::fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).map_err(|e| format!("{}: {e}", path.display()));
    let scripts = files.iter().map(read).collect::<Result<Vec<_>, _>>()?;
    let mysql = scripts.iter().any(|s| lex::looks_like_mysql(s)) && !scripts.iter().any(|s| s.contains("PostgreSQL database dump"));
    let mut schema = Schema::default();
    for (path, script) in files.iter().zip(&scripts) {
        schema.script(&without_down_sections(script), mysql).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let mut model = schema.finished()?;
    model.notes.push(format!("replayed {} migration files", files.len()));
    Ok(model)
}

fn in_order(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let journal = dir.join("meta/_journal.json");
    if journal.is_file() {
        return journaled(dir, &journal);
    }
    let nested = dir.join("migrations");
    if nested.is_dir() {
        return in_order(&nested);
    }
    let mut files = Vec::new();
    walk(dir, &mut files)?;
    if files.iter().any(|f| flyway(f).is_some()) {
        return Ok(flyway_order(files));
    }
    files.sort_by(|a, b| natural(&relative(dir, a), &relative(dir, b)));
    Ok(files)
}

fn journaled(dir: &Path, journal: &Path) -> Result<Vec<PathBuf>, String> {
    let fail = |e: String| format!("{}: {e}", journal.display());
    let text = std::fs::read_to_string(journal).map_err(|e| fail(e.to_string()))?;
    let doc: serde_json::Value = serde_json::from_str(&text).map_err(|e| fail(e.to_string()))?;
    let entries = doc["entries"].as_array().ok_or_else(|| fail("no `entries`".into()))?;
    let mut tagged = entries
        .iter()
        .map(|e| Some((e["idx"].as_u64()?, e["tag"].as_str()?)))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| fail("every entry needs `idx` and `tag`".into()))?;
    tagged.sort_unstable();
    tagged
        .into_iter()
        .map(|(_, tag)| {
            let file = dir.join(format!("{tag}.sql"));
            if file.is_file() { Ok(file) } else { Err(fail(format!("names {tag}, but {} is missing", file.display()))) }
        })
        .collect()
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        let name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if path.is_dir() {
            if !name.starts_with('.') && !["meta", "node_modules", "target"].contains(&name.as_str()) {
                walk(&path, files)?;
            }
        } else if name.ends_with(".sql") && name != "down.sql" && !name.ends_with(".down.sql") {
            files.push(path);
        }
    }
    Ok(())
}

fn relative(dir: &Path, file: &Path) -> String {
    file.strip_prefix(dir).unwrap_or(file).to_string_lossy().replace('\\', "/")
}

#[derive(PartialEq)]
enum Flyway {
    Baseline(Vec<u64>),
    Versioned(Vec<u64>),
    Repeatable(String),
}

fn flyway(file: &Path) -> Option<Flyway> {
    let name = file.file_name()?.to_str()?;
    let (head, description) = name.split_once("__")?;
    if head == "R" {
        return Some(Flyway::Repeatable(description.to_string()));
    }
    let kind = head.chars().next()?;
    let version = head[kind.len_utf8()..].split(['.', '_']).map(|n| n.parse().ok()).collect::<Option<Vec<u64>>>()?;
    match kind {
        'V' => Some(Flyway::Versioned(version)),
        'B' => Some(Flyway::Baseline(version)),
        _ => None,
    }
}

fn flyway_order(files: Vec<PathBuf>) -> Vec<PathBuf> {
    let named: Vec<(Flyway, PathBuf)> = files.into_iter().filter_map(|f| Some((flyway(&f)?, f))).collect();
    let baseline = named.iter().filter_map(|(k, _)| if let Flyway::Baseline(v) = k { Some(v.clone()) } else { None }).max();
    let rank = |kind: &Flyway| match kind {
        Flyway::Baseline(v) if Some(v) == baseline.as_ref() => Some((0, v.clone(), String::new())),
        Flyway::Versioned(v) if baseline.as_ref().is_none_or(|b| v > b) => Some((1, v.clone(), String::new())),
        Flyway::Repeatable(d) => Some((2, vec![], d.clone())),
        _ => None,
    };
    let mut ranked: Vec<_> = named.into_iter().filter_map(|(k, f)| Some((rank(&k)?, f))).collect();
    ranked.sort();
    ranked.into_iter().map(|(_, f)| f).collect()
}

fn natural(a: &str, b: &str) -> Ordering {
    let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (mut x, mut y) = (a, b);
    loop {
        let (n, m) = (digits(x), digits(y));
        if n > 0 && m > 0 {
            let (p, q) = (x[..n].trim_start_matches('0'), y[..m].trim_start_matches('0'));
            let order = p.len().cmp(&q.len()).then_with(|| p.cmp(q));
            if order != Ordering::Equal {
                return order;
            }
            (x, y) = (&x[n..], &y[m..]);
            continue;
        }
        let (mut xs, mut ys) = (x.chars(), y.chars());
        match (xs.next(), ys.next()) {
            (Some(c), Some(d)) if c == d => (x, y) = (xs.as_str(), ys.as_str()),
            (c, d) => return c.cmp(&d).then_with(|| a.cmp(b)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_names_sort_by_value() {
        let mut names = vec!["10_b.up.sql", "2_a.up.sql", "20260101_x/migration.sql", "1_z.up.sql", "20251231_y/migration.sql"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, ["1_z.up.sql", "2_a.up.sql", "10_b.up.sql", "20251231_y/migration.sql", "20260101_x/migration.sql"]);
    }

    #[test]
    fn flyway_runs_the_newest_baseline_then_later_versions_then_repeatables() {
        let files = ["V1__a.sql", "R__views.sql", "V2.1__c.sql", "V10__d.sql", "B2__base.sql", "V2__b.sql", "U2__undo.sql", "afterMigrate.sql"];
        let ordered = flyway_order(files.iter().map(PathBuf::from).collect());
        assert_eq!(ordered, ["B2__base.sql", "V2.1__c.sql", "V10__d.sql", "R__views.sql"].map(PathBuf::from));
    }
}
