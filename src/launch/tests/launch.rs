//! Port of `internal/launch/launch_test.go`.

use std::fs;
use std::path::{Path, PathBuf};

use super::*;
use crate::claude;
use crate::error::ErrorKind;
use crate::gh;
use crate::launch::git::{branch_key, same_path};
use crate::launch::name::MAX_TAB_TITLE;
use crate::launch::{branch_name, tab_label};
use crate::plugin::Plugins;
use crate::store::{self, Launch, RexPane};
use crate::testkit::Gh;

/// Reports whether `s` is a version 4 UUID in lower case.
fn is_uuid_v4(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && s.bytes()
            .all(|b| b == b'-' || b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && parts[2].starts_with('4')
        && parts[3].starts_with(['8', '9', 'a', 'b'])
}

/// Returns the branches that the git config of `repo` records for task `id`, oldest first,
/// joined with spaces.
fn recorded_branches(repo: &str, id: &str) -> String {
    let out = git(repo, &["config", "--get-all", &branch_key(id)]);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rex_pane(session: &str, tab: &str, pane: &str) -> RexPane {
    RexPane {
        session: session.into(),
        tab: tab.into(),
        pane: pane.into(),
    }
}

fn with_gh(e: &mut Env) -> Gh {
    let f = Gh::new();
    e.launcher.gh = Some(gh::Client {
        path: f.path.clone(),
        ..gh::Client::default()
    });
    f
}

/// Makes the project repository a clone of a new repository, its origin, and returns the path
/// of origin with the directory that holds both.
fn clone_origin(e: &mut Env) -> (TempDir, String) {
    let (tmp, origin) = testkit::git_repo();
    let clone = Path::new(&origin).parent().unwrap().join("clone");
    let clone = clone.to_str().unwrap().to_owned();
    git(&origin, &["clone", "-q", &origin, &clone]);
    e.project.repo = clone;
    (tmp, origin)
}

// go: internal/launch TestLaunchCreatesWorktreeRecordAndAgent
#[test]
fn test_launch_creates_worktree_record_and_agent() {
    let mut e = Env::new();
    e.project.claude_config_dir = "/Users/dev/.claude-work".into();
    let task = e.task(
        "Fix the login redirect",
        "Keep ?next= on redirect.",
        Status::Todo,
    );

    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();

    let wt = e.worktree();
    let branch = "dev/fix-the-login-redirect";
    assert_eq!(git(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]), branch);
    assert_eq!(recorded_branches(&e.project.repo, "MAE-1"), branch);
    assert_eq!(
        git(&wt, &["rev-parse", "HEAD"]),
        git(&e.project.repo, &["rev-parse", "main"])
    );

    // The record on disk, with the pane Rex returned for call 2 (rex new).
    let saved = e.store.get_launch("maestro", "MAE-1").unwrap();
    assert!(is_uuid_v4(&saved.session_id), "{:?}", saved.session_id);
    let want = Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        session_id: saved.session_id.clone(),
        worktree: wt.clone(),
        branch: branch.into(),
        rex: rex_pane("session:2", "window:2", "block:2"),
        launched: Some(fixed_now()),
        ..Launch::default()
    };
    assert_eq!(saved, want);
    assert_eq!(rec, saved);

    // Rex: no session labelled maestro, so a new one, in the worktree.
    let settings = claude::settings(MAESTRO_BIN, &e.home(), "MAE-1").unwrap();
    let text = builtin_prompt(&task, branch, MAESTRO_BIN);
    let home = format!("MAESTRO_HOME={}", e.home());
    let want_new = strings(&[
        "new",
        "-c",
        &wt,
        "--window=MAE-1 Fix the login redirect",
        "--json",
        "maestro",
        "--",
        "env",
        &home,
        "CLAUDE_CONFIG_DIR=/Users/dev/.claude-work",
        &e.claude.path,
        "--session-id",
        &saved.session_id,
        "--settings",
        &settings,
        "--model",
        "opus",
        &text,
    ]);
    assert_eq!(e.rex.calls(), [strings(&["ls", "--json"]), want_new]);

    // What claude saw.
    let runs = e.claude.runs();
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    let want_args = strings(&[
        "--session-id",
        &saved.session_id,
        "--settings",
        &settings,
        "--model",
        "opus",
        &text,
    ]);
    assert_eq!(run.args, want_args);
    assert_eq!(run.dir, wt);
    assert_eq!(run.env["CLAUDE_CONFIG_DIR"], "/Users/dev/.claude-work");
    assert_eq!(run.env["MAESTRO_HOME"], e.home());
    assert_eq!(e.status("MAE-1"), Status::InProgress);
}

// go: internal/launch TestLaunchModelPermissionModeAndNoConfigDir
#[test]
fn test_launch_model_permission_mode_and_no_config_dir() {
    let mut e = Env::new();
    e.project.model = "sonnet".into();
    e.project.permission_mode = "acceptEdits".into();
    let task = e.task("Someday", "", Status::Backlog);
    // A session labelled maestro exists: the tab opens in it.
    e.rex.reply(
        1,
        r#"{"sessions":[{"session_id":"session:home","label":"home"},{"session_id":"session:m","label":"maestro"}]}"#,
    );

    e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    let wt = e.worktree();
    assert_eq!(
        calls[1][..9],
        strings(&[
            "window",
            "new",
            "-s",
            "session:m",
            "-c",
            &wt,
            "--focus=false",
            "--json",
            "MAE-1 Someday",
        ])
    );
    let runs = e.claude.runs();
    assert_eq!(runs.len(), 1);
    let args = &runs[0].args;
    assert_eq!(args.len(), 9, "{args:?}");
    assert_eq!(
        args[4..8],
        strings(&["--model", "sonnet", "--permission-mode", "acceptEdits"])
    );
    assert_eq!(runs[0].env.get("CLAUDE_CONFIG_DIR"), None);
    let rec = e.store.get_launch("maestro", "MAE-1").unwrap();
    assert_eq!(rec.rex, rex_pane("session:m", "window:2", "block:2"));
    assert_eq!(e.status("MAE-1"), Status::InProgress);
}

// go: internal/launch TestNoPermissionFlagByDefault
#[test]
fn test_no_permission_flag_by_default() {
    let e = Env::new();
    let task = e.task("Task", "", Status::Todo);
    e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    for a in &e.claude.runs()[0].args {
        assert!(
            !a.starts_with("--permission") && !a.starts_with("--dangerously"),
            "claude got {a:?} with no permission_mode set"
        );
    }
}

// go: internal/launch TestLaunchRefusesLaunchedTask
#[test]
fn test_launch_refuses_launched_task() {
    let e = Env::new();
    let task = e.task("Task", "", Status::Todo);
    e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    // Back to todo by hand: the record still stands for a live agent.
    e.store.set_status(&task.id, Status::Todo).unwrap();
    let err = e.launcher.launch(CTX, &e.project, &task.id).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Launched, "{err}");
    assert_eq!(e.rex.calls().len(), 2);
    assert_eq!(e.claude.runs().len(), 1);
}

// go: internal/launch TestLaunchRefusesOtherStatuses
#[test]
fn test_launch_refuses_other_statuses() {
    let e = Env::new();
    for status in [Status::InProgress, Status::Done] {
        let task = e.task("Task", "", status);
        let err = e.launcher.launch(CTX, &e.project, &task.id).unwrap_err();
        assert!(err.to_string().contains("only todo and backlog"), "{err}");
    }
    assert!(e.rex.calls().is_empty());
    let claude_dir = PathBuf::from(&e.project.repo).join(".claude");
    assert!(!claude_dir.exists(), "a refused launch touched the repo");
}

// go: internal/launch TestRexFailureRemovesRecordAndRetryReusesWorktree
#[test]
fn test_rex_failure_removes_record_and_retry_reuses_worktree() {
    let e = Env::new();
    let task = e.task("Task", "", Status::Todo);
    e.rex.fail(2, 1, "Error: server not running\n");

    let err = e.launcher.launch(CTX, &e.project, &task.id).unwrap_err();
    assert!(err.to_string().contains("server not running"), "{err}");
    let gone = e.store.get_launch("maestro", &task.id).unwrap_err();
    assert_eq!(gone.kind(), ErrorKind::NotExist, "{gone}");
    assert_eq!(e.status(&task.id), Status::Todo);
    let wt = e.worktree();
    assert!(Path::new(&wt).exists(), "worktree removed");

    // Retry: the worktree is reused, Rex answers.
    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    assert_eq!((rec.worktree, rec.branch), (wt, "dev/task".to_owned()));
    assert_eq!(recorded_branches(&e.project.repo, "MAE-1"), "dev/task");
    assert_eq!(e.claude.runs().len(), 1);
}

// go: internal/launch TestLaunchChecksOutTheRecordedBranch
#[test]
fn test_launch_checks_out_the_recorded_branch() {
    let e = Env::new();
    // The title changed since the branch was made: the record wins.
    let task = e.task("Task renamed", "", Status::Todo);
    let repo = &e.project.repo;
    git(repo, &["branch", "dev/task"]);
    git(
        repo,
        &["config", "--add", "maestro.MAE-1.branch", "dev/task"],
    );
    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    assert_eq!(
        git(&rec.worktree, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "dev/task"
    );
    assert_eq!(rec.branch, "dev/task");
    assert_eq!(recorded_branches(repo, "MAE-1"), "dev/task");
}

// go: internal/launch TestLaunchSkipsTakenBranchNames
#[test]
fn test_launch_skips_taken_branch_names() {
    let mut e = Env::new();
    let f = with_gh(&mut e);
    let task = e.task("Task", "", Status::Todo);
    let repo = &e.project.repo;
    let head = git(repo, &["rev-parse", "HEAD"]);

    // dev/task: recorded for another task, whose branch is gone.
    git(
        repo,
        &["config", "--add", "maestro.MAE-9.branch", "dev/task"],
    );
    // dev/task-2: a local branch that no task recorded.
    git(repo, &["branch", "dev/task-2"]);
    // dev/task-3: a branch on the remote only.
    git(
        repo,
        &["update-ref", "refs/remotes/origin/dev/task-3", &head],
    );
    // dev/task-4: a folder of local branches.
    git(repo, &["branch", "dev/task-4/old"]);
    // dev/task-5: gh finds a merged pull request for it (call 1).
    f.reply(
        "1",
        r#"{"number":3,"state":"MERGED","url":"https://github.com/o/r/pull/3","headRefName":"dev/task-5"}"#,
    );

    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    assert_eq!(rec.branch, "dev/task-6");
    assert_eq!(
        git(&rec.worktree, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "dev/task-6"
    );
    assert_eq!(recorded_branches(repo, "MAE-1"), "dev/task-6");
    assert_eq!(recorded_branches(repo, "MAE-9"), "dev/task");
    assert_eq!(git(repo, &["rev-parse", "dev/task-2"]), head);
    // gh ran only for the names that git left free, in the repository.
    let calls = f.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0].args[2], "dev/task-5");
    assert_eq!(calls[1].args[2], "dev/task-6");
    let top = git(repo, &["rev-parse", "--show-toplevel"]);
    assert!(same_path(&calls[0].dir, &top), "gh ran in {}", calls[0].dir);
}

// go: internal/launch TestLaunchTakesTheNameWhenGHFails
#[test]
fn test_launch_takes_the_name_when_gh_fails() {
    let mut e = Env::new();
    let f = with_gh(&mut e);
    f.fail(
        "pr-view",
        1,
        "To get started with GitHub CLI, please run:  gh auth login\n",
    );
    let task = e.task("Task", "", Status::Todo);
    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    assert_eq!(rec.branch, "dev/task");
}

// go: internal/launch TestRelaunchGetsANewBranchWhenTheRecordedOneIsGone
#[test]
fn test_relaunch_gets_a_new_branch_when_the_recorded_one_is_gone() {
    let e = Env::new();
    let task = e.task("Task", "", Status::Todo);
    let first = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    // As after a cleanup of the merged task: worktree, branch and record gone. The task goes
    // back to todo for more work.
    let repo = &e.project.repo;
    git(repo, &["worktree", "remove", &first.worktree]);
    git(repo, &["branch", "-D", &first.branch]);
    e.store.remove_launch("maestro", &task.id).unwrap();
    e.store.set_status(&task.id, Status::Todo).unwrap();

    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    // dev/task may still have a merged pull request: never reuse it.
    assert_eq!(first.branch, "dev/task");
    assert_eq!(rec.branch, "dev/task-2");
    assert_eq!(recorded_branches(repo, "MAE-1"), "dev/task dev/task-2");
}

// go: internal/launch TestLaunchStartsFromTheFetchedMainOfOrigin
#[test]
fn test_launch_starts_from_the_fetched_main_of_origin() {
    let mut e = Env::new();
    let (_tmp, origin) = clone_origin(&mut e);
    let repo = e.project.repo.clone();
    commit(&origin, "merged.txt", "merged after the clone\n");
    let merged = git(&origin, &["rev-parse", "main"]);
    // The main checkout is behind origin, and on another branch.
    let local_main = git(&repo, &["rev-parse", "main"]);
    git(&repo, &["switch", "-q", "-c", "dev/other"]);
    commit(&repo, "wip.txt", "work in progress\n");
    let task = e.task("Task", "", Status::Todo);

    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    assert_eq!(git(&rec.worktree, &["rev-parse", "HEAD"]), merged);
    let branch = format!("refs/heads/{}", rec.branch);
    assert_eq!(
        git(&repo, &["for-each-ref", "--format=%(upstream)", &branch]),
        ""
    );
    assert_eq!(git(&repo, &["rev-parse", "main"]), local_main);
    assert_eq!(git(&repo, &["branch", "--show-current"]), "dev/other");
}

// go: internal/launch TestLaunchAsksOriginForItsDefaultBranch
#[test]
fn test_launch_asks_origin_for_its_default_branch() {
    let mut e = Env::new();
    let (_tmp, origin) = clone_origin(&mut e);
    let repo = e.project.repo.clone();
    // As for a remote added after the clone: no origin/HEAD, and the fetch does not make it.
    git(&repo, &["remote", "set-head", "origin", "--delete"]);
    git(
        &repo,
        &["config", "remote.origin.followRemoteHEAD", "never"],
    );
    commit(&origin, "merged.txt", "merged after the clone\n");
    let merged = git(&origin, &["rev-parse", "main"]);
    let task = e.task("Task", "", Status::Todo);

    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    assert_eq!(git(&rec.worktree, &["rev-parse", "HEAD"]), merged);
    assert_eq!(
        git(&repo, &["symbolic-ref", "refs/remotes/origin/HEAD"]),
        "refs/remotes/origin/main"
    );
}

// go: internal/launch TestLaunchStopsWhenTheFetchFails
#[test]
fn test_launch_stops_when_the_fetch_fails() {
    let mut e = Env::new();
    let (_tmp, _origin) = clone_origin(&mut e);
    let repo = e.project.repo.clone();
    let gone = tempfile::tempdir().unwrap();
    let url = gone.path().join("gone");
    git(
        &repo,
        &["remote", "set-url", "origin", url.to_str().unwrap()],
    );
    let task = e.task("Task", "", Status::Todo);

    let err = e.launcher.launch(CTX, &e.project, &task.id).unwrap_err();
    assert!(err.to_string().contains("git fetch"), "{err}");
    assert!(!Path::new(&e.worktree()).exists());
    let record = e.store.get_launch("maestro", &task.id).unwrap_err();
    assert_eq!(record.kind(), ErrorKind::NotExist, "{record}");
    assert_eq!(e.status(&task.id), Status::Todo);
    assert!(e.rex.calls().is_empty(), "rex ran");
}

/// Makes `repo` fetch one refspec per branch, as a single-branch clone does, with one for
/// dev/gone, a branch that origin does not have.
fn fetch_a_deleted_branch(repo: &str) {
    git(repo, &["remote", "set-branches", "origin", "dev/gone"]);
    git(repo, &["remote", "set-branches", "--add", "origin", "main"]);
}

#[test]
fn test_launch_gets_past_a_refspec_of_a_deleted_branch() {
    for has_head in [true, false] {
        let mut e = Env::new();
        let (_tmp, origin) = clone_origin(&mut e);
        let repo = e.project.repo.clone();
        fetch_a_deleted_branch(&repo);
        if !has_head {
            git(&repo, &["remote", "set-head", "origin", "--delete"]);
        }
        commit(&origin, "merged.txt", "merged after the clone\n");
        let merged = git(&origin, &["rev-parse", "main"]);
        let task = e.task("Task", "", Status::Todo);

        let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
        let head = git(&rec.worktree, &["rev-parse", "HEAD"]);
        assert_eq!(head, merged, "origin/HEAD: {has_head}");
    }
}

#[test]
fn test_launch_reports_the_first_fetch_error_when_the_retry_fails() {
    let mut e = Env::new();
    let (_tmp, origin) = clone_origin(&mut e);
    let repo = e.project.repo.clone();
    fetch_a_deleted_branch(&repo);
    // origin/HEAD of the clone still names main, so the retry asks for a branch that is gone too.
    git(&origin, &["branch", "-m", "main", "trunk"]);
    let task = e.task("Task", "", Status::Todo);

    let err = e.launcher.launch(CTX, &e.project, &task.id).unwrap_err();
    assert!(err.to_string().contains("refs/heads/dev/gone"), "{err}");
    assert!(!Path::new(&e.worktree()).exists());
}

// go: internal/launch TestLaunchSkipsBranchNamesPushedFromOtherClones
#[test]
fn test_launch_skips_branch_names_pushed_from_other_clones() {
    let mut e = Env::new();
    let (_tmp, origin) = clone_origin(&mut e);
    // Pushed after the clone, so only a fetch shows it.
    git(&origin, &["branch", "dev/task"]);
    let task = e.task("Task", "", Status::Todo);

    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    assert_eq!(rec.branch, "dev/task-2");
}

// go: internal/launch TestLaunchOfTheRecordedBranchDoesNotFetch
#[test]
fn test_launch_of_the_recorded_branch_does_not_fetch() {
    let mut e = Env::new();
    let (_tmp, _origin) = clone_origin(&mut e);
    let repo = e.project.repo.clone();
    git(&repo, &["branch", "dev/task"]);
    git(
        &repo,
        &["config", "--add", "maestro.MAE-1.branch", "dev/task"],
    );
    // A fetch would fail.
    let gone = tempfile::tempdir().unwrap();
    let url = gone.path().join("gone");
    git(
        &repo,
        &["remote", "set-url", "origin", url.to_str().unwrap()],
    );
    let task = e.task("Task", "", Status::Todo);

    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    assert_eq!(rec.branch, "dev/task");
}

// go: internal/launch TestLaunchKeepsBranchOfExistingWorktree
#[test]
fn test_launch_keeps_branch_of_existing_worktree() {
    let e = Env::new();
    let task = e.task("Task", "", Status::Todo);
    let wt = e.worktree();
    git(
        &e.project.repo,
        &["worktree", "add", "-q", "-b", "dev/old-name", &wt],
    );
    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    assert_eq!(rec.branch, "dev/old-name");
    assert_eq!(recorded_branches(&e.project.repo, "MAE-1"), "dev/old-name");
}

// go: internal/launch TestLaunchRefusesPathThatIsNotAWorktree
#[test]
fn test_launch_refuses_path_that_is_not_a_worktree() {
    let e = Env::new();
    let task = e.task("Task", "", Status::Todo);
    fs::create_dir_all(e.worktree()).unwrap();
    let err = e.launcher.launch(CTX, &e.project, &task.id).unwrap_err();
    assert!(err.to_string().contains("is not a worktree"), "{err}");
    assert!(e.rex.calls().is_empty(), "rex ran");
}

// go: internal/launch TestFocus
#[test]
fn test_focus() {
    let e = Env::new();
    let mut rec = Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        rex: rex_pane("session:s", "window:w", "block:b"),
        ..Launch::default()
    };
    e.launcher.focus(CTX, &rec).unwrap();
    assert_eq!(
        e.rex.calls(),
        [
            strings(&["window", "focus", "-s", "session:s", "window:w"]),
            strings(&[
                "do",
                "session.select",
                "--timeout=5s",
                "session_id=session:s",
                "window_id=window:w"
            ]),
        ]
    );

    rec.rex = RexPane::default();
    let err = e.launcher.focus(CTX, &rec).unwrap_err();
    assert!(err.to_string().contains("no Rex tab"), "{err}");
}

// go: internal/launch TestBranchName
#[test]
fn test_branch_name() {
    let long = "x".repeat(50);
    let cut = format!("dev/{}", "x".repeat(40));
    let cases = [
        ("dev", "Launch a task", "dev/launch-a-task"),
        (
            "Guila",
            "Corrigir a navegação do menu",
            "guila/corrigir-a-navegacao-do-menu",
        ),
        (
            "dev",
            "Fix: `go vet` fails on CI!!",
            "dev/fix-go-vet-fails-on-ci",
        ),
        ("", "No user", "no-user"),
        ("dev", "日本語", "dev/task"),
        ("", "", "task"),
        (
            "dev",
            "One two three four five six seven eight nine ten eleven",
            "dev/one-two-three-four-five-six-seven-eight",
        ),
        ("dev", &long, &cut),
    ];
    for (user, title, want) in cases {
        assert_eq!(branch_name(user, title), want, "{user:?} {title:?}");
    }
}

// go: internal/launch TestTabLabel
#[test]
fn test_tab_label() {
    assert_eq!(
        tab_label("MAE-1", "Fix\tthe  login\x1b[2J"),
        "MAE-1 Fix the login [2J"
    );
    let long = tab_label("MAE-2", &"abcd ".repeat(20));
    assert!(long.ends_with('…'), "{long:?}");
    assert_eq!(long.chars().count(), "MAE-2 ".len() + MAX_TAB_TITLE);
    assert_eq!(tab_label("MAE-3", ""), "MAE-3");
}

// go: internal/launch TestGrillPutsTheGrillingRulesAfterThePrompt
#[test]
fn test_grill_puts_the_grilling_rules_after_the_prompt() {
    let e = Env::new();
    let task = e.task(
        "Fix the login redirect",
        "Keep ?next= on redirect.",
        Status::Backlog,
    );
    let plugins = Plugins::builtin();
    let grilling = plugins.get("grilling").unwrap();
    let grill = || e.launcher.launch_with(CTX, &e.project, &task.id, grilling);
    let rec = grill().unwrap();
    let runs = e.claude.runs();
    assert_eq!(runs.len(), 1);
    let task = e.store.get(&task.id).unwrap();
    let got = runs[0].args.last().unwrap();
    let want =
        builtin_prompt(&task, &rec.branch, MAESTRO_BIN) + &grilling.rules(&task.id, MAESTRO_BIN);
    assert_eq!(*got, want);
    assert_eq!(e.status(&task.id), Status::InProgress);
    let err = grill().unwrap_err();
    assert!(err.to_string().contains("only todo and backlog"), "{err}");
}

// go: internal/launch TestLaunchHasNoGrillingRules
#[test]
fn test_launch_has_no_grilling_rules() {
    let e = Env::new();
    let task = e.task("Fix the login redirect", "", Status::Todo);
    e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    let runs = e.claude.runs();
    assert_eq!(runs.len(), 1);
    let text = runs[0].args.last().unwrap();
    assert!(!text.contains("Grilling rules") && !text.contains("Junji rules"));
}

// go: internal/launch TestGrillRules
#[test]
fn test_grill_rules() {
    let plugins = Plugins::builtin();
    let grill_rules = |id: &str, maestro: &str| plugins.get("grilling").unwrap().rules(id, maestro);
    let got = grill_rules("MAE-12", "/opt/maestro tools/maestro");
    assert!(
        got.starts_with("\nGrilling rules: before you build, grill the user"),
        "{got}"
    );
    for want in [
        "Change no file until the user confirms the record",
        "Ask the user only for decisions",
        "not with AskUserQuestion",
        "give your recommended answer",
        r#"word the question so that "yes" accepts it"#,
        "run '/opt/maestro tools/maestro' waiting MAE-12 and end your turn",
        r#"each decision as "question → answer", then the build steps"#,
        "do not create tasks",
        r#"Ask "Build on this?""#,
        "pipe it into '/opt/maestro tools/maestro' comment MAE-12",
    ] {
        assert!(got.contains(want), "lacks {want:?}:\n{got}");
    }
    assert!(got.ends_with('\n') && !got.ends_with("\n\n"), "{got:?}");
    let plain = grill_rules("MAE-1", "/usr/local/bin/maestro");
    assert!(
        plain.contains("run /usr/local/bin/maestro waiting MAE-1 "),
        "{plain}"
    );
}

#[test]
fn junji_rules_come_after_the_prompt() {
    let e = Env::new();
    let task = e.task("Port the store", "Keep the files.", Status::Todo);
    let plugins = Plugins::builtin();
    let junji = plugins.get("junji").unwrap();
    let rec = e
        .launcher
        .launch_with(CTX, &e.project, &task.id, junji)
        .unwrap();
    let runs = e.claude.runs();
    assert_eq!(runs.len(), 1);
    let task = e.store.get(&task.id).unwrap();
    let want =
        builtin_prompt(&task, &rec.branch, MAESTRO_BIN) + &junji.rules(&task.id, MAESTRO_BIN);
    assert_eq!(*runs[0].args.last().unwrap(), want);
    assert_eq!(e.status(&task.id), Status::InProgress);
}

#[test]
fn junji_rules_plan_and_stop_before_the_build() {
    let plugins = Plugins::builtin();
    let got = plugins
        .get("junji")
        .unwrap()
        .rules("MAE-12", "/opt/maestro tools/maestro");
    assert!(
        got.starts_with("\nJunji rules: before you build, plan this task with the junji skill."),
        "{got}"
    );
    for want in [
        "Run the verb begin of the junji skill, then its verb plan",
        "When .koi/run already holds a board or a plan, do not plan over it",
        "Change no file outside .koi/run until the user starts the build",
        "run '/opt/maestro tools/maestro' waiting MAE-12 and end your turn",
        "at most one pull request",
        "into '/opt/maestro tools/maestro' comment MAE-12",
        "Do not run the verbs refine and next yourself",
    ] {
        assert!(got.contains(want), "lacks {want:?}:\n{got}");
    }
    assert!(got.ends_with('\n') && !got.ends_with("\n\n"), "{got:?}");
}

// go: internal/launch TestPrompt
#[test]
fn test_prompt() {
    let data = "---\ntitle: Fix the login redirect\nstatus: todo\nproject: maestro\n---\n\n\
                Keep ?next= on redirect.\n\n## Checklist\n\n- [ ] Reproduce\n\
                - [x] Find the handler\n\n## Comments\n\n### 2026-12-08T10:00:00-03:00\n\n\
                Look at auth/redirect.go.\n";
    let mut task = store::parse("MAE-12", data.as_bytes()).unwrap();
    task.project = "maestro".into();
    let got = builtin_prompt(
        &task,
        "dev/mae-12-fix-the-login-redirect",
        "/opt/maestro tools/maestro",
    );
    let want = r#"Work on task MAE-12 of the project maestro: Fix the login redirect

Keep ?next= on redirect.

Checklist:
1. [ ] Reproduce
2. [x] Find the handler

Comments:

2026-12-08T10:00:00-03:00:
Look at auth/redirect.go.

Work rules:
- Work in this worktree, on the branch dev/mae-12-fix-the-login-redirect.
- Open a pull request only when you are asked for new work, such as a code or docs change. Open at most one pull request for this task.
- For a question, a review or an investigation, answer without a pull request. Write the answer as an HTML page outside this worktree and show it for review.
- To show a page, a document or another artifact for review, use scena when the scena command is available: scena open <file>. Without scena, publish it as a Claude artifact. Markdown files meant to be committed are not for review: commit them.
- When you write a page for scena, use the scena skill with --taste index, its Swiss look, unless the task or the user asks for another taste or look.
- To open a web page, use terminal-browser when the terminal-browser command is available: terminal-browser new-tab <url or file>. Without terminal-browser, use the default browser. With both commands, open the review with scena open --no-browser --json <file>, then open its launcher_url with terminal-browser new-tab.
- Commits and the pull request must not show that maestro tracks this work. Keep the task ID and the maestro commands out of their titles, messages, description and comments: write "Fix the login redirect", not "Fix the login redirect (MAE-12)".
- When you end your turn with a question for the user, run this first, so that maestro shows that you wait for an answer: '/opt/maestro tools/maestro' waiting MAE-12
- When you finish a checklist item, tick it: '/opt/maestro tools/maestro' check MAE-12 <item number>
- When the pull request is open, comment a short summary with its link: '/opt/maestro tools/maestro' comment MAE-12 "<summary and link>"
  (or pipe the text into '/opt/maestro tools/maestro' comment MAE-12)
  The user reads this summary above the diff. Say what changes, why, and what to check first. After a later push, comment what it changes, with the link again.
- After each of these comments, run this: '/opt/maestro tools/maestro' review MAE-12
  It makes the page that the user reads in maestro, with your summary, the description and the diff of the pull request, so that it is ready to open. Run it again when you change the title or the description. Do not open this page or make another one for the pull request.
"#;
    assert_eq!(got, want);

    let bare = store::Task {
        id: "MAE-1".into(),
        project: "maestro".into(),
        title: "Bare".into(),
        ..store::parse("MAE-1", b"---\ntitle: Bare\n---\n").unwrap()
    };
    let bare = builtin_prompt(&bare, "b", "/usr/local/bin/maestro");
    assert!(
        !bare.contains("Checklist:") && !bare.contains("Comments:"),
        "{bare}"
    );
    assert!(
        bare.contains("tick it: /usr/local/bin/maestro check MAE-1"),
        "{bare}"
    );
}

#[test]
fn the_work_rules_go_between_the_branch_and_the_maestro_commands() {
    let task = store::parse("MAE-12", b"---\ntitle: Sort the list\n---\n").unwrap();
    let got = prompt(
        &task,
        "b",
        "/bin/maestro",
        "- Answer in Portuguese.\n- Be brief.",
    );
    let want = "\nWork rules:\n- Work in this worktree, on the branch b.\n\
                - Answer in Portuguese.\n- Be brief.\n\
                - When you end your turn with a question for the user";
    assert!(got.contains(want), "{got}");
    let none = prompt(&task, "b", "/bin/maestro", "");
    let want = "on the branch b.\n- When you end your turn with a question";
    assert!(none.contains(want), "{none}");
    assert!(!none.contains("pull request only when"), "{none}");
    for word in ["check MAE-12", "comment MAE-12", "review MAE-12"] {
        assert!(none.contains(word), "lacks {word:?}:\n{none}");
    }
}

#[test]
fn work_rules_replace_the_ones_before_them() {
    let maestro = "/opt/maestro tools/maestro";
    let rules = |every, own| work_rules(every, own, "MAE-12", maestro).unwrap();
    let builtin = rules(None, None);
    assert!(
        builtin.starts_with("- Open a pull request only when you are asked for new work"),
        "{builtin}"
    );
    assert!(
        builtin.ends_with(r#"not "Fix the login redirect (MAE-12)"."#),
        "{builtin}"
    );
    assert_eq!(builtin.lines().count(), 6, "{builtin}");

    // Those of every project replace the built-in ones, and their {{default}} stands for them.
    assert_eq!(
        rules(Some("- Answer in Portuguese.\n"), None),
        "- Answer in Portuguese."
    );
    assert_eq!(
        rules(Some("\n  \n{{default}}\n- Answer in Portuguese.\n\n"), None),
        format!("{builtin}\n- Answer in Portuguese.")
    );
    // A project's replace those of every project, and its {{default}} stands for them.
    assert_eq!(rules(Some("- A."), Some("- B.")), "- B.");
    assert_eq!(rules(Some("- A."), Some("{{default}}\n- B.")), "- A.\n- B.");
    assert_eq!(
        rules(Some("{{default}}\n- A."), Some("- B.\n{{default}}")),
        format!("- B.\n{builtin}\n- A.")
    );
    // Without rules of every project, a project's {{default}} stands for the built-in ones.
    assert_eq!(
        rules(None, Some("- B.\n{{default}}")),
        format!("- B.\n{builtin}")
    );

    assert_eq!(
        rules(
            None,
            Some("- Run {{maestro}} done {{id}} when the PR is merged.")
        ),
        "- Run '/opt/maestro tools/maestro' done MAE-12 when the PR is merged."
    );
    // Empty rules give no rule. The first line keeps its indent.
    assert_eq!(rules(Some(""), None), "");
    assert_eq!(rules(Some("- A."), Some(" \n\n")), "");
    assert_eq!(rules(Some("\n  Indented.\n"), None), "  Indented.");

    // config.yml checks the placeholders, but another back-end of the projects may not.
    let err = work_rules(None, Some("{{branch}}"), "MAE-12", maestro).unwrap_err();
    assert_eq!(
        err.to_string(),
        "config.yml: work_rules of the project: unknown placeholder {{branch}}: \
         use {{maestro}}, {{id}} or {{default}}"
    );
}

#[test]
fn a_launch_gets_the_work_rules_of_config_yml() {
    let mut e = Env::new();
    let config = Path::new(&e.home()).join(store::CONFIG_FILE);
    fs::write(&config, "work_rules: |\n  - Answer in Portuguese.\n").unwrap();
    e.project.work_rules = Some("{{default}}\n- Run {{maestro}} check {{id}} 1 first.".into());
    let task = e.task("Fix the login redirect", "", Status::Todo);
    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    let runs = e.claude.runs();
    assert_eq!(runs.len(), 1);
    let rules = "- Answer in Portuguese.\n\
                 - Run '/opt/maestro tools/maestro' check MAE-1 1 first.";
    let task = e.store.get(&task.id).unwrap();
    assert_eq!(
        *runs[0].args.last().unwrap(),
        prompt(&task, &rec.branch, MAESTRO_BIN, rules)
    );
}

#[test]
fn a_launch_stops_when_config_yml_cannot_be_read() {
    let e = Env::new();
    let config = Path::new(&e.home()).join(store::CONFIG_FILE);
    fs::write(&config, "work_rules: \"{{cli}}\"\n").unwrap();
    let task = e.task("Fix the login redirect", "", Status::Todo);
    let err = e.launcher.launch(CTX, &e.project, &task.id).unwrap_err();
    assert!(
        err.to_string().contains("unknown placeholder {{cli}}"),
        "{err}"
    );
    assert!(e.claude.runs().is_empty());
    assert!(e.store.get_launch("maestro", &task.id).is_err());
    assert!(!Path::new(&e.worktree()).exists());
    assert_eq!(e.status(&task.id), Status::Todo);
}

#[test]
fn the_prompt_of_an_issue_says_who_reads_and_writes_there() {
    let data = b"---\ntitle: Sort the list\nstatus: todo\n---\n\n## Comments\n\n\
                 ### 2026-12-08T10:00:00-03:00\n\nAsk ana.\n\n\
                 ### 2026-12-08T11:00:00-03:00\n\nBy date.\n";
    let mut task = store::parse("MAE-57", data).unwrap();
    task.comments[1].author = "ana".into();
    let plain = builtin_prompt(&task, "b", "/bin/maestro");
    assert!(
        plain.contains("\n2026-12-08T11:00:00-03:00, by ana:\nBy date.\n"),
        "{plain}"
    );
    assert!(plain.contains("\n2026-12-08T10:00:00-03:00:\nAsk ana.\n"));

    let url = "https://github.com/gvc/maestro/issues/57";
    let mut rules = |in_repo| {
        task.issue = Some(store::IssueRef {
            number: 57,
            url: url.into(),
            mine: true,
            in_repo,
        });
        let got = builtin_prompt(&task, "b", "/bin/maestro");
        got.strip_prefix(&plain)
            .expect("only adds rules")
            .to_owned()
    };
    let readers = "- Your comments on the task are comments on that issue, and other people read \
                   them. Write them for teammates: name neither maestro nor its commands.\n";
    assert_eq!(
        rules(true),
        format!(
            "- This task is the GitHub issue {url}. Put \"Fixes #57\" in the description of the \
             pull request, so that its merge closes the issue.\n{readers}"
        )
    );
    assert_eq!(
        rules(false),
        format!(
            "- This task is the GitHub issue {url}. It is in another repository, so do not name \
             it in commits or in the pull request.\n{readers}"
        )
    );
}
