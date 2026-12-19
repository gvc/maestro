//! The GitHub back-end: new tasks are issues, and the task files that the project has stay tasks.
//!
//! ```text
//!  TUI ───── list ───> cache.json <── every 30 s ── gh ── GitHub
//!  CLI ── ids, get ──>     ^                               │
//!  both ─── a change ──────┴──── the issue as it is then ──┘
//! ```
//!
//! An issue is a task while it is assigned to the user of gh. Its ID is the prefix of the project
//! and its number. When a task file has that ID, the issue gets [`ISSUE_SUFFIX`] at the end of its
//! own.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::backend::{TaskBackend, TaskEdit, check_deletable, check_movable};
use super::files::Files;
use super::task::ISSUE_SUFFIX;
use super::{
    AgentCli, DirLock, Project, Status, Task, create_dir_all, id_order, issue, write_atomic,
};
use crate::error::{Error, ErrorKind, Result};
use crate::exec::Deadline;
use crate::gh::{
    self,
    issue::{CLOSED_PAGE, Found, ISSUE_CLOSED, Issue, Place, Repo, Update},
};

/// The directory, inside the maestro home, that holds one directory of issues per project.
pub const ISSUES_DIR: &str = "issues";

/// The issues of a project as the last read or change left them. maestro can make it again.
const CACHE_FILE: &str = "cache.json";

/// The numbers of the issues whose ID has the suffix. Their IDs name worktrees and records, so they
/// stay when the task file that had the ID goes away.
const SUFFIXED_FILE: &str = "suffixed.json";

/// The CLI of the agent of each issue whose task names one, by issue number. An issue has no place
/// for it, and it is the user's choice on this computer, so it stays here.
const AGENTS_FILE: &str = "agents.json";

/// The time between two reads of the issues of a project while the TUI is open.
pub(super) const READ_INTERVAL: Duration = Duration::from_secs(30);

/// How long one request may take.
const TIMEOUT: Duration = Duration::from_secs(30);

/// How often a read starts again because a task changed during it.
const READ_TRIES: usize = 3;

#[derive(Clone)]
pub(super) struct Github(Arc<Shared>);

struct Shared {
    files: Files,
    gh: gh::Client,
    /// The projects of this back-end, by name.
    projects: Mutex<BTreeMap<String, Project>>,
    reads: Mutex<BTreeMap<String, Read>>,
}

/// The last read of a project's issues that this process did for [`TaskBackend::list`].
#[derive(Default)]
struct Read {
    running: bool,
    started: Option<Instant>,
    err: Option<String>,
}

/// What [`CACHE_FILE`] holds.
#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
struct Cache {
    /// Where the issues are, as [`origin`] writes it. The cache of another place is not read.
    origin: String,
    repo: Repo,
    /// How many changes maestro made. A read that started before the last one is stale.
    changes: u64,
    issues: Vec<Issue>,
}

impl Cache {
    /// Puts `issue` in the place of its old version, or at the end.
    fn put(&mut self, issue: Issue) {
        match self.issues.iter_mut().find(|i| i.number == issue.number) {
            Some(old) => *old = issue,
            None => self.issues.push(issue),
        }
    }

    /// Takes the issues of a read. It keeps an issue that is newer here than in the read, and the
    /// closed issues that are older than the oldest one of a full page.
    fn take(&mut self, found: Found) {
        let oldest = match found.closed.last() {
            Some(last) if found.closed.len() >= CLOSED_PAGE => last.updated_at.clone(),
            _ => String::new(),
        };
        let mut old = std::mem::take(&mut self.issues);
        self.repo = found.repo;
        for issue in found.open.into_iter().chain(found.closed) {
            let newer = old
                .iter()
                .position(|o| o.number == issue.number)
                .map(|at| old.swap_remove(at))
                .filter(|o| o.updated_at > issue.updated_at);
            self.put(newer.unwrap_or(issue));
        }
        self.issues.extend(
            old.into_iter()
                .filter(|o| o.state == ISSUE_CLOSED && o.updated_at < oldest),
        );
        self.issues.sort_by_key(|i| i.number);
    }
}

/// Where the issues of `p` are, for [`Cache::origin`].
fn origin(p: &Project) -> String {
    if p.issues_repo.is_empty() {
        p.repo.clone()
    } else {
        p.issues_repo.clone()
    }
}

fn place(p: &Project) -> Place {
    Place {
        repo: p.issues_repo.clone(),
        dir: p.repo.clone(),
    }
}

fn deadline() -> Deadline {
    Deadline::after(TIMEOUT)
}

fn unknown(project: &str, id: &str) -> Error {
    Error::new(
        ErrorKind::NotFound,
        format!("unknown task {id} in project {project}"),
    )
}

impl Github {
    pub fn new(files: Files, gh: gh::Client) -> Github {
        Github(Arc::new(Shared {
            files,
            gh,
            projects: Mutex::default(),
            reads: Mutex::default(),
        }))
    }

    /// Replaces the projects of this back-end.
    pub fn set_projects(&self, projects: BTreeMap<String, Project>) {
        *lock(&self.0.projects) = projects;
    }

    fn project(&self, name: &str) -> Result<Project> {
        let projects = lock(&self.0.projects);
        projects
            .get(name)
            .cloned()
            .ok_or_else(|| Error::other(format!("project {name} has no issues")))
    }

    fn dir(&self, project: &str) -> PathBuf {
        self.0.files.home.join(ISSUES_DIR).join(project)
    }

    /// Returns the cache of `p`, or an empty one when there is none yet.
    fn cache(&self, p: &Project) -> Result<Cache> {
        let cache: Cache = read_json(&self.dir(&p.name).join(CACHE_FILE))?;
        if cache.origin == origin(p) {
            return Ok(cache);
        }
        Ok(Cache {
            origin: origin(p),
            ..Cache::default()
        })
    }

    /// Writes the cache of `p`, whose directory is locked. An issue whose ID a task file has or had
    /// gets the suffix for good.
    fn save(&self, p: &Project, cache: &Cache) -> Result<()> {
        let dir = self.dir(&p.name);
        let mut suffixed = self.suffixed(p)?;
        let before = suffixed.len();
        let used: BTreeSet<String> = self.0.files.used_ids(&p.name)?.into_iter().collect();
        if !used.is_empty() {
            let numbers = cache.issues.iter().map(|i| i.number);
            suffixed.extend(numbers.filter(|n| used.contains(&format!("{}-{n}", p.prefix))));
        }
        if suffixed.len() != before {
            write_json(&dir.join(SUFFIXED_FILE), &suffixed)?;
        }
        write_json(&dir.join(CACHE_FILE), cache)
    }

    fn suffixed(&self, p: &Project) -> Result<BTreeSet<i64>> {
        read_json(&self.dir(&p.name).join(SUFFIXED_FILE))
    }

    /// Returns the agent CLIs of the issues of project `name`, by issue number. A name that is not
    /// a CLI is left out.
    fn agents(&self, name: &str) -> Result<BTreeMap<i64, AgentCli>> {
        let names: BTreeMap<i64, String> = read_json(&self.dir(name).join(AGENTS_FILE))?;
        Ok(names
            .into_iter()
            .filter_map(|(number, cli)| Some((number, AgentCli::parse(&cli).ok()?)))
            .collect())
    }

    /// Sets the agent CLI of issue `number` of project `name`, whose directory is locked. `None`
    /// takes it out.
    fn set_agent(&self, name: &str, number: i64, agent: Option<AgentCli>) -> Result<()> {
        let mut agents = self.agents(name)?;
        let before = agents.clone();
        match agent {
            Some(cli) => agents.insert(number, cli),
            None => agents.remove(&number),
        };
        if agents == before {
            return Ok(());
        }
        let names: BTreeMap<i64, &str> = agents.iter().map(|(n, cli)| (*n, cli.name())).collect();
        write_json(&self.dir(name).join(AGENTS_FILE), &names)
    }

    /// Returns `issue` as task `id` of `p`, with the agent CLI that the task names.
    fn task(&self, issue: &Issue, id: &str, p: &Project, agents: &BTreeMap<i64, AgentCli>) -> Task {
        Task {
            agent: agents.get(&issue.number).copied(),
            ..issue::task(issue, id, p)
        }
    }

    /// Returns the issues of `project`, each with its task ID.
    fn issues(&self, p: &Project) -> Result<Vec<(String, Issue)>> {
        let suffixed = self.suffixed(p)?;
        let issues = self.cache(p)?.issues.into_iter();
        Ok(issues.map(|i| (id_of(p, i.number, &suffixed), i)).collect())
    }

    /// Whether task `id` of `project` is in a file.
    fn in_file(&self, project: &str, id: &str) -> bool {
        self.0.files.path(project, id).exists()
    }

    /// Locks the issues of `p` and returns the cache. Other processes wait, so that the changes of
    /// two agents to one issue follow each other.
    fn lock(&self, p: &Project) -> Result<(DirLock, Cache)> {
        let dir = self.dir(&p.name);
        create_dir_all(&dir)?;
        let lock = DirLock::new(&dir)?;
        Ok((lock, self.cache(p)?))
    }

    /// Returns the number of the issue that is task `id` of `p`.
    fn number(&self, p: &Project, id: &str) -> Result<i64> {
        let issues = self.issues(p)?;
        let issue = issues.into_iter().find(|(i, _)| i == id);
        issue
            .map(|(_, issue)| issue.number)
            .ok_or_else(|| unknown(&p.name, id))
    }

    /// Reads task `id` from GitHub, makes the changes that `change` returns for it, and puts the
    /// result in the cache. `change` also gets the repository, whose labels it may need.
    fn update(
        &self,
        project: &str,
        id: &str,
        change: impl FnOnce(&Project, &Issue, &mut Repo) -> Result<Update>,
    ) -> Result<()> {
        let p = self.project(project)?;
        let number = self.number(&p, id)?;
        let wrap = |e: Error| e.wrap(format_args!("task {id}"));
        let (_lock, mut cache) = self.lock(&p)?;

        let (mut issue, mut repo) = self
            .0
            .gh
            .issue(deadline(), &place(&p), number)
            .map_err(wrap)?;
        let update = change(&p, &issue, &mut repo).map_err(wrap)?;
        if !update.is_empty() {
            issue = self
                .0
                .gh
                .update_issue(deadline(), &issue.id, &update)
                .map_err(wrap)?;
        }
        cache.repo = repo;
        cache.changes += 1;
        cache.put(issue);
        self.save(&p, &cache)
    }

    /// Makes the changes of `edit` to the issue that is task `id` of `project`.
    fn edit_issue(&self, project: &str, id: &str, edit: &TaskEdit) -> Result<()> {
        self.update(project, id, |p, issue, repo| {
            let current = issue::task(issue, id, p);
            edit.check(&current)?;
            let mut want = current;
            edit.apply(&mut want);
            let mut update = Update::default();
            if let Some(status) = &edit.status {
                self.need_label(repo, &status.to)?;
                update = issue::status_update(issue, &status.to, &repo.labels);
            }
            if edit.title.is_some() && want.title != issue.title {
                update.title = Some(want.title.clone());
            }
            if edit.description.is_some() || edit.checklist.is_some() {
                let body = issue::edited_body(&issue.body, edit, &want)?;
                update.body = (body != issue.body).then_some(body);
            }
            Ok(update)
        })
    }

    /// Makes sure that `repo` has the label of an open issue with `status`.
    fn need_label(&self, repo: &mut Repo, status: &Status) -> Result<()> {
        if let Some(name) = issue::label_of(status)
            && !repo.labels.contains_key(name)
        {
            let id = self.0.gh.create_label(deadline(), repo, name)?;
            repo.labels.insert(name.to_owned(), id);
        }
        Ok(())
    }

    /// Fails when another project has the issues of `repo`: each issue would be two tasks.
    fn check_repo_free(&self, p: &Project, repo: &Repo) -> Result<()> {
        let projects = lock(&self.0.projects).clone();
        for other in projects.values().filter(|o| o.name != p.name) {
            if self.cache(other)?.repo.id == repo.id {
                return Err(Error::other(format!(
                    "project {} has the issues of {} already",
                    other.name, repo.name
                )));
            }
        }
        Ok(())
    }

    /// Reads the issues of `project` from GitHub into the cache.
    pub fn read(&self, project: &str) -> Result<()> {
        let p = self.project(project)?;
        for _ in 0..READ_TRIES {
            let before = self.cache(&p)?;
            let mut me = before.repo.me.login;
            if me.is_empty() {
                me = self.0.gh.issue_repo(deadline(), &place(&p))?.me.login;
            }
            let found = self.0.gh.issues(deadline(), &place(&p), &me)?;
            self.check_repo_free(&p, &found.repo)?;

            let (_lock, mut cache) = self.lock(&p)?;
            if found.repo.me.login != me {
                // The user of gh changed. The next try reads their issues.
                cache.repo.me = found.repo.me;
                cache.issues.clear();
                self.save(&p, &cache)?;
            } else if cache.changes == before.changes {
                let old = cache.clone();
                cache.take(found);
                return if cache == old {
                    Ok(())
                } else {
                    self.save(&p, &cache)
                };
            }
        }
        // The tasks changed all the time. The cache has those changes, and the next read the rest.
        Ok(())
    }

    /// Starts a read of the issues of `p` on a thread when the last one is old, and returns the
    /// error of the last one.
    fn read_when_due(&self, p: &Project) -> Option<Error> {
        let mut reads = lock(&self.0.reads);
        let read = reads.entry(p.name.clone()).or_default();
        let due = read.started.is_none_or(|at| at.elapsed() >= READ_INTERVAL);
        if due && !read.running && !p.archived {
            read.running = true;
            read.started = Some(Instant::now());
            let (this, name) = (self.clone(), p.name.clone());
            thread::spawn(move || {
                let err = this.read(&name).err();
                let mut reads = lock(&this.0.reads);
                let read = reads.entry(name.clone()).or_default();
                read.running = false;
                read.err = err.map(|e| e.wrap(format_args!("issues of {name}")).to_string());
            });
        }
        read.err.clone().map(Error::other)
    }

    /// Waits for the read that [`Github::read_when_due`] started.
    #[cfg(test)]
    pub fn settle(&self, project: &str) {
        while lock(&self.0.reads).get(project).is_some_and(|r| r.running) {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl TaskBackend for Github {
    fn ids(&self, project: &str) -> Result<Vec<String>> {
        let mut ids = self.0.files.ids(project)?;
        let issues = self.issues(&self.project(project)?)?;
        ids.extend(issues.into_iter().map(|(id, _)| id));
        Ok(ids)
    }

    /// The issues come from the cache. Only this method refreshes it, because only the TUI, which
    /// stays open, calls it.
    fn list(&self, project: &str) -> (Vec<Task>, Option<Error>) {
        let mut errs = Vec::new();
        // A project that never had a task in a file has no directory for them.
        let mut tasks = if self.0.files.dir(project).exists() {
            let (tasks, err) = self.0.files.list(project);
            errs.extend(err);
            tasks
        } else {
            Vec::new()
        };
        match self.project(project) {
            Ok(p) => {
                errs.extend(self.read_when_due(&p));
                match self.issues(&p).and_then(|i| Ok((i, self.agents(&p.name)?))) {
                    Ok((issues, agents)) => {
                        tasks.extend(issues.iter().map(|(id, i)| self.task(i, id, &p, &agents)))
                    }
                    Err(err) => errs.push(err),
                }
            }
            Err(err) => errs.push(err),
        }
        tasks.sort_by(|a, b| id_order(&a.id).cmp(&id_order(&b.id)));
        (tasks, Error::join(errs))
    }

    fn get(&self, project: &str, id: &str) -> Result<Task> {
        if self.in_file(project, id) {
            return self.0.files.get(project, id);
        }
        let p = self.project(project)?;
        let issues = self.issues(&p)?;
        let agents = self.agents(&p.name)?;
        let issue = issues.iter().find(|(i, _)| i == id);
        issue
            .map(|(_, i)| self.task(i, id, &p, &agents))
            .ok_or_else(|| unknown(project, id))
    }

    /// The agent CLI goes in [`AGENTS_FILE`] once GitHub has made the issue.
    fn create(
        &self,
        p: &Project,
        title: &str,
        description: &str,
        status: &Status,
        agent: Option<AgentCli>,
    ) -> Result<Task> {
        let p = self.project(&p.name)?;
        let (_lock, mut cache) = self.lock(&p)?;
        if cache.repo.id.is_empty() || issue::label_of(status).is_some() {
            let repo = self.0.gh.issue_repo(deadline(), &place(&p))?;
            self.check_repo_free(&p, &repo)?;
            cache.repo = repo;
        }
        self.need_label(&mut cache.repo, status)?;
        let label = issue::label_of(status).and_then(|name| cache.repo.labels.get(name));
        let labels: Vec<String> = label.cloned().into_iter().collect();

        let gh = &self.0.gh;
        let mut made = gh.create_issue(deadline(), &cache.repo, title, description, &labels)?;
        let me = &cache.repo.me.id;
        if !made.assignees.nodes.iter().any(|u| u.id == *me) {
            // GitHub ignores the assignment by a user who may not assign.
            return Err(Error::other(format!(
                "GitHub made {} but did not assign it to you, so it is not a task",
                made.url
            )));
        }
        let closing = issue::status_update(&made, status, &cache.repo.labels);
        if !closing.is_empty() {
            made = gh.update_issue(deadline(), &made.id, &closing)?;
        }
        let number = made.number;
        cache.changes += 1;
        cache.put(made.clone());
        self.save(&p, &cache)?;
        self.set_agent(&p.name, number, agent)?;
        let id = id_of(&p, number, &self.suffixed(&p)?);
        Ok(Task {
            agent,
            ..issue::task(&made, &id, &p)
        })
    }

    fn set_status(&self, project: &str, id: &str, status: &Status) -> Result<()> {
        if self.in_file(project, id) {
            return self.0.files.set_status(project, id, status);
        }
        self.update(project, id, |_, issue, repo| {
            self.need_label(repo, status)?;
            Ok(issue::status_update(issue, status, &repo.labels))
        })
    }

    fn set_checked(&self, project: &str, id: &str, n: usize, done: bool) -> Result<()> {
        if self.in_file(project, id) {
            return self.0.files.set_checked(project, id, n, done);
        }
        self.update(project, id, |_, issue, _| {
            let body = issue::set_checked(&issue.body, n, done)?;
            Ok(Update {
                body: (body != issue.body).then_some(body),
                ..Update::default()
            })
        })
    }

    fn add_comment(&self, project: &str, id: &str, text: &str) -> Result<()> {
        if self.in_file(project, id) {
            return self.0.files.add_comment(project, id, text);
        }
        let p = self.project(project)?;
        let number = self.number(&p, id)?;
        let text = text.trim();
        if text.is_empty() {
            return Err(Error::other(format!("task {id}: comment is empty")));
        }
        let (_lock, mut cache) = self.lock(&p)?;
        let issue = cache.issues.iter().find(|i| i.number == number);
        let node = &issue.ok_or_else(|| unknown(project, id))?.id;
        let commented = self.0.gh.comment_issue(deadline(), node, text);
        cache.put(commented.map_err(|e| e.wrap(format_args!("task {id}")))?);
        cache.changes += 1;
        self.save(&p, &cache)
    }

    /// The agent CLI changes in [`AGENTS_FILE`], after GitHub has the other changes.
    fn edit(&self, project: &str, id: &str, edit: &TaskEdit) -> Result<()> {
        if self.in_file(project, id) {
            return self.0.files.edit(project, id, edit);
        }
        if let Some(agent) = &edit.agent {
            let p = self.project(project)?;
            let number = self.number(&p, id)?;
            let (_lock, _) = self.lock(&p)?;
            let now = self.agents(&p.name)?.get(&number).copied();
            if agent.from != now && agent.to != now {
                return Err(Error::other(format!(
                    "task {id}: the agent changed during the edit"
                )));
            }
        }
        let text = edit.text_only();
        if !text.is_empty() {
            self.edit_issue(project, id, &text)?;
        }
        let Some(agent) = &edit.agent else {
            return Ok(());
        };
        let p = self.project(project)?;
        let number = self.number(&p, id)?;
        let (_lock, _) = self.lock(&p)?;
        self.set_agent(&p.name, number, agent.to)
    }

    /// GitHub keeps the comments and the assignment, and gives the issue a number in its new
    /// repository. The old address leads to the new one.
    fn move_task(&self, from: &str, id: &str, to: &Project) -> Result<Task> {
        let (from, to) = (self.project(from)?, self.project(&to.name)?);
        let number = self.number(&from, id)?;
        // Lock both projects in the order of their names, so two moves in opposite directions
        // cannot wait on each other.
        let mut projects = [&from, &to];
        projects.sort_by(|a, b| a.name.cmp(&b.name));
        let _locks = projects
            .iter()
            .map(|p| Ok(self.lock(p)?.0))
            .collect::<Result<Vec<_>>>()?;
        let (mut old, mut new) = (self.cache(&from)?, self.cache(&to)?);

        let gh = &self.0.gh;
        let (issue, _) = gh.issue(deadline(), &place(&from), number)?;
        check_movable(&issue::task(&issue, id, &from))?;
        new.repo = gh.issue_repo(deadline(), &place(&to))?;
        self.check_repo_free(&to, &new.repo)?;
        let moved = gh.transfer_issue(deadline(), &issue.id, &new.repo)?;
        // The answer comes before GitHub has moved everything. Without this read, the next one
        // brings the rest.
        let moved = match gh.issue(deadline(), &place(&to), moved.number) {
            Ok((issue, _)) => issue,
            Err(_) => moved,
        };

        old.issues.retain(|i| i.number != number);
        new.put(moved.clone());
        for (p, cache) in [(&to, &mut new), (&from, &mut old)] {
            cache.changes += 1;
            self.save(p, cache)?;
        }
        let agent = self.agents(&from.name)?.get(&number).copied();
        self.set_agent(&to.name, moved.number, agent)?;
        self.set_agent(&from.name, number, None)?;
        let id = id_of(&to, moved.number, &self.suffixed(&to)?);
        Ok(Task {
            agent,
            ..issue::task(&moved, &id, &to)
        })
    }

    /// An issue that the user wrote is closed as not planned. An issue of another person stays
    /// open. Both are unassigned from the user, so they are no task any more.
    fn delete(&self, project: &str, id: &str) -> Result<()> {
        if self.in_file(project, id) {
            return self.0.files.delete(project, id);
        }
        let p = self.project(project)?;
        let number = self.number(&p, id)?;
        let (_lock, mut cache) = self.lock(&p)?;
        let gh = &self.0.gh;
        let (issue, repo) = gh.issue(deadline(), &place(&p), number)?;
        check_deletable(&issue::task(&issue, id, &p))?;
        gh.drop_issue(deadline(), &issue.id, &repo.me.id, issue.viewer_did_author)?;
        cache.changes += 1;
        cache.issues.retain(|i| i.number != number);
        self.save(&p, &cache)?;
        self.set_agent(&p.name, number, None)
    }

    fn file(&self, project: &str, id: &str) -> Option<PathBuf> {
        let path = self.0.files.path(project, id);
        path.exists().then_some(path)
    }
}

/// Returns the task ID of issue `number` of `p`.
fn id_of(p: &Project, number: i64, suffixed: &BTreeSet<i64>) -> String {
    let id = format!("{}-{number}", p.prefix);
    if suffixed.contains(&number) {
        return format!("{id}{ISSUE_SUFFIX}");
    }
    id
}

/// A panic leaves no data half written behind these locks.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the JSON file at `path`. No file, or one that another version wrote, reads as the default.
fn read_json<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match fs::read(path) {
        Ok(data) => Ok(serde_json::from_slice(&data).unwrap_or_default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(Error::path("open", path, &e)),
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let data = serde_json::to_vec(value).map_err(|e| Error::other(e.to_string()))?;
    write_atomic(path, &data, 0o600)
}
