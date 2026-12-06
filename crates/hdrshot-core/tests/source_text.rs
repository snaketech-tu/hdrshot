#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests fail loudly")]
//! Text in the source that reads wrong once compiled: a `\r` escape where
//! a `\` line continuation was meant leaves a carriage return and the next
//! line's indent in the string, and a continuation lost in an edit leaves
//! a run of spaces in the middle of a sentence.

use std::path::{Path, PathBuf};

/// Every Rust file under the crates' `src` folders.
fn sources() -> Vec<PathBuf> {
    fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                found.push(path);
            }
        }
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for krate in std::fs::read_dir(&crates).unwrap().flatten() {
        let src = krate.path().join("src");
        if src.is_dir() {
            walk(&src, &mut found);
        }
    }
    assert!(found.len() > 20, "{found:?}");
    found
}

/// What is wrong with `line`, if anything.
fn problem(line: &str) -> Option<&'static str> {
    if line.trim_start().starts_with("//") {
        return None;
    }
    if line.trim_end().ends_with("\\r") {
        return Some("a \\r escape ends the line; a line continuation is \\ alone");
    }
    // Inside a string literal on one line: text, five spaces, text.
    let mut quoted = false;
    let mut escaped = false;
    let mut spaces = 0;
    for c in line.chars() {
        match c {
            '\\' if quoted && !escaped => {
                escaped = true;
                continue;
            }
            '"' if !escaped => {
                quoted = !quoted;
                spaces = 0;
            }
            ' ' if quoted => spaces += 1,
            _ if quoted && spaces >= 5 => {
                return Some("a run of spaces inside a string: a lost line continuation?");
            }
            _ => spaces = 0,
        }
        escaped = false;
    }
    None
}

#[test]
fn strings_have_no_stray_returns_or_space_runs() {
    let mut problems = Vec::new();
    for path in sources() {
        let text = std::fs::read_to_string(&path).unwrap();
        for (number, line) in text.lines().enumerate() {
            if let Some(problem) = problem(line) {
                problems.push(format!("{}:{}: {problem}", path.display(), number + 1));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn finds_the_problems() {
    assert!(problem(r#"    "as \r"#).is_some());
    assert!(problem(r#"    let x = "one      two";"#).is_some());
    assert_eq!(problem(r#"    let x = "one \"two\" three";"#), None);
    assert_eq!(problem(r#"    let x = "one";      let y = "two";"#), None);
    assert_eq!(problem(r#"    // "as \r"#), None);
    assert_eq!(problem(r#"    let x = "one \"#), None);
}
