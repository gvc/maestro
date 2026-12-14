//! Ports of `internal/store/config_test.go`.

use jiff::SignedDuration;

use super::*;
use crate::store::parse_config;

// go: internal/store TestParseConfig
#[test]
fn test_parse_config() {
    let data = "projects:
  maestro:
    repo: ~/code/maestro
    claude_config_dir: ~/.claude-personal
    permission_mode: acceptEdits
    model: sonnet
  work-app:
    repo: /src/app
    prefix: APP
    keep_done_days: 30
  9lives:
    repo: /src/9lives
";
    let cfg = parse_config(data.as_bytes(), "/Users/u").unwrap();
    let want = [
        Project {
            name: "9lives".into(),
            repo: "/src/9lives".into(),
            prefix: "LIV".into(),
            ..Project::default()
        },
        Project {
            name: "maestro".into(),
            repo: "/Users/u/code/maestro".into(),
            prefix: "MAE".into(),
            claude_config_dir: "/Users/u/.claude-personal".into(),
            permission_mode: "acceptEdits".into(),
            model: "sonnet".into(),
            ..Project::default()
        },
        Project {
            name: "work-app".into(),
            repo: "/src/app".into(),
            prefix: "APP".into(),
            keep_done_days: 30,
            ..Project::default()
        },
    ];
    assert_eq!(cfg.projects, want);
    assert!(cfg.project("missing").is_none(), "project(missing) found");
}

// go: internal/store TestParseConfigEmpty
#[test]
fn test_parse_config_empty() {
    let cfg = parse_config(b"", "/Users/u").unwrap();
    assert!(cfg.projects.is_empty(), "parse_config(empty) = {cfg:?}");
}

// go: internal/store TestParseConfigErrors
#[test]
fn test_parse_config_errors() {
    for (name, data, want) in [
        (
            "missing repo",
            "projects:\n  a:\n    prefix: A\n",
            "repo is required",
        ),
        (
            "bad prefix",
            "projects:\n  a:\n    repo: /a\n    prefix: a-b\n",
            "prefix",
        ),
        (
            "shared prefix",
            "projects:\n  alpha:\n    repo: /a\n  alps:\n    repo: /b\n",
            "share the prefix",
        ),
        (
            "unknown field",
            "projects:\n  a:\n    repo: /a\n    colour: red\n",
            "colour",
        ),
        (
            "bad project name",
            "projects:\n  ../x:\n    repo: /a\n",
            "name must match",
        ),
        (
            "no letters",
            "projects:\n  \"123\":\n    repo: /a\n",
            "prefix",
        ),
        (
            "negative keep",
            "projects:\n  a:\n    repo: /a\n    keep_done_days: -1\n",
            "keep_done_days",
        ),
    ] {
        match parse_config(data.as_bytes(), "/Users/u") {
            Err(err) if err.to_string().contains(want) => {}
            got => panic!("{name}: {got:?}; want an error containing {want:?}"),
        }
    }
}

// go: internal/store TestKeepDone
#[test]
fn test_keep_done() {
    assert_eq!(
        Project::default().keep_done(),
        SignedDuration::from_hours(7 * 24),
        "default keep_done, want a week"
    );
    let p = Project {
        keep_done_days: 30,
        ..Project::default()
    };
    assert_eq!(p.keep_done(), SignedDuration::from_hours(30 * 24));
}
