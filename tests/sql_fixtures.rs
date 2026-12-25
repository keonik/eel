use eel::parse::{Card, Model};
use eel::sql;
use std::io::Write;
use std::process::{Command, Stdio};

fn fixture(name: &str) -> String {
    format!("{}/tests/sql/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn model(name: &str) -> Model {
    sql::parse(&std::fs::read_to_string(fixture(name)).unwrap()).unwrap()
}

fn rel(m: &Model, parent: &str, child: &str, label: &str) -> (Card, Card) {
    let name = |i: usize| m.entities[i].name.as_str();
    let found = m.rels.iter().find(|r| name(r.a) == parent && name(r.b) == child && r.label == label);
    let r = found.unwrap_or_else(|| panic!("no relation {parent} -> {child} on {label}"));
    (r.ca, r.cb)
}

fn marks<'a>(m: &'a Model, table: &str, column: &str) -> (&'a str, &'a str) {
    let e = m.entities.iter().find(|e| e.name == table).unwrap_or_else(|| panic!("no table {table}"));
    let a = e.attrs.iter().find(|a| a.name == column).unwrap_or_else(|| panic!("no column {table}.{column}"));
    (a.ty.as_str(), a.marks.as_str())
}

#[test]
fn pg_dump_of_pagila() {
    let m = model("pagila-pg_dump.sql");
    assert_eq!((m.entities.len(), m.rels.len()), (15, 21));
    assert_eq!(rel(&m, "language", "film", "language_id"), (Card::One, Card::ZeroMany));
    assert_eq!(rel(&m, "language", "film", "original_language_id"), (Card::ZeroOne, Card::ZeroMany));
    assert_eq!(rel(&m, "customer", "payment", "customer_id"), (Card::One, Card::ZeroMany));
    assert_eq!(marks(&m, "film_actor", "film_id"), ("integer", "PK, FK"));
    assert_eq!(marks(&m, "film", "rating"), ("mpaa_rating", ""));
    assert!(m.notes.iter().any(|n| n.contains("partitions")));
}

#[test]
fn mysqldump_of_sakila() {
    let m = model("sakila-mysqldump.sql");
    assert_eq!((m.entities.len(), m.rels.len()), (16, 22));
    assert_eq!(rel(&m, "staff", "store", "manager_staff_id"), (Card::One, Card::ZeroOne));
    assert_eq!(rel(&m, "rental", "payment", "rental_id"), (Card::ZeroOne, Card::ZeroMany));
    assert_eq!(marks(&m, "store", "manager_staff_id"), ("tinyint unsigned", "FK, UK"));
    assert_eq!(marks(&m, "film", "rating"), ("enum", ""));
}

#[test]
fn sqlite_schema_of_chinook() {
    let m = model("chinook-sqlite.sql");
    assert_eq!((m.entities.len(), m.rels.len()), (11, 11));
    assert_eq!(rel(&m, "Artist", "Album", "ArtistId"), (Card::One, Card::ZeroMany));
    assert_eq!(rel(&m, "Employee", "Customer", "SupportRepId"), (Card::ZeroOne, Card::ZeroMany));
    assert_eq!(rel(&m, "Employee", "Employee", "ReportsTo"), (Card::ZeroOne, Card::ZeroMany));
    assert_eq!(marks(&m, "PlaylistTrack", "TrackId"), ("INTEGER", "PK, FK"));
}

#[test]
fn prisma_migration_draws_its_unique_indexes_as_one_to_one() {
    let m = model("prisma/migrations/20260105120000_init/migration.sql");
    assert_eq!((m.entities.len(), m.rels.len()), (6, 4));
    assert_eq!(rel(&m, "User", "Profile", "userId"), (Card::One, Card::ZeroOne));
    assert_eq!(rel(&m, "User", "Post", "authorId"), (Card::One, Card::ZeroMany));
    assert_eq!(marks(&m, "User", "email"), ("TEXT", "UK"));
    assert_eq!(marks(&m, "Profile", "userId"), ("INTEGER", "FK, UK"));
}

fn eel(args: &[&str], stdin: &[u8]) -> (bool, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_eel")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let _ = child.stdin.take().unwrap().write_all(stdin);
    let out = child.wait_with_output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn out_path(name: &str) -> String {
    std::env::temp_dir().join(format!("eel-sql-{}-{name}", std::process::id())).to_string_lossy().into_owned()
}

#[test]
fn each_dump_draws_without_overlaps_or_lines_through_tables() {
    for name in ["pagila-pg_dump.sql", "sakila-mysqldump.sql", "chinook-sqlite.sql"] {
        let out = out_path(&format!("{name}.svg"));
        let (ok, report, err) = eel(&[&fixture(name), "-o", &out, "--check"], b"");
        assert!(ok, "{name}: {err}");
        let report: serde_json::Value = serde_json::from_str(&report).unwrap();
        assert_eq!(report["overlaps"].as_array().map(Vec::len), Some(0), "{name}");
        assert_eq!(report["through_tables"].as_array().map(Vec::len), Some(0), "{name}");
        std::fs::remove_file(out).unwrap();
    }
}

#[test]
fn stdin_takes_from_sql_and_bytes_that_are_not_utf8() {
    let out = out_path("stdin.svg");
    let (ok, _, err) = eel(&["-", "--from", "sql", "-o", &out], b"CREATE TABLE `b` (`x` int);\nINSERT INTO `b` VALUES ('\xff\xfe');\n");
    assert!(ok, "{err}");
    assert!(std::fs::read_to_string(&out).unwrap().contains("data-id=\"b\""));
    std::fs::remove_file(out).unwrap();
}

#[test]
fn from_is_checked_and_markdown_is_refused() {
    let (ok, _, err) = eel(&["-", "--from", "yaml", "-o", "x.svg"], b"");
    assert!(!ok && err.contains("--from takes mermaid, sql, json"), "{err}");
    let (ok, _, err) = eel(&[&fixture("chinook-sqlite.sql"), "-o", &out_path("x.md")], b"");
    assert!(!ok && err.contains("cannot be written as .md"), "{err}");
}
