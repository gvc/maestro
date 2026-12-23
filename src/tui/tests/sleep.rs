//! The s key, which puts an agent to sleep, and the Sleeping group of the Tasks view.

use std::sync::Arc;

use super::launch::*;
use super::moves::err_line;
use super::recover::{record, set_agent};
use super::*;
use crate::gh;
use crate::launch::Check;
use crate::store::{Cleanup, Launch};
use crate::testkit;
use crate::tui::model::key_of;
use crate::watch::AGENT_INTERVAL;

fn hints(m: &Model) -> String {
    screen(m)[1].clone()
}

/// The lines of the list that are not blank, without the date and the project.
fn list(m: &Model) -> Vec<String> {
    screen(m)[2..2 + m.list_height()]
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split("   maestro ").next().unwrap().trim_end().into())
        .collect()
}

/// MAE-2 launched and selected, with its agent in `state`.
fn with_agent(state: &str) -> (TempDir, Arc<Fake>, PrModel) {
    let (dir, f) = new_pr_fixture();
    set_agent(&f.store, "MAE-2", state);
    let p = open_pr(&f);
    (dir, f, p)
}

#[test]
fn test_s_puts_a_ready_agent_to_sleep_and_enter_wakes_it() {
    let (_dir, f, mut p) = with_agent("ready");
    create(&f.store, &maestro(), "Keep going", Status::InProgress); // MAE-5
    p.poll();
    assert!(
        hints(&p.m).contains("enter focus  s sleep  d done"),
        "{}",
        hints(&p.m)
    );

    p.press("s");
    assert_eq!(f.calls().slept, ["maestro/MAE-2"]);
    assert_eq!(err_line(&p.m), "");
    // It moves to a group of its own between In progress and Todo. The cursor stays, on the task
    // that was below it.
    assert_eq!(
        list(&p.m)[..5],
        [
            "◐ In progress 1",
            "› MAE-5                 Keep going",
            "☾ Sleeping 1",
            "  MAE-2    ☾ sleeping   Fix the login redirect",
            "○ Todo 2",
        ]
    );
    p.select("MAE-2");
    assert_eq!(
        detail(&p.m)[1],
        "MAE-2 · ◐ in progress · maestro · ☾ sleeping"
    );
    assert_eq!(work_line(&p.m), "dev/mae-2-fix · no uncommitted changes");
    assert!(
        hints(&p.m).contains("enter resume  d done"),
        "{}",
        hints(&p.m)
    );
    assert_eq!(f.store.get("MAE-2").unwrap().status, Status::InProgress);

    p.press("s");
    assert_eq!(err_line(&p.m), "error: MAE-2 sleeps already");
    assert_eq!(f.calls().slept.len(), 1);

    p.press("enter");
    assert_eq!(f.calls().resumed, ["maestro/MAE-2"]);
    assert_eq!(f.calls().focused, ["maestro/MAE-2"]);
    not_on_screen(&p.m, "Sleeping");
    index_of(&screen(&p.m), "◐ In progress 2");
    assert!(selected_line(&p.m).contains("✓ ready"));
    check_widths(&p.m, 80, 24);
}

#[test]
fn test_sleep_leaves_the_cursor_in_place() {
    // From the last row, the cursor goes up.
    let (_dir, f) = new_pr_fixture();
    set_agent(&f.store, "MAE-2", "ready");
    create(&f.store, &maestro(), "Keep going", Status::InProgress); // MAE-5
    record(&f.store, "MAE-5", 5, Cleanup::default());
    set_agent(&f.store, "MAE-5", "ready");
    for id in ["MAE-1", "WOR-1"] {
        f.store.set_status(id, Status::Backlog).unwrap();
    }
    let mut p = open_pr(&f);
    p.select("MAE-5");
    p.press("s");
    assert!(selected_line(&p.m).contains("MAE-2 "));

    // The user moved on before the agent slept: the cursor stays where they put it.
    let (_dir, f, mut p) = with_agent("ready");
    let cmds = p.m.update(key("s"));
    press(&mut p.m, &["down", "down"]);
    run(&mut p.m, cmds, false);
    assert_eq!(f.calls().slept, ["maestro/MAE-2"]);
    assert!(selected_line(&p.m).contains("WOR-1 "));

    // With no other task, it stays on the one that sleeps.
    let (_dir, f) = new_pr_fixture();
    set_agent(&f.store, "MAE-2", "ready");
    for id in ["MAE-1", "WOR-1"] {
        f.store.set_status(id, Status::Backlog).unwrap();
    }
    let mut p = open_pr(&f);
    p.press("s");
    assert!(selected_line(&p.m).contains("MAE-2    ☾ sleeping"));
}

#[test]
fn test_s_asks_before_it_stops_an_agent_that_is_not_ready() {
    for state in ["working", "waiting"] {
        let (_dir, f, mut p) = with_agent(state);
        for k in ["n", "esc", "enter", "s"] {
            p.press("s");
            assert_eq!(
                hints(&p.m),
                "MAE-2 is not ready: sleep anyway? · y sleep  n cancel"
            );
            p.press(k);
            assert!(p.m.confirm.is_none(), "{state}: {k}");
            assert!(f.calls().slept.is_empty(), "{state}: {k}");
        }
        p.press("s");
        p.press("y");
        assert_eq!(f.calls().slept, ["maestro/MAE-2"], "{state}");
        p.select("MAE-2");
        assert!(selected_line(&p.m).contains("☾ sleeping"), "{state}");
    }

    // An agent with no state yet, as before its first hook.
    let (_dir, f) = new_pr_fixture();
    let mut p = open_pr(&f);
    p.press("s");
    assert!(p.m.confirm.is_some());
}

#[test]
fn test_s_on_a_stopped_agent_moves_it_to_sleeping() {
    let (_dir, f) = new_pr_fixture();
    set_agent(&f.store, "MAE-2", "working"); // its last state
    let changes = Check {
        changes: 2,
        ..Check::default()
    };
    f.calls().stopped.insert("maestro/MAE-2".into(), changes);
    let mut p = open_pr(&f);
    assert!(selected_line(&p.m).contains("■ stopped"));
    assert!(
        hints(&p.m).contains("enter resume  s sleep"),
        "{}",
        hints(&p.m)
    );
    p.press("s");
    assert_eq!(f.calls().slept, ["maestro/MAE-2"]);
    p.select("MAE-2");
    assert!(selected_line(&p.m).contains("☾ sleeping"));
    assert_eq!(work_line(&p.m), "dev/mae-2-fix · 2 uncommitted files");
}

#[test]
fn test_s_refusals() {
    let (_dir, f) = new_pr_fixture();
    create(&f.store, &maestro(), "Worktree gone", Status::InProgress); // MAE-5
    record(&f.store, "MAE-5", 5, Cleanup::default());
    create(&f.store, &maestro(), "By hand", Status::InProgress); // MAE-6
    let missing = Check {
        worktree_missing: true,
        ..Check::default()
    };
    f.calls().stopped.insert("maestro/MAE-5".into(), missing);
    let mut p = open_pr(&f);
    for (id, want) in [
        (
            "MAE-5",
            "MAE-5: its worktree is missing: /r/maestro/.claude/worktrees/MAE-5",
        ),
        ("MAE-6", "MAE-6 is not launched"),
        ("MAE-1", "MAE-1 is todo: only in progress tasks sleep"),
    ] {
        p.select(id);
        assert!(!hints(&p.m).contains("s sleep"), "{id}: {}", hints(&p.m));
        p.press("s");
        assert_eq!(err_line(&p.m), format!("error: {want}"));
    }

    // While the agent launches or resumes.
    for (launching, word) in [(true, "launching"), (false, "resuming")] {
        let (_dir, f, mut p) = with_agent("ready");
        let k = key_of(p.m.selected_task().unwrap());
        if launching {
            p.m.launching.push(k);
        } else {
            p.m.resuming.push(k);
        }
        p.press("s");
        assert_eq!(err_line(&p.m), format!("error: MAE-2 is {word}"));
        assert!(f.calls().slept.is_empty());
    }
    assert!(f.calls().slept.is_empty());
}

#[test]
fn test_a_failed_sleep_shows_its_error() {
    let (_dir, f, mut p) = with_agent("ready");
    f.calls().sleep_err = Some("rex window close: cannot connect to the server".into());
    p.press("s");
    assert_eq!(
        err_line(&p.m),
        "error: sleep MAE-2: rex window close: cannot connect to the server"
    );
    not_on_screen(&p.m, "Sleeping");
    assert!(selected_line(&p.m).contains("✓ ready"));
}

#[test]
fn test_a_failed_wake_shows_its_error() {
    let (_dir, f, mut p) = with_agent("ready");
    p.press("s");
    p.select("MAE-2");
    f.calls().resume_err = Some("rex window new: cannot connect to the server".into());
    p.press("enter");
    assert_eq!(
        err_line(&p.m),
        "error: resume MAE-2: rex window new: cannot connect to the server"
    );
    assert!(f.calls().focused.is_empty(), "there is no tab to focus");
    assert!(selected_line(&p.m).contains("☾ sleeping"));

    // The agent wakes, but Rex cannot show its tab: it runs all the same, and enter tries again.
    f.calls().resume_err = None;
    f.calls().err = Some("Rex 1.0.1 is not accepting actions".into());
    p.press("enter");
    assert_eq!(
        err_line(&p.m),
        "error: focus MAE-2: Rex 1.0.1 is not accepting actions"
    );
    assert!(selected_line(&p.m).contains("✓ ready"));
    f.calls().err = None;
    p.press("enter");
    assert_eq!(err_line(&p.m), "");
    assert_eq!(f.calls().resumed.len(), 2);
    assert_eq!(f.calls().focused.len(), 2);
}

#[test]
fn test_a_check_from_before_the_sleep_does_not_wake_the_task() {
    let (_dir, f, mut p) = with_agent("ready");
    p.advance(AGENT_INTERVAL);
    let checks = p.m.check_agents(); // it sees the agent run, and returns after the sleep
    let late: Vec<Msg> = checks
        .into_iter()
        .map(|c| match c {
            Cmd::Run(work) => work(),
            _ => panic!("a check is no Run"),
        })
        .collect();
    p.press("s");
    for msg in late {
        let cmds = p.m.update(msg);
        run(&mut p.m, cmds, true);
    }
    p.advance(crate::watch::PR_INTERVAL);
    p.poll();
    p.select("MAE-2");
    assert!(selected_line(&p.m).contains("☾ sleeping"));
    p.press("enter");
    assert_eq!(f.calls().resumed, ["maestro/MAE-2"]);
}

#[test]
fn test_a_merged_pr_finishes_a_sleeping_task() {
    let (_dir, f, mut p) = with_agent("ready");
    p.press("s");
    let merged = gh::Pr {
        state: gh::STATE_MERGED.into(),
        ..pr12()
    };
    f.calls().prs.insert("maestro/MAE-2".into(), merged);
    f.calls().kept = "uncommitted changes in 1 file".into();
    p.advance(crate::watch::PR_INTERVAL);
    p.poll();
    assert_eq!(f.store.get("MAE-2").unwrap().status, Status::Done);
    assert_eq!(f.calls().cleaned, ["maestro/MAE-2"]);
    not_on_screen(&p.m, "leeping");
    index_of(&screen(&p.m), "✓ Done 1");
}

/// Runs the real launcher on a real repository with a fake rex and a fake claude: s closes the
/// agent's tab, another TUI still shows the task asleep, and enter resumes the Claude session and
/// focuses its new tab.
#[test]
fn test_sleep_with_git_and_rex() {
    let (_dir, s) = new_store();
    let (_repo, repo) = testkit::git_repo();
    let project = Project { repo, ..maestro() };
    create(&s, &project, "Fix the login redirect", Status::Todo);
    let (rex, claude, gh_fake) = (
        testkit::Rex::new(),
        testkit::Claude::new(),
        testkit::Gh::new(),
    );
    let l = Arc::new(real_launcher(&s, &rex, &claude, &gh_fake));
    let cfg = Config {
        projects: vec![project],
        ..Config::default()
    };
    let mut p = start_pr(Model::new(s.clone(), cfg.clone(), "", Some(l.clone())));
    p.press("enter");
    set_agent(&s, "MAE-1", "ready");
    p.poll();
    let rec: Launch = s.get_launch("maestro", "MAE-1").unwrap();

    p.press("s");
    assert_eq!(err_line(&p.m), "");
    assert_eq!(
        actions(rex.calls()).last().unwrap()[..],
        ["window", "close", "-s", &rec.rex.session, &rec.rex.tab]
    );

    // maestro quits and starts again.
    let mut p = start_pr(Model::new(s.clone(), cfg, "", Some(l)));
    assert_eq!(list(&p.m)[0], "☾ Sleeping 1");
    assert_eq!(
        work_line(&p.m),
        "dev/fix-the-login-redirect · no uncommitted changes"
    );
    p.press("enter");
    assert_eq!(err_line(&p.m), "");
    let runs = claude.runs();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1].args[..2], ["--resume", rec.session_id.as_str()]);
    assert_eq!(runs[1].dir, rec.worktree);
    let woken = s.get_launch("maestro", "MAE-1").unwrap().rex;
    assert_ne!(woken.tab, rec.rex.tab);
    let calls = actions(rex.calls());
    assert_eq!(
        calls[calls.len() - 2],
        ["window", "focus", "-s", &woken.session, &woken.tab]
    );
    assert_eq!(calls[calls.len() - 1][..2], ["do", "session.select"]);
    assert_eq!(list(&p.m)[0], "◐ In progress 1");
}
