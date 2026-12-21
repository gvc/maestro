//! Tests of the tasks of the built-in project, which run in an empty folder with no git. The Go
//! version had no such project, so they port no Go test.

use std::fs;
use std::path::Path;

use super::*;
use crate::claude;
use crate::gh;
use crate::launch::{Check, temp_prompt};
use crate::store::{Launch, RexPane, TEMP_PREFIX, TEMP_PROJECT, temp_dir};
use crate::testkit::Gh;

/// Makes the project of `e` the built-in one, as `config.yml` gives it.
fn temp(e: &mut Env) {
    e.project = Project {
        name: TEMP_PROJECT.into(),
        repo: temp_dir(&e.store.home),
        prefix: TEMP_PREFIX.into(),
        ..Project::default()
    };
}

/// Launches TMP-1 for real: rex calls 1 (ls) and 2 (new), so its agent is pane block:2 in tab
/// window:2 of session session:2.
fn launched(e: &mut Env) -> (Task, Launch) {
    temp(e);
    let task = e.task("How do I list open ports?", "", Status::Todo);
    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    (task, rec)
}

fn with_gh(e: &mut Env) -> Gh {
    let f = Gh::new();
    e.launcher.gh = Some(gh::Client {
        path: f.path.clone(),
        ..gh::Client::default()
    });
    f
}

/// The path of `path` with its links resolved, as `pwd -P` prints it.
fn physical(path: &str) -> String {
    fs::canonicalize(path)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

#[test]
fn a_temp_task_launches_in_an_empty_folder_of_its_own() {
    let mut e = Env::new();
    let (task, rec) = launched(&mut e);

    let folder = format!("{}/tmp/TMP-1", e.home());
    assert_eq!(e.store.temp_folder("TMP-1"), folder);
    assert!(Path::new(&folder).is_dir(), "no folder {folder}");
    assert_eq!(
        fs::read_dir(&folder).unwrap().count(),
        0,
        "the folder is not empty"
    );

    let saved = e.store.get_launch(TEMP_PROJECT, "TMP-1").unwrap();
    let want = Launch {
        project: TEMP_PROJECT.into(),
        id: "TMP-1".into(),
        session_id: saved.session_id.clone(),
        worktree: folder.clone(),
        branch: String::new(),
        rex: RexPane {
            session: "session:2".into(),
            tab: "window:2".into(),
            pane: "block:2".into(),
        },
        launched: Some(fixed_now()),
        ..Launch::default()
    };
    assert_eq!(saved, want);
    assert_eq!(rec, saved);
    assert!(saved.is_temp());
    assert_eq!(e.status("TMP-1"), Status::InProgress);

    // The tab opens in the folder, in the session of the project.
    let settings = claude::settings(MAESTRO_BIN, &e.home(), "TMP-1").unwrap();
    let text = temp_prompt(&task, &folder, MAESTRO_BIN);
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(
        calls[1][..6],
        strings(&[
            "new",
            "-c",
            &folder,
            "--window=TMP-1 How do I list open ports?",
            "--json",
            TEMP_PROJECT,
        ])
    );
    let runs = e.claude.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].dir, physical(&folder));
    assert_eq!(
        runs[0].args,
        strings(&[
            "--session-id",
            &saved.session_id,
            "--settings",
            &settings,
            "--model",
            "opus",
            &text,
        ])
    );

    // The project's repository got no worktree.
    assert!(!Path::new(&e.project.repo).join(".claude").exists());
}

#[test]
fn the_prompt_of_a_temp_task_asks_for_an_answer_in_the_tab() {
    let mut e = Env::new();
    let (task, rec) = launched(&mut e);
    let text = temp_prompt(&task, &rec.worktree, MAESTRO_BIN);
    assert!(
        text.starts_with("Work on task TMP-1 of the project temp: How do I list open ports?\n"),
        "{text}"
    );
    for want in [
        &format!("an empty folder of its own: {}.", rec.worktree),
        "It is not a git repository. Make no commit and open no pull request.",
        "Answer here, in this terminal, as plain text.",
        "maestro deletes the folder when the user marks the task done.",
        "'/opt/maestro tools/maestro' waiting TMP-1",
        "'/opt/maestro tools/maestro' check TMP-1 <item number>",
    ] {
        assert!(text.contains(want), "no {want:?} in:\n{text}");
    }
    for gone in ["branch", "worktree", "comment TMP-1", "review TMP-1"] {
        assert!(!text.contains(gone), "{gone:?} in:\n{text}");
    }
}

#[test]
fn a_failed_tab_keeps_the_folder_for_the_next_launch() {
    let mut e = Env::new();
    temp(&mut e);
    let task = e.task("Convert a CSV", "", Status::Todo);
    e.rex.fail(2, 1, "Error: no server\n");
    assert!(e.launcher.launch(CTX, &e.project, &task.id).is_err());
    assert!(
        e.store.get_launch(TEMP_PROJECT, "TMP-1").is_err(),
        "a record stays"
    );
    let folder = e.store.temp_folder("TMP-1");
    fs::write(Path::new(&folder).join("data.csv"), "a,b\n").unwrap();

    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    assert_eq!(rec.worktree, folder);
    assert_eq!(
        fs::read_to_string(Path::new(&folder).join("data.csv")).unwrap(),
        "a,b\n"
    );
}

#[test]
fn a_stopped_temp_agent_resumes_in_its_folder() {
    let mut e = Env::new();
    let (_, rec) = launched(&mut e);
    fs::write(Path::new(&rec.worktree).join("notes.txt"), "kept\n").unwrap();
    e.rex.close_pane("block:2");
    let c = e.launcher.check(CTX, &rec).unwrap();
    assert_eq!(c, Check::default(), "a folder without git has no changes");

    let resumed = e.launcher.resume(CTX, &e.project, "TMP-1").unwrap();
    assert_eq!(resumed.worktree, rec.worktree);
    let runs = e.claude.runs();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1].dir, physical(&rec.worktree));
    assert_eq!(runs[1].args[..2], strings(&["--resume", &rec.session_id]));
    assert!(Path::new(&rec.worktree).join("notes.txt").exists());
}

#[test]
fn a_temp_task_without_its_folder_does_not_resume() {
    let mut e = Env::new();
    let (_, rec) = launched(&mut e);
    e.rex.close_pane("block:2");
    fs::remove_dir_all(&rec.worktree).unwrap();
    let c = e.launcher.check(CTX, &rec).unwrap();
    assert!(c.worktree_missing && !c.running, "{c:?}");
    let err = e.launcher.resume(CTX, &e.project, "TMP-1").unwrap_err();
    assert_eq!(
        err.to_string(),
        format!("TMP-1: its folder is missing: {}", rec.worktree)
    );
}

#[test]
fn a_temp_task_has_no_pr() {
    let mut e = Env::new();
    let (_, rec) = launched(&mut e);
    let f = with_gh(&mut e);
    assert_eq!(e.launcher.pr(CTX, &rec).unwrap(), None);
    assert!(f.calls().is_empty(), "gh ran: {:?}", f.calls());
}

#[test]
fn cleanup_deletes_the_folder_with_all_it_holds() {
    let mut e = Env::new();
    let (_, rec) = launched(&mut e);
    let f = with_gh(&mut e);
    let folder = Path::new(&rec.worktree);
    fs::create_dir(folder.join("out")).unwrap();
    fs::write(folder.join("out").join("page.html"), "<p>hi</p>\n").unwrap();
    e.store.set_status("TMP-1", Status::Done).unwrap();

    e.launcher.cleanup(CTX, &e.project, "TMP-1").unwrap();
    assert!(!folder.exists(), "the folder stays");
    assert!(
        Path::new(&temp_dir(&e.store.home)).is_dir(),
        "the folder of the folders went"
    );
    assert!(
        e.store.get_launch(TEMP_PROJECT, "TMP-1").is_err(),
        "the record stays"
    );
    assert!(f.calls().is_empty(), "gh ran: {:?}", f.calls());
    let calls = e.rex.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert_eq!(calls[2][..2], strings(&["window", "close"]));
}

#[test]
fn cleanup_deletes_no_folder_but_the_temp_folder_of_the_task() {
    let mut e = Env::new();
    let (_, rec) = launched(&mut e);
    let other = tempfile::tempdir().unwrap();
    let other_path = other.path().to_str().unwrap().to_owned();
    fs::write(other.path().join("keep.txt"), "mine\n").unwrap();
    e.store
        .update_launch(TEMP_PROJECT, "TMP-1", |r| {
            r.worktree = other_path.clone();
            Ok(())
        })
        .unwrap();
    e.store.set_status("TMP-1", Status::Done).unwrap();

    let err = e.launcher.cleanup(CTX, &e.project, "TMP-1").unwrap_err();
    assert!(err.to_string().contains("delete it by hand"), "{err}");
    assert!(other.path().join("keep.txt").exists());
    assert!(Path::new(&rec.worktree).exists());
    assert!(e.store.get_launch(TEMP_PROJECT, "TMP-1").is_ok());
}

#[test]
fn a_cleanup_finds_a_folder_that_is_gone_already() {
    let mut e = Env::new();
    let (_, rec) = launched(&mut e);
    fs::remove_dir_all(&rec.worktree).unwrap();
    e.store.set_status("TMP-1", Status::Done).unwrap();
    e.launcher.cleanup(CTX, &e.project, "TMP-1").unwrap();
    assert!(e.store.get_launch(TEMP_PROJECT, "TMP-1").is_err());
}
