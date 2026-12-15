//! The parity ledger: every Go test at the baseline `c0de052` has a Rust port or a pending line.
//!
//! `tests/go-tests.txt` lists each Go test as `<package dir> <TestName>`. The Rust test that ports
//! one carries the comment `// go: <package dir> <TestName>` directly above it, in a `.rs` file
//! under `src/` or `tests/`. A Go test not ported yet has its line in `tests/go-tests-pending.txt`,
//! which only shrinks and is empty at cutover. The ledger counts ports; whether a port is faithful
//! is for the phase review. A feature newer than the port, such as `maestro new`, has no Go test, so
//! its tests get no line and no marker.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// What a marker line starts with, after its indentation.
const MARKER: &str = "// go: ";

/// A `// go:` comment found in a source file.
struct Marker {
    /// The Go test it names, as `<package dir> <TestName>`.
    test: String,
    /// Where it was found, as `path:line`.
    at: String,
}

#[test]
fn every_go_test_is_ported_or_pending() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let ledger = read_list(&root.join("tests/go-tests.txt"));
    let pending = read_list(&root.join("tests/go-tests-pending.txt"));
    let mut markers = Vec::new();
    for dir in ["src", "tests"] {
        for path in rust_files(&root.join(dir)) {
            markers.extend(markers_in(root, &path));
        }
    }
    let found = problems(&ledger, &pending, &markers);
    assert!(
        found.is_empty(),
        "parity ledger broken ({} problems):\n{}",
        found.len(),
        found.join("\n")
    );
}

#[test]
fn problems_flags_unported_and_unknown_lines() {
    let ledger = lines(&[
        "internal/rex TestFocus",
        "internal/tui TestFocus",
        "cmd/maestro TestMain",
    ]);
    let pending = lines(&["internal/tui TestFocus", "internal/gh TestGone"]);
    let markers = [Marker {
        test: "internal/rex TestFocus".into(),
        at: "src/rex/mod.rs:9".into(),
    }];
    assert_eq!(
        problems(&ledger, &pending, &markers),
        [
            "tests/go-tests.txt: \"cmd/maestro TestMain\" has no `// go:` marker and no pending line",
            "tests/go-tests-pending.txt: \"internal/gh TestGone\" is not in the ledger",
        ]
    );
}

#[test]
fn problems_flags_malformed_and_repeated_lines() {
    let ledger = lines(&[
        "internal/rex TestFocus",
        "internal/rex TestFocus",
        "TestLoose",
    ]);
    let markers = [
        Marker {
            test: "internal/rex TestFocus".into(),
            at: "src/rex/mod.rs:9".into(),
        },
        Marker {
            test: "internal/rex Focus".into(),
            at: "src/rex/mod.rs:20".into(),
        },
    ];
    assert_eq!(
        problems(&ledger, &[], &markers),
        [
            "tests/go-tests.txt: \"TestLoose\" is not `<package dir> <TestName>`",
            "tests/go-tests.txt: \"internal/rex TestFocus\" is listed more than once",
            "src/rex/mod.rs:20: marker \"internal/rex Focus\" is not `<package dir> <TestName>`",
            "tests/go-tests.txt: \"TestLoose\" has no `// go:` marker and no pending line",
        ]
    );
}

/// Returns one message per broken rule, in a stable order; empty when the ledger holds.
fn problems(ledger: &[String], pending: &[String], markers: &[Marker]) -> Vec<String> {
    let mut found = Vec::new();
    for (name, list) in [
        ("tests/go-tests.txt", ledger),
        ("tests/go-tests-pending.txt", pending),
    ] {
        let mut counts = BTreeMap::new();
        for line in list {
            if !well_formed(line) {
                found.push(format!(
                    "{name}: {line:?} is not `<package dir> <TestName>`"
                ));
            }
            *counts.entry(line).or_insert(0) += 1;
        }
        for (line, n) in counts {
            if n > 1 {
                found.push(format!("{name}: {line:?} is listed more than once"));
            }
        }
    }
    for m in markers {
        if !well_formed(&m.test) {
            found.push(format!(
                "{}: marker {:?} is not `<package dir> <TestName>`",
                m.at, m.test
            ));
        }
    }
    let marked: BTreeSet<&str> = markers.iter().map(|m| m.test.as_str()).collect();
    let pending_set: BTreeSet<&str> = pending.iter().map(String::as_str).collect();
    let ledger_set: BTreeSet<&str> = ledger.iter().map(String::as_str).collect();
    for line in ledger {
        if !marked.contains(line.as_str()) && !pending_set.contains(line.as_str()) {
            found.push(format!(
                "tests/go-tests.txt: {line:?} has no `// go:` marker and no pending line"
            ));
        }
    }
    for line in pending {
        if !ledger_set.contains(line.as_str()) {
            found.push(format!(
                "tests/go-tests-pending.txt: {line:?} is not in the ledger"
            ));
        }
    }
    found
}

/// Reports whether line is `<package dir> <TestName>`, as `go test` names a test function.
fn well_formed(line: &str) -> bool {
    let Some((dir, name)) = line.split_once(' ') else {
        return false;
    };
    !dir.is_empty()
        && !dir.contains(char::is_whitespace)
        && name.starts_with("Test")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Reads a list file: one entry per line.
fn read_list(path: &Path) -> Vec<String> {
    let text =
        fs::read_to_string(path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    text.lines().map(str::to_owned).collect()
}

/// Returns every `.rs` file under dir, sorted.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let entries = fs::read_dir(dir).unwrap_or_else(|err| panic!("read {}: {err}", dir.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|err| panic!("read {}: {err}", dir.display()))
            .path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    files.sort();
    files
}

/// Returns the `// go:` markers in the file at path, which lies under root.
fn markers_in(root: &Path, path: &Path) -> Vec<Marker> {
    let text =
        fs::read_to_string(path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    let shown = path
        .strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string();
    text.lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let test = line.trim_start().strip_prefix(MARKER)?;
            Some(Marker {
                test: test.trim_end().to_owned(),
                at: format!("{shown}:{}", i + 1),
            })
        })
        .collect()
}

/// Turns string literals into owned lines, for the tests of `problems`.
fn lines(items: &[&str]) -> Vec<String> {
    items.iter().map(|&s| s.to_owned()).collect()
}
