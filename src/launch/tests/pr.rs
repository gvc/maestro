//! Port of `internal/launch/pr_test.go`.

use super::*;
use crate::gh;
use crate::store::{Launch, PrPane, RexPane};
use crate::testkit::{Gh, GhCall};

fn open_pr() -> gh::Pr {
    gh::Pr {
        number: 12,
        state: gh::STATE_OPEN.into(),
        url: "https://github.com/o/r/pull/12".into(),
        head_ref_name: "dev/mae-1-task".into(),
        head_ref_oid: "0123abcd".into(),
        ..gh::Pr::default()
    }
}

/// Writes the record of a launched MAE-1 whose worktree is the test repository, and gives the
/// launcher a fake gh.
fn launched(e: &mut Env) -> (Launch, Gh) {
    let f = Gh::new();
    e.launcher.gh = Some(gh::Client {
        path: f.path.clone(),
        ..gh::Client::default()
    });
    let rec = Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        session_id: "s".into(),
        worktree: e.project.repo.clone(),
        branch: "dev/mae-1-task".into(),
        rex: RexPane {
            session: "session:s".into(),
            tab: "window:w".into(),
            pane: "block:agent".into(),
        },
        ..Launch::default()
    };
    e.store.create_launch(&rec).unwrap();
    (rec, f)
}

fn pr_pane(number: i64, pane: &str) -> PrPane {
    PrPane {
        number,
        pane: pane.into(),
    }
}

/// The answer of `rex window ls` for the agent's tab with the given blocks.
fn tab_with(blocks: &[&str]) -> String {
    let blocks: Vec<String> = blocks
        .iter()
        .map(|b| format!(r#"{{"block_id":"{b}"}}"#))
        .collect();
    format!(
        r#"{{"session_id":"session:s","windows":[{{"window_id":"window:w","label":"MAE-1","layers":[{{"blocks":[{}]}}]}}]}}"#,
        blocks.join(",")
    )
}

// go: internal/launch TestPRLooksUpTheBranchInTheWorktree
#[test]
fn test_pr_looks_up_the_branch_in_the_worktree() {
    let mut e = Env::new();
    let (rec, f) = launched(&mut e);
    assert_eq!(e.launcher.pr(CTX, &rec).unwrap(), None);
    f.reply(
        "pr-view",
        r#"{"number":12,"state":"MERGED","url":"https://github.com/o/r/pull/12","headRefName":"dev/mae-1-task"}"#,
    );
    let pr = e.launcher.pr(CTX, &rec).unwrap().unwrap();
    assert_eq!((pr.number, pr.state.as_str()), (12, gh::STATE_MERGED));
    let calls = f.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].dir, rec.worktree);
    assert_eq!(
        calls[0].args[..3],
        strings(&["pr", "view", "dev/mae-1-task"])
    );
}

// go: internal/launch TestOpenPRSplitsBesideTheAgentOnce
#[test]
fn test_open_pr_splits_beside_the_agent_once() {
    let mut e = Env::new();
    let (rec, f) = launched(&mut e);
    let pr = open_pr();

    e.launcher.open_pr(CTX, &rec, &pr).unwrap();
    let want_split = strings(&[
        "split",
        "-s",
        "session:s",
        "-b",
        "block:agent",
        "--split=right",
        "--focus=false",
        "--label=PR #12",
        "-c",
        &rec.worktree,
        "--keep-open",
        "--json",
        "--",
        &f.path,
        "pr",
        "view",
        &pr.url,
        "--comments",
    ]);
    assert_eq!(e.rex.calls(), [want_split]);
    // The pane ran gh pr view in the worktree.
    assert_eq!(
        f.calls(),
        [GhCall {
            args: strings(&["pr", "view", &pr.url, "--comments"]),
            dir: rec.worktree.clone(),
        }]
    );
    let rec = e.store.get_launch("maestro", "MAE-1").unwrap();
    assert_eq!(rec.pr, pr_pane(12, "block:1"));
    assert_eq!(rec.rex.pane, "block:agent");

    // The pane is still in the agent's tab: focus, no second split.
    e.rex.reply(2, &tab_with(&["block:agent", "block:1"]));
    e.launcher.open_pr(CTX, &rec, &pr).unwrap();
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 4, "{calls:?}");
    assert_eq!(calls[1][..2], strings(&["window", "ls"]));
    assert_eq!(calls[2][1], "focus");
    assert_eq!(calls[3][1], "session.select");

    // The user closed the pane: a new split, recorded.
    e.rex.reply(5, &tab_with(&["block:agent"]));
    e.launcher.open_pr(CTX, &rec, &pr).unwrap();
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 6, "{calls:?}");
    assert_eq!(calls[5][0], "split");
    let rec = e.store.get_launch("maestro", "MAE-1").unwrap();
    assert_eq!(rec.pr, pr_pane(12, "block:6"));
}

// go: internal/launch TestOpenPRForANewPRSplitsAgain
#[test]
fn test_open_pr_for_a_new_pr_splits_again() {
    let mut e = Env::new();
    let (mut rec, _f) = launched(&mut e);
    rec.pr = pr_pane(11, "block:old");
    e.launcher.open_pr(CTX, &rec, &open_pr()).unwrap();
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0][0], "split");
}

// go: internal/launch TestOpenPRFailureKeepsRecord
#[test]
fn test_open_pr_failure_keeps_record() {
    let mut e = Env::new();
    let (rec, _f) = launched(&mut e);
    e.rex
        .fail(1, 3, "Error: block target \"block:agent\" not found\n");
    let err = e.launcher.open_pr(CTX, &rec, &open_pr()).unwrap_err();
    assert!(err.to_string().contains("not found"), "{err}");
    let got = e.store.get_launch("maestro", "MAE-1").unwrap();
    assert_eq!(got.pr, PrPane::default());
}

// go: internal/launch TestMergeSendsMethodAndHead
#[test]
fn test_merge_sends_method_and_head() {
    let mut e = Env::new();
    let (rec, f) = launched(&mut e);
    let pr = open_pr();
    e.launcher.merge(CTX, &rec, &pr).unwrap();
    assert_eq!(
        f.calls(),
        [GhCall {
            args: strings(&[
                "pr",
                "merge",
                &pr.url,
                "--squash",
                "--match-head-commit",
                "0123abcd"
            ]),
            dir: rec.worktree,
        }]
    );
}

// go: internal/launch TestPRActionsNeedGH
#[test]
fn test_pr_actions_need_gh() {
    let e = Env::new();
    let rec = Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        rex: RexPane {
            session: "s".into(),
            tab: "w".into(),
            pane: "b".into(),
        },
        ..Launch::default()
    };
    assert!(e.launcher.pr(CTX, &rec).is_err());
    assert!(e.launcher.open_pr(CTX, &rec, &open_pr()).is_err());
    assert!(e.launcher.merge(CTX, &rec, &open_pr()).is_err());
    assert!(e.rex.calls().is_empty(), "rex ran");
}
