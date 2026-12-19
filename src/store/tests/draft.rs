//! Editing a task as a Markdown copy, and the edits of a task file.

use std::fs;

use super::*;
use crate::store::backend::TaskEdit;
use crate::store::edit::{set_checklist, set_description};
use crate::store::memory::MemoryTasks;
use crate::store::{ChecklistItem, Draft, EDITS_DIR, Launch, Status};

/// A store whose project maestro is in memory, with the task MAE-1.
fn memory_store(description: &str) -> (TempDir, Store) {
    let (home, mut s) = new_test_store();
    s.user_home = s.home.parent().unwrap().to_str().unwrap().into();
    s.set_task_backend("maestro", MemoryTasks::new(Arc::new(fixed_now)));
    s.create(&maestro_project(), "Fix: it", description, Status::Todo)
        .unwrap();
    (home, s)
}

/// Replaces `from`, which the copy must have, with `to`.
fn rewrite(draft: &Draft, from: &str, to: &str) {
    let text = fs::read_to_string(&draft.path).unwrap();
    assert!(text.contains(from), "no {from:?} in:\n{text}");
    fs::write(&draft.path, text.replacen(from, to, 1)).unwrap();
}

fn copies(s: &Store) -> usize {
    fs::read_dir(s.home.join(EDITS_DIR)).unwrap().count()
}

#[test]
fn a_task_file_is_edited_in_place() {
    let (_home, s) = new_test_store();
    s.create(&maestro_project(), "Task", "", Status::Todo)
        .unwrap();
    let draft = s.draft("maestro", "MAE-1").unwrap();
    assert_eq!(draft.path, s.task_path("maestro", "MAE-1"));
    assert!(!draft.is_copy());
    s.save_draft(&draft, None).unwrap();
    assert!(draft.path.exists(), "the task file is gone");
}

#[test]
fn a_copy_saves_what_the_user_changed() {
    // The text of a service has headings of its own.
    let (_home, s) = memory_store("Intro.\n\n## Steps\n\n1. Open it.");
    let draft = s.draft("maestro", "MAE-1").unwrap();
    assert!(draft.is_copy());
    assert_eq!(
        fs::read_to_string(&draft.path).unwrap(),
        "---
# MAE-1 in maestro. Comments are read-only.
title: 'Fix: it'
status: todo # backlog | todo | in-progress | done
agent: # claude | codex | opencode; empty: the project's
---

Intro.

## Steps

1. Open it.
"
    );
    rewrite(&draft, "'Fix: it'", "Fixed");
    rewrite(&draft, "status: todo", "status: backlog");
    rewrite(&draft, "agent: #", "agent: codex #");
    rewrite(
        &draft,
        "1. Open it.\n",
        "1. Close it.\n\n## Checklist\n\n- [ ] one\n- [x] two\n",
    );
    s.add_comment("MAE-1", "From the agent.").unwrap();
    s.save_draft(&draft, None).unwrap();

    let t = s.get("MAE-1").unwrap();
    assert_eq!((t.title.as_str(), t.status), ("Fixed", Status::Backlog));
    assert_eq!(t.agent, Some(AgentCli::Codex));
    assert_eq!(t.description, "Intro.\n\n## Steps\n\n1. Close it.");
    let checklist: Vec<_> = t.checklist.iter().map(|i| (&*i.text, i.done)).collect();
    assert_eq!(checklist, [("one", false), ("two", true)]);
    assert_eq!(t.comments.len(), 1);
    assert_eq!(copies(&s), 0, "the saved copy stays");

    // With a checklist and a comment in the copy.
    let draft = s.draft("maestro", "MAE-1").unwrap();
    rewrite(&draft, "- [ ] one\n", "");
    // An empty agent follows the project again.
    rewrite(&draft, "agent: codex #", "agent: #");
    s.save_draft(&draft, None).unwrap();
    let t = s.get("MAE-1").unwrap();
    assert_eq!((t.checklist.len(), t.comments.len()), (1, 1));
    assert_eq!(t.agent, None);
}

#[test]
fn a_copy_without_changes_goes() {
    let (_home, s) = memory_store("Text.");
    let before = s.get("MAE-1").unwrap();
    for editor in [None, Some("editor: exit status 1".to_owned())] {
        let draft = s.draft("maestro", "MAE-1").unwrap();
        let saved = s.save_draft(&draft, editor.clone());
        assert_eq!(saved.err().map(|e| e.to_string()), editor);
        assert_eq!(copies(&s), 0);
    }
    assert_eq!(s.get("MAE-1").unwrap(), before);
}

#[test]
fn a_copy_that_cannot_be_saved_stays() {
    let (_home, s) = memory_store("Text.\n\n```\n## Checklist\n```");
    s.add_comment("MAE-1", "First.").unwrap();
    let before = s.get("MAE-1").unwrap();
    for (i, (from, to, want)) in [
        ("'Fix: it'", "''", "title is required"),
        ("status: todo", "status: later", r#"invalid status "later""#),
        (
            "agent: #",
            "agent: codx #",
            r#"front matter: unknown agent "codx": want claude, codex or opencode"#,
        ),
        ("status: todo", "state: todo", "front matter: "),
        ("First.", "Second.", "comments cannot change in an edit"),
        (
            "## Comments",
            "## Remarks",
            "comments cannot change in an edit",
        ),
        (
            "\n## Comments",
            "\n## Checklist\n\n- [ ] one\nLost text.\n\n## Comments",
            r#"checklist line "Lost text." is not an item, as in "- [ ] text""#,
        ),
        (
            "\n## Comments",
            "\n## Checklist\n\n- [ ] one\n\n## Notes\n\n## Comments",
            r###"checklist line "## Notes" is not an item, as in "- [ ] text""###,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let draft = s.draft("maestro", "MAE-1").unwrap();
        rewrite(&draft, from, to);
        let err = s.save_draft(&draft, None).unwrap_err().to_string();
        let path = s.tilde(draft.path.to_str().unwrap());
        assert!(path.starts_with("~/"), "{path}");
        let want = format!("your edit is in {path}: {want}");
        assert!(err.starts_with(&want), "{err}\nwant {want}");
        assert_eq!(copies(&s), i + 1);
    }
    assert_eq!(s.get("MAE-1").unwrap(), before);

    // The editor failed after a change.
    let draft = s.draft("maestro", "MAE-1").unwrap();
    rewrite(&draft, "Text.", "Better text.");
    let err = s.save_draft(&draft, Some("editor: exit status 1".into()));
    let err = err.unwrap_err().to_string();
    assert!(err.ends_with(".md: editor: exit status 1"), "{err}");
    assert_eq!(s.get("MAE-1").unwrap(), before);
}

#[test]
fn a_copy_does_not_undo_the_change_of_an_agent() {
    let (_home, s) = memory_store("Text.");
    let draft = s.draft("maestro", "MAE-1").unwrap();
    rewrite(&draft, "status: todo", "status: backlog");
    rewrite(&draft, "Text.", "Better text.");
    s.set_status("MAE-1", Status::Done).unwrap();
    let err = s.save_draft(&draft, None).unwrap_err().to_string();
    assert!(
        err.ends_with(": task MAE-1: the status changed during the edit"),
        "{err}"
    );
    assert_eq!(s.get("MAE-1").unwrap().description, "Text.");
    let kept = fs::read_to_string(&draft.path).unwrap();
    assert!(kept.contains("Better text."), "{kept}");
}

#[test]
fn a_copy_keeps_the_agent_of_a_launched_task() {
    let (_home, s) = memory_store("Text.");
    s.create_launch(&Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        ..Launch::default()
    })
    .unwrap();
    let draft = s.draft("maestro", "MAE-1").unwrap();
    rewrite(&draft, "agent: #", "agent: codex #");
    let err = s.save_draft(&draft, None).unwrap_err().to_string();
    assert!(
        err.ends_with(": MAE-1 is launched: its agent keeps its CLI"),
        "{err}"
    );
    assert_eq!(s.get("MAE-1").unwrap().agent, None);
    assert_eq!(copies(&s), 1, "the copy with the change stays");
}

#[test]
fn a_text_that_a_copy_cannot_hold_does_not_open() {
    for description in ["## Comments\n\nIn the text.", "```\nan open fence"] {
        let (_home, s) = memory_store(description);
        s.add_comment("MAE-1", "Hi.").unwrap();
        let err = s.draft("maestro", "MAE-1").unwrap_err();
        assert_eq!(
            err.to_string(),
            "MAE-1 has text that a Markdown copy cannot hold"
        );
        assert!(!s.home.join(EDITS_DIR).exists());
    }
}

fn items(items: &[(&str, bool)]) -> Vec<ChecklistItem> {
    items
        .iter()
        .map(|&(text, done)| ChecklistItem {
            text: text.into(),
            done,
        })
        .collect()
}

#[test]
fn set_description_keeps_the_rest() {
    for (raw, text, want) in [
        ("---\na: b\n---\n", "New.", "---\na: b\n---\n\nNew.\n"),
        ("---\na: b\n---", "New.", "---\na: b\n---\n\nNew.\n"),
        ("---\na: b\n---\n\nOld.", "", "---\na: b\n---\n"),
        (
            "---\na: b\n---\n\nOld.\n\n```\n## Not a heading\n```\n\n## Notes\n\nKept. \n",
            "New.",
            "---\na: b\n---\n\nNew.\n\n## Notes\n\nKept. \n",
        ),
    ] {
        let got = set_description(raw.as_bytes(), text).unwrap();
        assert_eq!(String::from_utf8(got).unwrap(), want, "{raw:?}");
    }
}

#[test]
fn set_checklist_keeps_the_rest() {
    let raw = "---\na: b\n---\n\n## Checklist\n\nFirst:\n\n  * [X] one\n- [ ] two\n\nEnd.\n\n## Comments\n";
    let head = "---\na: b\n---\n\n## Checklist\n\nFirst:\n\n";
    let tail = "\nEnd.\n\n## Comments\n";
    for (to, lines) in [
        (
            &[("one", true), ("two", true)][..],
            "  * [X] one\n- [x] two\n",
        ),
        (&[("uno", true)], "  * [x] uno\n"),
        (
            &[("one", true), ("two", false), ("three", true)],
            "  * [X] one\n- [ ] two\n- [x] three\n",
        ),
        (&[], ""),
    ] {
        let got = set_checklist(raw.as_bytes(), &items(to)).unwrap();
        let want = format!("{head}{lines}{tail}");
        assert_eq!(String::from_utf8(got).unwrap(), want, "{to:?}");
    }

    let one = items(&[("one", false)]);
    for (raw, want) in [
        (
            "---\na: b\n---\n\nText.",
            "---\na: b\n---\n\nText.\n\n## Checklist\n\n- [ ] one\n",
        ),
        (
            "---\na: b\n---\n\n## Comments\n",
            "---\na: b\n---\n\n## Checklist\n\n- [ ] one\n\n## Comments\n",
        ),
        (
            "---\na: b\n---\n\n## Checklist\n\n## Comments\n",
            "---\na: b\n---\n\n## Checklist\n\n- [ ] one\n\n## Comments\n",
        ),
        (
            "---\na: b\n---\n\n## Checklist\n\n- [ ] zero",
            "---\na: b\n---\n\n## Checklist\n\n- [ ] one\n",
        ),
    ] {
        let got = set_checklist(raw.as_bytes(), &one).unwrap();
        assert_eq!(String::from_utf8(got).unwrap(), want, "{raw:?}");
    }
}

#[test]
fn a_file_refuses_text_that_it_cannot_hold() {
    let (_home, s) = new_test_store();
    let before = s
        .create(&maestro_project(), "Task", "Text.", Status::Todo)
        .unwrap();
    for (description, item) in [("A\n\n## Heading", "ok"), ("A", "two\nlines")] {
        let mut want = before.clone();
        want.description = description.into();
        want.checklist = items(&[(item, false)]);
        let edit = TaskEdit::between(&before, &want);
        let err = s.tasks_of("maestro").edit("maestro", "MAE-1", &edit);
        assert_eq!(
            err.unwrap_err().to_string(),
            "task MAE-1: the file format cannot hold this text"
        );
        assert_eq!(s.get("MAE-1").unwrap(), before);
    }
}
