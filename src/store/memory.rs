//! Back-ends in memory, for tests. They show that nothing but the default back-ends needs files.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use super::backend::{
    ProjectBackend, ProjectCheck, TaskBackend, TaskEdit, check_deletable, check_movable, next_id,
};
use super::{AgentCli, Clock, Comment, Config, Project, ProjectEdit, Status, Task};
use crate::error::{Error, ErrorKind, Result};

/// Tasks in memory, by project.
pub(crate) struct MemoryTasks {
    now: Clock,
    tasks: Mutex<BTreeMap<String, Vec<Task>>>,
}

impl MemoryTasks {
    pub fn new(now: Clock) -> Arc<MemoryTasks> {
        Arc::new(MemoryTasks {
            now,
            tasks: Mutex::default(),
        })
    }

    /// Changes the task with `change`, which makes no change when it fails.
    fn update(
        &self,
        project: &str,
        id: &str,
        change: impl FnOnce(&mut Task) -> Result<()>,
    ) -> Result<()> {
        let mut tasks = self.tasks.lock().unwrap();
        let task = tasks
            .get_mut(project)
            .and_then(|tasks| tasks.iter_mut().find(|t| t.id == id))
            .ok_or_else(|| unknown(project, id))?;
        change(task).map_err(|e| e.wrap(format_args!("task {id}")))
    }

    fn set(&self, t: &mut Task, status: &Status) {
        if *status != Status::Done {
            t.done = None;
        } else if t.status != Status::Done {
            t.done = Some((self.now)());
        }
        t.status = status.clone();
    }
}

fn unknown(project: &str, id: &str) -> Error {
    Error::new(
        ErrorKind::NotFound,
        format!("unknown task {id} in project {project}"),
    )
}

fn ids(tasks: &[Task]) -> Vec<String> {
    tasks.iter().map(|t| t.id.clone()).collect()
}

impl TaskBackend for MemoryTasks {
    fn ids(&self, project: &str) -> Result<Vec<String>> {
        Ok(ids(&self.list(project).0))
    }

    fn list(&self, project: &str) -> (Vec<Task>, Option<Error>) {
        let tasks = self.tasks.lock().unwrap();
        (tasks.get(project).cloned().unwrap_or_default(), None)
    }

    fn get(&self, project: &str, id: &str) -> Result<Task> {
        let (tasks, _) = self.list(project);
        tasks
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| unknown(project, id))
    }

    fn create(
        &self,
        project: &Project,
        title: &str,
        description: &str,
        status: &Status,
        agent: Option<AgentCli>,
    ) -> Result<Task> {
        let mut tasks = self.tasks.lock().unwrap();
        let tasks = tasks.entry(project.name.clone()).or_default();
        let now = (self.now)();
        let task = Task {
            id: next_id(&ids(tasks), &project.prefix),
            title: title.into(),
            status: status.clone(),
            project: project.name.clone(),
            created: Some(now.clone()),
            done: (*status == Status::Done).then_some(now),
            description: description.into(),
            checklist: Vec::new(),
            comments: Vec::new(),
            agent,
            issue: None,
            link: None,
            raw: Vec::new(),
        };
        tasks.push(task.clone());
        Ok(task)
    }

    fn set_status(&self, project: &str, id: &str, status: &Status) -> Result<()> {
        self.update(project, id, |t| {
            self.set(t, status);
            Ok(())
        })
    }

    fn set_checked(&self, project: &str, id: &str, n: usize, done: bool) -> Result<()> {
        self.update(project, id, |t| {
            let count = t.checklist.len();
            let item = n.checked_sub(1).and_then(|i| t.checklist.get_mut(i));
            let item = item.ok_or_else(|| {
                Error::other(format!("no checklist item {n}: the checklist has {count}"))
            })?;
            item.done = done;
            Ok(())
        })
    }

    fn add_comment(&self, project: &str, id: &str, text: &str) -> Result<()> {
        self.update(project, id, |t| {
            if text.trim().is_empty() {
                return Err(Error::other("comment is empty"));
            }
            t.comments.push(Comment {
                time: (self.now)(),
                author: String::new(),
                text: text.trim().into(),
            });
            Ok(())
        })
    }

    fn edit(&self, project: &str, id: &str, edit: &TaskEdit) -> Result<()> {
        self.update(project, id, |t| {
            edit.check(t)?;
            if let Some(status) = &edit.status {
                self.set(t, &status.to);
            }
            edit.apply(t);
            Ok(())
        })
    }

    fn move_task(&self, from: &str, id: &str, to: &Project) -> Result<Task> {
        let mut task = self.get(from, id)?;
        check_movable(&task)?;
        let mut tasks = self.tasks.lock().unwrap();
        let there = tasks.entry(to.name.clone()).or_default();
        task.id = next_id(&ids(there), &to.prefix);
        task.project.clone_from(&to.name);
        there.push(task.clone());
        tasks.entry(from.into()).or_default().retain(|t| t.id != id);
        Ok(task)
    }

    fn delete(&self, project: &str, id: &str) -> Result<()> {
        check_deletable(&self.get(project, id)?)?;
        let mut tasks = self.tasks.lock().unwrap();
        tasks
            .entry(project.into())
            .or_default()
            .retain(|t| t.id != id);
        Ok(())
    }
}

/// Projects in memory, sorted by name.
#[derive(Default)]
pub(crate) struct MemoryProjects(Mutex<Config>);

impl ProjectBackend for MemoryProjects {
    fn load(&self) -> Result<Config> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn add(&self, p: Project, check: ProjectCheck) -> Result<Config> {
        let mut config = self.0.lock().unwrap();
        check(&config)?;
        config.projects.push(p);
        config.projects.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(config.clone())
    }

    fn edit(&self, name: &str, edit: &ProjectEdit, check: ProjectCheck) -> Result<Config> {
        let mut config = self.0.lock().unwrap();
        let Some(at) = config.projects.iter().position(|p| p.name == name) else {
            return Err(Error::other(format!("no project {name}")));
        };
        check(&config)?;
        edit.apply(&mut config.projects[at], "");
        Ok(config.clone())
    }
}
