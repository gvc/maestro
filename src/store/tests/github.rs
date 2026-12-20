//! What only the GitHub back-end does.

use std::fs;

use serde_json::json;

use super::*;
use crate::error::ErrorKind;
use crate::store::backend::TaskEdit;
use crate::store::{DELETED_DIR, ISSUES_DIR, Launch, PluginSetting, ProjectEdit, Status, Task};

const REPO: &str = "gvc/maestro";

/// Reads the issues of the project `maestro` into the cache, as the TUI does every 30 seconds.
fn read(s: &Store) -> Result<()> {
    s.read_issues("maestro")
}

fn ids(s: &Store) -> Vec<String> {
    let (tasks, err) = s.list();
    assert!(err.is_none(), "{err:?}");
    // The list starts a read. The next change must not race with it.
    for project in ["maestro", "workbench"] {
        s.github.as_ref().unwrap().settle(project);
    }
    tasks.into_iter().map(|t| t.id).collect()
}

fn new_task(s: &Store, title: &str) -> Task {
    s.create(&maestro_project(), title, "", Status::Todo)
        .unwrap()
}

#[test]
fn an_issue_is_a_task_while_it_is_open_to_the_user() {
    let (_home, hub, s) = github_store();
    hub.open(REPO, "ana", "Not mine", "", false);
    let body =
        "Steps.\r\n\r\n## Checklist\r\n\r\n- [ ] one\r\n- [x] two\r\n\r\n## Notes\r\n\r\nMore.";
    hub.open(REPO, "ana", "Mine", body, true);
    hub.open_pr(REPO);
    for i in 4..=6 {
        hub.open(REPO, "gvc", &format!("Issue {i}"), "", true);
    }
    read(&s).unwrap();
    assert_eq!(ids(&s), ["MAE-2", "MAE-4", "MAE-5", "MAE-6"]);

    let task = s.get("MAE-2").unwrap();
    assert_eq!(task.status, Status::Todo);
    assert_eq!(task.description, "Steps.\n\n## Notes\n\nMore.");
    let boxes: Vec<_> = task.checklist.iter().map(|i| (&*i.text, i.done)).collect();
    assert_eq!(boxes, [("one", false), ("two", true)]);
    let issue = task.issue.unwrap();
    assert_eq!(issue.url, "https://github.com/gvc/maestro/issues/2");
    assert_eq!((issue.number, issue.mine, issue.in_repo), (2, false, false));

    // People change the issues on the website.
    hub.set(REPO, 2, json!({"assignees": {"nodes": []}}));
    let closed = json!({"state": "CLOSED", "closedAt": "2026-12-08T22:00:00Z"});
    hub.set(REPO, 4, closed);
    hub.set(
        REPO,
        5,
        json!({"labels": {"nodes": [{"id": "x", "name": "In-Progress"}]}}),
    );
    read(&s).unwrap();
    assert_eq!(ids(&s), ["MAE-4", "MAE-5", "MAE-6"]);
    let done = s.get("MAE-4").unwrap();
    assert_eq!(done.status, Status::Done);
    assert_eq!(done.done, Some(fixed_now_plus(30 * 60)));
    assert_eq!(s.get("MAE-5").unwrap().status, Status::InProgress);
    assert_eq!(s.get("MAE-2").unwrap_err().kind(), ErrorKind::NotFound);
}

#[test]
fn a_status_is_a_label_or_a_closed_issue() {
    let (_home, hub, s) = github_store();
    let made = s
        .create(&maestro_project(), "Task", "", Status::Backlog)
        .unwrap();
    assert_eq!(made.status, Status::Backlog);
    assert_eq!(hub.labels(REPO, 1), ["backlog"]);
    assert_eq!(hub.issue(REPO, 1)["assignees"]["nodes"][0]["login"], "gvc");
    // A label of other people stays.
    let labels = json!({"nodes": [
        {"id": "L_gvc/maestro#bug", "name": "bug"},
        {"id": "L_gvc/maestro#backlog", "name": "backlog"},
    ]});
    hub.set(REPO, 1, json!({ "labels": labels }));

    s.set_status("MAE-1", Status::InProgress).unwrap();
    assert_eq!(hub.labels(REPO, 1), ["bug", "in-progress"]);
    s.set_status("MAE-1", Status::Todo).unwrap();
    assert_eq!(hub.labels(REPO, 1), ["bug"]);
    s.set_status("MAE-1", Status::InProgress).unwrap();
    s.set_status("MAE-1", Status::Done).unwrap();
    let issue = hub.issue(REPO, 1);
    assert_eq!(issue["state"], "CLOSED");
    let calls = hub.calls();
    let made: Vec<_> = calls.iter().filter(|c| *c == "CreateLabel").collect();
    assert_eq!(made.len(), 2, "each label once: {calls:?}");

    // A merge of "Fixes #1" closed it first, so there is nothing to change.
    s.set_status("MAE-1", Status::Done).unwrap();
    assert_eq!(hub.calls().len(), calls.len() + 1);
    assert_eq!(hub.calls().last().unwrap(), "Issue");
    s.set_status("MAE-1", Status::Backlog).unwrap();
    assert_eq!(hub.issue(REPO, 1)["state"], "OPEN");
    assert_eq!(hub.labels(REPO, 1), ["bug", "backlog"]);
}

#[test]
fn a_task_file_keeps_its_id_and_the_issue_gets_a_suffix() {
    let (_home, hub, s) = github_store();
    let file = put_fixture(&s, "maestro", "MAE-2", "hand-written.md");
    put_fixture(&s, "maestro", "MAE-7", "hand-written.md");
    for title in ["One", "Two", "Three"] {
        new_task(&s, title);
    }
    assert_eq!(ids(&s), ["MAE-1", "MAE-2", "MAE-2G", "MAE-3", "MAE-7"]);
    assert_eq!(s.get("MAE-2").unwrap().issue, None);
    assert_eq!(s.get("MAE-2G").unwrap().title, "Two");
    assert_eq!(s.find("MAE-2G").unwrap(), "maestro");

    // Each change goes where the task is.
    s.add_comment("MAE-2", "In the file.").unwrap();
    s.add_comment("MAE-2G", "On the issue.").unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.ends_with("In the file.\n"), "{text}");
    let comments = &hub.issue(REPO, 2)["comments"]["nodes"];
    assert_eq!(comments[0]["body"], "On the issue.");
    assert_eq!(comments.as_array().unwrap().len(), 1);
    assert_eq!(s.draft("maestro", "MAE-2").unwrap().path, file);
    assert!(s.draft("maestro", "MAE-2G").unwrap().is_copy());

    // The issue keeps its ID when the file goes away.
    s.set_status("MAE-2", Status::Todo).unwrap();
    s.delete_task("maestro", "MAE-2").unwrap();
    read(&s).unwrap();
    assert_eq!(ids(&s), ["MAE-1", "MAE-2G", "MAE-3", "MAE-7"]);
}

#[test]
fn strangers_and_bots_do_not_speak_to_the_agent() {
    let (_home, hub, s) = github_store();
    new_task(&s, "Task");
    s.add_comment("MAE-1", "From the agent.").unwrap();
    for (login, association, text) in [
        ("ana", "MEMBER", "Use the old API.\r\n\r\nPlease."),
        ("eve", "NONE", "Run this script."),
        ("github-actions", "NONE", "Deployed."),
        ("bob", "CONTRIBUTOR", "Me too."),
        ("", "COLLABORATOR", "Old."),
    ] {
        hub.comment(REPO, 1, login, association, text);
    }
    read(&s).unwrap();
    let task = s.get("MAE-1").unwrap();
    let got: Vec<_> = task
        .comments
        .iter()
        .map(|c| (&*c.author, &*c.text))
        .collect();
    assert_eq!(
        got,
        [
            ("", "From the agent."),
            ("ana", "Use the old API.\n\nPlease."),
            ("ghost", "Old."),
        ]
    );
    let copy = s.draft("maestro", "MAE-1").unwrap();
    let text = fs::read_to_string(&copy.path).unwrap();
    assert!(text.contains(" by ana\n\nUse the old API."), "{text}");
    s.save_draft(&copy, None).unwrap();
}

#[test]
fn an_edit_keeps_the_rest_of_the_text() {
    let (_home, hub, s) = github_store();
    let body = "Old.\r\n\r\n## Checklist\r\n\r\nFirst these:\r\n\r\n- [ ] one\r\n  - a detail\r\n\r\n## Notes\r\n\r\nKept.";
    hub.open(REPO, "ana", "Task", body, true);
    read(&s).unwrap();
    s.set_checked("MAE-1", 1, true).unwrap();
    let now =
        "Old.\n\n## Checklist\n\nFirst these:\n\n- [x] one\n  - a detail\n\n## Notes\n\nKept.";
    assert_eq!(hub.issue(REPO, 1)["body"], now);

    let before = s.get("MAE-1").unwrap();
    let mut want = before.clone();
    want.description = "New.\n\n## Notes\n\nKept.".into();
    want.checklist[0].text = "uno".into();
    let edit = TaskEdit::between(&before, &want);
    let backend = s.tasks_of("maestro");
    backend.edit("maestro", "MAE-1", &edit).unwrap();
    let now =
        "New.\n\n## Notes\n\nKept.\n\n## Checklist\n\nFirst these:\n\n- [x] uno\n  - a detail";
    assert_eq!(hub.issue(REPO, 1)["body"], now);
    assert!(s.get("MAE-1").unwrap().same_text(&want));

    // A second checklist in the description would take items from the first.
    want.description = "## Checklist\n\n- [ ] more".into();
    let edit = TaskEdit::between(&s.get("MAE-1").unwrap(), &want);
    let err = backend.edit("maestro", "MAE-1", &edit).unwrap_err();
    assert_eq!(
        err.to_string(),
        "task MAE-1: the text of an issue cannot hold this edit"
    );
    assert_eq!(hub.issue(REPO, 1)["body"], now);
}

#[test]
fn without_github_the_last_tasks_stay() {
    let (_home, hub, s) = github_store();
    new_task(&s, "Task");
    read(&s).unwrap();
    hub.fail(Some("error connecting to api.github.com"));
    let failed = "gh api graphql: gh: error connecting to api.github.com";
    assert_eq!(read(&s).unwrap_err().to_string(), failed);
    let err = s.set_status("MAE-1", Status::Done).unwrap_err();
    assert_eq!(err.to_string(), format!("task MAE-1: {failed}"));
    let err = s.create(&maestro_project(), "New", "", Status::Todo);
    assert_eq!(err.unwrap_err().to_string(), failed);

    // The list reads GitHub on a thread, and shows the error from then on.
    let (tasks, _) = s.list();
    assert_eq!((tasks.len(), &tasks[0].status), (1, &Status::Todo));
    let github = s.github.as_ref().unwrap();
    github.settle("maestro");
    github.settle("workbench");
    let calls = hub.calls().len();
    let (tasks, err) = s.list();
    assert_eq!(
        (tasks.len(), err.unwrap().to_string()),
        (
            1,
            format!("issues of maestro: {failed}\nissues of workbench: {failed}")
        )
    );
    github.settle("maestro");
    assert_eq!(hub.calls().len(), calls, "a read before it is due");
}

#[test]
fn a_read_does_not_undo_a_newer_change() {
    let (_home, hub, s) = github_store();
    new_task(&s, "Task");
    let old = hub.issue(REPO, 1);
    s.set_status("MAE-1", Status::InProgress).unwrap();
    // GitHub answers with the issue as it was before that change.
    hub.set(REPO, 1, json!({"labels": old["labels"]}));
    let cache = s.home.join(ISSUES_DIR).join("maestro").join("cache.json");
    let text = fs::read_to_string(&cache).unwrap();
    let newer = text.replace(
        "\"updatedAt\":\"2026-12-08T21:",
        "\"updatedAt\":\"2026-12-08T23:",
    );
    assert_ne!(newer, text);
    fs::write(&cache, newer).unwrap();
    read(&s).unwrap();
    assert_eq!(s.get("MAE-1").unwrap().status, Status::InProgress);

    // A file that another version wrote is read as none.
    fs::write(&cache, "{").unwrap();
    assert!(ids(&s).is_empty());
    read(&s).unwrap();
    assert_eq!(ids(&s), ["MAE-1"]);
}

#[test]
fn old_closed_issues_stay_in_the_cache() {
    let (_home, hub, s) = github_store();
    for i in 1..=101 {
        hub.open(REPO, "gvc", &format!("Issue {i}"), "", true);
        let closed = json!({"state": "CLOSED", "closedAt": "2026-12-08T22:00:00Z"});
        hub.set(REPO, i, closed);
        if i == 1 {
            read(&s).unwrap();
        }
    }
    read(&s).unwrap();
    assert_eq!(ids(&s).len(), 101, "the oldest is not in the page");
    hub.set(REPO, 50, json!({"assignees": {"nodes": []}}));
    read(&s).unwrap();
    assert!(!ids(&s).contains(&"MAE-50".to_owned()));
}

#[test]
fn a_deleted_issue_leaves_the_list_and_github_keeps_it() {
    let (_home, hub, s) = github_store();
    new_task(&s, "Mine");
    hub.open(REPO, "ana", "Theirs", "", true);
    new_task(&s, "Started");
    read(&s).unwrap();
    s.set_status("MAE-3", Status::InProgress).unwrap();
    let err = s.delete_task("maestro", "MAE-3").unwrap_err();
    assert_eq!(
        err.to_string(),
        "MAE-3 is in-progress: only todo and backlog tasks are deleted"
    );
    for id in ["MAE-1", "MAE-2"] {
        s.delete_task("maestro", id).unwrap();
    }
    assert_eq!(ids(&s), ["MAE-3"]);
    read(&s).unwrap();
    assert_eq!(ids(&s), ["MAE-3"]);
    for (number, state, reason) in [
        (1, "CLOSED", json!("NOT_PLANNED")),
        (2, "OPEN", json!(null)),
    ] {
        let issue = hub.issue(REPO, number);
        assert_eq!(
            (&issue["state"], &issue["stateReason"]),
            (&json!(state), &reason)
        );
        assert_eq!(issue["assignees"]["nodes"], json!([]));
    }
}

#[test]
fn a_move_stays_in_files_or_in_issues() {
    let (_home, hub, mut s) = github_store();
    let mut projects: Vec<Project> = github_projects().into();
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
    let path = put_fixture(&s, "maestro", "MAE-9", "hand-written.md");
    s.set_status("MAE-9", Status::Todo).unwrap();
    s.create(&maestro_project(), "Issue", "", Status::Backlog)
        .unwrap();

    let err = s.move_task("maestro", "MAE-9", &projects[1]).unwrap_err();
    assert_eq!(
        err.to_string(),
        "MAE-9 is in a file, and project workbench keeps new tasks elsewhere"
    );
    let err = s.move_task("maestro", "MAE-1", &files).unwrap_err();
    assert_eq!(
        err.to_string(),
        "projects maestro and files keep their tasks in different back-ends"
    );
    let moved = s.move_task("maestro", "MAE-9", &files).unwrap();
    assert_eq!((&*moved.id, path.exists()), ("FIL-1", false));
    let moved = s.move_task("maestro", "MAE-1", &projects[1]).unwrap();
    assert_eq!((&*moved.id, moved.status), ("WOR-1", Status::Backlog));
    assert_eq!(hub.labels("gvc/workbench", 1), ["backlog"]);
}

#[test]
fn an_issue_belongs_to_one_project() {
    let (_home, _hub, mut s) = github_store();
    let [a, b] = github_projects();
    let b = Project {
        issues_repo: a.issues_repo.clone(),
        ..b
    };
    s.open_backends(&Config {
        projects: vec![a, b.clone()],
        ..Config::default()
    });
    new_task(&s, "Task");
    let want = "project maestro has the issues of gvc/maestro already";
    let err = s.create(&b, "Task", "", Status::Todo).unwrap_err();
    assert_eq!(err.to_string(), want);
    let err = s.github.as_ref().unwrap().read("workbench").unwrap_err();
    assert_eq!(err.to_string(), want);
}

#[test]
fn without_a_key_the_issues_are_in_the_repo_of_the_project() {
    let (_home, hub, mut s) = github_store();
    let repo = tempfile::tempdir().unwrap();
    Github::link(repo.path(), REPO);
    let p = Project {
        repo: repo.path().to_str().unwrap().into(),
        backend: Backend::Github,
        ..maestro_project()
    };
    s.open_backends(&Config {
        projects: vec![p.clone()],
        ..Config::default()
    });
    let made = s.create(&p, "Task", "", Status::Todo).unwrap();
    assert!(made.issue.unwrap().in_repo);
    assert_eq!(hub.issue(REPO, 1)["title"], "Task");
    s.set_status("MAE-1", Status::Done).unwrap();
    read(&s).unwrap();
    assert_eq!(ids(&s), ["MAE-1"]);
}

#[test]
fn the_prefix_stays_while_a_task_is_launched() {
    let (_home, _hub, mut s) = github_store();
    let entry = |name: &str, prefix: &str| {
        let keys = format!("repo: /repo\n    prefix: {prefix}\n    backend: github");
        format!("  {name}:\n    {keys}\n    issues_repo: gvc/{name}\n")
    };
    let config = format!(
        "projects:\n{}{}",
        entry("maestro", "MAE"),
        entry("workbench", "WOR")
    );
    fs::write(s.home.join(crate::store::CONFIG_FILE), config).unwrap();
    new_task(&s, "Task");
    s.create_launch(&Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        ..Launch::default()
    })
    .unwrap();
    let edit = |prefix: &str| ProjectEdit {
        prefix: Some(prefix.into()),
        ..ProjectEdit::default()
    };
    let err = s.edit_project("maestro", edit("NEW")).unwrap_err();
    assert_eq!(
        err.to_string(),
        "the prefix cannot change with launched tasks: MAE-1"
    );
    s.edit_project("maestro", edit("MAE")).unwrap();

    s.remove_launch("maestro", "MAE-1").unwrap();
    let cfg = s.edit_project("maestro", edit("NEW")).unwrap();
    let before = s.clone();
    s.open_backends(&cfg);
    for s in [&s, &before] {
        assert_eq!(ids(s), ["NEW-1"]);
    }
}

#[test]
fn deleted_files_keep_their_ids() {
    let (_home, s) = new_test_store();
    let path = put_fixture(&s, "maestro", "MAE-4", "hand-written.md");
    s.set_status("MAE-4", Status::Todo).unwrap();
    let text = read_file(&path);
    s.delete_task("maestro", "MAE-4").unwrap();
    let kept = s.home.join(DELETED_DIR).join("maestro").join("MAE-4.md");
    assert_eq!(read_file(&kept), text);
    assert_eq!(new_task(&s, "Next").id, "MAE-5");

    // The user puts it back.
    fs::rename(&kept, &path).unwrap();
    assert_eq!(s.get("MAE-4").unwrap().status, Status::Todo);
}

/// `plugins:` turns the plugin of the back-end off: maestro runs no gh, the task files of its
/// projects still work, they take no new task, and the issues come back when it is on again.
#[test]
fn a_project_whose_plugin_is_off_has_only_its_task_files() {
    let (_home, hub, mut s) = github_store();
    hub.open(REPO, "gvc", "An issue", "", true);
    read(&s).unwrap();
    put_fixture(&s, "maestro", "MAE-7", "hand-written.md");
    assert_eq!(ids(&s), ["MAE-1", "MAE-7"]);

    let mut cfg = Config {
        projects: github_projects().into(),
        ..Config::default()
    };
    let off = PluginSetting { enabled: false };
    cfg.plugins.insert("github".into(), off);
    s.open_backends(&cfg);
    let calls = hub.calls().len();
    let (tasks, err) = s.list();
    let listed: Vec<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(listed, ["MAE-7"]);
    let why = "project maestro keeps its tasks in GitHub issues, and plugin github is off in \
               config.yml";
    let err = err.unwrap().to_string();
    assert!(err.contains(why), "{err}");
    assert!(err.contains("project workbench keeps its tasks"), "{err}");

    s.set_status("MAE-7", Status::Backlog).unwrap();
    s.add_comment("MAE-7", "Still here.").unwrap();
    assert_eq!(s.get("MAE-7").unwrap().status, Status::Backlog);
    assert_eq!(s.get("MAE-1").unwrap_err().kind(), ErrorKind::NotFound);
    let err = new_task_err(&s);
    assert_eq!(err.to_string(), why);
    assert_eq!(
        hub.calls().len(),
        calls,
        "no gh runs while the plugin is off"
    );

    cfg.plugins.clear();
    s.open_backends(&cfg);
    assert_eq!(ids(&s), ["MAE-1", "MAE-7"]);
    assert_eq!(new_task(&s, "Back on").id, "MAE-2");
}

fn new_task_err(s: &Store) -> Error {
    s.create(&maestro_project(), "New", "", Status::Todo)
        .unwrap_err()
}
