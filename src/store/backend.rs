//! The back-ends of the store: where the projects and their tasks live.
//!
//! [`Store`](super::Store) is the only caller. It checks what holds for every back-end, such as the
//! form of a task ID, and leaves the rest to the back-end. Launch records, agent files, review pages
//! and the look have no back-end: they describe this computer and stay in the maestro home.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::task::split_id;
use super::{AgentCli, ChecklistItem, Config, Project, ProjectEdit, Status, Task};
use crate::error::{Error, Result};

/// Where the tasks of a project live: the `backend` key of its entry in `config.yml`. The code of
/// every back-end is compiled into maestro. One in [`Backend::PLUGINS`] is also a plugin, with the
/// name that `backend` gives it, which `plugins:` in `config.yml` can turn off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    /// One Markdown file per task, under the maestro home. It is maestro's own, and always on.
    #[default]
    Files,
    /// New tasks are GitHub issues. The project keeps the task files that it has.
    Github,
    /// New tasks are Todoist tasks. The project keeps the task files that it has.
    Todoist,
}

impl Backend {
    /// The back-ends that are plugins.
    pub const PLUGINS: [Backend; 1] = [Backend::Github];

    /// The value of `backend` that names it, which is the name of its plugin, if it is one.
    pub fn name(self) -> &'static str {
        match self {
            Backend::Files => "files",
            Backend::Github => "github",
            Backend::Todoist => "todoist",
        }
    }

    /// Returns the back-end whose plugin is named `name`.
    pub fn of_plugin(name: &str) -> Option<Backend> {
        Backend::PLUGINS.into_iter().find(|b| b.name() == name)
    }

    /// Where it keeps tasks, for messages: "no other project keeps its tasks in GitHub issues".
    pub fn place(self) -> &'static str {
        match self {
            Backend::Files => "files",
            Backend::Github => "GitHub issues",
            Backend::Todoist => "Todoist",
        }
    }
}

/// Holds the tasks of projects. One back-end may hold several projects, and every method names the
/// project it is about.
///
/// - A task ID has the form that [`valid_id`](super::valid_id) accepts. It starts with the prefix
///   that the project has now, or had when the task was made. A back-end whose service has other
///   IDs keeps the mapping.
/// - `ids`, `list` and `get` return at once, from local data: the TUI lists every task each second,
///   and a command asks every project for an ID. A back-end of a service keeps a cache, and decides
///   when to refresh it.
/// - Writes reach the service before they return. An error means that nothing changed.
/// - A task has its title on one line, its description without blank space around it, and its
///   checklist and comments in order.
/// - A task the project does not have is an error of kind
///   [`NotFound`](crate::error::ErrorKind::NotFound) or
///   [`NotExist`](crate::error::ErrorKind::NotExist).
pub trait TaskBackend: Send + Sync {
    /// Returns the ID of every task of `project`, those that [`TaskBackend::list`] cannot read
    /// included. An unknown project has none.
    fn ids(&self, project: &str) -> Result<Vec<String>>;

    /// Returns the tasks of `project` by ID number. A task that cannot be read is left out, and its
    /// error is joined into the returned error.
    fn list(&self, project: &str) -> (Vec<Task>, Option<Error>);

    fn get(&self, project: &str, id: &str) -> Result<Task>;

    /// Makes a task, gives it an ID, and returns it. `agent` is the CLI of the task's agent when it
    /// is not the project's.
    fn create(
        &self,
        project: &Project,
        title: &str,
        description: &str,
        status: &Status,
        agent: Option<AgentCli>,
    ) -> Result<Task>;

    /// Changes the status. A task that becomes done gets the time as its done time, and a task
    /// already done keeps the one it has.
    fn set_status(&self, project: &str, id: &str, status: &Status) -> Result<()>;

    /// Ticks (`done`) or clears checklist item `n`, counting from 1.
    fn set_checked(&self, project: &str, id: &str, n: usize, done: bool) -> Result<()>;

    /// Appends a comment, dated now.
    fn add_comment(&self, project: &str, id: &str, text: &str) -> Result<()>;

    /// Makes the changes of `edit`. It reads the task as it is now and calls [`TaskEdit::check`]
    /// right before it writes, so that it does not undo the write of an agent.
    fn edit(&self, project: &str, id: &str, edit: &TaskEdit) -> Result<()>;

    /// Moves the task from project `from` to project `to`, which is in this back-end too, and
    /// returns it under its new ID. It fails when [`check_movable`] does.
    fn move_task(&self, from: &str, id: &str, to: &Project) -> Result<Task>;

    /// Deletes the task, in a way that the user can undo outside maestro. It fails when
    /// [`check_deletable`] does.
    fn delete(&self, project: &str, id: &str) -> Result<()>;

    /// Returns the path of the task's own file, when an edit of that file is an edit of the task.
    /// Without one, the user edits a copy, and [`TaskBackend::edit`] gets the changes.
    fn file(&self, _project: &str, _id: &str) -> Option<PathBuf> {
        None
    }
}

/// Checks a change against the projects as they are. A [`ProjectBackend`] calls it right before it
/// writes, when no other process can write them.
pub type ProjectCheck<'a> = &'a dyn Fn(&Config) -> Result<()>;

/// Holds the projects. maestro has one, because an entry names the back-end of the project's tasks.
pub trait ProjectBackend: Send + Sync {
    /// Reads the projects, sorted by name.
    fn load(&self) -> Result<Config>;

    /// Adds project `p` when `check` passes, and returns the projects with it.
    fn add(&self, p: Project, check: ProjectCheck) -> Result<Config>;

    /// Changes the entry of project `name` when `check` passes, and returns the projects with the
    /// change. An unknown project is an error, before `check`.
    fn edit(&self, name: &str, edit: &ProjectEdit, check: ProjectCheck) -> Result<Config>;
}

/// A new value, and the value that the user saw when they changed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change<T> {
    pub from: T,
    pub to: T,
}

impl<T: Clone + PartialEq> Change<T> {
    fn between(from: &T, to: &T) -> Option<Change<T>> {
        (from != to).then(|| Change {
            from: from.clone(),
            to: to.clone(),
        })
    }
}

/// The changes to a task. `None` leaves a field as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskEdit {
    pub title: Option<Change<String>>,
    pub status: Option<Change<Status>>,
    pub description: Option<Change<String>>,
    pub checklist: Option<Change<Vec<ChecklistItem>>>,
    /// The CLI of the task's agent. `None` in the change follows the project.
    pub agent: Option<Change<Option<AgentCli>>>,
}

impl TaskEdit {
    /// Returns the changes that make `from` into `to`.
    pub fn between(from: &Task, to: &Task) -> TaskEdit {
        TaskEdit {
            title: Change::between(&from.title, &to.title),
            status: Change::between(&from.status, &to.status),
            description: Change::between(&from.description, &to.description),
            checklist: Change::between(&from.checklist, &to.checklist),
            agent: Change::between(&from.agent, &to.agent),
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == TaskEdit::default()
    }

    /// Fails when a field to change is no longer what the user saw in `current`, the task as it is
    /// now. A field that already has the new value passes.
    pub fn check(&self, current: &Task) -> Result<()> {
        fn stale<T: PartialEq>(change: &Option<Change<T>>, now: &T) -> bool {
            change
                .as_ref()
                .is_some_and(|c| c.from != *now && c.to != *now)
        }
        let stale: Vec<&str> = [
            ("title", stale(&self.title, &current.title)),
            ("status", stale(&self.status, &current.status)),
            (
                "description",
                stale(&self.description, &current.description),
            ),
            ("checklist", stale(&self.checklist, &current.checklist)),
            ("agent", stale(&self.agent, &current.agent)),
        ]
        .into_iter()
        .filter_map(|(field, stale)| stale.then_some(field))
        .collect();
        if stale.is_empty() {
            return Ok(());
        }
        Err(Error::other(format!(
            "the {} changed during the edit",
            stale.join(" and the ")
        )))
    }

    /// Makes the changes to `t`.
    pub fn apply(&self, t: &mut Task) {
        if let Some(c) = &self.title {
            t.title.clone_from(&c.to);
        }
        if let Some(c) = &self.status {
            t.status.clone_from(&c.to);
        }
        if let Some(c) = &self.description {
            t.description.clone_from(&c.to);
        }
        if let Some(c) = &self.checklist {
            t.checklist.clone_from(&c.to);
        }
        if let Some(c) = &self.agent {
            t.agent = c.to;
        }
    }

    /// The edit without its change of the agent, which some back-ends keep apart from the text.
    pub(super) fn text_only(&self) -> TaskEdit {
        TaskEdit {
            agent: None,
            ..self.clone()
        }
    }
}

/// Fails when task `t` may not change project. An agent works on a task in progress, in a worktree
/// of the project's repo.
pub fn check_movable(t: &Task) -> Result<()> {
    check_not_started(t, "only todo and backlog tasks change project")
}

/// Fails when task `t` may not be deleted. A done task leaves the list by itself.
pub fn check_deletable(t: &Task) -> Result<()> {
    check_not_started(t, "only todo and backlog tasks are deleted")
}

fn check_not_started(t: &Task, why: &str) -> Result<()> {
    if t.status == Status::Todo || t.status == Status::Backlog {
        return Ok(());
    }
    Err(Error::other(format!("{} is {}: {why}", t.id, t.status)))
}

/// Returns the ID of a new task: `prefix`, followed by one more than the highest number that `ids`
/// has with it.
pub fn next_id(ids: &[String], prefix: &str) -> String {
    let highest = ids
        .iter()
        .filter_map(|id| split_id(id))
        .filter(|(p, _)| *p == prefix)
        .filter_map(|(_, number)| number.parse::<i64>().ok())
        .max()
        .unwrap_or(0);
    // Go's int wraps past its maximum; so does this.
    format!("{prefix}-{}", highest.wrapping_add(1))
}
