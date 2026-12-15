//! Reads and writes maestro's configuration, task files, launch records and agent files under the
//! maestro home directory (`~/.maestro` by default).

mod agent;
mod config;
mod edit;
mod home;
mod launch;
mod look;
mod moves;
mod project;
pub(crate) mod record;
mod review;
mod task;
mod yaml;

#[cfg(test)]
mod tests;

use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};

pub use agent::{AGENTS_DIR, Agent, AgentState};
pub use config::{
    CONFIG_FILE, Config, DEFAULT_KEEP_DONE_DAYS, Project, default_prefix, load_config, parse_config,
};
pub use home::{HOME_ENV, home};
pub(crate) use launch::launched_error;
pub use launch::{Cleanup, LAUNCHES_DIR, Launch, PrPane, RexPane};
pub use look::{LOOK_FILE, Look};
pub use project::ProjectEdit;
pub use review::REVIEWS_DIR;
pub use task::{ChecklistItem, Comment, Status, Task, parse, valid_id};

use crate::error::{Error, ErrorKind, Result, quote};

/// The directory, inside the maestro home, that holds one directory of task files per project.
pub const PROJECTS_DIR: &str = "projects";

const LOCK_FILE: &str = ".lock";

/// A clock: returns the current time.
pub type Clock = Arc<dyn Fn() -> ZonedDateTime + Send + Sync>;

/// Reads and writes the task files under a maestro home.
#[derive(Clone)]
pub struct Store {
    pub home: PathBuf,
    /// The user's home directory: a leading `~` in a `config.yml` path stands for it.
    pub user_home: String,
    /// Dates new tasks, comments and agent states. `None` means the system clock in the local time
    /// zone.
    pub now: Option<Clock>,
}

impl Store {
    /// Returns a store for the given maestro home.
    pub fn new(home: impl Into<PathBuf>) -> Store {
        Store {
            home: home.into(),
            user_home: String::new(),
            now: None,
        }
    }

    fn now(&self) -> ZonedDateTime {
        match &self.now {
            Some(now) => now(),
            None => ZonedDateTime::now(),
        }
    }

    fn project_dir(&self, project: &str) -> PathBuf {
        self.home.join(PROJECTS_DIR).join(project)
    }

    /// Returns the path of the file of task `id` in `project`. The file may not exist.
    pub fn task_path(&self, project: &str, id: &str) -> PathBuf {
        self.project_dir(project).join(format!("{id}.md"))
    }

    /// Returns the path and project of the task file for `id`.
    pub fn find(&self, id: &str) -> Result<(PathBuf, String)> {
        if !valid_id(id) {
            return Err(Error::new(
                ErrorKind::InvalidId,
                format!("invalid task ID {}: want the form ABC-12", quote(id)),
            ));
        }
        let mut found: Option<(PathBuf, String)> = None;
        for p in self.project_names()? {
            let candidate = self.task_path(&p, id);
            if fs::metadata(&candidate).is_ok() {
                if let Some((_, project)) = &found {
                    return Err(Error::new(
                        ErrorKind::Ambiguous,
                        format!("task ID found in several projects: {id} is in {project} and {p}"),
                    ));
                }
                found = Some((candidate, p));
            }
        }
        found.ok_or_else(|| Error::new(ErrorKind::NotFound, format!("unknown task {id}")))
    }

    /// Returns the names of the project directories, sorted.
    fn project_names(&self) -> Result<Vec<String>> {
        let dir = self.home.join(PROJECTS_DIR);
        let entries = match read_dir(&dir) {
            Err(err) if err.kind() == ErrorKind::NotExist => return Ok(Vec::new()),
            entries => entries?,
        };
        Ok(entries
            .into_iter()
            .filter(|(name, is_dir)| *is_dir && config::valid_project_name(name))
            .map(|(name, _)| name)
            .collect())
    }

    /// Reads the task with the given ID. The task's project is the name of the directory that
    /// holds its file.
    pub fn get(&self, id: &str) -> Result<Task> {
        let (path, project) = self.find(id)?;
        read_task(&path, id, &project)
    }

    /// Reads every task of every project, sorted by project, then by ID number. A file that fails
    /// to parse is left out, and its error is joined into the returned error.
    pub fn list(&self) -> (Vec<Task>, Option<Error>) {
        let projects = match self.project_names() {
            Ok(projects) => projects,
            Err(err) => return (Vec::new(), Some(err)),
        };
        let mut tasks = Vec::new();
        let mut errs = Vec::new();
        for p in projects {
            let dir = self.project_dir(&p);
            let entries = match read_dir(&dir) {
                Ok(entries) => entries,
                Err(err) => {
                    errs.push(err);
                    continue;
                }
            };
            let mut in_project = Vec::new();
            for (name, is_dir) in entries {
                let Some(id) = name.strip_suffix(".md") else {
                    continue;
                };
                if is_dir || !valid_id(id) {
                    continue;
                }
                match read_task(&dir.join(&name), id, &p) {
                    Ok(t) => in_project.push(t),
                    Err(err) => errs.push(err),
                }
            }
            in_project.sort_by(|a, b| id_order(&a.id).cmp(&id_order(&b.id)));
            tasks.extend(in_project);
        }
        (tasks, Error::join(errs))
    }

    /// Writes a new task file for the project and returns the task. Its ID is the project prefix
    /// followed by one more than the highest number in use.
    pub fn create(
        &self,
        p: &Project,
        title: &str,
        description: &str,
        status: Status,
    ) -> Result<Task> {
        let title = title.trim();
        if title.is_empty() {
            return Err(Error::other("title is required"));
        }
        if !status.valid() {
            return Err(Error::other(format!(
                "invalid status {}",
                quote(status.as_str())
            )));
        }
        let dir = self.project_dir(&p.name);
        create_dir_all(&dir)?;
        let _lock = DirLock::new(&dir)?;

        let n = highest_number(&dir, &p.prefix)?;
        // Go's int wraps past its maximum; so does this.
        let id = format!("{}-{}", p.prefix, n.wrapping_add(1));
        let content = render_task(title, &status, &p.name, &self.now(), description)?;
        let path = dir.join(format!("{id}.md"));
        if fs::metadata(&path).is_ok() {
            return Err(Error::other(format!(
                "task file {} already exists",
                path.display()
            )));
        }
        write_atomic(&path, &content, 0o644)?;
        read_task(&path, &id, &p.name)
    }

    /// Changes the status of the task. Only the status line changes, except when the task becomes
    /// done: its done line then gets the time, so the Done view knows how long to keep it. A task
    /// already done keeps its done time.
    pub fn set_status(&self, id: &str, status: Status) -> Result<()> {
        if !status.valid() {
            return Err(Error::other(format!(
                "invalid status {}",
                quote(status.as_str())
            )));
        }
        let now = self.now();
        self.update(id, |raw| {
            let t = parse(id, raw)?;
            let out = edit::set_field(raw, "status", status.as_str())?;
            if status != Status::Done || t.status == Status::Done {
                return Ok(out);
            }
            edit::set_time(&out, "done", &now)
        })
    }

    /// Ticks (`done`) or clears checklist item `n` of the task, counting from 1. Only that item's
    /// box changes.
    pub fn set_checked(&self, id: &str, n: usize, done: bool) -> Result<()> {
        self.update(id, |raw| edit::set_checked(raw, n, done))
    }

    /// Appends a comment, dated now, to the end of the task file.
    pub fn add_comment(&self, id: &str, text: &str) -> Result<()> {
        let now = self.now();
        self.update(id, |raw| edit::append_comment(raw, &now, text))
    }

    /// Applies `edit` to the task file while holding its project's lock. The file is rewritten
    /// only when its content changes.
    fn update(&self, id: &str, edit: impl FnOnce(&[u8]) -> Result<Vec<u8>>) -> Result<()> {
        let (path, _) = self.find(id)?;
        let dir = path.parent().unwrap_or(Path::new("."));
        let _lock = DirLock::new(dir)?;

        let perm = fs::metadata(&path)
            .map_err(|e| Error::path("stat", &path, &e))?
            .permissions()
            .mode()
            & 0o777;
        let raw = fs::read(&path).map_err(|e| Error::path("open", &path, &e))?;
        let out = edit(&raw).map_err(|e| e.wrap(format_args!("task {id}")))?;
        if out == raw {
            return Ok(());
        }
        write_atomic(&path, &out, perm)
    }
}

fn read_task(path: &Path, id: &str, project: &str) -> Result<Task> {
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

/// The order of task IDs within a project: by prefix, then by number. A number too large for Go's
/// int reads as its maximum, as `strconv.Atoi` clamps it.
fn id_order(id: &str) -> (&str, i64) {
    let (prefix, number) = task::split_id(id).unwrap_or((id, "0"));
    (prefix, number.parse().unwrap_or(i64::MAX))
}

/// Returns the highest number of an ID with `prefix` among the task files in `dir`.
fn highest_number(dir: &Path, prefix: &str) -> Result<i64> {
    let mut highest = 0;
    for (name, _) in read_dir(dir)? {
        let Some((p, number)) = name.strip_suffix(".md").and_then(task::split_id) else {
            continue;
        };
        if p != prefix {
            continue;
        }
        if let Ok(n) = number.parse::<i64>()
            && n > highest
        {
            highest = n;
        }
    }
    Ok(highest)
}

fn render_task(
    title: &str,
    status: &Status,
    project: &str,
    created: &ZonedDateTime,
    description: &str,
) -> Result<Vec<u8>> {
    if title.contains(['\r', '\n']) {
        return Err(Error::other("title must be a single line"));
    }
    let created = crate::gotime::format_rfc3339(created);
    let mut out = format!(
        "---\ntitle: {}\nstatus: {status}\nproject: {project}\ncreated: {created}\n",
        yaml::scalar(title)
    );
    if *status == Status::Done {
        out.push_str(&format!("done: {created}\n"));
    }
    out.push_str("---\n");
    let description = description.trim();
    if !description.is_empty() {
        out.push_str(&format!("\n{description}\n"));
    }
    Ok(out.into_bytes())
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
    let (mut tmp, tmp_path) = create_temp(dir, &format!(".{base}.tmp-"))?;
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

/// Creates a new file named `prefix` and a random number in `dir`, mode 0600, as Go's
/// `os.CreateTemp`.
fn create_temp(dir: &Path, prefix: &str) -> Result<(File, PathBuf)> {
    for _ in 0..10_000 {
        // A fresh RandomState is randomly keyed: its hash of nothing is a random number.
        let random = RandomState::new().hash_one(()) as u32;
        let path = dir.join(format!("{prefix}{random}"));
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
        "createtemp {}*: file already exists",
        dir.join(prefix).display()
    )))
}
