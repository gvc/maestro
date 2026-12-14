//! Ports of `internal/store/move_test.go`.

use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::error::ErrorKind;
use crate::store::{Launch, Status};

fn workbench_project() -> Project {
    Project {
        name: "workbench".into(),
        repo: "/repo2".into(),
        prefix: "WOR".into(),
        ..Project::default()
    }
}

// go: internal/store TestMoveRewritesOnlyTheProjectLine
#[test]
fn test_move_rewrites_only_the_project_line() {
    let (_home, s) = new_test_store();
    let path = put_fixture(&s, "maestro", "MAE-7", "hand-written.md");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let before = read_file(&path);
    // The new ID follows the highest WOR number, as in create.
    s.create(&workbench_project(), "Already here", "", Status::Todo)
        .unwrap();

    let moved = s
        .move_task("maestro", "MAE-7", &workbench_project())
        .unwrap();
    assert!(
        moved.id == "WOR-2"
            && moved.project == "workbench"
            && moved.status == Status::Todo
            && moved.title == "Fix: login redirect loses the query"
            && moved.comments.len() == 2,
        "moved = {moved:?}"
    );
    assert!(!path.exists(), "old file not removed");
    let new_path = s.task_path("workbench", "WOR-2");
    let want = replace_once(&before, "project: maestro\n", "project: workbench\n");
    assert_eq!(read_file(&new_path), want);
    let mode = fs::metadata(&new_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let err = s.get("MAE-7").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound, "get(MAE-7): {err}");
    for entry in fs::read_dir(new_path.parent().unwrap()).unwrap() {
        let name = entry.unwrap().file_name();
        assert!(
            !name.to_string_lossy().contains(".tmp-"),
            "temp file left behind: {name:?}"
        );
    }
}

// go: internal/store TestMoveBacklogTaskToANewProjectFolder
#[test]
fn test_move_backlog_task_to_a_new_project_folder() {
    let (_home, s) = new_test_store();
    s.create(&maestro_project(), "Someday", "", Status::Backlog)
        .unwrap();
    let moved = s
        .move_task("maestro", "MAE-1", &workbench_project())
        .unwrap();
    assert!(
        moved.id == "WOR-1" && moved.status == Status::Backlog,
        "moved = {moved:?}"
    );
    let (tasks, err) = s.list();
    assert!(
        err.is_none() && tasks.len() == 1 && tasks[0].id == "WOR-1",
        "list = {tasks:?}, {err:?}; want WOR-1 alone"
    );
}

// go: internal/store TestMoveRefusals
#[test]
fn test_move_refusals() {
    let (_home, s) = new_test_store();
    for status in [Status::Todo, Status::InProgress, Status::Done] {
        s.create(&maestro_project(), &format!("Task {status}"), "", status)
            .unwrap();
    }
    s.create_launch(&Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        branch: "dev/task".into(),
        ..Launch::default()
    })
    .unwrap();
    let to = |name: &str, prefix: &str| Project {
        name: name.into(),
        prefix: prefix.into(),
        ..Project::default()
    };
    for (name, from, id, to, want) in [
        (
            "launched",
            "maestro",
            "MAE-1",
            workbench_project(),
            "task already launched: MAE-1",
        ),
        (
            "in progress",
            "maestro",
            "MAE-2",
            workbench_project(),
            "MAE-2 is in-progress: only todo and backlog tasks change project",
        ),
        (
            "done",
            "maestro",
            "MAE-3",
            workbench_project(),
            "MAE-3 is done: only todo and backlog tasks change project",
        ),
        (
            "same project",
            "maestro",
            "MAE-1",
            maestro_project(),
            "MAE-1 is already in project maestro",
        ),
        (
            "unknown task",
            "maestro",
            "MAE-9",
            workbench_project(),
            "unknown task MAE-9 in project maestro",
        ),
        (
            "bad ID",
            "maestro",
            "../x",
            workbench_project(),
            "invalid task ID",
        ),
        (
            "bad project",
            "maestro",
            "MAE-1",
            to("../x", "X"),
            "project name",
        ),
        ("bad prefix", "maestro", "MAE-1", to("x", "x"), "prefix"),
    ] {
        match s.move_task(from, id, &to) {
            Err(err) if err.to_string().contains(want) => {}
            got => panic!("{name}: {got:?}; want an error containing {want:?}"),
        }
    }
    let (tasks, err) = s.list();
    assert!(
        err.is_none() && tasks.len() == 3,
        "list = {tasks:?}, {err:?}; want the three tasks unmoved"
    );
    for task in tasks {
        assert_eq!(task.project, "maestro", "{} moved", task.id);
    }
}
