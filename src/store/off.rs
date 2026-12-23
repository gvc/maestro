//! The back-end of a project whose back-end plugin is off in `config.yml`. maestro runs none of the
//! plugin's code: the task files of the project work as before, the rest of its tasks do not show,
//! and it takes no new task.

use std::path::PathBuf;

use super::backend::{Backend, TaskBackend, TaskEdit};
use super::files::Files;
use super::{AgentCli, CONFIG_FILE, Project, Status, Task};
use crate::error::{Error, Result};

pub(super) struct Off {
    pub files: Files,
    /// The back-end that the project names.
    pub backend: Backend,
}

impl Off {
    /// Why project `project` has only its task files.
    fn why(&self, project: &str) -> Error {
        Error::other(format!(
            "project {project} keeps its tasks in {}, and plugin {} is off in {CONFIG_FILE}",
            self.backend.place(),
            self.backend.name()
        ))
    }
}

impl TaskBackend for Off {
    fn ids(&self, project: &str) -> Result<Vec<String>> {
        self.files.ids(project)
    }

    /// The error says why the other tasks are missing.
    fn list(&self, project: &str) -> (Vec<Task>, Option<Error>) {
        let mut errs = Vec::new();
        // A project that never had a task in a file has no directory for them.
        let tasks = if self.files.dir(project).exists() {
            let (tasks, err) = self.files.list(project);
            errs.extend(err);
            tasks
        } else {
            Vec::new()
        };
        errs.push(self.why(project));
        (tasks, Error::join(errs))
    }

    fn get(&self, project: &str, id: &str) -> Result<Task> {
        self.files.get(project, id)
    }

    fn create(
        &self,
        p: &Project,
        _title: &str,
        _description: &str,
        _status: &Status,
        _agent: Option<AgentCli>,
    ) -> Result<Task> {
        Err(self.why(&p.name))
    }

    fn set_status(&self, project: &str, id: &str, status: &Status) -> Result<()> {
        self.files.set_status(project, id, status)
    }

    fn set_checked(&self, project: &str, id: &str, n: usize, done: bool) -> Result<()> {
        self.files.set_checked(project, id, n, done)
    }

    fn add_comment(&self, project: &str, id: &str, text: &str) -> Result<()> {
        self.files.add_comment(project, id, text)
    }

    fn edit(&self, project: &str, id: &str, edit: &TaskEdit) -> Result<()> {
        self.files.edit(project, id, edit)
    }

    /// The store moves a task file itself, to a project whose new tasks are files.
    fn move_task(&self, from: &str, _id: &str, _to: &Project) -> Result<Task> {
        Err(self.why(from))
    }

    fn delete(&self, project: &str, id: &str) -> Result<()> {
        self.files.delete(project, id)
    }

    fn file(&self, project: &str, id: &str) -> Option<PathBuf> {
        let path = self.files.path(project, id);
        path.exists().then_some(path)
    }
}
