//! Tests of the review pane.

use std::fs;

use super::*;
use crate::gh;
use crate::store::{Launch, Look, RexPane};
use crate::testkit::{Gh, Tool};

const URL: &str = "https://github.com/o/r/pull/12";
const LAUNCHER_URL: &str = "file:///state/scena/r1.html";
const DETAIL: &str = r#"{"number":12,"state":"OPEN","url":"https://github.com/o/r/pull/12","title":"Fix the login redirect","headRefName":"dev/fix","headRefOid":"0123abcd","baseRefName":"main"}"#;
const DIFF: &str = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+new\n";

fn pr12() -> gh::Pr {
    gh::Pr {
        number: 12,
        state: gh::STATE_OPEN.into(),
        url: URL.into(),
        ..gh::Pr::default()
    }
}

/// The programs a review pane needs, as fakes.
struct Fakes {
    gh: Gh,
    scena: Tool,
    browser: Tool,
}

/// Gives the launcher every fake, a pane in Rex and a launched MAE-1 with a comment on its PR. The
/// agent's pane is gone: a review pane does not need it.
fn launched(e: &mut Env) -> (Launch, Fakes) {
    let f = Fakes {
        gh: Gh::new(),
        scena: Tool::new("scena"),
        browser: Tool::new("terminal-browser"),
    };
    f.gh.reply("pr-view", DETAIL);
    f.gh.reply("pr-diff", DIFF);
    f.scena
        .reply(&format!(r#"{{"launcher_url":"{LAUNCHER_URL}"}}"#));
    e.launcher.gh = Some(gh::Client {
        path: f.gh.path.clone(),
        ..gh::Client::default()
    });
    e.launcher.scena = Some(f.scena.path.clone());
    e.launcher.terminal_browser = Some(f.browser.path.clone());
    e.launcher.rex.caller = "block:maestro".into();

    let task = e.task("Fix the login redirect", "", Status::InProgress);
    e.store
        .add_comment(&task.id, &format!("Keeps ?next= on redirect. {URL}"))
        .unwrap();
    let rec = Launch {
        project: "maestro".into(),
        id: task.id,
        worktree: "/gone".into(),
        branch: "dev/fix".into(),
        rex: RexPane {
            session: "session:s".into(),
            tab: "window:agent".into(),
            pane: "block:agent".into(),
        },
        ..Launch::default()
    };
    e.store.create_launch(&rec).unwrap();
    (rec, f)
}

/// The answer of `rex window ls` for maestro's tab: its own pane, then the given ones, as
/// `(id, label)`.
fn maestro_tab(panes: &[(&str, &str)]) -> String {
    let blocks: Vec<String> = [("block:maestro", "shell")]
        .iter()
        .chain(panes)
        .map(|(id, label)| format!(r#"{{"block_id":"{id}","label":"{label}"}}"#))
        .collect();
    format!(
        r#"{{"session_id":"session:home","windows":[{{"window_id":"window:agent","layers":[{{"blocks":[{{"block_id":"block:x"}}]}}]}},{{"window_id":"window:home","layers":[{{"blocks":[{}]}}]}}]}}"#,
        blocks.join(",")
    )
}

/// The call that splits maestro's pane to run `command`.
fn split(e: &Env, options: &[&str], command: &[&str]) -> Vec<String> {
    let home = e.home();
    let mut args = vec![
        "split",
        "-s",
        "session:home",
        "-b",
        "block:maestro",
        "--split=right",
        "--focus=true",
        "--label=PR #12 · MAE-1",
        "-c",
        &home,
    ];
    args.extend(options);
    args.extend(["--json", "--"]);
    args.extend(command);
    strings(&args)
}

#[test]
fn show_pr_splits_beside_maestro() {
    let mut e = Env::new();
    let (rec, f) = launched(&mut e);
    e.rex.reply(1, &maestro_tab(&[("block:logs", "logs")]));
    e.launcher.show_pr(CTX, &rec, &pr12()).unwrap();

    let calls = e.rex.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(
        calls[0],
        strings(&["window", "ls", "-s", "block:maestro", "--json"])
    );
    assert_eq!(
        calls[1],
        split(&e, &[], &[&f.browser.path, "open", LAUNCHER_URL])
    );
    assert_eq!(f.browser.calls(), [strings(&["open", LAUNCHER_URL])]);

    let path = e.store.review_path("maestro", "MAE-1");
    assert_eq!(
        f.scena.calls(),
        [strings(&[
            "open",
            "--no-browser",
            "--json",
            path.to_str().unwrap()
        ])]
    );
    let page = fs::read_to_string(path).unwrap();
    for part in [
        "Fix the login redirect",
        "Keeps ?next= on redirect. #12",
        "+new",
    ] {
        assert!(page.contains(part), "no {part:?} in {page}");
    }
    // The record of the pane beside the agent stays as it was.
    assert_eq!(e.store.get_launch("maestro", "MAE-1").unwrap(), rec);
}

#[test]
fn show_pr_opens_the_page_that_the_agent_prepared() {
    let mut e = Env::new();
    let (mut rec, f) = launched(&mut e);
    rec.worktree = e.project.repo.clone();
    e.launcher.prepare_review(CTX, &rec).unwrap();
    assert_eq!(f.scena.calls().len(), 1, "scena did not get the page");
    assert!(e.rex.calls().is_empty() && f.browser.calls().is_empty());
    let args: Vec<_> = f.gh.calls().into_iter().map(|c| c.args).collect();
    assert_eq!(args.len(), 3, "{args:?}");
    assert_eq!(args[0][..3], strings(&["pr", "view", "dev/fix"]));

    // The last check of the pull request found what the page shows: gh does not run again.
    let mut pr = e.launcher.pr(CTX, &rec).unwrap().unwrap();
    let home = maestro_tab(&[]);
    e.rex.reply(1, &home);
    e.launcher.show_pr(CTX, &rec, &pr).unwrap();
    assert_eq!(f.gh.calls().len(), 4, "{:?}", f.gh.calls());
    assert_eq!(
        e.rex.calls()[1],
        split(&e, &[], &[&f.browser.path, "open", LAUNCHER_URL])
    );

    // After a push that the agent made no page for, show_pr makes it.
    pr.head_ref_oid = "4567cdef".into();
    f.gh.reply("pr-view", &DETAIL.replace("0123abcd", "4567cdef"));
    f.gh.reply("pr-diff", &DIFF.replace("+new", "+newer"));
    e.rex.reply(3, &home);
    e.launcher.show_pr(CTX, &rec, &pr).unwrap();
    assert_eq!(f.gh.calls().len(), 6, "{:?}", f.gh.calls());
    let page = fs::read_to_string(e.store.review_path("maestro", "MAE-1")).unwrap();
    assert!(page.contains("+newer"), "{page}");
}

#[test]
fn a_switch_of_the_look_makes_the_page_once_more() {
    let mut e = Env::new();
    let (mut rec, f) = launched(&mut e);
    rec.worktree = e.project.repo.clone();
    e.launcher.prepare_review(CTX, &rec).unwrap();
    let pr = e.launcher.pr(CTX, &rec).unwrap().unwrap();
    let calls = f.gh.calls().len();
    let page = || fs::read_to_string(e.store.review_path("maestro", "MAE-1")).unwrap();
    let plain = page();

    let mut n = 1;
    let mut show = || {
        e.rex.reply(n, &maestro_tab(&[]));
        n += 2;
        e.launcher.show_pr(CTX, &rec, &pr).unwrap();
    };
    e.store.set_look(Look::Cyber).unwrap();
    show();
    let cyber = page();
    assert_ne!(cyber, plain);
    assert!(cyber.contains("class=\"gauge\""), "{cyber}");
    assert_eq!(f.gh.calls().len(), calls + 2, "{:?}", f.gh.calls());
    show();
    assert_eq!(
        f.gh.calls().len(),
        calls + 2,
        "a current page was made again"
    );

    // The page that the agent makes has the look too.
    e.store.set_look(Look::Plain).unwrap();
    e.launcher.prepare_review(CTX, &rec).unwrap();
    assert_eq!(page(), plain);
}

#[test]
fn prepare_review_needs_a_pr_but_not_scena() {
    let mut e = Env::new();
    let (mut rec, f) = launched(&mut e);
    rec.worktree = e.project.repo.clone();
    e.launcher.scena = None;
    e.launcher.prepare_review(CTX, &rec).unwrap();
    let page = e.store.review_path("maestro", "MAE-1");
    assert!(page.exists());

    e.store.remove_review("maestro", "MAE-1").unwrap();
    f.gh.fail(
        "pr-view",
        1,
        "no pull requests found for branch \"dev/fix\"\n",
    );
    let err = e.launcher.prepare_review(CTX, &rec).unwrap_err();
    assert_eq!(err.to_string(), "MAE-1: dev/fix has no PR");
    assert!(!page.exists());
}

#[test]
fn show_pr_updates_the_pane_that_shows_it() {
    let mut e = Env::new();
    let (rec, f) = launched(&mut e);
    e.rex
        .reply(1, &maestro_tab(&[("block:pr", "PR #12 · MAE-1")]));
    e.launcher.show_pr(CTX, &rec, &pr12()).unwrap();
    assert_eq!(
        e.rex.calls()[1..],
        [strings(&[
            "block",
            "focus",
            "-s",
            "session:home",
            "block:pr"
        ])]
    );
    assert_eq!(f.scena.calls().len(), 1, "scena did not get the new page");
    assert!(f.browser.calls().is_empty(), "a second browser opened");
}

#[test]
fn show_pr_replaces_the_pane_of_another_pr() {
    let mut e = Env::new();
    let (rec, f) = launched(&mut e);
    let other = maestro_tab(&[("block:pr", "PR #12 · MAE-7"), ("block:logs", "logs")]);
    e.rex.reply(1, &other);
    e.launcher.show_pr(CTX, &rec, &pr12()).unwrap();
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert_eq!(
        calls[1],
        strings(&["block", "close", "-s", "session:home", "block:pr"])
    );
    assert_eq!(calls[2][0], "split");

    // With nothing to show, the old pane stays.
    e.rex.reply(4, &other);
    f.gh.fail("pr-view", 1, "HTTP 502: Bad Gateway\n");
    let err = e.launcher.show_pr(CTX, &rec, &pr12()).unwrap_err();
    assert_eq!(err.to_string(), "gh pr view: HTTP 502: Bad Gateway");
    f.gh.reply("pr-view", DETAIL);
    f.scena.fail("Error: cannot start the review service\n");
    e.rex.reply(5, &other);
    let err = e.launcher.show_pr(CTX, &rec, &pr12()).unwrap_err();
    assert_eq!(
        err.to_string(),
        "scena open: cannot start the review service"
    );
    assert_eq!(e.rex.calls().len(), 5, "{:?}", e.rex.calls());
}

#[test]
fn show_pr_without_a_diff_says_why() {
    let mut e = Env::new();
    let (rec, f) = launched(&mut e);
    e.rex.reply(1, &maestro_tab(&[]));
    f.gh.fail("pr-diff", 1, "could not find pull request diff: HTTP 406\n");
    e.launcher.show_pr(CTX, &rec, &pr12()).unwrap();
    let page = fs::read_to_string(e.store.review_path("maestro", "MAE-1")).unwrap();
    assert!(
        page.contains("No diff: gh pr diff: could not find pull request diff: HTTP 406."),
        "{page}"
    );
}

#[test]
fn show_pr_without_the_tools() {
    // Without scena, terminal-browser opens the page itself, in a new pane each time.
    let mut e = Env::new();
    let (rec, f) = launched(&mut e);
    e.launcher.scena = None;
    let same = maestro_tab(&[("block:pr", "PR #12 · MAE-1")]);
    e.rex.reply(1, &same);
    e.launcher.show_pr(CTX, &rec, &pr12()).unwrap();
    let page = e.store.review_path("maestro", "MAE-1");
    let calls = e.rex.calls();
    assert_eq!(calls[1][..2], strings(&["block", "close"]));
    let open = [f.browser.path.as_str(), "open", page.to_str().unwrap()];
    assert_eq!(calls[2], split(&e, &[], &open));

    // Without terminal-browser, gh prints the pull request.
    let mut e = Env::new();
    let (rec, f) = launched(&mut e);
    e.launcher.terminal_browser = None;
    e.rex.reply(1, &same);
    e.launcher.show_pr(CTX, &rec, &pr12()).unwrap();
    let view = [f.gh.path.as_str(), "pr", "view", URL, "--comments"];
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert_eq!(calls[2], split(&e, &["--keep-open"], &view));
    assert!(f.scena.calls().is_empty(), "scena ran without a browser");
}

#[test]
fn show_pr_outside_rex_opens_beside_the_agent() {
    let mut e = Env::new();
    let (mut rec, _f) = launched(&mut e);
    rec.worktree = e.project.repo.clone();
    e.launcher.rex.caller = String::new();
    e.launcher.show_pr(CTX, &rec, &pr12()).unwrap();
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(
        calls[0][..5],
        strings(&["split", "-s", "session:s", "-b", "block:agent"])
    );

    e.rex
        .fail(2, 3, "Error: block target \"block:agent\" not found\n");
    let err = e.launcher.show_pr(CTX, &rec, &pr12()).unwrap_err();
    assert_eq!(err.to_string(), "its agent is stopped: enter resumes it");
}

#[test]
fn cleanup_closes_the_review_pane() {
    let mut e = Env::new();
    let (_rec, _f) = launched(&mut e);
    e.launcher.gh = None;
    e.store
        .update_launch("maestro", "MAE-1", |r| {
            (r.worktree, r.branch) = (String::new(), "dev/none".into());
            Ok(())
        })
        .unwrap();
    e.store
        .save_review("maestro", "MAE-1", "<p>page</p>")
        .unwrap();
    e.store
        .save_review("maestro", "MAE-7", "<p>page</p>")
        .unwrap();
    e.store.set_status("MAE-1", Status::Done).unwrap();
    // Call 1 closes the agent's tab.
    let panes = [
        ("block:a", "PR #12 · MAE-1"),
        ("block:b", "PR #13 · MAE-11"),
    ];
    e.rex.reply(2, &maestro_tab(&panes));
    e.launcher.cleanup(CTX, &e.project, "MAE-1").unwrap();
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert_eq!(
        calls[2],
        strings(&["block", "close", "-s", "session:home", "block:a"])
    );
    assert!(!e.store.review_path("maestro", "MAE-1").exists());
    assert!(e.store.review_path("maestro", "MAE-7").exists());
}
