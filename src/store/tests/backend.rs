//! What every back-end must do, tested on the default ones and on the ones in memory.

use std::fs;

use super::*;
use crate::error::ErrorKind;
use crate::store::backend::{Change, TaskEdit};
use crate::store::memory::{MemoryProjects, MemoryTasks};
use crate::store::{AgentCli, ChecklistItem, Launch, ProjectEdit, Status, Task};

fn workbench_project() -> Project {
    Project {
        name: "workbench".into(),
        repo: "/repo".into(),
        prefix: "WOR".into(),
        ..Project::default()
    }
}

/// Runs `test` on a store with task files, then on one whose two projects share a back-end in
/// memory, then on one whose two projects have issues on GitHub, then on one
/// whose two projects have tasks in Todoist.
fn on_each_task_backend(test: impl Fn(&Store)) {
    let (_home, files) = new_test_store();
    test(&files);

    let (_home, mut memory) = new_test_store();
    let tasks = MemoryTasks::new(Arc::new(fixed_now));
    for project in ["maestro", "workbench"] {
        memory.set_task_backend(project, tasks.clone());
    }
    test(&memory);
    let written = memory.home.join(PROJECTS_DIR).exists();
    assert!(!written, "tasks in memory went to files");

    let (_home, _hub, github) = github_store();
    test(&github);
    let written = github.home.join(PROJECTS_DIR).exists();
    assert!(!written, "issues went to files");

    let (_home, _hub, todoist) = todoist_store();
    test(&todoist);
    let written = todoist.home.join(PROJECTS_DIR).exists();
    assert!(!written, "Todoist tasks went to files");
}

fn new_task(s: &Store, title: &str) -> Task {
    let description = "First line.\n\nLast line.";
    s.create(&maestro_project(), title, description, Status::Todo)
        .unwrap()
}

fn items(items: &[(&str, bool)]) -> Vec<ChecklistItem> {
    items
        .iter()
        .map(|&(text, done)| ChecklistItem {
            text: text.into(),
            done,
        })
        .collect()
}

/// Makes the checklist of task `id` `to`, through the back-end's edit.
fn set_checklist(s: &Store, id: &str, to: &[(&str, bool)]) {
    let edit = TaskEdit {
        checklist: Some(Change {
            from: s.get(id).unwrap().checklist,
            to: items(to),
        }),
        ..TaskEdit::default()
    };
    s.tasks_of("maestro").edit("maestro", id, &edit).unwrap();
}

#[test]
fn a_new_task_reads_back() {
    on_each_task_backend(|s| {
        let made = new_task(s, "  Fix: the \"login\" redirect ");
        assert_eq!(made.id, "MAE-1");
        assert_eq!(made.project, "maestro");
        assert_eq!(made.title, "Fix: the \"login\" redirect");
        assert_eq!(made.description, "First line.\n\nLast line.");
        assert_eq!(made.status, Status::Todo);
        assert_eq!(
            (made.created.clone(), &made.done),
            (Some(fixed_now()), &None)
        );
        assert_eq!(s.get("MAE-1").unwrap(), made);
        assert_eq!(s.find("MAE-1").unwrap(), "maestro");

        assert_eq!(new_task(s, "Second").id, "MAE-2");
        let other = s
            .create(&workbench_project(), "Other", "", Status::Done)
            .unwrap();
        assert_eq!(other.id, "WOR-1");
        assert_eq!(other.done, Some(fixed_now()));

        let (tasks, err) = s.list();
        assert!(err.is_none(), "{err:?}");
        let ids: Vec<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["MAE-1", "MAE-2", "WOR-1"]);
    });
}

#[test]
fn wrong_input_makes_no_task() {
    on_each_task_backend(|s| {
        for (title, status) in [
            (" ", Status::Todo),
            ("two\nlines", Status::Todo),
            ("Title", Status::Other("later".into())),
        ] {
            let made = s.create(&maestro_project(), title, "", status);
            assert!(made.is_err(), "{title:?}: {made:?}");
        }
        assert!(s.list().0.is_empty());
        for err in [
            s.get("MAE-1").map(drop),
            s.set_status("MAE-1", Status::Done),
            s.set_checked("MAE-1", 1, true),
            s.add_comment("MAE-1", "hi"),
        ] {
            assert_eq!(err.unwrap_err().kind(), ErrorKind::NotFound);
        }
    });
}

#[test]
fn status_checklist_and_comments_change() {
    on_each_task_backend(|s| {
        new_task(s, "Task");
        s.set_status("MAE-1", Status::Done).unwrap();
        assert_eq!(s.get("MAE-1").unwrap().done, Some(fixed_now()));
        s.set_status("MAE-1", Status::InProgress).unwrap();
        let task = s.get("MAE-1").unwrap();
        assert_eq!((task.status, task.done), (Status::InProgress, None));

        set_checklist(s, "MAE-1", &[("one", false), ("two", false)]);
        s.set_checked("MAE-1", 2, true).unwrap();
        s.set_checked("MAE-1", 1, true).unwrap();
        s.set_checked("MAE-1", 1, false).unwrap();
        for n in [0, 3] {
            assert!(s.set_checked("MAE-1", n, true).is_err(), "item {n}");
        }
        assert!(s.add_comment("MAE-1", " \n").is_err());
        s.add_comment("MAE-1", "First.\n").unwrap();
        s.add_comment("MAE-1", "## Second\n\nWith a heading.")
            .unwrap();

        let task = s.get("MAE-1").unwrap();
        assert_eq!(task.checklist, items(&[("one", false), ("two", true)]));
        let comments: Vec<_> = task.comments.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(comments, ["First.", "## Second\n\nWith a heading."]);
        assert_eq!(task.comments[0].time, fixed_now());
        assert_eq!(task.description, "First line.\n\nLast line.");
    });
}

#[test]
fn an_edit_changes_only_its_fields() {
    on_each_task_backend(|s| {
        let before = new_task(s, "Task");
        let mut want = before.clone();
        want.title = "New: title".into();
        want.status = Status::Done;
        want.description = "New text.\n\n- a list".into();
        want.checklist = items(&[("one", true), ("two", false)]);
        // An agent writes while the user edits.
        s.add_comment("MAE-1", "From the agent.").unwrap();

        let edit = TaskEdit::between(&before, &want);
        let backend = s.tasks_of("maestro");
        backend.edit("maestro", "MAE-1", &edit).unwrap();
        let after = s.get("MAE-1").unwrap();
        assert_eq!(after.comments.len(), 1);
        assert_eq!(after.done, Some(fixed_now()));
        want.comments.clone_from(&after.comments);
        assert!(after.same_text(&want), "{after:?}");

        // Shorter, longer and empty again.
        for list in [&[("uno", true)][..], &[("uno", true), ("dos", false)], &[]] {
            set_checklist(s, "MAE-1", list);
            assert_eq!(s.get("MAE-1").unwrap().checklist, items(list));
        }
    });
}

#[test]
fn an_edit_does_not_undo_a_newer_change() {
    on_each_task_backend(|s| {
        let before = new_task(s, "Task");
        let mut mine = before.clone();
        mine.title = "Mine".into();
        mine.status = Status::Backlog;
        let edit = TaskEdit::between(&before, &mine);
        s.set_status("MAE-1", Status::InProgress).unwrap();

        let backend = s.tasks_of("maestro");
        let err = backend.edit("maestro", "MAE-1", &edit).unwrap_err();
        assert_eq!(
            err.to_string(),
            "task MAE-1: the status changed during the edit"
        );
        let after = s.get("MAE-1").unwrap();
        assert_eq!(
            (after.title.as_str(), after.status),
            ("Task", Status::InProgress)
        );

        // Both made the same change.
        s.set_status("MAE-1", Status::Backlog).unwrap();
        backend.edit("maestro", "MAE-1", &edit).unwrap();
        assert_eq!(s.get("MAE-1").unwrap().title, "Mine");
    });
}

#[test]
fn a_task_moves_between_projects_of_one_back_end() {
    on_each_task_backend(|s| {
        let task = new_task(s, "Task");
        s.add_comment("MAE-1", "Kept.").unwrap();
        let moved = s
            .move_task("maestro", "MAE-1", &workbench_project())
            .unwrap();
        assert_eq!((&*moved.id, &*moved.project), ("WOR-1", "workbench"));
        assert_eq!((&moved.title, moved.comments.len()), (&task.title, 1));
        assert_eq!(s.get("MAE-1").unwrap_err().kind(), ErrorKind::NotFound);
        assert_eq!(s.get("WOR-1").unwrap(), moved);

        s.set_status("WOR-1", Status::InProgress).unwrap();
        let err = s.move_task("workbench", "WOR-1", &maestro_project());
        assert_eq!(
            err.unwrap_err().to_string(),
            "WOR-1 is in-progress: only todo and backlog tasks change project"
        );
    });
}

#[test]
fn a_todo_or_backlog_task_is_deleted() {
    on_each_task_backend(|s| {
        for title in ["One", "Two", "Three"] {
            new_task(s, title);
        }
        s.set_status("MAE-2", Status::Backlog).unwrap();
        s.set_status("MAE-3", Status::Done).unwrap();
        s.delete_task("maestro", "MAE-1").unwrap();
        s.delete_task("maestro", "MAE-2").unwrap();
        let err = s.delete_task("maestro", "MAE-3").unwrap_err();
        assert_eq!(
            err.to_string(),
            "MAE-3 is done: only todo and backlog tasks are deleted"
        );
        assert_eq!(s.get("MAE-1").unwrap_err().kind(), ErrorKind::NotFound);
        assert_eq!(s.list().0.len(), 1);
        assert!(s.delete_task("maestro", "MAE-1").is_err());

        new_task(s, "Launched");
        s.create_launch(&Launch {
            project: "maestro".into(),
            id: "MAE-4".into(),
            ..Launch::default()
        })
        .unwrap();
        let err = s.delete_task("maestro", "MAE-4").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Launched);
    });
}

#[test]
fn a_task_overrides_the_agent_of_its_project() {
    on_each_task_backend(|s| {
        let p = maestro_project();
        let follows = s
            .create_with(&p, "Follows", "", Status::Todo, Some(AgentCli::Claude))
            .unwrap();
        assert_eq!(
            (follows.agent, follows.agent_cli(&p)),
            (None, AgentCli::Claude)
        );
        let own = s
            .create_with(&p, "Own", "", Status::Todo, Some(AgentCli::Codex))
            .unwrap();
        assert_eq!(own.agent, Some(AgentCli::Codex));
        assert_eq!(s.get(&own.id).unwrap().agent, Some(AgentCli::Codex));
        let mut codex_project = p.clone();
        codex_project.agent = AgentCli::Codex;
        assert_eq!(follows.agent_cli(&codex_project), AgentCli::Codex);
        assert_eq!(own.agent_cli(&codex_project), AgentCli::Codex);

        let change = |from, to| TaskEdit {
            agent: Some(Change { from, to }),
            ..TaskEdit::default()
        };
        s.edit_task(
            &own.id,
            &change(Some(AgentCli::Codex), Some(AgentCli::Opencode)),
        )
        .unwrap();
        assert_eq!(s.get(&own.id).unwrap().agent, Some(AgentCli::Opencode));
        // Someone else changed it since: the edit fails.
        let err = s
            .edit_task(&own.id, &change(Some(AgentCli::Codex), None))
            .unwrap_err();
        assert!(err.to_string().contains("agent"), "{err}");
        s.edit_task(&own.id, &change(Some(AgentCli::Opencode), None))
            .unwrap();
        let back = s.get(&own.id).unwrap();
        assert_eq!(back.agent, None);
        // The text stays as it was.
        assert_eq!(
            (back.title.as_str(), back.description.as_str()),
            ("Own", "")
        );

        // A launched task keeps its CLI, and its other fields still change.
        s.create_launch(&Launch {
            project: "maestro".into(),
            id: follows.id.clone(),
            ..Launch::default()
        })
        .unwrap();
        let err = s
            .edit_task(&follows.id, &change(None, Some(AgentCli::Codex)))
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Launched, "{err}");
        let retitle = TaskEdit {
            title: Some(Change {
                from: "Follows".into(),
                to: "Renamed".into(),
            }),
            agent: Some(Change {
                from: None,
                to: None,
            }),
            ..TaskEdit::default()
        };
        s.edit_task(&follows.id, &retitle).unwrap();
        assert_eq!(s.get(&follows.id).unwrap().title, "Renamed");
    });
}

#[test]
fn each_project_has_its_own_back_end() {
    let (_home, mut s) = new_test_store();
    new_task(&s, "In a file");
    // A folder that an earlier back-end left does not add tasks.
    put_fixture(&s, "workbench", "WOR-7", "hand-written.md");
    s.set_task_backend("workbench", MemoryTasks::new(Arc::new(fixed_now)));
    s.create(&workbench_project(), "In memory", "", Status::Todo)
        .unwrap();

    let (tasks, err) = s.list();
    assert!(err.is_none(), "{err:?}");
    let titles: Vec<&str> = tasks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["In a file", "In memory"]);
    s.add_comment("WOR-1", "Hi.").unwrap();
    assert_eq!(s.get("WOR-1").unwrap().comments.len(), 1);

    let there = s.move_task("maestro", "MAE-1", &workbench_project());
    let back = s.move_task("workbench", "WOR-1", &maestro_project());
    for (moved, want) in [
        (
            there,
            "projects maestro and workbench keep their tasks in different back-ends",
        ),
        (
            back,
            "projects workbench and maestro keep their tasks in different back-ends",
        ),
    ] {
        assert_eq!(moved.unwrap_err().to_string(), want);
    }
    assert_eq!(s.list().0.len(), 2);
}

/// Fails every read, as a back-end without its cache.
struct Broken;

impl TaskBackend for Broken {
    fn ids(&self, _: &str) -> Result<Vec<String>> {
        Err(Error::other("no cache"))
    }
    fn list(&self, _: &str) -> (Vec<Task>, Option<Error>) {
        (Vec::new(), Some(Error::other("no cache")))
    }
    fn get(&self, _: &str, _: &str) -> Result<Task> {
        unreachable!()
    }
    fn create(
        &self,
        _: &Project,
        _: &str,
        _: &str,
        _: &Status,
        _: Option<AgentCli>,
    ) -> Result<Task> {
        unreachable!()
    }
    fn set_status(&self, _: &str, _: &str, _: &Status) -> Result<()> {
        unreachable!()
    }
    fn set_checked(&self, _: &str, _: &str, _: usize, _: bool) -> Result<()> {
        unreachable!()
    }
    fn add_comment(&self, _: &str, _: &str, _: &str) -> Result<()> {
        unreachable!()
    }
    fn edit(&self, _: &str, _: &str, _: &TaskEdit) -> Result<()> {
        unreachable!()
    }
    fn move_task(&self, _: &str, _: &str, _: &Project) -> Result<Task> {
        unreachable!()
    }
    fn delete(&self, _: &str, _: &str) -> Result<()> {
        unreachable!()
    }
}

#[test]
fn a_broken_back_end_does_not_stop_the_others() {
    let (_home, mut s) = new_test_store();
    new_task(&s, "Task");
    s.set_task_backend("workbench", Arc::new(Broken));
    let (tasks, err) = s.list();
    assert_eq!(
        (tasks.len(), err.unwrap().to_string()),
        (1, "no cache".into())
    );
    s.add_comment("MAE-1", "Still works.").unwrap();
    let err = s.get("WOR-1").unwrap_err();
    assert_eq!(err.to_string(), "find task WOR-1: no cache");
}

#[test]
fn an_agent_reports_without_asking_the_back_end() {
    let (_home, mut s) = new_test_store();
    s.set_task_backend("workbench", Arc::new(Broken));
    s.create_launch(&Launch {
        project: "workbench".into(),
        id: "WOR-1".into(),
        ..Launch::default()
    })
    .unwrap();
    s.ask("WOR-1").unwrap();
    s.set_agent("WOR-1", AgentState::Ready, "Stop", "s", false)
        .unwrap();
    let (agents, err) = s.agents();
    assert!(err.is_none(), "{err:?}");
    assert_eq!(agents[0].project, "workbench");
    assert_eq!(agents[0].state, AgentState::Waiting);
}

#[test]
fn projects_are_added_and_edited_in_each_back_end() {
    let (_home, files) = new_test_store();
    let (_home2, mut memory) = new_test_store();
    memory.set_project_backend(Arc::new(MemoryProjects::default()));
    for s in [&files, &memory] {
        let repo = s.home.join("repo");
        fs::create_dir(&repo).unwrap();
        let project = |name: &str, prefix: &str| Project {
            name: name.into(),
            repo: repo.to_str().unwrap().into(),
            prefix: prefix.into(),
            ..Project::default()
        };
        s.add_project(project("workbench", "")).unwrap();
        let cfg = s.add_project(project("maestro", "MAE")).unwrap();
        // Only config.yml has the built-in project.
        let added: Vec<&Project> = cfg.projects.iter().filter(|p| !p.is_temp()).collect();
        assert_eq!(
            added,
            [&project("maestro", "MAE"), &project("workbench", "WOR")]
        );
        assert_eq!(s.config().unwrap(), cfg);

        for (p, want) in [
            (project("maestro", "NEW"), "project maestro already exists"),
            (
                project("new", "MAE"),
                "prefix MAE is taken by project maestro",
            ),
        ] {
            assert_eq!(s.add_project(p).unwrap_err().to_string(), want);
        }
        let archive = || ProjectEdit {
            archived: Some(true),
            ..ProjectEdit::default()
        };
        assert!(s.edit_project("gone", archive()).is_err());
        s.create_launch(&Launch {
            project: "maestro".into(),
            id: "MAE-1".into(),
            ..Launch::default()
        })
        .unwrap();
        let err = s.edit_project("maestro", archive()).unwrap_err();
        assert_eq!(err.to_string(), "it has launched tasks: MAE-1");
        let cfg = s.edit_project("workbench", archive()).unwrap();
        assert!(cfg.project("workbench").unwrap().archived);
        assert_eq!(s.config().unwrap(), cfg);
    }
    assert!(!memory.home.join(crate::store::CONFIG_FILE).exists());
}

#[test]
fn a_prefix_is_taken_by_tasks_of_any_back_end() {
    let (_home, mut s) = new_test_store();
    let repo = s.home.to_str().unwrap().to_owned();
    s.set_task_backend("workbench", MemoryTasks::new(Arc::new(fixed_now)));
    s.create(&workbench_project(), "Task", "", Status::Todo)
        .unwrap();
    let err = s.add_project(Project {
        name: "new".into(),
        repo,
        prefix: "WOR".into(),
        ..Project::default()
    });
    assert_eq!(
        err.unwrap_err().to_string(),
        "prefix WOR is taken by tasks of project workbench"
    );
}
