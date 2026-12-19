//! The default back-end: one Markdown file per task, under the maestro home.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};

use super::backend::{TaskBackend, TaskEdit, check_deletable, next_id};
use super::{
    AgentCli, Clock, DirLock, Project, Status, Task, config, create_dir_all, edit, id_order, parse,
    read_dir, task, valid_id, write_atomic, yaml,
};
use crate::error::{Error, ErrorKind, Result};

/// The directory, inside the maestro home, that holds one directory of task files per project.
pub const PROJECTS_DIR: &str = "projects";

/// The directory, inside the maestro home, that holds the files of deleted tasks, one directory
/// per project as in [`PROJECTS_DIR`]. maestro only writes to it: the user can put a file back.
pub const DELETED_DIR: &str = "deleted";

/// The task files under a maestro home. The project of a task is the name of the directory that
/// holds its file, and its ID is the name of the file.
pub(super) struct Files {
    pub home: PathBuf,
    /// Dates new tasks and comments. `None` means the system clock.
    pub now: Option<Clock>,
}

impl Files {
    pub fn dir(&self, project: &str) -> PathBuf {
        self.home.join(PROJECTS_DIR).join(project)
    }

    fn deleted_dir(&self, project: &str) -> PathBuf {
        self.home.join(DELETED_DIR).join(project)
    }

    /// Returns the ID of every task file that `project` has or had: an ID is not used again after
    /// its task is deleted, because other text may still name it.
    pub fn used_ids(&self, project: &str) -> Result<Vec<String>> {
        let mut ids = ids_in(&self.dir(project))?;
        ids.extend(ids_in(&self.deleted_dir(project))?);
        Ok(ids)
    }

    /// Returns the path of the file of task `id` in `project`. The file may not exist.
    pub fn path(&self, project: &str, id: &str) -> PathBuf {
        self.dir(project).join(format!("{id}.md"))
    }

    /// Returns the names of the project directories, sorted.
    pub fn projects(&self) -> Result<Vec<String>> {
        let entries = match read_dir(&self.home.join(PROJECTS_DIR)) {
            Err(err) if err.kind() == ErrorKind::NotExist => return Ok(Vec::new()),
            entries => entries?,
        };
        Ok(entries
            .into_iter()
            .filter(|(name, is_dir)| *is_dir && config::valid_project_name(name))
            .map(|(name, _)| name)
            .collect())
    }

    /// Applies `edit` to the task file while holding its project's lock. The file is rewritten
    /// only when its content changes.
    fn update(
        &self,
        project: &str,
        id: &str,
        edit: impl FnOnce(&[u8]) -> Result<Vec<u8>>,
    ) -> Result<()> {
        let path = self.path(project, id);
        let _lock = DirLock::new(&self.dir(project))?;

        let perm = permissions(&path)?;
        let raw = fs::read(&path).map_err(|e| Error::path("open", &path, &e))?;
        let out = edit(&raw).map_err(|e| e.wrap(format_args!("task {id}")))?;
        if out == raw {
            return Ok(());
        }
        write_atomic(&path, &out, perm)
    }
}

impl TaskBackend for Files {
    fn ids(&self, project: &str) -> Result<Vec<String>> {
        ids_in(&self.dir(project))
    }

    fn list(&self, project: &str) -> (Vec<Task>, Option<Error>) {
        let dir = self.dir(project);
        let entries = match read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) => return (Vec::new(), Some(err)),
        };
        let mut tasks = Vec::new();
        let mut errs = Vec::new();
        for (name, is_dir) in entries {
            let Some(id) = name.strip_suffix(".md") else {
                continue;
            };
            if is_dir || !valid_id(id) {
                continue;
            }
            match read_task(&dir.join(&name), id, project) {
                Ok(t) => tasks.push(t),
                Err(err) => errs.push(err),
            }
        }
        tasks.sort_by(|a, b| id_order(&a.id).cmp(&id_order(&b.id)));
        (tasks, Error::join(errs))
    }

    fn get(&self, project: &str, id: &str) -> Result<Task> {
        read_task(&self.path(project, id), id, project)
    }

    fn create(
        &self,
        p: &Project,
        title: &str,
        description: &str,
        status: &Status,
        agent: Option<AgentCli>,
    ) -> Result<Task> {
        let dir = self.dir(&p.name);
        create_dir_all(&dir)?;
        let _lock = DirLock::new(&dir)?;

        let id = next_id(&self.used_ids(&p.name)?, &p.prefix);
        let now = super::now(&self.now);
        let content = render_task(title, status, &p.name, &now, description, agent);
        let path = new_file(&dir, &id)?;
        write_atomic(&path, &content, 0o644)?;
        read_task(&path, &id, &p.name)
    }

    /// Only the status line changes, except when the task becomes done: its done line then gets
    /// the time.
    fn set_status(&self, project: &str, id: &str, status: &Status) -> Result<()> {
        let now = super::now(&self.now);
        self.update(project, id, |raw| {
            with_status(raw, &parse(id, raw)?, status, &now)
        })
    }

    /// Only the item's box changes.
    fn set_checked(&self, project: &str, id: &str, n: usize, done: bool) -> Result<()> {
        self.update(project, id, |raw| edit::set_checked(raw, n, done))
    }

    fn add_comment(&self, project: &str, id: &str, text: &str) -> Result<()> {
        let now = super::now(&self.now);
        self.update(project, id, |raw| edit::append_comment(raw, &now, text))
    }

    /// The lines of the changed fields change, and no others. A text that would read back as
    /// something else, such as a description with a `## ` heading, is an error.
    fn edit(&self, project: &str, id: &str, changes: &TaskEdit) -> Result<()> {
        let now = super::now(&self.now);
        self.update(project, id, |raw| {
            let current = parse(id, raw)?;
            changes.check(&current)?;
            let mut out = raw.to_vec();
            if let Some(title) = &changes.title {
                out = edit::set_field(&out, "title", &title.to)?;
            }
            if let Some(status) = &changes.status {
                out = with_status(&out, &current, &status.to, &now)?;
            }
            if let Some(description) = &changes.description {
                out = edit::set_description(&out, &description.to)?;
            }
            if let Some(checklist) = &changes.checklist {
                out = edit::set_checklist(&out, &checklist.to)?;
            }
            if let Some(agent) = &changes.agent {
                out = match agent.to {
                    Some(cli) => edit::set_field(&out, AGENT_KEY, cli.name())?,
                    None => edit::remove_field(&out, AGENT_KEY)?,
                };
            }
            let mut want = current;
            changes.apply(&mut want);
            let got = parse(id, &out)?;
            if !got.same_text(&want) {
                return Err(Error::other("the file format cannot hold this text"));
            }
            Ok(out)
        })
    }

    /// The file keeps every byte but its project line.
    fn move_task(&self, from: &str, id: &str, to: &Project) -> Result<Task> {
        self.move_file(from, id, to)
    }

    /// The file moves to [`DELETED_DIR`] as it is.
    fn delete(&self, project: &str, id: &str) -> Result<()> {
        let path = self.path(project, id);
        let dst = self.deleted_dir(project);
        create_dir_all(&dst)?;
        let _lock = DirLock::new(&self.dir(project))?;

        check_deletable(&read_task(&path, id, project)?)?;
        let to = new_file(&dst, id)?;
        fs::rename(&path, &to).map_err(|e| Error::rename(&path, &to, &e))
    }

    fn file(&self, project: &str, id: &str) -> Option<PathBuf> {
        Some(self.path(project, id))
    }
}

/// Returns `raw`, the file of `current`, with its status line changed to `status`, and with a done
/// line when the task becomes done.
fn with_status(
    raw: &[u8],
    current: &Task,
    status: &Status,
    now: &ZonedDateTime,
) -> Result<Vec<u8>> {
    let out = edit::set_field(raw, "status", status.as_str())?;
    if *status != Status::Done || current.status == Status::Done {
        return Ok(out);
    }
    edit::set_time(&out, "done", now)
}

pub(super) fn read_task(path: &Path, id: &str, project: &str) -> Result<Task> {
    let data = fs::read(path).map_err(|e| Error::path("open", path, &e))?;
    let mut t = parse(id, &data)?;
    t.project = project.to_owned();
    if t.status == Status::Done && t.done.is_none() {
        // Marked done before maestro wrote the done key: the last write of the file is the best
        // guess.
        let modified = fs::metadata(path)
            .and_then(|m| m.modified())
            .map_err(|e| Error::path("stat", path, &e))?;
        let ts = Timestamp::try_from(modified).map_err(|e| Error::other(e.to_string()))?;
        t.done = Some(ZonedDateTime::new(ts, TimeZone::system()));
    }
    Ok(t)
}

/// Returns the mode bits of the file at `path`.
pub(super) fn permissions(path: &Path) -> Result<u32> {
    let meta = fs::metadata(path).map_err(|e| Error::path("stat", path, &e))?;
    Ok(meta.permissions().mode() & 0o777)
}

/// Returns the IDs that the names of the task files in `dir` hold. No directory holds none.
pub(super) fn ids_in(dir: &Path) -> Result<Vec<String>> {
    let entries = match read_dir(dir) {
        Err(err) if err.kind() == ErrorKind::NotExist => return Ok(Vec::new()),
        entries => entries?,
    };
    Ok(entries
        .iter()
        .filter_map(|(name, _)| name.strip_suffix(".md"))
        .filter(|id| task::split_id(id).is_some())
        .map(str::to_owned)
        .collect())
}

/// Returns the path of the file of a new task `id` in `dir`. It fails when there is one already.
pub(super) fn new_file(dir: &Path, id: &str) -> Result<PathBuf> {
    let path = dir.join(format!("{id}.md"));
    if fs::metadata(&path).is_ok() {
        return Err(Error::other(format!(
            "task file {} already exists",
            path.display()
        )));
    }
    Ok(path)
}

/// The front matter key of the CLI of a task's agent, when it is not its project's.
const AGENT_KEY: &str = "agent";

/// Returns the file of a new task. `title` is a single line.
fn render_task(
    title: &str,
    status: &Status,
    project: &str,
    created: &ZonedDateTime,
    description: &str,
    agent: Option<AgentCli>,
) -> Vec<u8> {
    let created = crate::gotime::format_rfc3339(created);
    let mut out = format!(
        "---\ntitle: {}\nstatus: {status}\nproject: {project}\ncreated: {created}\n",
        yaml::scalar(title)
    );
    if *status == Status::Done {
        out.push_str(&format!("done: {created}\n"));
    }
    if let Some(agent) = agent {
        out.push_str(&format!("{AGENT_KEY}: {agent}\n"));
    }
    out.push_str("---\n");
    if !description.is_empty() {
        out.push_str(&format!("\n{description}\n"));
    }
    out.into_bytes()
}
