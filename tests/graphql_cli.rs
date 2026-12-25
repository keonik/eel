use std::io::Write;
use std::process::{Command, Stdio};

fn eel(args: &[&str], stdin: &[u8]) -> (bool, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_eel")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    let done = child.wait_with_output().unwrap();
    (done.status.success(), String::from_utf8_lossy(&done.stderr).into_owned())
}

#[test]
fn graphql_input_is_read_from_a_schema_file_or_stdin() {
    let dir = std::env::temp_dir().join(format!("eel-graphql-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, out) = (dir.join("s.GraphQL"), dir.join("s.svg"));
    let schema = "type User { posts: [Post!]! } type Post { author: User! }";
    std::fs::write(&file, schema).unwrap();
    let out = out.to_str().unwrap();
    for (args, stdin) in [(vec![file.to_str().unwrap(), "-o", out], ""), (vec!["-", "--from", "graphql", "-o", out], schema)] {
        let (ok, err) = eel(&args, stdin.as_bytes());
        assert!(ok && err.contains("2 entities, 2 relations"), "{err}");
        assert!(std::fs::read_to_string(out).unwrap().starts_with("<svg"));
    }
    let (ok, err) = eel(&["-", "--from", "graphql", "-o", out], b"type A {\n b }");
    assert!(!ok && err.contains("parse error: line 2"), "{err}");
    let (ok, err) = eel(&["-", "--from", "graphql", "-o", out], b"query { me }");
    assert!(!ok && err.contains("no types to draw"), "{err}");
    let (ok, err) = eel(&[file.to_str().unwrap(), "-o", dir.join("s.md").to_str().unwrap()], b"");
    assert!(!ok && err.contains("cannot be written as .md"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}
