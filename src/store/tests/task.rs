//! Ports of `internal/store/task_test.go`.

use jiff::civil::date;
use jiff::tz::{Offset, TimeZone};

use super::*;
use crate::store::edit::{append_comment, set_field};
use crate::store::{AgentCli, ChecklistItem, Status, parse};

fn noon_utc() -> ZonedDateTime {
    date(2026, 12, 8)
        .at(12, 0, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
}

// go: internal/store TestParseHandWritten
#[test]
fn test_parse_hand_written() {
    let data =
        fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hand-written.md"))
            .unwrap();
    let task = parse("MAE-7", &data).unwrap();
    assert_eq!(task.id, "MAE-7");
    assert_eq!(task.title, "Fix: login redirect loses the query");
    assert_eq!(task.status, Status::Todo);
    assert_eq!(task.project, "maestro");
    let want_created = date(2026, 12, 1)
        .at(9, 30, 0, 0)
        .to_zoned_datetime(TimeZone::fixed(Offset::constant(-3)))
        .unwrap();
    assert_eq!(task.created, Some(want_created));
    let want_desc = "The login page drops `?next=` when it redirects.\nKeep  the   spacing  of this line.\n\n```md\n## Not a heading inside a fence\n```";
    assert_eq!(task.description, want_desc);
    let item = |text: &str, done| ChecklistItem {
        text: text.into(),
        done,
    };
    assert_eq!(
        task.checklist,
        [
            item("Reproduce with a test", false),
            item("Find the redirect handler", true),
            item("Star bullets count too", true),
        ]
    );
    assert_eq!(task.comments.len(), 2, "comments = {:?}", task.comments);
    assert_eq!(
        task.comments[0].text,
        "Started looking at `auth/redirect.go`."
    );
    let second = &task.comments[1].text;
    assert!(
        second.ends_with("Still part of the second comment.") && second.starts_with("Opened a PR."),
        "second comment = {second:?}"
    );
    assert_eq!(task.raw, data, "raw differs from the input");
}

// go: internal/store TestParseErrors
#[test]
fn test_parse_errors() {
    for (name, data) in [
        ("no front matter", "# Title\n"),
        ("unclosed", "---\ntitle: x\n"),
        ("bad yaml", "---\ntitle: [x\n---\n"),
    ] {
        assert!(
            parse("MAE-1", data.as_bytes()).is_err(),
            "{name}: parse succeeded"
        );
    }
}

// go: internal/store TestParseKeepsUnknownStatus
#[test]
fn test_parse_keeps_unknown_status() {
    let task = parse("MAE-1", b"---\nstatus: started\n---\n").unwrap();
    assert_eq!(task.status, Status::Other("started".into()));
    assert!(!task.status.valid());
}

// go: internal/store TestSetField
#[test]
fn test_set_field() {
    for (name, input, key, value, want) in [
        (
            "replace",
            "---\ntitle: a\nstatus: todo\n---\nbody\n",
            "status",
            "done",
            "---\ntitle: a\nstatus: done\n---\nbody\n",
        ),
        (
            "insert when absent",
            "---\ntitle: a\n---\nbody\n",
            "status",
            "done",
            "---\ntitle: a\nstatus: done\n---\nbody\n",
        ),
        (
            "empty front matter",
            "---\n---\n",
            "status",
            "todo",
            "---\nstatus: todo\n---\n",
        ),
        (
            "drops continuation lines",
            "---\nstatus: >\n  in\n  progress\nproject: m\n---\n",
            "status",
            "done",
            "---\nstatus: done\nproject: m\n---\n",
        ),
        (
            "does not match a longer key",
            "---\nstatus_note: x\nstatus: todo\n---\n",
            "status",
            "done",
            "---\nstatus_note: x\nstatus: done\n---\n",
        ),
        (
            "quotes when needed",
            "---\ntitle: a\n---\n",
            "title",
            "Fix: colon",
            "---\ntitle: 'Fix: colon'\n---\n",
        ),
        (
            "body without trailing newline",
            "---\nstatus: todo\n---\nbody",
            "status",
            "done",
            "---\nstatus: done\n---\nbody",
        ),
    ] {
        let got = set_field(input.as_bytes(), key, value).unwrap();
        assert_eq!(String::from_utf8(got).unwrap(), want, "{name}");
    }
    assert!(
        set_field(b"---\n---\n", "title", "two\nlines").is_err(),
        "multi-line value accepted"
    );
}

// go: internal/store TestAppendCommentWithoutTrailingNewline
#[test]
fn test_append_comment_without_trailing_newline() {
    let got = append_comment(b"---\ntitle: a\n---\nbody", &noon_utc(), "hi").unwrap();
    let want = "---\ntitle: a\n---\nbody\n\n## Comments\n\n### 2026-12-08T12:00:00Z\n\nhi\n";
    assert_eq!(String::from_utf8(got).unwrap(), want);
}

// go: internal/store TestCommentsHeadingInsideFenceIsIgnored
#[test]
fn test_comments_heading_inside_fence_is_ignored() {
    let input = "---\ntitle: a\n---\n```\n## Comments\n```\n";
    let got = append_comment(input.as_bytes(), &noon_utc(), "hi").unwrap();
    let text = String::from_utf8(got.clone()).unwrap();
    assert_eq!(
        text.matches("## Comments").count(),
        2,
        "expected a real heading after the fenced one:\n{text}"
    );
    let task = parse("MAE-1", &got).unwrap();
    assert_eq!(task.comments.len(), 1, "comments = {:?}", task.comments);
    assert_eq!(task.comments[0].text, "hi");
}

#[test]
fn a_task_file_names_its_agent() {
    let (_home, s) = new_test_store();
    let p = maestro_project();
    let t = s
        .create_with(&p, "Task", "", Status::Todo, Some(AgentCli::Opencode))
        .unwrap();
    let raw = String::from_utf8(t.raw.clone()).unwrap();
    assert!(raw.contains("\nagent: opencode\n"), "{raw}");
    assert_eq!(
        parse("MAE-1", raw.as_bytes()).unwrap().agent,
        Some(AgentCli::Opencode)
    );

    let wrong = raw.replace("agent: opencode", "agent: gemini");
    let err = parse("MAE-1", wrong.as_bytes()).unwrap_err();
    assert_eq!(
        err.to_string(),
        r#"task MAE-1: front matter: unknown agent "gemini": want claude, codex or opencode"#
    );
    let empty = raw.replace("agent: opencode", "agent:");
    assert_eq!(parse("MAE-1", empty.as_bytes()).unwrap().agent, None);
}
