//! Ports of `internal/tui/done_test.go` and `doneview_test.go`.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use jiff::{ToSpan, ZonedDateTime};

use super::launch::*;
use super::moves::err_line;
use super::pr::later;
use super::recover::set_agent;
use super::*;
use crate::gh;
use crate::launch::worktree_path;
use crate::store::{Launch, RexPane};
use crate::testkit;
use crate::tui::theme::MIDORI_DARK;

fn status(s: &Store, id: &str) -> Status {
    s.get(id).unwrap().status
}

fn hints(m: &Model) -> String {
    screen(m)[1].clone()
}

/// Presses d, then answers yes.
fn mark_done(p: &mut PrModel) {
    p.press("d");
    p.press("y");
}

// go: internal/tui TestMergedPRMarksTheTaskDoneAndCleansUp
#[test]
fn test_merged_pr_marks_the_task_done_and_cleans_up() {
    let (_dir, f) = new_pr_fixture();
    set_agent(&f.store, "MAE-2", "ready");
    let mut p = open_pr(&f);
    let merged = gh::Pr {
        state: gh::STATE_MERGED.into(),
        ..pr12()
    };
    f.calls().prs.insert("maestro/MAE-2".into(), merged);
    later(&mut p);

    assert_eq!(status(&f.store, "MAE-2"), Status::Done);
    assert_eq!(f.calls().cleaned, ["maestro/MAE-2"]);
    not_on_screen(&p.m, "MAE-2");
    let checks = f.calls().pr_checks.len();
    later(&mut p);
    assert_eq!(f.calls().cleaned.len(), 1);
    assert_eq!(f.calls().pr_checks.len(), checks);
    assert_eq!(err_line(&p.m), "");
}

// go: internal/tui TestDKeyAsksBeforeMarkingDone
#[test]
fn test_d_key_asks_before_marking_done() {
    let (_dir, f) = new_pr_fixture();
    let mut p = open_pr(&f); // MAE-2 launched and selected

    p.press("d");
    assert_eq!(
        hints(&p.m),
        "mark MAE-2 done and close its tab? · y done  n cancel"
    );
    for k in ["n", "esc", "enter", "d"] {
        p.press(k);
        assert_eq!(status(&f.store, "MAE-2"), Status::InProgress, "{k}");
        assert!(p.m.confirm.is_none(), "{k}");
        p.press("d");
    }
    assert!(
        f.calls().focused.is_empty(),
        "enter on the question focused the tab"
    );

    p.press("y");
    assert_eq!(status(&f.store, "MAE-2"), Status::Done);
    assert_eq!(f.calls().cleaned, ["maestro/MAE-2"]);
    not_on_screen(&p.m, "MAE-2");
}

// go: internal/tui TestDKeyOnATaskNotLaunched
#[test]
fn test_d_key_on_a_task_not_launched() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone()); // MAE-2, in progress, no record
    press(&mut m, &["d"]);
    assert_eq!(hints(&m), "mark MAE-2 done? · y done  n cancel");
    press_run(&mut m, "y");
    assert_eq!(status(&s, "MAE-2"), Status::Done);
    assert!(f.calls().cleaned.is_empty(), "cleaned without a record");
    not_on_screen(&m, "MAE-2");

    // Todo and backlog tasks are not marked done with d.
    press(&mut m, &["d"]); // MAE-1, todo
    assert_eq!(
        err_line(&m),
        "error: MAE-1 is todo: only in progress tasks are marked done"
    );
    assert!(m.confirm.is_none());
    press(&mut m, &["2", "d"]);
    assert_eq!(
        err_line(&m),
        "error: MAE-3 is backlog: only in progress tasks are marked done"
    );
    assert!(!hints(&m).contains("d "), "{}", hints(&m));
}

/// The cursor does not follow a done task to the Done group, where its cleanup runs.
#[test]
fn test_done_moves_the_cursor_to_the_next_task() {
    let (_dir, f) = new_pr_fixture();
    f.calls().kept = "uncommitted changes in 1 file".into(); // so MAE-2 stays listed
    let mut p = open_pr(&f);
    mark_done(&mut p);
    index_of(&screen(&p.m), "✓ Done 1");
    assert!(selected_line(&p.m).contains("MAE-1 "));
    later(&mut p);
    assert!(selected_line(&p.m).contains("MAE-1 "));

    // From the last row, the cursor goes up.
    let (_dir, f) = new_pr_fixture();
    f.calls().kept = "uncommitted changes in 1 file".into();
    create(
        &f.store,
        &project("alpha", "ALP"),
        "Above",
        Status::InProgress,
    ); // ALP-1
    for id in ["MAE-1", "WOR-1"] {
        f.store.set_status(id, Status::Backlog).unwrap();
    }
    let mut p = open_pr(&f);
    p.select("MAE-2");
    mark_done(&mut p);
    assert!(selected_line(&p.m).contains("ALP-1 "));
}

// go: internal/tui TestKeptWorktreeShowsWhy
#[test]
fn test_kept_worktree_shows_why() {
    let (_dir, f) = new_pr_fixture();
    f.calls().kept = "uncommitted changes in 2 files".into();
    let mut p = open_pr(&f);
    mark_done(&mut p);
    p.select("MAE-2");

    let lines = screen(&p.m);
    let done = index_of(&lines, "✓ Done 1");
    assert_eq!(index_of(&lines, "MAE-2"), done + 2);
    assert!(selected_line(&p.m).contains("MAE-2"), "MAE-2 not kept");
    let want = "worktree kept: uncommitted changes in 2 files · /r/maestro/.claude/worktrees/MAE-2";
    let got = work_line(&p.m);
    assert!(
        want.starts_with(got.strip_suffix('…').unwrap_or(&got))
            && got.starts_with("worktree kept: uncommitted changes in 2 files · /r/"),
        "want {want:?} cut to the width, got {got:?}"
    );
    assert_eq!(
        hints(&p.m),
        "/ project  ↑↓ select  n new  d clean up  D delete worktree  e edit  q quit"
    );
    check_widths(&p.m, 80, 24);

    // No retry on its own; enter, p and m are refused on a done task.
    later(&mut p);
    later(&mut p);
    assert_eq!(f.calls().cleaned.len(), 1, "want one try");
    for k in ["enter", "p", "m"] {
        p.press(k);
        assert_eq!(err_line(&p.m), "error: MAE-2 is done", "{k}");
    }
    {
        let calls = f.calls();
        assert!(calls.focused.is_empty() && calls.merged.is_empty());
    }

    // The user commits the work: d cleans up again.
    f.calls().kept.clear();
    p.press("d");
    assert_eq!(f.calls().cleaned.len(), 2);
    not_on_screen(&p.m, "MAE-2");
}

#[test]
fn test_shift_d_deletes_a_kept_worktree() {
    let (_dir, f) = new_pr_fixture();
    f.calls().kept = "uncommitted changes in 3 files".into();
    let mut p = open_pr(&f);

    // MAE-2 is in progress: neither the task nor a worktree is deleted.
    p.press("D");
    assert_eq!(
        err_line(&p.m),
        "error: MAE-2 is in progress: only todo and backlog tasks are deleted"
    );
    assert!(p.m.confirm.is_none() && !hints(&p.m).contains("D delete"));

    mark_done(&mut p);
    p.select("MAE-2");
    p.press("D");
    assert_eq!(
        hints(&p.m),
        "delete MAE-2's worktree and changes? · y delete  n cancel"
    );
    for k in ["n", "esc", "enter", "d", "D"] {
        p.press(k);
        assert!(p.m.confirm.is_none(), "{k}");
        assert!(f.calls().discarded.is_empty(), "{k} deleted the worktree");
        p.press("D");
    }

    let cmds = p.m.update(key("y")); // the command does not run yet
    assert!(!cmds.is_empty(), "y returned no command");
    assert_eq!(work_line(&p.m), "dev/mae-2-fix · cleaning up");
    assert!(!hints(&p.m).contains("D delete"), "{}", hints(&p.m));
    press(&mut p.m, &["D"]);
    assert_eq!(err_line(&p.m), "error: MAE-2 is cleaning up");
    run(&mut p.m, cmds, false);
    p.press("k"); // clears the error
    assert_eq!(f.calls().discarded, ["maestro/MAE-2"]);
    assert_eq!(f.calls().cleaned.len(), 1, "want only the first cleanup");
    not_on_screen(&p.m, "MAE-2");
    assert_eq!(err_line(&p.m), "");
}

#[test]
fn test_shift_d_failure_shows_and_can_be_tried_again() {
    let (_dir, f) = new_pr_fixture();
    f.calls().kept = "uncommitted changes in 1 file".into();
    let mut p = open_pr(&f);
    mark_done(&mut p);
    p.select("MAE-2");

    f.calls().clean_err = Some("git worktree: Permission denied".into());
    p.press("D");
    p.press("y");
    assert_eq!(
        work_line(&p.m),
        "dev/mae-2-fix · cleanup failed: git worktree: Permission denied"
    );
    f.calls().clean_err = None;
    p.press("D");
    p.press("y");
    assert_eq!(f.calls().discarded.len(), 2);
    not_on_screen(&p.m, "MAE-2");
}

// go: internal/tui TestCleanupFailureShowsInTheWorkLine
#[test]
fn test_cleanup_failure_shows_in_the_work_line() {
    let (_dir, f) = new_pr_fixture();
    f.calls().clean_err = Some("rex window close: server not running".into());
    let mut p = open_pr(&f);
    mark_done(&mut p);
    p.select("MAE-2");

    assert_eq!(
        work_line(&p.m),
        "dev/mae-2-fix · cleanup failed: rex window close: server not running"
    );
    let lines = p.m.screen();
    assert!(
        lines[lines.len() - 2]
            .spans
            .iter()
            .any(|sp| sp.style.fg == Some(MIDORI_DARK.red)),
        "cleanup error not red"
    );
    assert_eq!(err_line(&p.m), "", "want the error in the work line only");
    later(&mut p);
    assert_eq!(f.calls().cleaned.len(), 1, "want one try");
    f.calls().clean_err = None;
    p.press("d");
    assert_eq!(f.calls().cleaned.len(), 2, "want d to try again");
    not_on_screen(&p.m, "MAE-2");
}

// go: internal/tui TestCleanupWhileRunning
#[test]
fn test_cleanup_while_running() {
    let (_dir, f) = new_pr_fixture();
    f.calls().kept = "uncommitted changes in 1 file".into();
    let mut p = open_pr(&f);
    mark_done(&mut p);
    p.select("MAE-2");
    let cmds = p.m.update(key("d")); // the cleanup command does not run yet
    assert!(!cmds.is_empty(), "d on a kept worktree returned no command");
    assert_eq!(work_line(&p.m), "dev/mae-2-fix · cleaning up");
    assert!(!hints(&p.m).contains("d clean up"), "{}", hints(&p.m));
    press(&mut p.m, &["d"]);
    assert_eq!(err_line(&p.m), "error: MAE-2 is cleaning up");
}

/// Marks a task done the way `maestro done` does, outside the TUI: the next read cleans it up.
// go: internal/tui TestDoneFromTheCLICleansUp
#[test]
fn test_done_from_the_cli_cleans_up() {
    let (_dir, f) = new_pr_fixture();
    let mut p = open_pr(&f);
    f.store.set_status("MAE-2", Status::Done).unwrap();
    p.poll();
    assert_eq!(f.calls().cleaned, ["maestro/MAE-2"]);
    not_on_screen(&p.m, "MAE-2");
}

/// Opens the TUI on a done task whose cleanup stopped halfway: it resumes at once, with no PR
/// check.
// go: internal/tui TestPendingCleanupRunsOnStart
#[test]
fn test_pending_cleanup_runs_on_start() {
    let (_dir, f) = new_pr_fixture();
    f.store.set_status("MAE-2", Status::Done).unwrap();
    f.calls().kept = "uncommitted changes in 1 file".into();
    let mut p = open_pr(&f);
    assert_eq!(f.calls().cleaned, ["maestro/MAE-2"]);
    assert!(f.calls().pr_checks.is_empty());
    p.press("down");
    p.press("down"); // MAE-1, WOR-1, then MAE-2 in Done
    assert!(selected_line(&p.m).contains("MAE-2"));
    let got = work_line(&p.m);
    assert!(
        got.starts_with("worktree kept: uncommitted changes in 1 file"),
        "{got:?}"
    );
}

// go: internal/tui TestCleanupNeedsAConfiguredProject
#[test]
fn test_cleanup_needs_a_configured_project() {
    let (_dir, s, _) = fixture();
    let f = Arc::new(Fake::new(&s));
    s.create_launch(&Launch {
        project: "workbench".into(),
        id: "WOR-1".into(),
        branch: "dev/wor-1".into(),
        rex: RexPane {
            session: "s".into(),
            tab: "w".into(),
            pane: "b".into(),
        },
        ..Launch::default()
    })
    .unwrap();
    s.set_status("WOR-1", Status::Done).unwrap();
    let cfg = Config {
        projects: vec![maestro()],
        ..Config::default()
    };
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    filter_to(&mut m, "workbench");
    let got = work_line(&m);
    assert!(
        got.starts_with("dev/wor-1 · cleanup failed: project workbench is not in config.yml"),
        "{got:?}"
    );
    assert!(f.calls().cleaned.is_empty());
}

/// Launches a task with the real launcher, a real repository, a fake rex and a fake claude; marks
/// it done with d while its worktree holds uncommitted work; then cleans up again once the work is
/// committed.
// go: internal/tui TestDoneFlowWithGitAndRex
#[test]
fn test_done_flow_with_git_and_rex() {
    let (_dir, s) = new_store();
    let (_repo, repo) = testkit::git_repo();
    let project = Project {
        repo: repo.clone(),
        ..maestro()
    };
    create(&s, &project, "Fix the login redirect", Status::Todo);
    let (rex, claude, fake_gh) = (
        testkit::Rex::new(),
        testkit::Claude::new(),
        testkit::Gh::new(),
    );
    let l = real_launcher(&s, &rex, &claude, &fake_gh);
    let cfg = Config {
        projects: vec![project],
        ..Config::default()
    };
    let mut m = start_pr(Model::new(s.clone(), cfg, "", Some(Arc::new(l))));
    m.press("enter");
    let wt = worktree_path(&repo, "MAE-1");
    let branch = "dev/fix-the-login-redirect";
    assert_eq!(err_line(&m.m), "", "launch failed");
    set_agent(&s, "MAE-1", "working");
    fs::write(Path::new(&wt).join("fix.txt"), "wip\n").unwrap();

    mark_done(&mut m);
    let calls = actions(rex.calls());
    assert_eq!(calls.len(), 3, "want ls, new, window close: {calls:?}");
    assert_eq!(calls[2], ["window", "close", "-s", "session:2", "window:2"]);
    let got = work_line(&m.m);
    let want = format!(
        "worktree kept: uncommitted changes in 1 file · {}",
        &wt[..20]
    );
    assert!(got.starts_with(&want), "{got:?}");
    assert!(Path::new(&wt).exists(), "worktree with uncommitted work");
    assert!(!s.agent_path("maestro", "MAE-1").exists(), "agent file");
    let lines = screen(&m.m);
    let row = &lines[index_of(&lines, "MAE-1")];
    assert!(!row.contains("working"), "row of a closed agent = {row:?}");

    testkit::git(&wt, &["add", "fix.txt"]);
    testkit::git(
        &wt,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-q",
            "-m",
            "fix",
        ],
    );
    m.press("d");
    assert_eq!(actions(rex.calls()).len(), 3, "want no second close");
    assert!(!Path::new(&wt).exists());
    assert!(!s.launch_path("maestro", "MAE-1").exists());
    // No PR: the branch stays.
    assert_ne!(testkit::git(&repo, &["branch", "--list", branch]), "");
    assert_eq!(screen(&m.m)[2], "No tasks");
    assert_eq!(err_line(&m.m), "");
}

/// Creates a task in `p` and marks it done at `at`.
fn done_at(s: &Store, p: &Project, title: &str, at: ZonedDateTime) {
    let task = create(s, p, title, Status::InProgress);
    let mut then = s.clone();
    then.now = Some(Arc::new(move || at.clone()));
    then.set_status(&task.id, Status::Done).unwrap();
}

/// A model at 80 by 24 in the Done view, whose clock reads `now`.
fn done_view(s: &Store, cfg: &Config, now: &Arc<Mutex<ZonedDateTime>>) -> Model {
    let mut m = open(s, cfg, 80, 24);
    let clock = now.clone();
    m.now = Arc::new(move || clock.lock().unwrap().clone());
    refresh(&mut m);
    press(&mut m, &["3"]);
    m
}

// go: internal/tui TestDoneViewListsTheTasksDoneLately
#[test]
fn test_done_view_lists_the_tasks_done_lately() {
    // MAE-4 is done at fixed_now, Dec 08 18:30. Workbench keeps done tasks for a month.
    let (_dir, s, mut cfg) = fixture();
    cfg.projects[2].keep_done_days = 30;
    let ago = |days: i64| fixed_now().checked_sub(days.days()).unwrap();

    done_at(&s, &maestro(), "Past the week", ago(8)); // MAE-5
    done_at(&s, &maestro(), "Inside the week", ago(6)); // MAE-6
    done_at(&s, &workbench(), "Kept for a month", ago(20)); // WOR-2

    let now = Arc::new(Mutex::new(fixed_now().checked_add(1.hour()).unwrap()));
    let mut m = done_view(&s, &cfg, &now);
    let lines = screen(&m);

    let tab = m.theme.tab;
    assert!(
        m.screen()[0]
            .spans
            .iter()
            .any(|sp| sp.content == " 3 Done " && sp.style == tab),
        "Done tab is not the active tab"
    );
    let heading = index_of(&lines, "✓ Done 3");
    let [mae4, mae6, wor2] = ["MAE-4", "MAE-6", "WOR-2"].map(|id| index_of(&lines, id));
    assert!(
        heading < mae4 && mae4 < mae6 && mae6 < wor2,
        "want the most recently done first"
    );
    not_on_screen(&m, "MAE-5");
    not_on_screen(&m, "MAE-1 ");
    assert!(lines[mae6].ends_with("Dec 02"), "{}", lines[mae6]);
    assert!(lines[wor2].ends_with("Nov 18"), "{}", lines[wor2]);
    assert_eq!(lines[1], "/ project  ↑↓ select  e edit  q quit");
    assert_eq!(
        lines[index_of(&lines, "MAE-4 · ")],
        "MAE-4 · ✓ done Dec 08 18:30 · maestro"
    );
    check_widths(&m, 80, 24);

    press(&mut m, &["n"]);
    assert!(!m.form.open(), "n opened a form in the Done view");

    filter_to(&mut m, "maestro");
    index_of(&screen(&m), "✓ Done 2");
    not_on_screen(&m, "WOR-2");

    // A week after MAE-6 was done, it leaves the view.
    *now.lock().unwrap() = fixed_now().checked_add(1.day()).unwrap();
    refresh(&mut m);
    index_of(&screen(&m), "✓ Done 1");
    not_on_screen(&m, "MAE-6");

    // The Tasks view still lists no done task without a launch record.
    press(&mut m, &["1", "esc"]);
    for id in ["MAE-4", "MAE-6", "WOR-2"] {
        not_on_screen(&m, id);
    }
}

// go: internal/tui TestDoneViewEmpty
#[test]
fn test_done_view_empty() {
    let (_dir, s, cfg) = fixture();
    let now = Arc::new(Mutex::new(fixed_now().checked_add(7.days()).unwrap()));
    let m = done_view(&s, &cfg, &now);
    assert_eq!(screen(&m)[2], "No tasks");
    check_widths(&m, 80, 24);
}
