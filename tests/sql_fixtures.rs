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
    let m = model("prisma-postgresql/migrations/20260105120000_init/migration.sql");
    assert_eq!((m.entities.len(), m.rels.len()), (6, 4));
    assert_eq!(rel(&m, "User", "Profile", "userId"), (Card::One, Card::ZeroOne));
    assert_eq!(rel(&m, "User", "Post", "authorId"), (Card::One, Card::ZeroMany));
    assert_eq!(marks(&m, "User", "email"), ("TEXT", "UK"));
    assert_eq!(marks(&m, "Profile", "userId"), ("INTEGER", "FK, UK"));
}

type Shape = (Vec<(String, Vec<(String, String, String, String)>)>, Vec<(String, String, String, String)>);

fn shape(m: &Model) -> Shape {
    let mut tables: Vec<_> = m
        .entities
        .iter()
        .map(|e| {
            let mut columns: Vec<_> = e.attrs.iter().map(|a| (a.name.clone(), a.ty.clone(), a.marks.clone(), a.comment.clone())).collect();
            columns.sort();
            (e.name.clone(), columns)
        })
        .collect();
    tables.sort();
    let mut rels: Vec<_> = m.rels.iter().map(|r| (m.entities[r.a].name.clone(), m.entities[r.b].name.clone(), r.label.clone(), format!("{:?} {:?}", r.ca, r.cb))).collect();
    rels.sort();
    (tables, rels)
}

#[test]
fn replaying_each_history_gives_the_schema_the_tool_writes_for_its_end() {
    for tool in ["prisma", "drizzle"] {
        for database in ["postgresql", "sqlite", "mysql"] {
            let name = format!("{tool}-{database}");
            let replayed = sql::parse_dir(std::path::Path::new(&fixture(&name))).unwrap_or_else(|e| panic!("{name}: {e}"));
            let expected = model(&format!("expected/{name}.sql"));
            assert!(expected.rels.len() >= 5, "{name}: {:?}", expected.rels);
            assert_eq!(shape(&replayed), shape(&expected), "{name}");
        }
    }
}

fn folder(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let root = std::path::PathBuf::from(out_path(name));
    let _ = std::fs::remove_dir_all(&root);
    for (path, text) in files {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    root
}

#[test]
fn each_migration_layout_is_replayed_in_its_own_order() {
    const FIRST: &str = "CREATE TABLE a (id int PRIMARY KEY);";
    const SECOND: &str = "ALTER TABLE a ADD COLUMN x int;";
    const THIRD: &str = "ALTER TABLE a RENAME COLUMN x TO y;";
    let layouts: [(&str, &[(&str, &str)]); 7] = [
        ("supabase", &[("migrations/20240101000000_a.sql", FIRST), ("migrations/20240201000000_b.sql", SECOND), ("migrations/20240301000000_c.sql", THIRD), ("seed.sql", "DROP TABLE a;")]),
        ("flyway", &[("V1__a.sql", FIRST), ("V2__b.sql", SECOND), ("V10__c.sql", THIRD), ("U10__c.sql", "DROP TABLE a;")]),
        ("golang-migrate", &[("1_a.up.sql", FIRST), ("1_a.down.sql", "DROP TABLE a;"), ("2_b.up.sql", SECOND), ("10_c.up.sql", THIRD), ("10_c.down.sql", "DROP TABLE a;")]),
        ("dbmate", &[("migrations/20240101_a.sql", "-- migrate:up\nCREATE TABLE a (id int PRIMARY KEY);\n-- migrate:down\nDROP TABLE a;"), ("migrations/20240201_b.sql", SECOND), ("migrations/20240301_c.sql", THIRD), ("schema.sql", "DROP TABLE a;")]),
        ("knex", &[("20240101120000_a.sql", FIRST), ("20240101120001_b.sql", SECOND), ("20240101120002_c.sql", THIRD)]),
        ("diesel", &[("2024-01-01_a/up.sql", FIRST), ("2024-01-01_a/down.sql", "DROP TABLE a;"), ("2024-02-01_b/up.sql", SECOND), ("2024-03-01_c/up.sql", THIRD)]),
        ("journal", &[("meta/_journal.json", r#"{"entries":[{"idx":2,"tag":"a"},{"idx":1,"tag":"b"},{"idx":0,"tag":"z"}]}"#), ("z.sql", FIRST), ("b.sql", SECOND), ("a.sql", THIRD), ("unlisted.sql", "DROP TABLE a;")]),
    ];
    for (name, files) in layouts {
        let root = folder(name, files);
        let m = sql::parse_dir(&root).unwrap_or_else(|e| panic!("{name}: {e}"));
        let columns: Vec<_> = m.entities[0].attrs.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(columns, ["id", "y"], "{name}");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn folder_errors_name_the_file() {
    let broken = folder("broken", &[("1.sql", "CREATE TABLE a (x int);"), ("2.sql", "SELECT 'oops;")]);
    let error = sql::parse_dir(&broken).unwrap_err();
    assert!(error.contains("2.sql: line 1: unterminated string"), "{error}");
    let empty = folder("empty", &[("readme.txt", "")]);
    assert!(sql::parse_dir(&empty).unwrap_err().contains("no .sql migrations"));
    let gap = folder("gap", &[("meta/_journal.json", r#"{"entries":[{"idx":0,"tag":"lost"}]}"#)]);
    assert!(sql::parse_dir(&gap).unwrap_err().contains("lost"));
    for root in [broken, empty, gap] {
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn the_command_takes_a_migrations_folder() {
    let out = out_path("folder.svg");
    let (ok, _, err) = eel(&[&fixture("prisma-postgresql"), "-o", &out], b"");
    assert!(ok && err.contains("replayed 4 migration files"), "{err}");
    std::fs::remove_file(out).unwrap();
    let (ok, _, err) = eel(&[&fixture("prisma-postgresql"), "--from", "mermaid", "-o", "x.svg"], b"");
    assert!(!ok && err.contains("only SQL migrations"), "{err}");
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
