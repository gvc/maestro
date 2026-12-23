//! Reads and writes maestro's projects and tasks in their back-ends, and its launch records and agent
//! files under the maestro home directory (`~/.maestro` by default), where the default back-ends keep
//! their files too.

mod agent;
mod backend;
mod config;
mod draft;
mod edit;
mod files;
mod github;
mod home;
mod issue;
mod launch;
mod lock;
mod look;
#[cfg(test)]
pub(crate) mod memory;
mod moves;
mod off;
mod project;
pub(crate) mod record;
mod review;
mod service;
mod task;
mod todoist;
mod yaml;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jiff::ZonedDateTime;

pub use agent::{AGENTS_DIR, Agent, AgentState};
pub use backend::{Backend, Change, ProjectBackend, ProjectCheck, TaskBackend, TaskEdit};
pub use config::{
    AgentCli, CONFIG_FILE, Config, DEFAULT_KEEP_DONE_DAYS, PluginSetting, Project, TEMP_DIR,
    TEMP_PREFIX, TEMP_PROJECT, default_prefix, load_config, parse_config, temp_dir,
};
pub use draft::{Draft, EDITS_DIR};
pub use files::{DELETED_DIR, PROJECTS_DIR};
pub use github::ISSUES_DIR;
pub use home::{HOME_ENV, home};
pub(crate) use launch::launched_error;
pub use launch::{Cleanup, LAUNCHES_DIR, Launch, PrPane, RexPane};
pub use lock::HomeLock;
pub use look::{LOOK_FILE, Look};
pub use project::ProjectEdit;
pub use review::REVIEWS_DIR;
pub(crate) use task::CHECKLIST_HEADING;
pub use task::{ChecklistItem, Comment, IssueRef, Status, Task, parse, valid_id};
pub use todoist::TODOIST_DIR;

use crate::error::{Error, ErrorKind, Result, quote};
use crate::{gh, todoist as service_todoist};
use config::{PREFIX_PATTERN, PROJECT_NAME_PATTERN, valid_prefix, valid_project_name};
use files::Files;
use github::Github;
use launch::check_record_key;
use off::Off;
use todoist::Todoist;

const LOCK_FILE: &str = ".lock";

/// The file, inside the maestro home, that holds the user's Todoist API token.
pub const TODOIST_TOKEN_FILE: &str = "todoist-token";

/// A clock: returns the current time.
pub type Clock = Arc<dyn Fn() -> ZonedDateTime + Send + Sync>;

/// Returns the time of `clock`, or the system's without one.
fn now(clock: &Option<Clock>) -> ZonedDateTime {
    match clock {
        Some(now) => now(),
        None => ZonedDateTime::now(),
    }
}

/// Reads and writes the projects and tasks in their back-ends, and the records under a maestro home.
#[derive(Clone)]
pub struct Store {
    pub home: PathBuf,
    /// The user's home directory: a leading `~` in a `config.yml` path stands for it.
    pub user_home: String,
    /// Dates new tasks, comments and agent states. `None` means the system clock in the local time
    /// zone.
    pub now: Option<Clock>,
    /// Runs gh for the projects whose tasks are GitHub issues. Set it before
    /// [`Store::open_backends`].
    pub gh: gh::Client,
    /// Calls Todoist for the projects whose tasks are there. Set it before
    /// [`Store::open_backends`].
    pub todoist: service_todoist::Client,
    /// The back-end of the projects whose tasks are GitHub issues. `None` without such a project.
    github: Option<Arc<Github>>,
    /// The same for the projects whose tasks are in Todoist.
    todoist_tasks: Option<Arc<Todoist>>,
    /// The back-end of each project whose tasks are not in files.
    task_backends: BTreeMap<String, Arc<dyn TaskBackend>>,
    /// The projects whose back-end [`Store::open_backends`] opened.
    opened: BTreeSet<String>,
    /// The back-end of the projects. `None` means `config.yml`.
    project_backend: Option<Arc<dyn ProjectBackend>>,
}

impl Store {
    /// Returns a store for the given maestro home.
    pub fn new(home: impl Into<PathBuf>) -> Store {
        let home = home.into();
        Store {
            user_home: String::new(),
            now: None,
            gh: gh::Client::default(),
            todoist: service_todoist::Client {
                token_file: home.join(TODOIST_TOKEN_FILE),
                ..service_todoist::Client::default()
            },
            github: None,
            todoist_tasks: None,
            task_backends: BTreeMap::new(),
            opened: BTreeSet::new(),
            project_backend: None,
            home,
        }
    }

    fn now(&self) -> ZonedDateTime {
        now(&self.now)
    }

    /// Returns the back-end of the tasks of `project`.
    fn tasks_of(&self, project: &str) -> Arc<dyn TaskBackend> {
        match self.task_backends.get(project) {
            Some(backend) => Arc::clone(backend),
            None => Arc::new(self.files()),
        }
    }

    /// The default back-end. It is made for each use, because it takes the store's home and clock.
    fn files(&self) -> Files {
        Files {
            home: self.home.clone(),
            now: self.now.clone(),
        }
    }

    /// Opens the back-end that each project of `cfg` names. Tasks of a project that is not in `cfg`
    /// are in files. A project whose back-end plugin is off in `cfg` has only its task files, and
    /// maestro runs none of the plugin's code. When the projects or the plugins changed, call it
    /// again: the clones of this store that were made after the first call follow the projects.
    pub fn open_backends(&mut self, cfg: &Config) {
        // What an earlier call opened, for projects that may be gone from `cfg` or name another
        // back-end now.
        for name in std::mem::take(&mut self.opened) {
            self.task_backends.remove(&name);
        }
        let off = |b: Backend| Backend::PLUGINS.contains(&b) && !cfg.plugin_on(b.name());
        for p in &cfg.projects {
            if p.backend == Backend::Files {
                self.task_backends.remove(&p.name);
            } else if off(p.backend) {
                let backend = Arc::new(Off {
                    files: self.files(),
                    backend: p.backend,
                });
                self.assign(&(backend as _), [&p.name]);
            }
        }
        let of = |backend: Backend| -> BTreeMap<String, Project> {
            let projects = cfg.projects.iter();
            let projects = projects.filter(|p| p.backend == backend && !off(backend));
            projects.map(|p| (p.name.clone(), p.clone())).collect()
        };
        let issues = of(Backend::Github);
        if !issues.is_empty() || self.github.is_some() {
            let (files, gh) = (self.files(), self.gh.clone());
            let github = self
                .github
                .get_or_insert_with(|| Arc::new(Github::new(files, gh)));
            github.set_projects(issues.clone());
            let backend = Arc::clone(github) as _;
            self.assign(&backend, issues.keys());
        }
        let items = of(Backend::Todoist);
        if !items.is_empty() || self.todoist_tasks.is_some() {
            let (files, client) = (self.files(), self.todoist.clone());
            let todoist = self
                .todoist_tasks
                .get_or_insert_with(|| Arc::new(Todoist::new(files, client)));
            todoist.set_projects(items.clone());
            let backend = Arc::clone(todoist) as _;
            self.assign(&backend, items.keys());
        }
    }

    /// Gives `backend` the projects `names`, until the next [`Store::open_backends`].
    fn assign<'a>(
        &mut self,
        backend: &Arc<dyn TaskBackend>,
        names: impl IntoIterator<Item = &'a String>,
    ) {
        for name in names {
            self.task_backends.insert(name.clone(), Arc::clone(backend));
            self.opened.insert(name.clone());
        }
    }

    /// Checks `token` with Todoist, keeps it for the calls of every maestro on this computer, and
    /// returns its user and their projects.
    pub fn login_todoist(
        &self,
        token: &str,
    ) -> Result<(service_todoist::User, Vec<service_todoist::Project>)> {
        let account = self.todoist.account(todoist::deadline(), token)?;
        create_dir_all(&self.home)?;
        todoist::forget_others(&self.home, &account.0.id)?;
        write_atomic(&self.todoist.token_file, token.as_bytes(), 0o600)?;
        Ok(account)
    }

    /// Keeps the tasks of `project` in `backend`.
    pub fn set_task_backend(&mut self, project: &str, backend: Arc<dyn TaskBackend>) {
        self.task_backends.insert(project.to_owned(), backend);
    }

    /// Reads the issues of `project` into the cache, after the read that a list started.
    #[cfg(test)]
    pub(crate) fn read_issues(&self, project: &str) -> Result<()> {
        let github = self.github.as_ref().unwrap();
        github.settle(project);
        github.read(project)
    }

    /// Reads the tasks of `project` from Todoist into the cache, after the read that a list started.
    #[cfg(test)]
    pub(crate) fn read_todoist(&self, project: &str) -> Result<()> {
        let todoist = self.todoist_tasks.as_ref().unwrap();
        todoist.wait(project);
        todoist.read(project)
    }

    /// Returns the path of the file of task `id` in `project`. The file may not exist.
    #[cfg(test)]
    pub(crate) fn task_path(&self, project: &str, id: &str) -> PathBuf {
        self.files().path(project, id)
    }

    /// Returns the project of task `id`.
    pub fn find(&self, id: &str) -> Result<String> {
        if !valid_id(id) {
            return Err(Error::new(
                ErrorKind::InvalidId,
                format!("invalid task ID {}: want the form ABC-12", quote(id)),
            ));
        }
        let mut found: Option<String> = None;
        let mut errs = Vec::new();
        for p in self.project_names()? {
            match self.tasks_of(&p).ids(&p) {
                Ok(ids) if !ids.iter().any(|i| i == id) => {}
                Ok(_) => {
                    if let Some(project) = &found {
                        return Err(Error::new(
                            ErrorKind::Ambiguous,
                            format!(
                                "task ID found in several projects: {id} is in {project} and {p}"
                            ),
                        ));
                    }
                    found = Some(p);
                }
                Err(err) => errs.push(err),
            }
        }
        // A project that cannot be read does not hide the tasks of the others.
        match (found, Error::join(errs)) {
            (Some(project), _) => Ok(project),
            (None, Some(err)) => Err(err.wrap(format_args!("find task {id}"))),
            (None, None) => Err(Error::new(
                ErrorKind::NotFound,
                format!("unknown task {id}"),
            )),
        }
    }

    /// Returns the names of the projects that can hold tasks, sorted: those with a folder of task
    /// files, in `config.yml` or not, and those with another back-end.
    fn project_names(&self) -> Result<Vec<String>> {
        let mut names = self.files().projects()?;
        names.extend(self.task_backends.keys().cloned());
        names.sort();
        names.dedup();
        Ok(names)
    }

    /// Reads the task with the given ID.
    pub fn get(&self, id: &str) -> Result<Task> {
        let project = self.find(id)?;
        self.tasks_of(&project).get(&project, id)
    }

    /// Reads every task of every project, sorted by project, then by ID number. A task that cannot
    /// be read is left out, and its error is joined into the returned error.
    pub fn list(&self) -> (Vec<Task>, Option<Error>) {
        let projects = match self.project_names() {
            Ok(projects) => projects,
            Err(err) => return (Vec::new(), Some(err)),
        };
        let mut tasks = Vec::new();
        let mut errs = Vec::new();
        for p in projects {
            let (in_project, err) = self.tasks_of(&p).list(&p);
            tasks.extend(in_project);
            errs.extend(err);
        }
        (tasks, Error::join(errs))
    }

    /// Makes a task in the project and returns it, with the ID that its back-end gave it. Its agent
    /// runs the project's CLI.
    pub fn create(
        &self,
        p: &Project,
        title: &str,
        description: &str,
        status: Status,
    ) -> Result<Task> {
        self.create_with(p, title, description, status, None)
    }

    /// Makes a task as [`Store::create`] does, whose agent runs `agent`, or the project's CLI with
    /// `None`. A task that names the project's CLI follows the project, as one that names none.
    pub fn create_with(
        &self,
        p: &Project,
        title: &str,
        description: &str,
        status: Status,
        agent: Option<AgentCli>,
    ) -> Result<Task> {
        let title = title.trim();
        check_title(title)?;
        check_status(&status)?;
        let agent = agent.filter(|cli| *cli != p.agent);
        self.tasks_of(&p.name)
            .create(p, title, description.trim(), &status, agent)
    }

    /// Changes the status of the task. A task that becomes done gets the time, so the Done view knows
    /// how long to keep it. A task already done keeps its done time.
    pub fn set_status(&self, id: &str, status: Status) -> Result<()> {
        check_status(&status)?;
        let project = self.find(id)?;
        self.tasks_of(&project).set_status(&project, id, &status)
    }

    /// Ticks (`done`) or clears checklist item `n` of the task, counting from 1.
    pub fn set_checked(&self, id: &str, n: usize, done: bool) -> Result<()> {
        let project = self.find(id)?;
        self.tasks_of(&project).set_checked(&project, id, n, done)
    }

    /// Appends a comment, dated now, to the task.
    pub fn add_comment(&self, id: &str, text: &str) -> Result<()> {
        let project = self.find(id)?;
        self.tasks_of(&project).add_comment(&project, id, text)
    }

    /// Makes the changes of `edit` to the task. It fails when a field to change is no longer what the
    /// user saw (see [`TaskEdit::check`]).
    ///
    /// A task with a launch record keeps its agent CLI: its agent runs that one, and resumes the
    /// session of that one.
    pub fn edit_task(&self, id: &str, edit: &TaskEdit) -> Result<()> {
        if let Some(title) = &edit.title {
            check_title(&title.to)?;
        }
        if let Some(status) = &edit.status {
            check_status(&status.to)?;
        }
        if edit.is_empty() {
            return Ok(());
        }
        let project = self.find(id)?;
        self.check_agent_change(&project, id, edit)?;
        self.tasks_of(&project).edit(&project, id, edit)
    }

    /// Refuses an edit that changes the agent CLI of a task with a launch record.
    fn check_agent_change(&self, project: &str, id: &str, edit: &TaskEdit) -> Result<()> {
        if edit.agent.as_ref().is_some_and(|c| c.from != c.to) && self.has_launch(project, id)? {
            return Err(Error::new(
                ErrorKind::Launched,
                format!("{id} is launched: its agent keeps its CLI"),
            ));
        }
        Ok(())
    }

    /// Moves the todo or backlog task `id` from project `from` to project `to`, and returns the
    /// task under its new ID. Go names this `Move`; `move` is a Rust keyword.
    ///
    /// A task with a launch record does not move: its worktree, branch and agent state are filed
    /// under its old ID. Nor does a task move to another back-end: a task in a file moves to a
    /// project whose new tasks are in files, an issue to one whose new tasks are issues, and a Todoist
    /// task to one whose new tasks are there.
    pub fn move_task(&self, from: &str, id: &str, to: &Project) -> Result<Task> {
        check_record_key(from, id)?;
        if !valid_project_name(&to.name) {
            return Err(Error::other(format!(
                "project name {} must match {PROJECT_NAME_PATTERN}",
                quote(&to.name)
            )));
        }
        if !valid_prefix(&to.prefix) {
            return Err(Error::other(format!(
                "prefix {} must match {PREFIX_PATTERN}",
                quote(&to.prefix)
            )));
        }
        if to.name == from {
            return Err(Error::other(format!("{id} is already in project {from}")));
        }
        let same_backend = match [from, &to.name].map(|p| self.task_backends.get(p)) {
            [None, None] => true,
            [Some(a), Some(b)] => Arc::ptr_eq(a, b),
            _ => false,
        };
        // A project with another back-end may still have tasks in files.
        let in_file = self.tasks_of(from).file(from, id).is_some();
        let to_files = !self.task_backends.contains_key(&to.name);
        if in_file && !to_files && same_backend {
            return Err(Error::other(format!(
                "{id} is in a file, and project {} keeps new tasks elsewhere",
                to.name
            )));
        }
        if !same_backend && !(in_file && to_files) {
            return Err(Error::other(format!(
                "projects {from} and {} keep their tasks in different back-ends",
                to.name
            )));
        }
        if self.has_launch(from, id)? {
            return Err(launched_error(id));
        }
        if in_file {
            return self.files().move_task(from, id, to);
        }
        self.tasks_of(from).move_task(from, id, to)
    }

    /// Deletes the todo or backlog task `id` of `project`. The user can undo it: see
    /// [`DELETED_DIR`], the closed issues of a GitHub repository, and the completed tasks of Todoist.
    ///
    /// A task with a launch record stays: its worktree, branch and agent would have no task.
    pub fn delete_task(&self, project: &str, id: &str) -> Result<()> {
        check_record_key(project, id)?;
        if self.has_launch(project, id)? {
            return Err(launched_error(id));
        }
        self.tasks_of(project).delete(project, id)
    }
}

fn check_title(title: &str) -> Result<()> {
    if title.is_empty() {
        return Err(Error::other("title is required"));
    }
    if title.contains(['\r', '\n']) {
        return Err(Error::other("title must be a single line"));
    }
    Ok(())
}

fn check_status(status: &Status) -> Result<()> {
    if status.valid() {
        return Ok(());
    }
    Err(Error::other(format!(
        "invalid status {}",
        quote(status.as_str())
    )))
}

/// The order of task IDs within a project: by prefix, then by number, whatever its suffix. A number
/// too large for Go's int reads as its maximum, as `strconv.Atoi` clamps it.
fn id_order(id: &str) -> (&str, i64) {
    let (prefix, number) = task::split_id(id).unwrap_or((id, "0"));
    (prefix, number.parse().unwrap_or(i64::MAX))
}

/// Returns the entries of `dir` sorted by name, as Go's `os.ReadDir`: each name and whether it is
/// a directory (a symlink is not). Names that are not UTF-8 are left out: no project or task can
/// have one.
fn read_dir(dir: &Path) -> Result<Vec<(String, bool)>> {
    let err = |e: io::Error| Error::path("open", dir, &e);
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(err)? {
        let entry = entry.map_err(err)?;
        let is_dir = entry.file_type().map_err(err)?.is_dir();
        if let Ok(name) = entry.file_name().into_string() {
            entries.push((name, is_dir));
        }
    }
    entries.sort();
    Ok(entries)
}

/// Creates `dir` and its parents with mode 0755 (before the umask), as Go's `os.MkdirAll`.
fn create_dir_all(dir: &Path) -> Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(dir)
        .map_err(|e| Error::path("mkdir", dir, &e))
}

/// An exclusive flock on a directory's lock file, released on drop.
struct DirLock(File);

impl DirLock {
    fn new(dir: &Path) -> Result<DirLock> {
        let path = dir.join(LOCK_FILE);
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o644)
            .open(&path)
            .map_err(|e| Error::path("open", &path, &e))?;
        file.lock().map_err(|e| {
            Error::other(format!(
                "lock {}: {}",
                dir.display(),
                crate::error::reason(&e)
            ))
        })?;
        Ok(DirLock(file))
    }
}

impl Drop for DirLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Writes `data` to a temporary file in the target's directory, then renames it over the target.
/// The file gets mode `perm`, whatever the umask.
fn write_atomic(path: &Path, data: &[u8], perm: u32) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let base = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    let (mut tmp, tmp_path) = create_temp(dir, &format!(".{base}.tmp-"), "")?;
    let written = (|| {
        tmp.write_all(data)
            .map_err(|e| Error::path("write", &tmp_path, &e))?;
        tmp.set_permissions(Permissions::from_mode(perm))
            .map_err(|e| Error::path("chmod", &tmp_path, &e))?;
        tmp.sync_all()
            .map_err(|e| Error::path("sync", &tmp_path, &e))?;
        drop(tmp);
        fs::rename(&tmp_path, path).map_err(|e| Error::rename(&tmp_path, path, &e))
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    written
}

/// Creates a new file named `prefix`, a random number and `suffix` in `dir`, mode 0600, as Go's
/// `os.CreateTemp`.
fn create_temp(dir: &Path, prefix: &str, suffix: &str) -> Result<(File, PathBuf)> {
    for _ in 0..10_000 {
        // A fresh RandomState is randomly keyed: its hash of nothing is a random number.
        let random = RandomState::new().hash_one(()) as u32;
        let path = dir.join(format!("{prefix}{random}{suffix}"));
        match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(file) => return Ok((file, path)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(Error::path("open", &path, &e)),
        }
    }
    Err(Error::other(format!(
        "createtemp {}*{suffix}: file already exists",
        dir.join(prefix).display()
    )))
}
