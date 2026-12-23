//! What only the Todoist back-end does.

use std::fs;

use serde_json::json;

use super::*;
use crate::error::ErrorKind;
use crate::store::backend::TaskEdit;
use crate::store::{Status, TODOIST_DIR, Task};
use crate::testkit::todoist::TOKEN;

/// Reads the tasks of the project `maestro` into the cache, as the TUI does every 30 seconds.
fn read(s: &Store) -> Result<()> {
    s.read_todoist("maestro")
}

/// Reads, and returns the tasks with their titles.
fn tasks(s: &Store) -> Vec<(String, String)> {
    read(s).unwrap();
    let backend = s.tasks_of("maestro");
    let mut ids = backend.ids("maestro").unwrap();
    ids.sort();
    ids.into_iter()
        .map(|id| {
            let title = s.get(&id).unwrap().title;
            (id, title)
        })
        .collect()
}

fn pairs(want: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = want.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned()));
    owned.collect()
}

fn new_task(s: &Store, title: &str) -> Task {
    s.create(&maestro_project(), title, "", Status::Todo)
        .unwrap()
}

/// Returns a store on another computer, with the same Todoist.
fn other_computer(hub: &Todoist) -> (TempDir, Store) {
    let (home, mut s) = new_test_store();
    s.todoist = hub.client();
    s.open_backends(&Config {
        projects: todoist_projects().into(),
        ..Config::default()
    });
    (home, s)
}

#[test]
fn a_task_of_the_todoist_project_gets_an_id() {
    let (_home, hub, s) = todoist_store();
    let first = hub.add("P1", "First", json!({"description": "Text."}));
    hub.add("P1", "Subtask", json!({"parent_id": first}));
    hub.add("P1", "Of Ana", json!({"responsible_uid": "200"}));
    hub.add("P1", "Assigned to me", json!({"responsible_uid": "100"}));
    hub.add("P2", "Elsewhere", json!({}));
    let done = json!({"checked": true, "completed_at": "2026-12-07T10:00:00Z"});
    hub.add("P1", "Done before", done);
    let want = pairs(&[("MAE-1", "First"), ("MAE-2", "Assigned to me")]);
    assert_eq!(tasks(&s), want);
    assert_eq!(hub.item("First")["description"], "Text.\n\nmaestro: MAE-1");
    assert_eq!(hub.item("Assigned to me")["description"], "maestro: MAE-2");
    for title in ["Subtask", "Of Ana", "Done before"] {
        assert_eq!(hub.item(title)["description"], "", "{title}");
    }

    let task = s.get("MAE-1").unwrap();
    assert_eq!(task.description, "Text.");
    let link = format!("https://app.todoist.com/app/task/{first}");
    assert_eq!((task.link, task.issue), (Some(link), None));

    // Another computer sees the same IDs, and writes nothing.
    let (_home, other) = other_computer(&hub);
    let calls = hub.calls().len();
    assert_eq!(tasks(&other), want);
    let new = &hub.calls()[calls..];
    assert!(!new.iter().any(|c| c.contains("item_update")), "{new:?}");
    // A read without changes is one request.
    let calls = hub.calls().len();
    read(&s).unwrap();
    assert_eq!(hub.calls()[calls..], ["sync"]);
}

#[test]
fn a_status_is_a_section_or_a_completed_task() {
    let (_home, hub, s) = todoist_store();
    hub.add_section("P1", "in progress");
    let ideas = hub.add_section("P1", "Ideas");
    let made = s
        .create(&maestro_project(), "Task", "", Status::Backlog)
        .unwrap();
    assert_eq!(made.status, Status::Backlog);
    assert_eq!(hub.section("Task").as_deref(), Some("Backlog"));
    s.set_status("MAE-1", Status::InProgress).unwrap();
    assert_eq!(hub.section("Task").as_deref(), Some("in progress"));
    s.set_status("MAE-1", Status::Todo).unwrap();
    assert_eq!(hub.section("Task"), None);
    s.set_status("MAE-1", Status::Backlog).unwrap();
    let calls = hub.calls();
    let made = calls.iter().filter(|c| c.contains("section_add")).count();
    assert_eq!(made, 1, "{calls:?}");

    // A section of the user is todo, and the task stays in it.
    let id = hub.item("Task")["id"].as_str().unwrap().to_owned();
    hub.set(&id, json!({"section_id": ideas}));
    read(&s).unwrap();
    assert_eq!(s.get("MAE-1").unwrap().status, Status::Todo);
    s.set_status("MAE-1", Status::Todo).unwrap();
    assert_eq!(hub.section("Task").as_deref(), Some("Ideas"));

    // The user ticks it in the app, then maestro reopens it.
    let done = json!({"checked": true, "completed_at": "2026-12-08T22:00:00Z"});
    hub.set(&id, done);
    read(&s).unwrap();
    let task = s.get("MAE-1").unwrap();
    assert_eq!(
        (task.status, task.done),
        (Status::Done, Some(fixed_now_plus(30 * 60)))
    );
    s.set_status("MAE-1", Status::Done).unwrap();
    assert_eq!(hub.item("Task")["completed_at"], "2026-12-08T22:00:00Z");
    s.set_status("MAE-1", Status::InProgress).unwrap();
    assert_eq!(hub.item("Task")["checked"], false);
    assert_eq!(hub.section("Task").as_deref(), Some("in progress"));
}

#[test]
fn the_line_of_the_id_comes_back() {
    let (_home, hub, s) = todoist_store();
    s.create(&maestro_project(), "Task", "Text.", Status::Todo)
        .unwrap();
    let id = hub.item("Task")["id"].as_str().unwrap().to_owned();
    hub.set(&id, json!({"description": "New text."}));
    assert_eq!(tasks(&s), pairs(&[("MAE-1", "Task")]));
    let want = "New text.\n\nmaestro: MAE-1";
    assert_eq!(hub.item("Task")["description"], want);

    // Text below the line stays, and an edit puts the line last again.
    hub.set(&id, json!({"description": "One.\n\nmaestro: MAE-1\nTwo."}));
    read(&s).unwrap();
    let before = s.get("MAE-1").unwrap();
    assert_eq!(before.description, "One.\n\nTwo.");
    let mut after = before.clone();
    after.description = "Three.".into();
    let backend = s.tasks_of("maestro");
    let edit = |to: &Task| TaskEdit::between(&s.get("MAE-1").unwrap(), to);
    backend.edit("maestro", "MAE-1", &edit(&after)).unwrap();
    let want = "Three.\n\nmaestro: MAE-1";
    assert_eq!(hub.item("Task")["description"], want);

    after.description = "Three.\n\nmaestro: MAE-7".into();
    let err = backend.edit("maestro", "MAE-1", &edit(&after)).unwrap_err();
    assert_eq!(
        err.to_string(),
        "task MAE-1: a line \"maestro: <ID>\" is for maestro: remove it"
    );
}

#[test]
fn the_older_of_two_tasks_with_one_id_keeps_it() {
    let (_home, hub, s) = todoist_store();
    let old = json!({"description": "maestro: MAE-4", "added_at": "2026-12-01T10:00:00Z"});
    hub.add(
        "P1",
        "Copy",
        json!({"description": "Text.\n\nmaestro: MAE-4"}),
    );
    hub.add("P1", "Original", old);
    // Dragged here from the other project.
    hub.add("P1", "Moved", json!({"description": "maestro: WOR-2"}));
    let want = [("MAE-4", "Original"), ("MAE-5", "Copy"), ("MAE-6", "Moved")];
    assert_eq!(tasks(&s), pairs(&want));
    assert_eq!(hub.item("Copy")["description"], "Text.\n\nmaestro: MAE-5");
}

#[test]
fn an_id_is_not_used_again() {
    let (_home, hub, s) = todoist_store();
    put_fixture(&s, "maestro", "MAE-7", "hand-written.md");
    assert_eq!(new_task(&s, "Eight").id, "MAE-8");
    let id = hub.item("Eight")["id"].as_str().unwrap().to_owned();
    hub.set(&id, json!({"is_deleted": true}));
    read(&s).unwrap();
    assert_eq!(s.get("MAE-8").unwrap_err().kind(), ErrorKind::NotFound);
    assert_eq!(new_task(&s, "Nine").id, "MAE-9");

    // On another computer, the numbers of the completed tasks count too, however old they are.
    let old = json!({"description": "maestro: MAE-20", "checked": true,
        "completed_at": "2026-03-02T10:00:00Z"});
    hub.add("P1", "Old", old);
    let (_home, other) = other_computer(&hub);
    assert_eq!(new_task(&other, "Next").id, "MAE-21");
    // A file here has the ID of a task there.
    put_fixture(&s, "maestro", "MAE-21", "hand-written.md");
    read(&s).unwrap();
    assert_eq!(s.get("MAE-22").unwrap().title, "Next");
}

#[test]
fn a_deleted_task_comes_back_when_it_is_reopened() {
    let (_home, hub, s) = todoist_store();
    s.create(&maestro_project(), "Task", "Text.", Status::Backlog)
        .unwrap();
    s.delete_task("maestro", "MAE-1").unwrap();
    let item = hub.item("Task");
    assert_eq!(item["checked"], true);
    assert_eq!(item["description"], "Text.\n\nmaestro: deleted MAE-1");
    assert_eq!(tasks(&s), []);
    let (_home, other) = other_computer(&hub);
    assert_eq!(tasks(&other), []);
    assert_eq!(new_task(&other, "Next").id, "MAE-2");

    let reopened = json!({"checked": false, "completed_at": null});
    hub.set(item["id"].as_str().unwrap(), reopened);
    let want = pairs(&[("MAE-1", "Task"), ("MAE-2", "Next")]);
    assert_eq!(tasks(&s), want);
    assert_eq!(hub.item("Task")["description"], "Text.\n\nmaestro: MAE-1");
    assert_eq!(s.get("MAE-1").unwrap().status, Status::Backlog);
}

#[test]
fn comments_show_who_wrote_them() {
    let (_home, hub, s) = todoist_store();
    new_task(&s, "Task");
    s.add_comment("MAE-1", "From the agent.").unwrap();
    let id = hub.item("Task")["id"].as_str().unwrap().to_owned();
    for (who, text) in [("200", "Use the old API."), ("300", "Old."), ("200", " ")] {
        hub.comment(&id, who, text);
    }
    let want = [
        ("", "From the agent."),
        ("Ana Silva", "Use the old API."),
        ("unknown", "Old."),
    ];
    let comments = |s: &Store, id: &str| -> Vec<(String, String)> {
        let comments = s.get(id).unwrap().comments.into_iter();
        comments.map(|c| (c.author, c.text)).collect()
    };
    read(&s).unwrap();
    assert_eq!(comments(&s, "MAE-1"), pairs(&want));

    // A new computer reads the comments of a done task too.
    s.set_status("MAE-1", Status::Done).unwrap();
    let (_home, other) = other_computer(&hub);
    read(&other).unwrap();
    assert_eq!(comments(&other, "MAE-1"), pairs(&want));

    // So does a project that gets a task from elsewhere.
    let moved = hub.add("P2", "Moved", json!({}));
    hub.comment(&moved, "200", "Kept.");
    s.read_todoist("maestro").unwrap();
    hub.set(&moved, json!({"project_id": "P1"}));
    read(&s).unwrap();
    assert_eq!(comments(&s, "MAE-2"), pairs(&[("Ana Silva", "Kept.")]));
}

#[test]
fn without_todoist_the_last_tasks_stay() {
    let (_home, hub, s) = todoist_store();
    new_task(&s, "Task");
    hub.fail(Some("(6) Could not resolve host: api.todoist.com"));
    let failed = "todoist: curl: (6) Could not resolve host: api.todoist.com";
    assert_eq!(read(&s).unwrap_err().to_string(), failed);
    let err = s.set_status("MAE-1", Status::Done).unwrap_err();
    assert_eq!(err.to_string(), format!("task MAE-1: {failed}"));
    let err = s.create(&maestro_project(), "New", "", Status::Todo);
    assert_eq!(err.unwrap_err().to_string(), failed);

    let (tasks, _) = s.list();
    assert_eq!((tasks.len(), &tasks[0].status), (1, &Status::Todo));
    let backend = s.todoist_tasks.as_ref().unwrap();
    backend.wait("maestro");
    backend.wait("workbench");
    let (tasks, err) = s.list();
    let want = format!("Todoist tasks of maestro: {failed}\nTodoist tasks of workbench: {failed}");
    assert_eq!((tasks.len(), err.unwrap().to_string()), (1, want));

    hub.fail(None);
    s.set_status("MAE-1", Status::Done).unwrap();
    assert_eq!(hub.item("Task")["checked"], true);
}

#[test]
fn a_command_that_todoist_refuses_is_an_error() {
    let (_home, hub, s) = todoist_store();
    new_task(&s, "Task");
    hub.refuse(Some("item_complete"));
    let err = s.set_status("MAE-1", Status::Done).unwrap_err();
    let want = "todoist item_complete: Invalid argument value";
    assert_eq!(err.to_string(), format!("task MAE-1: {want}"));
    assert_eq!(s.get("MAE-1").unwrap().status, Status::Todo);

    // A move that fails leaves the task where it is.
    hub.refuse(Some("item_move"));
    let to = todoist_projects()[1].clone();
    s.move_task("maestro", "MAE-1", &to).unwrap_err();
    s.read_todoist("workbench").unwrap();
    assert!(s.tasks_of("workbench").ids("workbench").unwrap().is_empty());
    assert_eq!(s.find("MAE-1").unwrap(), "maestro");
}

#[test]
fn an_answer_without_the_change_is_asked_for_again() {
    let (_home, hub, s) = todoist_store();
    hub.silent();
    assert_eq!(new_task(&s, "Task").id, "MAE-1");
    s.set_status("MAE-1", Status::InProgress).unwrap();
    assert_eq!(s.get("MAE-1").unwrap().status, Status::InProgress);
}

#[test]
fn a_login_keeps_a_token_that_works() {
    let (_home, hub, mut s) = todoist_store();
    new_task(&s, "Task");
    let cache = s.home.join(TODOIST_DIR).join("maestro/cache.json");
    let file = s.home.join("todoist-token");
    s.todoist.token_file.clone_from(&file);

    let err = s.login_todoist("wrong").unwrap_err().to_string();
    assert_eq!(
        err,
        "todoist: the token is not valid: run maestro login todoist"
    );
    let err = s.login_todoist("a\"\nurl = x").unwrap_err().to_string();
    assert_eq!(err, "this is not a Todoist API token");
    assert!(!file.exists());

    let (user, projects) = s.login_todoist(TOKEN).unwrap();
    assert_eq!(user.full_name, "Guila");
    let ids: Vec<&str> = projects.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["P1", "P2"]);
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!((read_file(&file), mode), (TOKEN.into(), 0o600));
    assert!(cache.exists(), "the cache is of the same user");

    let text = fs::read_to_string(&cache).unwrap();
    fs::write(&cache, text.replace("\"me\":\"100\"", "\"me\":\"999\"")).unwrap();
    s.login_todoist(TOKEN).unwrap();
    assert!(!cache.exists(), "the cache is of another user");
    let calls = hub.calls();
    assert!(!calls.is_empty());
}

#[test]
fn without_a_login_or_a_project_the_error_says_what_to_do() {
    let (home, _hub, mut s) = todoist_store();
    s.todoist.token_file = home.path().join("none");
    let mut projects = todoist_projects();
    projects[0].todoist_project = "P9".into();
    let config = |projects: &[Project]| Config {
        projects: projects.to_vec(),
        ..Config::default()
    };
    s.open_backends(&config(&projects));
    // The back-end keeps the client that it was made with.
    let err = read(&s).unwrap_err().to_string();
    assert_eq!(
        err,
        "Todoist has no project P9: maestro login todoist lists the IDs"
    );
    let mut fresh = Store::new(home.path());
    fresh.open_backends(&config(&projects));
    let err = read(&fresh).unwrap_err().to_string();
    assert_eq!(err, "not logged in to Todoist: run maestro login todoist");
}

#[test]
fn a_move_stays_in_todoist() {
    let (_home, hub, mut s) = todoist_store();
    let mut projects: Vec<Project> = todoist_projects().into();
    let files = Project {
        name: "files".into(),
        prefix: "FIL".into(),
        ..maestro_project()
    };
    projects.push(files.clone());
    s.open_backends(&Config {
        projects: projects.clone(),
        ..Config::default()
    });
    s.create(&maestro_project(), "Task", "Text.", Status::Backlog)
        .unwrap();
    let err = s.move_task("maestro", "MAE-1", &files).unwrap_err();
    assert_eq!(
        err.to_string(),
        "projects maestro and files keep their tasks in different back-ends"
    );
    let moved = s.move_task("maestro", "MAE-1", &projects[1]).unwrap();
    assert_eq!((&*moved.id, moved.status), ("WOR-1", Status::Backlog));
    let item = hub.item("Task");
    assert_eq!(item["project_id"], "P2");
    assert_eq!(item["description"], "Text.\n\nmaestro: WOR-1");
    assert_eq!(tasks(&s), []);
    assert_eq!(new_task(&s, "Next").id, "MAE-2");
}
