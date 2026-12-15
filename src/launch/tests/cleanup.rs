//! Port of `internal/launch/cleanup_test.go`.

use std::fs;
use std::path::Path;

use super::*;
use crate::gh;
use crate::store::{AgentState, Cleanup, Launch};
use crate::testkit::Gh;

/// Launches MAE-1 for real (rex calls 1 and 2), commits one change on its branch, gives it an
/// agent state and marks it done. Returns the record, the fake gh and the branch's last commit.
/// The launcher gets the fake gh after the launch, so the fake logs only the cleanup's calls.
fn done_task(e: &mut Env) -> (Launch, Gh, String) {
    let task = e.task("Fix the login redirect", "", Status::Todo);
    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    let f = Gh::new();
    e.launcher.gh = Some(gh::Client {
        path: f.path.clone(),
        ..gh::Client::default()
    });
    commit(&rec.worktree, "fix.txt", "fixed\n");
    e.store
        .set_agent(&task.id, AgentState::Ready, "Stop", &rec.session_id, false)
        .unwrap();
    e.store.set_status(&task.id, Status::Done).unwrap();
    let head = git(&rec.worktree, &["rev-parse", "HEAD"]);
    (rec, f, head)
}

fn merged_pr(branch: &str, head: &str) -> String {
    format!(
        r#"{{"number":12,"state":"MERGED","url":"https://github.com/o/r/pull/12","headRefName":"{branch}","headRefOid":"{head}"}}"#
    )
}

fn exists(path: impl AsRef<Path>) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn has_branch(repo: &str, branch: &str) -> bool {
    !git(repo, &["branch", "--list", branch]).is_empty()
}

fn has_worktree(repo: &str, path: &str) -> bool {
    let list = git(repo, &["worktree", "list", "--porcelain"]) + "\n";
    list.contains(&format!("worktree {path}\n"))
}

fn record_exists(e: &Env) -> bool {
    exists(e.store.launch_path("maestro", "MAE-1"))
}

fn agent_file_exists(e: &Env) -> bool {
    exists(e.store.agent_path("maestro", "MAE-1"))
}

fn cleanup(e: &Env) -> crate::error::Result<()> {
    e.launcher.cleanup(CTX, &e.project, "MAE-1")
}

fn set_progress(e: &Env, c: Cleanup) {
    e.store
        .update_launch("maestro", "MAE-1", |r| {
            r.cleanup = c;
            Ok(())
        })
        .unwrap();
}

// go: internal/launch TestCleanupAfterMergeRemovesEverything
#[test]
fn test_cleanup_after_merge_removes_everything() {
    let mut e = Env::new();
    let (rec, f, head) = done_task(&mut e);
    f.reply("pr-view", &merged_pr(&rec.branch, &head));

    cleanup(&e).unwrap();
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert_eq!(
        calls[2],
        strings(&["window", "close", "-s", "session:2", "window:2"])
    );
    let repo = &e.project.repo;
    assert!(!exists(&rec.worktree) && !has_worktree(repo, &rec.worktree));
    assert!(!has_branch(repo, &rec.branch));
    assert!(!agent_file_exists(&e) && !record_exists(&e));
    let gh_calls = f.calls();
    assert_eq!(gh_calls.len(), 1, "{gh_calls:?}");
    assert_eq!(gh_calls[0].dir, *repo);
    assert_eq!(gh_calls[0].args[..3], strings(&["pr", "view", &rec.branch]));
    assert_eq!(e.status("MAE-1"), Status::Done);
}

// go: internal/launch TestCleanupKeepsADirtyWorktree
#[test]
fn test_cleanup_keeps_a_dirty_worktree() {
    let mut e = Env::new();
    let (rec, f, _) = done_task(&mut e);
    let readme = Path::new(&rec.worktree).join("README.md");
    let notes = Path::new(&rec.worktree).join("notes.txt");
    fs::write(&readme, "changed\n").unwrap();
    fs::write(&notes, "draft\n").unwrap();

    cleanup(&e).unwrap();
    let got = e.store.get_launch("maestro", "MAE-1").unwrap();
    assert_eq!(
        got.cleanup,
        Cleanup {
            tab_closed: true,
            worktree_removed: false,
            kept: "uncommitted changes in 2 files".into(),
        }
    );
    assert!(exists(&readme) && has_branch(&e.project.repo, &rec.branch));
    assert!(!agent_file_exists(&e), "the agent file outlived its tab");
    assert_eq!(e.rex.calls().len(), 3);
    assert!(f.calls().is_empty(), "gh ran before the worktree went");

    // The user commits the README and drops the notes: the next try finishes without closing
    // the tab again.
    commit(&rec.worktree, "README.md", "changed\n");
    fs::remove_file(&notes).unwrap();
    cleanup(&e).unwrap();
    assert_eq!(e.rex.calls().len(), 3, "want no second close");
    assert!(!exists(&rec.worktree) && !record_exists(&e));
    assert!(
        has_branch(&e.project.repo, &rec.branch),
        "branch without a merged PR deleted"
    );
}

/// The pull request was closed, not merged: the worktree goes with its changes, and the branch
/// keeps the commits.
#[test]
fn test_discard_removes_a_dirty_worktree() {
    let mut e = Env::new();
    let (rec, f, head) = done_task(&mut e);
    let closed = merged_pr(&rec.branch, &head).replacen("MERGED", "CLOSED", 1);
    f.reply("pr-view", &closed);
    let repo = &e.project.repo;
    fs::write(Path::new(&rec.worktree).join("README.md"), "changed\n").unwrap();
    fs::write(Path::new(&rec.worktree).join("notes.txt"), "draft\n").unwrap();
    cleanup(&e).unwrap();
    assert!(exists(&rec.worktree) && record_exists(&e));

    e.launcher.discard(CTX, &e.project, "MAE-1").unwrap();
    assert!(!exists(&rec.worktree) && !has_worktree(repo, &rec.worktree));
    assert!(!record_exists(&e));
    assert_eq!(e.rex.calls().len(), 3, "want no second close");
    assert_eq!(git(repo, &["rev-parse", &rec.branch]), head);
}

#[test]
fn test_discard_refusals() {
    // Not done.
    let mut e = Env::new();
    let (rec, _f, _) = done_task(&mut e);
    e.store.set_status("MAE-1", Status::InProgress).unwrap();
    let err = e.launcher.discard(CTX, &e.project, "MAE-1").unwrap_err();
    assert_eq!(
        err.to_string(),
        "MAE-1 is in-progress: only done tasks are cleaned up"
    );
    assert!(exists(&rec.worktree));

    // Not a worktree: the folder is not maestro's to delete.
    let e = Env::new();
    e.task("Task", "", Status::Done);
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("plain");
    fs::create_dir(&dir).unwrap();
    let rec = Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        worktree: dir.to_str().unwrap().into(),
        branch: "b".into(),
        ..Launch::default()
    };
    e.store.create_launch(&rec).unwrap();
    let err = e.launcher.discard(CTX, &e.project, "MAE-1").unwrap_err();
    assert!(err.to_string().contains("is not a worktree of"), "{err}");
    assert!(exists(&dir) && record_exists(&e));
}

// go: internal/launch TestCleanupIgnoresIgnoredFiles
#[test]
fn test_cleanup_ignores_ignored_files() {
    let mut e = Env::new();
    commit(&e.project.repo, ".gitignore", "build/\n");
    let (rec, _f, _) = done_task(&mut e);
    let build = Path::new(&rec.worktree).join("build");
    fs::create_dir_all(&build).unwrap();
    fs::write(build.join("out"), "x").unwrap();
    cleanup(&e).unwrap();
    assert!(!exists(&rec.worktree) && !record_exists(&e));
}

// go: internal/launch TestCleanupResumesFromTheRecord
#[test]
fn test_cleanup_resumes_from_the_record() {
    // Interrupted after the tab step.
    let mut e = Env::new();
    let (rec, _f, _) = done_task(&mut e);
    let tab_closed = Cleanup {
        tab_closed: true,
        ..Cleanup::default()
    };
    set_progress(&e, tab_closed.clone());
    cleanup(&e).unwrap();
    assert_eq!(e.rex.calls().len(), 2, "want only the launch");
    assert!(!exists(&rec.worktree) && !record_exists(&e));

    // Interrupted after the worktree step.
    let mut e = Env::new();
    let (rec, f, head) = done_task(&mut e);
    git(&e.project.repo, &["worktree", "remove", &rec.worktree]);
    set_progress(
        &e,
        Cleanup {
            worktree_removed: true,
            ..tab_closed
        },
    );
    f.reply("pr-view", &merged_pr(&rec.branch, &head));
    cleanup(&e).unwrap();
    assert_eq!(e.rex.calls().len(), 2, "want only the launch");
    assert!(!has_branch(&e.project.repo, &rec.branch) && !record_exists(&e));
}

// go: internal/launch TestCleanupKeepsTheBranchUnlessItsPRMergedIt
#[test]
fn test_cleanup_keeps_the_branch_unless_its_pr_merged_it() {
    type Setup = fn(&mut Env, &Launch, &Gh, &str);
    let cases: [(&str, Setup); 6] = [
        ("no PR", |_, _, _, _| {}),
        ("open PR", |_, rec, f, head| {
            f.reply(
                "pr-view",
                &merged_pr(&rec.branch, head).replacen("MERGED", "OPEN", 1),
            );
        }),
        ("gh fails", |_, _, f, _| {
            f.fail(
                "pr-view",
                4,
                "To get started with GitHub CLI, please run:  gh auth login\n",
            );
        }),
        ("commit after the merge", |_, rec, f, head| {
            f.reply("pr-view", &merged_pr(&rec.branch, head));
            commit(&rec.worktree, "later.txt", "not in the PR\n");
        }),
        ("head unknown here", |_, rec, f, _| {
            f.reply("pr-view", &merged_pr(&rec.branch, &"ab".repeat(20)));
        }),
        ("no gh", |e, rec, f, head| {
            f.reply("pr-view", &merged_pr(&rec.branch, head));
            e.launcher.gh = None;
        }),
    ];
    for (name, setup) in cases {
        let mut e = Env::new();
        let (rec, f, head) = done_task(&mut e);
        setup(&mut e, &rec, &f, &head);
        cleanup(&e).unwrap();
        assert!(
            has_branch(&e.project.repo, &rec.branch),
            "{name}: branch deleted"
        );
        assert!(!exists(&rec.worktree) && !record_exists(&e), "{name}");
    }
}

// go: internal/launch TestCleanupOfAWorktreeFolderAlreadyGone
#[test]
fn test_cleanup_of_a_worktree_folder_already_gone() {
    let mut e = Env::new();
    let (rec, _f, _) = done_task(&mut e);
    fs::remove_dir_all(&rec.worktree).unwrap();
    cleanup(&e).unwrap();
    assert!(!has_worktree(&e.project.repo, &rec.worktree) && !record_exists(&e));
}

// go: internal/launch TestCleanupRefusals
#[test]
fn test_cleanup_refusals() {
    // Not done.
    let mut e = Env::new();
    let (rec, _f, _) = done_task(&mut e);
    e.store.set_status("MAE-1", Status::InProgress).unwrap();
    let err = cleanup(&e).unwrap_err();
    assert_eq!(
        err.to_string(),
        "MAE-1 is in-progress: only done tasks are cleaned up"
    );
    assert_eq!(e.rex.calls().len(), 2);
    assert!(exists(&rec.worktree));

    // Rex fails.
    let mut e = Env::new();
    let (rec, _f, _) = done_task(&mut e);
    e.rex.fail(3, 1, "Error: server not running\n");
    let err = cleanup(&e).unwrap_err();
    assert!(err.to_string().contains("server not running"), "{err}");
    let got = e.store.get_launch("maestro", "MAE-1").unwrap();
    assert_eq!(got.cleanup, Cleanup::default());
    assert!(exists(&rec.worktree));

    // Not a worktree.
    let e = Env::new();
    e.task("Task", "", Status::Done);
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("plain");
    fs::create_dir(&dir).unwrap();
    let rec = Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        worktree: dir.to_str().unwrap().into(),
        branch: "b".into(),
        ..Launch::default()
    };
    e.store.create_launch(&rec).unwrap();
    let err = cleanup(&e).unwrap_err();
    assert!(err.to_string().contains("is not a worktree of"), "{err}");
    assert!(exists(&dir) && record_exists(&e));
    assert!(
        e.rex.calls().is_empty(),
        "rex ran for a record without a tab"
    );
}
