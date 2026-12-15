//! Ports of `internal/tui/recover_test.go`.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use super::launch::*;
use super::moves::err_line;
use super::*;
use crate::gh;
use crate::launch::Check;
use crate::store::{AgentState, Cleanup, Launch, RexPane};
use crate::testkit;
use crate::tui::actions::AGENT_INTERVAL;
use crate::tui::model::TaskKey;
use crate::tui::theme::MIDORI_DARK;

/// Writes the launch record of task `id` of maestro, with the agent in pane `block:<n>` of tab
/// `window:<n>`.
pub(super) fn record(s: &Store, id: &str, n: usize, cleanup: Cleanup) {
    Store::new(&s.home)
        .create_launch(&Launch {
            project: "maestro".into(),
            id: id.into(),
            session_id: "0b7ad1f4-3c39-4f2e-9d55-1b0c8e6d2a71".into(),
            worktree: format!("/r/maestro/.claude/worktrees/{id}"),
            branch: format!("dev/{}-fix", id.to_lowercase()),
            rex: RexPane {
                session: "session:1".into(),
                tab: format!("window:{n}"),
                pane: format!("block:{n}"),
            },
            cleanup,
            ..Launch::default()
        })
        .unwrap();
}

pub(super) fn set_agent(s: &Store, id: &str, state: &str) {
    s.set_agent(id, AgentState::parse(state), "Test", "sess", false)
        .unwrap();
}

/// The list line of task `id`.
fn row_of(m: &Model, id: &str) -> String {
    let lines = screen(m);
    lines[index_of(&lines, &format!("{id} "))].clone()
}

fn hints(m: &Model) -> String {
    screen(m)[1].clone()
}

fn status(s: &Store, id: &str) -> Status {
    s.get(id).unwrap().status
}

fn red_work_line(m: &Model) -> bool {
    let lines = m.screen();
    lines[lines.len() - 2]
        .spans
        .iter()
        .any(|sp| sp.style.fg == Some(MIDORI_DARK.red))
}

fn stopped(f: &Fake, changes: usize) {
    let check = Check {
        changes,
        ..Check::default()
    };
    f.calls().stopped.insert("maestro/MAE-2".into(), check);
}

/// Starts the TUI over one launch record of each kind and checks what it shows and does on its
/// own.
// go: internal/tui TestStartReconcilesEveryRecord
#[test]
fn test_start_reconciles_every_record() {
    let (_dir, s) = new_store();
    for (title, status) in [
        ("Live agent", Status::InProgress),        // MAE-1
        ("Agent gone", Status::InProgress),        // MAE-2
        ("Worktree gone", Status::InProgress),     // MAE-3
        ("Merged while away", Status::InProgress), // MAE-4
        ("Cleanup cut short", Status::Done),       // MAE-5
        ("Never launched", Status::Todo),          // MAE-6
    ] {
        create(&s, &maestro(), title, status);
    }
    for (i, id) in ["MAE-1", "MAE-2", "MAE-3", "MAE-4"].into_iter().enumerate() {
        record(&s, id, i + 1, Cleanup::default());
    }
    let cut_short = Cleanup {
        tab_closed: true,
        ..Cleanup::default()
    };
    record(&s, "MAE-5", 5, cut_short);
    set_agent(&s, "MAE-1", "working");
    set_agent(&s, "MAE-2", "ready"); // last state before the agent went away
    let f = Arc::new(Fake::new(&s));
    {
        let mut calls = f.calls();
        // Open: no pane opens for a stopped agent.
        calls.prs.insert("maestro/MAE-2".into(), pr12());
        let merged = gh::Pr {
            number: 14,
            state: gh::STATE_MERGED.into(),
            ..pr12()
        };
        calls.prs.insert("maestro/MAE-4".into(), merged);
        let gone = Check {
            changes: 2,
            ..Check::default()
        };
        calls.stopped.insert("maestro/MAE-2".into(), gone);
        let missing = Check {
            worktree_missing: true,
            ..Check::default()
        };
        calls.stopped.insert("maestro/MAE-3".into(), missing);
    }
    let cfg = Config {
        projects: vec![maestro()],
    };
    let mut p = start_pr(Model::new(s.clone(), cfg, "", Some(f.clone())));

    // Agents are checked once each; nothing resumes or opens on its own.
    {
        let calls = f.calls();
        assert_eq!(
            calls.checked,
            [
                "maestro/MAE-1",
                "maestro/MAE-2",
                "maestro/MAE-3",
                "maestro/MAE-4"
            ]
        );
        assert!(calls.resumed.is_empty() && calls.opened.is_empty() && calls.launched.is_empty());
        // MAE-4 and the cut-short MAE-5 are cleaned up.
        assert_eq!(calls.cleaned, ["maestro/MAE-5", "maestro/MAE-4"]);
    }
    // The merged PR made MAE-4 done; MAE-4 and MAE-5 are gone.
    assert_eq!(status(&s, "MAE-4"), Status::Done);
    not_on_screen(&p.m, "MAE-4");
    not_on_screen(&p.m, "MAE-5");

    assert!(row_of(&p.m, "MAE-1").contains("● working"));
    for id in ["MAE-2", "MAE-3"] {
        let row = row_of(&p.m, id);
        assert!(row.contains("■ stopped") && !row.contains("ready"), "{row}");
    }

    let nav = "/ project  ↑↓ select  n new  ";
    p.select("MAE-1");
    assert_eq!(
        hints(&p.m),
        format!("{nav}enter focus  s sleep  d done  e edit  q quit")
    );

    p.select("MAE-2");
    assert_eq!(
        hints(&p.m),
        "/ project  n new  enter resume  p pr  m merge  s sleep  d done  e edit  q quit"
    );
    assert_eq!(
        detail(&p.m)[1],
        "MAE-2 · ◐ in progress · maestro · ■ stopped"
    );
    assert_eq!(
        work_line(&p.m),
        "dev/mae-2-fix · 2 uncommitted files · PR #12 ○ open"
    );

    p.select("MAE-3");
    assert_eq!(hints(&p.m), format!("{nav}d done  e edit  q quit"));
    assert_eq!(
        work_line(&p.m),
        "worktree missing: /r/maestro/.claude/worktrees/MAE-3"
    );
    assert!(red_work_line(&p.m), "missing worktree not red");
    p.press("enter");
    assert_eq!(
        err_line(&p.m),
        "error: MAE-3: its worktree is missing: /r/maestro/.claude/worktrees/MAE-3"
    );
    assert!(f.calls().resumed.is_empty() && f.calls().focused.is_empty());

    p.select("MAE-6");
    assert_eq!(work_line(&p.m), "Not launched");
    check_widths(&p.m, 80, 24);
}

// go: internal/tui TestEnterResumesAStoppedAgent
#[test]
fn test_enter_resumes_a_stopped_agent() {
    let (_dir, f) = new_pr_fixture();
    set_agent(&f.store, "MAE-2", "ready");
    f.calls().prs.insert("maestro/MAE-2".into(), pr12());
    let mut p = open_pr(&f); // MAE-2 launched and selected; its agent runs
    assert_eq!(f.calls().opened, ["maestro/MAE-2#12"]);

    // The agent stops.
    stopped(&f, 0);
    p.advance(AGENT_INTERVAL);
    p.poll();
    assert_eq!(
        work_line(&p.m),
        "dev/mae-2-fix · no uncommitted changes · PR #12 ○ open"
    );
    // Its PR shows beside the list all the same.
    assert!(
        hints(&p.m).contains("enter resume  p pr"),
        "{}",
        hints(&p.m)
    );
    p.press("p");
    assert_eq!(f.calls().shown, ["maestro/MAE-2#12"]);
    assert_eq!(err_line(&p.m), "");
    let checks = f.calls().checked.len();

    p.press("enter");
    assert_eq!(f.calls().resumed, ["maestro/MAE-2"]);
    assert!(f.calls().focused.is_empty());
    assert_eq!(
        f.store.get_launch("maestro", "MAE-2").unwrap().rex.pane,
        "block:r"
    );
    // The new pane is checked at once and runs.
    assert_eq!(f.calls().checked.len(), checks + 1);
    assert!(row_of(&p.m, "MAE-2").contains("✓ ready"));
    assert!(
        hints(&p.m).contains("enter focus  p pr  m merge"),
        "{}",
        hints(&p.m)
    );
    assert_eq!(err_line(&p.m), "");

    // The PR pane stayed in the old tab: it opens again in the new one, at the next PR check.
    p.advance(crate::tui::actions::PR_INTERVAL);
    p.poll();
    assert_eq!(f.calls().opened, ["maestro/MAE-2#12", "maestro/MAE-2#12"]);

    // The agent runs: enter focuses it, and never resumes it again.
    p.press("enter");
    assert_eq!(f.calls().resumed.len(), 1);
    assert_eq!(f.calls().focused, ["maestro/MAE-2"]);
}

// go: internal/tui TestARunningAgentIsNeverResumed
#[test]
fn test_a_running_agent_is_never_resumed() {
    let (_dir, f) = new_pr_fixture();
    let mut p = open_pr(&f); // the agent runs
    p.press("enter");
    assert!(f.calls().resumed.is_empty());
    assert_eq!(f.calls().focused, ["maestro/MAE-2"]);

    // The agent stops, then comes back before the TUI checks again: the launcher refuses the
    // resume, and the next check shows it running.
    stopped(&f, 0);
    p.advance(AGENT_INTERVAL);
    p.poll();
    assert!(row_of(&p.m, "MAE-2").contains("■ stopped"));
    f.calls().stopped.remove("maestro/MAE-2");
    f.calls().resume_err = Some("MAE-2: its agent is still running".into());
    p.press("enter");
    assert_eq!(
        err_line(&p.m),
        "error: resume MAE-2: MAE-2: its agent is still running"
    );
    assert!(hints(&p.m).contains("enter focus"), "{}", hints(&p.m));
}

// go: internal/tui TestKeysWhileResuming
#[test]
fn test_keys_while_resuming() {
    let (_dir, f) = new_pr_fixture();
    stopped(&f, 0);
    let mut p = open_pr(&f);
    let cmds = p.m.update(key("enter")); // the resume has not returned
    assert!(!cmds.is_empty(), "enter returned no command");
    assert_eq!(hints(&p.m), "/ project  ↑↓ select  n new  e edit  q quit");
    for k in ["enter", "d"] {
        p.m.update(key(k));
        assert_eq!(err_line(&p.m), "error: MAE-2 is resuming", "{k}");
    }
    // No check while the record changes.
    let checks = f.calls().checked.len();
    p.advance(AGENT_INTERVAL);
    p.poll();
    assert_eq!(f.calls().checked.len(), checks, "checked while resuming");
    run(&mut p.m, cmds, false);
    assert_eq!(f.calls().resumed.len(), 1);
    assert_eq!(f.calls().checked.len(), checks + 1);
}

fn set_pane(s: &Store, pane: &str) {
    s.update_launch("maestro", "MAE-2", |r| {
        r.rex.pane = pane.into();
        Ok(())
    })
    .unwrap();
}

// go: internal/tui TestAgentChecksAreDueOnSightIntervalAndNewPane
#[test]
fn test_agent_checks_are_due_on_sight_interval_and_new_pane() {
    let (_dir, f) = new_pr_fixture();
    let mut p = open_pr(&f);
    let checks = || f.calls().checked.len();
    assert_eq!(f.calls().checked, ["maestro/MAE-2"], "on sight");
    p.poll();
    assert_eq!(checks(), 1, "checked again before the interval");
    p.advance(AGENT_INTERVAL);
    p.poll();
    assert_eq!(checks(), 2, "not checked after the interval");
    // The record names a new pane (another TUI resumed the task).
    set_pane(&f.store, "block:other");
    p.poll();
    assert_eq!(checks(), 3, "not checked after a new pane");
    // Done tasks are not checked.
    f.store.set_status("MAE-2", Status::Done).unwrap();
    f.calls().kept = "uncommitted changes in 1 file".into();
    p.advance(AGENT_INTERVAL);
    p.poll();
    assert_eq!(checks(), 3, "checked a done task");
}

// go: internal/tui TestAStaleStoppedCheckDoesNotApplyToANewPane
#[test]
fn test_a_stale_stopped_check_does_not_apply_to_a_new_pane() {
    let (_dir, f) = new_pr_fixture();
    stopped(&f, 0);
    let mut p = open_pr(&f);
    // The pane changes on disk; until the new pane is checked, the old check says nothing about it.
    set_pane(&f.store, "block:other");
    refresh(&mut p.m);
    let k = TaskKey {
        project: "maestro".into(),
        id: "MAE-2".into(),
    };
    assert!(
        p.m.stopped(&k).is_none(),
        "a check of the old pane marks the new one stopped"
    );
    assert!(hints(&p.m).contains("enter focus"), "{}", hints(&p.m));
}

// go: internal/tui TestAgentCheckFailureShowsInTheWorkLine
#[test]
fn test_agent_check_failure_shows_in_the_work_line() {
    let (_dir, f) = new_pr_fixture();
    f.calls().check_err = Some("rex window ls: cannot connect to the server".into());
    let mut p = open_pr(&f);
    assert_eq!(
        work_line(&p.m),
        "dev/mae-2-fix · agent check failed: rex window ls: cannot connect to the server"
    );
    assert!(red_work_line(&p.m), "check error not red");
    assert_eq!(
        err_line(&p.m),
        "",
        "a background check filled the error line"
    );
    // Nothing is known: enter focuses, as before any check.
    assert!(hints(&p.m).contains("enter focus"), "{}", hints(&p.m));
    f.calls().check_err = None;
    p.advance(AGENT_INTERVAL);
    p.poll();
    assert_eq!(work_line(&p.m), "dev/mae-2-fix · no PR");
}

// go: internal/tui TestResumeNeedsAConfiguredProject
#[test]
fn test_resume_needs_a_configured_project() {
    let (_dir, s) = new_store();
    create(
        &s,
        &project("other", "OTH"),
        "Elsewhere",
        Status::InProgress,
    );
    s.create_launch(&Launch {
        project: "other".into(),
        id: "OTH-1".into(),
        worktree: "/r/other/wt".into(),
        branch: "dev/oth-1".into(),
        rex: RexPane {
            session: "session:1".into(),
            tab: "window:1".into(),
            pane: "block:1".into(),
        },
        ..Launch::default()
    })
    .unwrap();
    let f = Arc::new(Fake::new(&s));
    f.calls()
        .stopped
        .insert("other/OTH-1".into(), Check::default());
    let cfg = Config {
        projects: vec![maestro()],
    };
    let mut p = start_pr(Model::new(s.clone(), cfg, "", Some(f.clone())));
    p.press("enter");
    assert_eq!(
        err_line(&p.m),
        "error: project other is not in config.yml: add it to resume its tasks"
    );
    assert!(f.calls().resumed.is_empty());
}

/// Runs the real launcher on a real repository with a fake rex and a fake claude: a live agent is
/// focused, an agent that went away shows stopped with its worktree's changes, and enter resumes
/// its Claude session in the same worktree.
// go: internal/tui TestRecoveryWithGitAndRex
#[test]
fn test_recovery_with_git_and_rex() {
    let (_dir, s) = new_store();
    let (_repo, repo) = testkit::git_repo();
    let p = Project { repo, ..maestro() };
    create(&s, &p, "Fix the login redirect", Status::Todo);
    let (rex, claude, gh_fake) = (
        testkit::Rex::new(),
        testkit::Claude::new(),
        testkit::Gh::new(),
    );
    let l = Arc::new(real_launcher(&s, &rex, &claude, &gh_fake));
    // An earlier TUI launched MAE-1, then quit. The agent kept working.
    let rec = l
        .launch(
            Deadline::after(std::time::Duration::from_secs(60)),
            &p,
            "MAE-1",
        )
        .unwrap();
    set_agent(&s, "MAE-1", "working");
    fs::write(Path::new(&rec.worktree).join("fix.txt"), "wip\n").unwrap();

    let cfg = Config {
        projects: vec![p.clone()],
    };
    let mut m = start_pr(Model::new(s.clone(), cfg, "", Some(l)));
    assert!(row_of(&m.m, "MAE-1").contains("● working"));
    m.press("enter");
    let calls = actions(rex.calls());
    assert_eq!(calls.len(), 4, "want ls, new, then a focus: {calls:?}");
    assert_eq!(calls[2][1], "focus");

    // The agent exits: the next check shows it stopped, with the change.
    rex.close_pane(&rec.rex.pane);
    m.advance(AGENT_INTERVAL);
    m.poll();
    assert!(row_of(&m.m, "MAE-1").contains("■ stopped"));
    assert_eq!(
        work_line(&m.m),
        "dev/fix-the-login-redirect · 1 uncommitted file"
    );

    let before = rex.calls().len();
    m.press("enter");
    assert_eq!(err_line(&m.m), "", "resume failed");
    let calls = rex.calls().split_off(before);
    assert_eq!(calls.len(), 4, "want a check, ls, new, a check: {calls:?}");
    assert_eq!(
        calls[0],
        ["window", "ls", "-s", rec.rex.session.as_str(), "--json"]
    );
    assert_eq!(
        (
            calls[1][0].as_str(),
            calls[2][0].as_str(),
            calls[3][1].as_str()
        ),
        ("ls", "new", "ls")
    );
    let runs = claude.runs();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1].args[..2], ["--resume", rec.session_id.as_str()]);
    assert_eq!(runs[1].dir, rec.worktree);
    // --resume, the settings, the model and no prompt.
    assert!(!runs[1].args.iter().any(|a| a == "--session-id"));
    assert_eq!(runs[1].args.len(), 6, "{:?}", runs[1].args);
    let saved = s.get_launch("maestro", "MAE-1").unwrap();
    assert_eq!(saved.session_id, rec.session_id);
    assert!(saved.rex != rec.rex && !saved.rex.pane.is_empty());
    assert!(row_of(&m.m, "MAE-1").contains("● working"));
    assert!(hints(&m.m).contains("enter focus"), "{}", hints(&m.m));

    // The resumed agent runs: enter focuses it.
    m.press("enter");
    assert_eq!(claude.runs().len(), 2);
    check_widths(&m.m, 80, 24);
}
