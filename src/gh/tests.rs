//! Port of `internal/gh/gh_test.go`.

use std::fs;

use tempfile::TempDir;

use super::*;
use crate::testkit::{Gh, GhCall};

const OPEN_PR: &str = concat!(
    r#"{"number":12,"state":"OPEN","url":"https://github.com/o/r/pull/12","title":"Fix the login redirect (MAE-1)","#,
    r#""isDraft":false,"baseRefName":"main","headRefName":"dev/mae-1-fix","headRefOid":"0123abcd"}"#
);

const CTX: Deadline = Deadline::NONE;

/// Returns a client of a fake gh, the fake, and a directory with symlinks resolved.
fn new_client() -> (Client, Gh, TempDir, String) {
    let f = Gh::new();
    let dir = tempfile::tempdir().unwrap();
    let real = fs::canonicalize(dir.path())
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let c = Client {
        path: f.path.clone(),
        ..Client::default()
    };
    (c, f, dir, real)
}

fn call(args: &[&str], dir: &str) -> GhCall {
    GhCall {
        args: args.iter().map(|&a| a.to_owned()).collect(),
        dir: dir.to_owned(),
    }
}

// go: internal/gh TestPRForBranchNoPR
#[test]
fn test_pr_for_branch_no_pr() {
    let (c, f, _tmp, dir) = new_client();
    assert_eq!(c.pr_for_branch(CTX, &dir, "dev/mae-1-fix").unwrap(), None);
    let fields = "number,state,url,title,isDraft,baseRefName,headRefName,headRefOid";
    assert_eq!(
        f.calls(),
        [call(
            &["pr", "view", "dev/mae-1-fix", "--json", fields],
            &dir
        )]
    );
}

#[test]
fn detail_and_diff_take_the_url_alone() {
    const URL: &str = "https://github.com/o/r/pull/12";
    let (c, f, _tmp, _) = new_client();
    f.reply(
        "pr-view",
        r#"{"number":12,"state":"OPEN","url":"https://github.com/o/r/pull/12","title":"Fix it","body":"Why.","author":{"login":"dev"},"baseRefName":"main","headRefName":"dev/fix","headRefOid":"0123abcd","additions":3,"deletions":1,"changedFiles":2}"#,
    );
    f.reply("pr-diff", "diff --git a/x b/x\n");
    let want = Detail {
        number: 12,
        state: STATE_OPEN.into(),
        url: URL.into(),
        title: "Fix it".into(),
        body: "Why.".into(),
        is_draft: false,
        author: Author {
            login: "dev".into(),
        },
        base_ref_name: "main".into(),
        head_ref_name: "dev/fix".into(),
        head_ref_oid: "0123abcd".into(),
        additions: 3,
        deletions: 1,
        changed_files: 2,
    };
    assert_eq!(c.detail(CTX, URL).unwrap(), want);
    assert_eq!(c.diff(CTX, URL).unwrap(), "diff --git a/x b/x\n");
    let calls = f.calls();
    assert_eq!(calls[0].args[..4], ["pr", "view", URL, "--json"]);
    assert_eq!(calls[1].args, ["pr", "diff", URL, "--color", "never"]);

    f.fail("pr-diff", 1, "could not find pull request diff: HTTP 406\n");
    assert_eq!(
        c.diff(CTX, URL).unwrap_err().to_string(),
        "gh pr diff: could not find pull request diff: HTTP 406"
    );
    for url in ["", "--web"] {
        assert!(c.detail(CTX, url).is_err() && c.diff(CTX, url).is_err());
    }
    assert_eq!(f.calls().len(), 3, "gh ran without a URL");
}

// go: internal/gh TestPRForBranchOpenAndMerged
#[test]
fn test_pr_for_branch_open_and_merged() {
    let (c, f, _tmp, dir) = new_client();
    f.reply("pr-view", OPEN_PR);
    let pr = c.pr_for_branch(CTX, &dir, "dev/mae-1-fix").unwrap();
    let want = Pr {
        number: 12,
        state: STATE_OPEN.into(),
        url: "https://github.com/o/r/pull/12".into(),
        title: "Fix the login redirect (MAE-1)".into(),
        is_draft: false,
        base_ref_name: "main".into(),
        head_ref_name: "dev/mae-1-fix".into(),
        head_ref_oid: "0123abcd".into(),
    };
    assert_eq!(pr, Some(want));

    f.reply("pr-view", &OPEN_PR.replacen("OPEN", "MERGED", 1));
    let pr = c.pr_for_branch(CTX, &dir, "dev/mae-1-fix").unwrap();
    assert_eq!(pr.unwrap().state, STATE_MERGED);
}

// go: internal/gh TestPRForBranchErrors
#[test]
fn test_pr_for_branch_errors() {
    let (c, f, _tmp, dir) = new_client();
    let err = |branch: &str| c.pr_for_branch(CTX, &dir, branch).unwrap_err().to_string();
    f.fail(
        "pr-view",
        4,
        "To get started with GitHub CLI, please run:  gh auth login\n",
    );
    assert_eq!(
        err("b"),
        "gh pr view: To get started with GitHub CLI, please run:  gh auth login"
    );
    f.reply("pr-view", "not json");
    assert!(err("b").contains("parse output"));
    f.reply("pr-view", "{}");
    assert_eq!(err("b"), "gh pr view: no number or URL in output");
    for branch in ["", "--web"] {
        err(branch);
    }
    assert_eq!(f.calls().len(), 3);
}

// go: internal/gh TestMerge
#[test]
fn test_merge() {
    let (c, f, _tmp, dir) = new_client();
    let url = "https://github.com/o/r/pull/12";
    c.merge(CTX, &dir, url, "0123abcd").unwrap();
    c.merge(CTX, &dir, "https://github.com/o/r/pull/13", "")
        .unwrap();
    assert_eq!(
        f.calls(),
        [
            call(
                &[
                    "pr",
                    "merge",
                    url,
                    "--squash",
                    "--match-head-commit",
                    "0123abcd"
                ],
                &dir
            ),
            call(
                &["pr", "merge", "https://github.com/o/r/pull/13", "--squash"],
                &dir
            ),
        ]
    );

    f.fail(
        "pr-merge",
        1,
        "X Pull request o/r#12 is not mergeable: the head branch is out of date.\n",
    );
    let err = c.merge(CTX, &dir, url, "0123abcd").unwrap_err();
    assert!(err.to_string().contains("not mergeable"), "{err}");
    assert!(c.merge(CTX, &dir, "-x", "").is_err());
}

#[test]
fn browse_opens_the_url_in_the_browser() {
    const URL: &str = "https://github.com/o/r/pull/12";
    let (c, f, _tmp, _) = new_client();
    f.reply("pr-view", "");
    c.browse(CTX, URL).unwrap();
    assert_eq!(f.calls()[0].args, ["pr", "view", URL, "--web"]);

    f.fail("pr-view", 1, "HTTP 502\n");
    assert_eq!(
        c.browse(CTX, URL).unwrap_err().to_string(),
        "gh pr view: HTTP 502"
    );
    assert!(c.browse(CTX, "").is_err() && c.browse(CTX, "-R").is_err());
    assert_eq!(f.calls().len(), 2, "gh ran without a URL");
}

// go: internal/gh TestBin
#[test]
fn test_bin() {
    let (c, f, _tmp, _) = new_client();
    assert_eq!(c.bin().unwrap(), f.path);
}
