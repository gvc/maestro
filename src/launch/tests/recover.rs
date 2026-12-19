//! Port of `internal/launch/recover_test.go`.

use std::fs;
use std::path::Path;

use super::*;
use crate::claude;
use crate::error::ErrorKind;
use crate::launch::Check;
use crate::store::{AgentState, Cleanup, Launch, PrPane, RexPane};

/// Launches MAE-1 for real: rex calls 1 (ls) and 2 (new), so its agent is pane block:2 in tab
/// window:2 of session session:2.
fn launched_task(e: &Env) -> Launch {
    let task = e.task("Fix the login redirect", "", Status::Todo);
    e.launcher.launch(CTX, &e.project, &task.id).unwrap()
}

fn window_ls(session: &str) -> Vec<String> {
    strings(&["window", "ls", "-s", session, "--json"])
}

fn record_file(e: &Env) -> Option<String> {
    fs::read_to_string(e.store.launch_path("maestro", "MAE-1")).ok()
}

fn edit(e: &Env, f: impl FnOnce(&mut Launch)) {
    e.store
        .update_launch("maestro", "MAE-1", |r| {
            f(r);
            Ok(())
        })
        .unwrap();
}

fn stopped(worktree_missing: bool, changes: usize) -> Check {
    Check {
        running: false,
        worktree_missing,
        changes,
    }
}

// go: internal/launch TestCheckARunningAgent
#[test]
fn test_check_a_running_agent() {
    let e = Env::new();
    let rec = launched_task(&e);
    // Changes in the worktree are not counted while the agent runs.
    fs::write(Path::new(&rec.worktree).join("wip.txt"), "wip\n").unwrap();

    let c = e.launcher.check(CTX, &rec).unwrap();
    assert_eq!(
        c,
        Check {
            running: true,
            ..Check::default()
        }
    );
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert_eq!(calls[2], window_ls("session:2"));
}

// go: internal/launch TestCheckAStoppedAgent
#[test]
fn test_check_a_stopped_agent() {
    type Stop = fn(&Env);
    let cases: [(&str, Stop); 3] = [
        ("pane gone, tab open", |e| {
            e.rex.add_pane("session:2", "window:2", "block:pr");
            e.rex.close_pane("block:2");
        }),
        ("tab gone", |e| e.rex.close_pane("block:2")),
        ("session gone", |e| {
            e.rex
                .fail(3, 3, "Error: session target \"session:2\" not found\n");
        }),
    ];
    for (name, stop) in cases {
        let e = Env::new();
        let rec = launched_task(&e);
        stop(&e);
        assert_eq!(
            e.launcher.check(CTX, &rec).unwrap(),
            stopped(false, 0),
            "{name}"
        );
    }
}

// go: internal/launch TestCheckCountsChanges
#[test]
fn test_check_counts_changes() {
    let e = Env::new();
    let rec = launched_task(&e);
    e.rex.close_pane("block:2");
    fs::write(Path::new(&rec.worktree).join("README.md"), "changed\n").unwrap();
    fs::write(Path::new(&rec.worktree).join("new.txt"), "new\n").unwrap();
    assert_eq!(e.launcher.check(CTX, &rec).unwrap(), stopped(false, 2));
}

// go: internal/launch TestCheckAMissingWorktree
#[test]
fn test_check_a_missing_worktree() {
    let e = Env::new();
    let rec = launched_task(&e);
    e.rex.close_pane("block:2");
    fs::remove_dir_all(&rec.worktree).unwrap();
    assert_eq!(e.launcher.check(CTX, &rec).unwrap(), stopped(true, 0));
}

// go: internal/launch TestCheckErrors
#[test]
fn test_check_errors() {
    // A plain folder inside the main checkout: git would report the main checkout.
    let e = Env::new();
    let rec = launched_task(&e);
    e.rex.close_pane("block:2");
    fs::remove_dir_all(&rec.worktree).unwrap();
    fs::create_dir(&rec.worktree).unwrap();
    let err = e.launcher.check(CTX, &rec).unwrap_err();
    assert!(err.to_string().contains("is not a git worktree"), "{err}");

    let e = Env::new();
    let rec = launched_task(&e);
    e.rex.fail(3, 1, "Error: cannot connect to the server\n");
    let err = e.launcher.check(CTX, &rec).unwrap_err();
    assert!(err.to_string().contains("cannot connect"), "{err}");

    let e = Env::new();
    let rec = Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        worktree: e.project.repo.clone(),
        ..Launch::default()
    };
    let err = e.launcher.check(CTX, &rec).unwrap_err();
    assert!(
        err.to_string()
            .contains("MAE-1: the launch record has no Rex pane"),
        "{err}"
    );
    assert!(e.rex.calls().is_empty());
}

// go: internal/launch TestResumeRunsClaudeWithTheRecordedSession
#[test]
fn test_resume_runs_claude_with_the_recorded_session() {
    let mut e = Env::new();
    e.project.claude_config_dir = "/Users/dev/.claude-work".into();
    e.project.permission_mode = "acceptEdits".into();
    let launched = launched_task(&e);
    // A PR pane and cleanup progress belong to the old tab.
    edit(&e, |r| {
        r.pr = PrPane {
            number: 12,
            pane: "block:pr".into(),
        };
        r.cleanup = Cleanup {
            kept: "uncommitted changes in 1 file".into(),
            ..Cleanup::default()
        };
    });
    e.rex.close_pane("block:2");

    let rec = e.launcher.resume(CTX, &e.project, "MAE-1").unwrap();

    let settings = claude::settings(MAESTRO_BIN, &e.home(), "MAE-1").unwrap();
    let want_args = strings(&[
        "--resume",
        &launched.session_id,
        "--settings",
        &settings,
        "--model",
        "opus",
        "--permission-mode",
        "acceptEdits",
    ]);
    let home = format!("MAESTRO_HOME={}", e.home());
    let mut want_new = strings(&[
        "new",
        "-c",
        &launched.worktree,
        "--window=MAE-1 Fix the login redirect",
        "--json",
        "maestro",
        "--",
        "env",
        &home,
        "CLAUDE_CONFIG_DIR=/Users/dev/.claude-work",
        &e.claude.path,
    ]);
    want_new.extend(want_args.iter().cloned());
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 5, "{calls:?}");
    assert_eq!(
        calls[2..],
        [window_ls("session:2"), strings(&["ls", "--json"]), want_new]
    );

    let runs = e.claude.runs();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1].args, want_args);
    assert_eq!(runs[1].dir, launched.worktree);
    assert_eq!(runs[1].env["CLAUDE_CONFIG_DIR"], "/Users/dev/.claude-work");
    assert_eq!(runs[1].env["MAESTRO_HOME"], e.home());

    let mut want = launched;
    want.rex = RexPane {
        session: "session:5".into(),
        tab: "window:5".into(),
        pane: "block:5".into(),
    };
    assert_eq!(e.store.get_launch("maestro", "MAE-1").unwrap(), want);
    assert_eq!(rec, want);
    assert_eq!(e.status("MAE-1"), Status::InProgress);

    // The new agent runs: a second resume opens nothing.
    let err = e.launcher.resume(CTX, &e.project, "MAE-1").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::AgentRunning, "{err}");
    assert_eq!(e.rex.calls().len(), 6);
}

// go: internal/launch TestResumeRefusesARunningAgent
#[test]
fn test_resume_refuses_a_running_agent() {
    let e = Env::new();
    launched_task(&e);
    let before = record_file(&e);

    let err = e.launcher.resume(CTX, &e.project, "MAE-1").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::AgentRunning);
    assert_eq!(err.to_string(), "MAE-1: its agent is still running");
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert_eq!(calls[2], window_ls("session:2"));
    assert_eq!(e.claude.runs().len(), 1);
    assert_eq!(record_file(&e), before);
}

// go: internal/launch TestResumeMovesATodoTaskInProgress
#[test]
fn test_resume_moves_a_todo_task_in_progress() {
    let e = Env::new();
    launched_task(&e);
    e.store.set_status("MAE-1", Status::Todo).unwrap();
    e.rex.close_pane("block:2");
    e.launcher.resume(CTX, &e.project, "MAE-1").unwrap();
    assert_eq!(e.status("MAE-1"), Status::InProgress);
}

// go: internal/launch TestResumeRefusals
#[test]
fn test_resume_refusals() {
    type Setup = fn(&Env) -> Project;
    let cases: [(&str, Setup, &str); 6] = [
        (
            "done",
            |e| {
                e.store.set_status("MAE-1", Status::Done).unwrap();
                e.project.clone()
            },
            "MAE-1 is done: done tasks do not resume",
        ),
        (
            "other project",
            |e| Project {
                name: "other".into(),
                repo: e.project.repo.clone(),
                prefix: "OTH".into(),
                ..Project::default()
            },
            "MAE-1 is in project maestro, not other",
        ),
        (
            "worktree missing",
            |e| {
                let rec = e.store.get_launch("maestro", "MAE-1").unwrap();
                fs::remove_dir_all(rec.worktree).unwrap();
                e.project.clone()
            },
            "MAE-1: its worktree is missing: ",
        ),
        (
            "no pane",
            |e| {
                edit(e, |r| r.rex = RexPane::default());
                e.project.clone()
            },
            "MAE-1: the launch record has no Rex pane: ",
        ),
        (
            "no session ID",
            |e| {
                edit(e, |r| r.session_id = "--continue".into());
                e.project.clone()
            },
            "MAE-1: the launch record has no Claude Code session ID: ",
        ),
        (
            "no record",
            |e| {
                e.store.remove_launch("maestro", "MAE-1").unwrap();
                e.project.clone()
            },
            "launch record MAE-1: ",
        ),
    ];
    for (name, setup, want) in cases {
        let e = Env::new();
        launched_task(&e);
        e.rex.close_pane("block:2");
        let p = setup(&e);
        let before = record_file(&e);

        let err = e.launcher.resume(CTX, &p, "MAE-1").unwrap_err();
        assert!(err.to_string().starts_with(want), "{name}: {err}");
        for call in &e.rex.calls()[2..] {
            assert_eq!(call[..2], strings(&["window", "ls"]), "{name}");
        }
        assert_eq!(e.claude.runs().len(), 1, "{name}");
        assert_eq!(record_file(&e), before, "{name}");
    }
}

/// The call that closes the tab of the agent of [`launched_task`].
fn close_tab() -> Vec<String> {
    strings(&["window", "close", "-s", "session:2", "window:2"])
}

#[test]
fn test_sleep_closes_the_tab_and_resume_wakes_the_agent() {
    let e = Env::new();
    let launched = launched_task(&e);

    e.launcher.sleep(CTX, &launched).unwrap();
    assert_eq!(e.rex.calls()[2..], [close_tab()]);
    let asleep = e.store.get_launch("maestro", "MAE-1").unwrap();
    let want = Launch {
        asleep: true,
        ..launched.clone()
    };
    assert_eq!(asleep, want, "only the mark changes");
    assert!(record_file(&e).unwrap().contains("\"asleep\": true"));
    assert_eq!(e.launcher.check(CTX, &asleep).unwrap(), stopped(false, 0));
    assert_eq!(e.status("MAE-1"), Status::InProgress);

    let rec = e.launcher.resume(CTX, &e.project, "MAE-1").unwrap();
    assert!(!rec.asleep);
    assert!(!record_file(&e).unwrap().contains("asleep"));
    let runs = e.claude.runs();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1].args[..2], ["--resume", &launched.session_id]);
    assert_eq!(runs[1].dir, launched.worktree);
}

#[test]
fn test_sleep_marks_an_agent_that_stopped() {
    let e = Env::new();
    let rec = launched_task(&e);
    e.rex
        .fail(3, 3, "Error: window target \"window:2\" not found\n");
    e.launcher.sleep(CTX, &rec).unwrap();
    assert!(e.store.get_launch("maestro", "MAE-1").unwrap().asleep);
}

#[test]
fn test_sleep_keeps_the_session_that_the_agent_is_in() {
    const CLEARED: &str = "11111111-2222-4333-8444-555555555555";
    // The event and the session of the last hook, and whether the record takes the session.
    let cases = [
        ("Stop", CLEARED, true),
        // Right after /clear, the new session has no conversation to resume.
        ("SessionStart", CLEARED, false),
        ("Stop", "", false),
        ("Stop", "--continue", false),
    ];
    for (event, session, takes) in cases {
        let e = Env::new();
        let rec = launched_task(&e);
        e.store
            .set_agent("MAE-1", AgentState::Ready, event, session, false)
            .unwrap();
        e.launcher.sleep(CTX, &rec).unwrap();
        let want = if takes { session } else { &rec.session_id };
        let got = e.store.get_launch("maestro", "MAE-1").unwrap();
        assert_eq!(got.session_id, want, "{event} {session:?}");
    }
}

#[test]
fn test_sleep_refusals() {
    type Setup = fn(&Env);
    let cases: [(&str, Setup, &str, usize); 4] = [
        (
            "no tab",
            |e| edit(e, |r| r.rex = RexPane::default()),
            "MAE-1: the launch record has no Rex tab: ",
            0,
        ),
        (
            "no session ID",
            |e| edit(e, |r| r.session_id = "--continue".into()),
            "MAE-1: the launch record has no Claude Code session ID: ",
            0,
        ),
        (
            "no record",
            |e| e.store.remove_launch("maestro", "MAE-1").unwrap(),
            "launch record MAE-1: ",
            0,
        ),
        (
            "rex fails",
            |e| e.rex.fail(3, 1, "Error: cannot connect to the server\n"),
            "rex window close",
            1,
        ),
    ];
    for (name, setup, want, closes) in cases {
        let e = Env::new();
        let rec = launched_task(&e);
        setup(&e);
        let before = record_file(&e);
        let err = e.launcher.sleep(CTX, &rec).unwrap_err();
        assert!(err.to_string().starts_with(want), "{name}: {err}");
        assert_eq!(e.rex.calls().len(), 2 + closes, "{name}");
        assert_eq!(record_file(&e), before, "{name}");
    }
}
