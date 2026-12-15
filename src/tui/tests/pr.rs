//! Ports of `internal/tui/pr_test.go`.

use std::sync::Arc;

use jiff::tz::{Offset, TimeZone};

use super::launch::*;
use super::moves::err_line;
use super::recover::set_agent;
use super::*;
use crate::gh;
use crate::launch::worktree_path;
use crate::store::{Launch, RexPane};
use crate::testkit::{self, GhCall};
use crate::tui::actions::PR_INTERVAL;
use crate::tui::theme::{MIDORI_DARK, Role, pr_look};

fn draft() -> gh::Pr {
    gh::Pr {
        is_draft: true,
        ..pr12()
    }
}

fn in_state(state: &str) -> gh::Pr {
    gh::Pr {
        state: state.into(),
        ..pr12()
    }
}

fn set_pr(f: &Fake, pr: gh::Pr) {
    f.calls().prs.insert("maestro/MAE-2".into(), pr);
}

/// Moves the clock past the PR interval and polls.
pub(super) fn later(p: &mut PrModel) {
    p.advance(PR_INTERVAL);
    p.poll();
}

fn hints(m: &Model) -> String {
    screen(m)[1].clone()
}

// go: internal/tui TestWorkLineShowsThePR
#[test]
fn test_work_line_shows_the_pr() {
    let (_dir, f) = new_pr_fixture();
    let mut p = open_pr(&f);
    assert_eq!(work_line(&p.m), "dev/mae-2-fix · no PR");
    // A merged PR marks the task done at once (see done.rs): its look is checked on its own.
    for (pr, want) in [
        (pr12(), "PR #12 · ○ open · https://github.com/o/r/pull/12"),
        (draft(), "PR #12 · ◌ draft · https://github.com/o/r/pull/12"),
        (
            in_state(gh::STATE_CLOSED),
            "PR #12 · ✕ closed · https://github.com/o/r/pull/12",
        ),
    ] {
        set_pr(&f, pr);
        later(&mut p);
        assert_eq!(work_line(&p.m), want);
    }
    let look = pr_look(&in_state(gh::STATE_MERGED));
    assert_eq!((look.glyph, look.word.as_str()), ("✓", "merged"));
    assert!(
        matches!(look.role, Role::Done),
        "merged is not done-colored"
    );

    f.calls().pr_err =
        Some("gh pr view: To get started with GitHub CLI, please run:  gh auth login".into());
    later(&mut p);
    let line = work_line(&p.m);
    assert!(
        line.starts_with("dev/mae-2-fix · PR check failed: gh pr view: To get started")
            && line.ends_with('…'),
        "{line:?}"
    );
    let lines = p.m.screen();
    assert!(
        lines[lines.len() - 2]
            .spans
            .iter()
            .any(|sp| sp.style.fg == Some(MIDORI_DARK.red)),
        "check error not red"
    );
    assert_eq!(
        err_line(&p.m),
        "",
        "a background check filled the error line"
    );

    p.press("down"); // MAE-1, not launched
    assert_eq!(work_line(&p.m), "Not launched");
    check_widths(&p.m, 80, 24);
}

// go: internal/tui TestPRChecksAreDueOnSightIntervalAndReady
#[test]
fn test_pr_checks_are_due_on_sight_interval_and_ready() {
    let (_dir, s, _) = fixture();
    // Agent times at an offset that is neither local nor a whole hour.
    let zone = TimeZone::fixed(Offset::from_seconds(5 * 3600 + 45 * 60).unwrap());
    let mut s = s;
    s.now = Some(Arc::new(move || fixed_now().with_time_zone(zone.clone())));
    set_agent(&s, "MAE-2", "working");
    let f = Arc::new(Fake::new(&s));
    let mut p = open_pr(&f);
    let checks = || f.calls().pr_checks.len();
    assert_eq!(checks(), 1, "at start");
    for _ in 0..3 {
        p.poll();
    }
    assert_eq!(checks(), 1, "within the interval");
    set_agent(&s, "MAE-2", "ready");
    p.poll();
    p.poll();
    assert_eq!(checks(), 2, "after the agent turned ready");
    later(&mut p);
    assert_eq!(checks(), 3, "after the interval");
}

// go: internal/tui TestPRPaneOpensOncePerPR
#[test]
fn test_pr_pane_opens_once_per_pr() {
    let (_dir, f) = new_pr_fixture();
    set_pr(&f, pr12());
    set_agent(&f.store, "MAE-2", "working");
    let mut p = open_pr(&f);
    assert!(f.calls().opened.is_empty(), "opened while the agent works");

    set_agent(&f.store, "MAE-2", "ready");
    p.poll();
    assert_eq!(f.calls().opened, ["maestro/MAE-2#12"]);
    assert_eq!(
        f.store.get_launch("maestro", "MAE-2").unwrap().pr.number,
        12
    );
    later(&mut p);
    later(&mut p);
    assert_eq!(f.calls().opened.len(), 1, "after more checks");

    // A new PR on the same branch gets its pane.
    let pr13 = gh::Pr {
        number: 13,
        url: "https://github.com/o/r/pull/13".into(),
        ..pr12()
    };
    set_pr(&f, pr13);
    later(&mut p);
    assert_eq!(f.calls().opened, ["maestro/MAE-2#12", "maestro/MAE-2#13"]);
    assert_eq!(err_line(&p.m), "");
}

// go: internal/tui TestPRPaneIsNotRetriedOnItsOwn
#[test]
fn test_pr_pane_is_not_retried_on_its_own() {
    let (_dir, f) = new_pr_fixture();
    set_pr(&f, pr12());
    f.calls().open_err = Some("rex split: block target not found".into());
    set_agent(&f.store, "MAE-2", "ready");
    let mut p = open_pr(&f);
    assert_eq!(
        err_line(&p.m),
        "error: PR pane MAE-2: rex split: block target not found"
    );
    later(&mut p);
    assert_eq!(f.calls().opened.len(), 1, "want one try");
    // p shows the PR beside the list, whatever happened beside the agent.
    p.press("p");
    assert_eq!(f.calls().shown, ["maestro/MAE-2#12"]);
    assert_eq!(f.calls().opened.len(), 1);
    assert_eq!(err_line(&p.m), "");
}

// go: internal/tui TestPKey
#[test]
fn test_p_key() {
    let (_dir, f) = new_pr_fixture();
    let mut p = open_pr(&f);
    p.press("p");
    assert_eq!(err_line(&p.m), "error: MAE-2 has no PR");
    set_pr(&f, pr12());
    later(&mut p);
    p.press("p");
    assert_eq!(f.calls().shown, ["maestro/MAE-2#12"]);
    assert!(f.calls().opened.is_empty() && f.calls().focused.is_empty());
    p.press("down");
    p.press("p");
    assert_eq!(err_line(&p.m), "error: MAE-1 is not launched");
}

#[test]
fn p_shows_that_the_diff_loads() {
    let (_dir, f) = new_pr_fixture();
    set_pr(&f, pr12());
    let mut p = open_pr(&f);
    let cmds = p.m.update(key("p")); // gh has not answered
    assert_eq!(work_line(&p.m), "PR #12 · loading the diff");
    assert!(p.m.update(key("p")).is_empty(), "p ran twice");

    f.calls().show_err = Some("gh pr view: HTTP 502".into());
    run(&mut p.m, cmds, false);
    assert_eq!(f.calls().shown.len(), 1);
    assert_eq!(err_line(&p.m), "error: PR pane MAE-2: gh pr view: HTTP 502");
    assert_eq!(
        work_line(&p.m),
        "PR #12 · ○ open · https://github.com/o/r/pull/12"
    );
    p.press("p");
    assert_eq!(f.calls().shown.len(), 2, "no second try");
}

// go: internal/tui TestHintsWithAPR
#[test]
fn test_hints_with_a_pr() {
    let (_dir, f) = new_pr_fixture();
    set_pr(&f, pr12());
    let mut p = open_pr(&f);
    assert_eq!(
        hints(&p.m),
        "/ project  ↑↓ select  n new  enter focus  p pr  m merge  d done  e edit  q quit"
    );
    set_pr(&f, draft());
    later(&mut p);
    let draft_hints = hints(&p.m);
    assert!(
        !draft_hints.contains("m merge") && draft_hints.contains("p pr"),
        "{draft_hints:?}"
    );
    check_widths(&p.m, 80, 24);
}

// go: internal/tui TestMergeNeedsConfirmation
#[test]
fn test_merge_needs_confirmation() {
    let (_dir, f) = new_pr_fixture();
    set_pr(&f, pr12());
    let mut p = open_pr(&f);

    p.press("m");
    assert_eq!(hints(&p.m), "merge PR #12 with squash? · y merge  n cancel");
    for k in ["n", "esc", "enter", "q"] {
        p.press(k);
        assert!(f.calls().merged.is_empty() && p.m.confirm.is_none(), "{k}");
        if k != "q" {
            p.press("m");
        }
    }
    assert!(
        f.calls().focused.is_empty(),
        "enter on the question focused the tab"
    );

    let checks = f.calls().pr_checks.len();
    set_pr(&f, in_state(gh::STATE_MERGED));
    p.press("m");
    p.press("y");
    assert_eq!(f.calls().merged, ["maestro/MAE-2#12"]);
    assert_eq!(f.calls().pr_checks.len(), checks + 1);
    // The check after the merge finds it merged: done, then cleaned up.
    assert_eq!(f.store.get("MAE-2").unwrap().status, Status::Done);
    assert_eq!(f.calls().cleaned, ["maestro/MAE-2"]);
}

// go: internal/tui TestMergeRefusals
#[test]
fn test_merge_refusals() {
    let (_dir, f) = new_pr_fixture();
    set_pr(&f, draft());
    let mut p = open_pr(&f);
    p.press("m");
    assert_eq!(err_line(&p.m), "error: MAE-2: PR #12 is a draft");
    assert!(p.m.confirm.is_none());

    set_pr(&f, in_state(gh::STATE_CLOSED));
    later(&mut p);
    p.press("m");
    assert_eq!(err_line(&p.m), "error: MAE-2: PR #12 is closed");
    assert!(p.m.confirm.is_none());

    set_pr(&f, pr12());
    f.calls().merge_err = Some("gh pr merge: X Pull request o/r#12 is not mergeable".into());
    later(&mut p);
    p.press("m");
    p.press("y");
    assert_eq!(
        err_line(&p.m),
        "error: merge MAE-2: gh pr merge: X Pull request o/r#12 is not mergeable"
    );

    // While a merge runs, m is refused.
    f.calls().merge_err = None;
    press(&mut p.m, &["m", "y", "m"]); // the merge command never runs
    assert_eq!(err_line(&p.m), "error: MAE-2: PR #12 is merging");
    assert!(!hints(&p.m).contains("m merge"), "{}", hints(&p.m));
}

/// Runs each command of `cmds` once, without the timers, and returns what the messages start.
fn step(p: &mut PrModel, cmds: Vec<Cmd>) -> Vec<Cmd> {
    let mut next = Vec::new();
    for cmd in cmds {
        if let Cmd::Run(work) = cmd {
            next.extend(p.m.update(work()));
        }
    }
    next
}

/// Presses m, then y, and returns the merge, which has not run yet.
fn start_merge(p: &mut PrModel) -> Vec<Cmd> {
    press(&mut p.m, &["m"]);
    p.m.update(key("y"))
}

const MERGING: &str = "MAE-2 · ◐ in progress · maestro · ⠋ merging";

#[test]
fn a_merge_spins_until_a_check_finds_the_pr_merged() {
    let (_dir, f) = new_pr_fixture();
    set_pr(&f, pr12());
    set_agent(&f.store, "MAE-2", "ready");
    let mut p = open_pr(&f);
    assert!(selected_line(&p.m).starts_with("› MAE-2    ✓ ready      Fix"));

    let merge = start_merge(&mut p);
    let row = selected_line(&p.m);
    assert!(row.starts_with("› MAE-2    ⠋ merging    Fix"), "{row:?}");
    assert_eq!(detail(&p.m)[1], MERGING);
    check_widths(&p.m, 80, 24);
    assert!(!p.m.update(Msg::Spin).is_empty(), "no next tick");
    assert!(selected_line(&p.m).contains("⠙ merging"));
    p.m.spin_frame = 0;

    // gh returned, and no check has seen the merged PR yet.
    let load = step(&mut p, merge);
    set_pr(&f, in_state(gh::STATE_MERGED));
    let check = step(&mut p, load);
    assert_eq!(detail(&p.m)[1], MERGING);
    assert_eq!(
        work_line(&p.m),
        "PR #12 · ○ open · https://github.com/o/r/pull/12"
    );
    assert!(!hints(&p.m).contains("m merge"), "{}", hints(&p.m));
    press(&mut p.m, &["m"]);
    assert_eq!(err_line(&p.m), "error: MAE-2: PR #12 is merging");

    let done = step(&mut p, check);
    assert!(p.m.merging.is_empty());
    run(&mut p.m, done, false);
    assert_eq!(f.store.get("MAE-2").unwrap().status, Status::Done);
    assert!(p.m.update(Msg::Spin).is_empty(), "the spinner still turns");
}

/// With a merge queue, gh returns at once and GitHub merges the PR later.
#[test]
fn a_merge_stops_spinning_when_the_pr_stays_open() {
    let (_dir, f) = new_pr_fixture();
    set_pr(&f, pr12());
    let mut p = open_pr(&f);
    p.press("m");
    p.press("y");
    assert_eq!(f.calls().merged, ["maestro/MAE-2#12"]);
    assert!(!selected_line(&p.m).contains("merging"));
    assert!(!p.m.spin_timer, "the spinner timer still runs");
    assert!(hints(&p.m).contains("m merge"), "{}", hints(&p.m));
    let checks = f.calls().pr_checks.len();
    p.poll();
    assert_eq!(f.calls().pr_checks.len(), checks, "checked again at once");
}

#[test]
fn a_failed_merge_stops_spinning() {
    let (_dir, f) = new_pr_fixture();
    set_pr(&f, pr12());
    f.calls().merge_err = Some("gh pr merge: HTTP 502".into());
    let mut p = open_pr(&f);
    let merge = start_merge(&mut p);
    step(&mut p, merge);
    assert_eq!(err_line(&p.m), "error: merge MAE-2: gh pr merge: HTTP 502");
    assert!(!selected_line(&p.m).contains("merging"));
    assert!(p.m.update(Msg::Spin).is_empty(), "the spinner still turns");
}

/// A round of checks can start before y and return after the merge, with the PR still open.
#[test]
fn a_check_older_than_the_merge_does_not_end_it() {
    let (_dir, f) = new_pr_fixture();
    set_pr(&f, pr12());
    let mut p = open_pr(&f);
    p.advance(PR_INTERVAL);
    let load = p.m.update(Msg::Tick);
    let old_check = step(&mut p, load);
    p.advance(std::time::Duration::from_secs(1));

    let merge = start_merge(&mut p);
    let load = step(&mut p, merge);
    step(&mut p, load);
    step(&mut p, old_check);
    assert_eq!(detail(&p.m)[1], MERGING);

    set_pr(&f, in_state(gh::STATE_MERGED));
    p.poll();
    assert!(p.m.merging.is_empty());
    assert_eq!(f.store.get("MAE-2").unwrap().status, Status::Done);
}

#[test]
fn a_task_marked_done_stops_merging() {
    let (_dir, f) = new_pr_fixture();
    set_pr(&f, pr12());
    let mut p = open_pr(&f);
    let merge = start_merge(&mut p);
    f.store.set_status("MAE-2", Status::Done).unwrap();
    p.poll();
    assert!(p.m.merging.is_empty());
    run(&mut p.m, merge, false);
    assert!(p.m.merging.is_empty() && !p.m.spin_timer);
    assert_eq!(err_line(&p.m), "");
}

/// Runs the PR flow with the real launcher, a real worktree, a fake gh and a fake rex: no PR,
/// open PR with its pane once, merge after the question, merged PR, then done and cleaned up.
// go: internal/tui TestPRFlowWithGHAndRex
#[test]
fn test_pr_flow_with_gh_and_rex() {
    let (_dir, s) = new_store();
    let (_repo, repo) = testkit::git_repo();
    let project = Project {
        repo: repo.clone(),
        ..maestro()
    };
    create(&s, &project, "Fix the login redirect", Status::InProgress);
    let wt = worktree_path(&repo, "MAE-1");
    testkit::git(
        &repo,
        &["worktree", "add", "-q", "-b", "dev/mae-1-fix", &wt],
    );
    let head = testkit::git(&wt, &["rev-parse", "HEAD"]);
    s.create_launch(&Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        worktree: wt.clone(),
        branch: "dev/mae-1-fix".into(),
        rex: RexPane {
            session: "session:s".into(),
            tab: "window:w".into(),
            pane: "block:agent".into(),
        },
        ..Launch::default()
    })
    .unwrap();
    set_agent(&s, "MAE-1", "ready");
    let (rex, claude, fake_gh) = (
        testkit::Rex::new(),
        testkit::Claude::new(),
        testkit::Gh::new(),
    );
    rex.add_pane("session:s", "window:w", "block:agent"); // the agent runs
    let l = real_launcher(&s, &rex, &claude, &fake_gh);
    let cfg = Config {
        projects: vec![project],
    };
    let mut m = start_pr(Model::new(s.clone(), cfg, "", Some(Arc::new(l))));

    let view = [
        "pr",
        "view",
        "dev/mae-1-fix",
        "--json",
        "number,state,url,title,isDraft,baseRefName,headRefName,headRefOid",
    ];
    let call = |args: &[&str], dir: &str| GhCall {
        args: args.iter().map(|a| a.to_string()).collect(),
        dir: dir.into(),
    };
    assert_eq!(fake_gh.calls(), [call(&view, &wt)]);
    assert_eq!(work_line(&m.m), "dev/mae-1-fix · no PR");
    assert!(actions(rex.calls()).is_empty(), "rex calls without a PR");

    const URL: &str = "https://github.com/o/r/pull/7";
    let pr_json = |state: &str| {
        format!(
            "{{\"number\":7,\"state\":\"{state}\",\"url\":\"{URL}\",\"headRefName\":\"dev/mae-1-fix\",\"headRefOid\":\"{head}\"}}"
        )
    };
    fake_gh.reply("pr-view", &pr_json("OPEN"));
    later(&mut m);
    assert_eq!(work_line(&m.m), format!("PR #7 · ○ open · {URL}"));
    let split = [
        "split",
        "-s",
        "session:s",
        "-b",
        "block:agent",
        "--split=right",
        "--focus=false",
        "--label=PR #7",
        "-c",
        &wt,
        "--keep-open",
        "--json",
        "--",
        &fake_gh.path,
        "pr",
        "view",
        URL,
        "--comments",
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(actions(rex.calls()), [split]);
    later(&mut m);
    assert_eq!(actions(rex.calls()).len(), 1, "rex ran again");

    let before = fake_gh.calls().len();
    m.press("m");
    assert_eq!(fake_gh.calls().len(), before, "m alone ran gh");
    fake_gh.reply("pr-view", &pr_json("MERGED"));
    m.press("y");
    let calls = fake_gh.calls().split_off(before);
    let merge = ["pr", "merge", URL, "--squash", "--match-head-commit", &head];
    // The check finds the PR merged: the task is done and cleaned up. The cleanup asks gh again,
    // in the repository, before deleting the branch.
    assert_eq!(
        calls.len(),
        3,
        "want merge, a check, a cleanup check: {calls:?}"
    );
    assert_eq!(calls[0], call(&merge, &wt));
    assert_eq!((calls[1].args[1].as_str(), &calls[1].dir), ("view", &wt));
    assert_eq!((calls[2].args[1].as_str(), &calls[2].dir), ("view", &repo));
    assert_eq!(s.get("MAE-1").unwrap().status, Status::Done);
    let rex_calls = actions(rex.calls());
    assert_eq!(rex_calls.len(), 2, "want the split then the tab closed");
    assert_eq!(
        rex_calls[1],
        ["window", "close", "-s", "session:s", "window:w"]
    );
    assert!(!std::path::Path::new(&wt).exists());
    assert_eq!(
        testkit::git(&repo, &["branch", "--list", "dev/mae-1-fix"]),
        ""
    );
    assert!(!s.launch_path("maestro", "MAE-1").exists());
    assert_eq!(screen(&m.m)[2], "No tasks");
    assert_eq!(err_line(&m.m), "");
}
