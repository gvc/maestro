//! The Todoist back-end: new tasks are Todoist tasks, and the task files that the project has stay
//! tasks.
//!
//! ```text
//!  TUI ───── list ───> cache.json <── every 30 s ── the changes ── Todoist
//!  CLI ── ids, get ──>     ^                                          │
//!  both ─── a change ──────┴── the changes, then commands and theirs ─┘
//! ```
//!
//! Todoist has no IDs such as MAE-12. The ID of a task is the last line of its description, so
//! every computer sees the same one. maestro hides that line.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::backend::{TaskBackend, TaskEdit, check_deletable, check_movable};
use super::files::Files;
use super::issue::{self, Text};
use super::service::{AgentClis, Reads, lock, read_json, write_json};
use super::task::split_id;
use super::{
    AgentCli, Comment, DirLock, Project, Status, Task, create_dir_all, id_order, valid_id,
};
use crate::error::{Error, ErrorKind, Result};
use crate::exec::Deadline;
use crate::todoist::{Answer, Client, Command, FULL, Item, Note, Section};

/// The directory, inside the maestro home, that holds one directory per project with tasks in
/// Todoist.
pub const TODOIST_DIR: &str = "todoist";

/// The tasks of a project as the last read or change left them. maestro can make it again.
const CACHE_FILE: &str = "cache.json";

/// The CLI of the agent of each task that names one, by the ID that Todoist gives the task.
const AGENTS_FILE: &str = "agents.json";

/// The section of the tasks that nobody plans to start yet.
const BACKLOG: &str = "Backlog";
/// The section of the tasks that somebody works on.
const IN_PROGRESS: &str = "In progress";

/// Starts the line of a description that has the ID of the task.
const MARK: &str = "maestro:";
/// Follows [`MARK`] in a task that was deleted in maestro.
const DELETED: &str = "deleted";

/// How long one request may take.
const TIMEOUT: Duration = Duration::from_secs(30);

/// How often a read starts again because a task changed during it.
const READ_TRIES: usize = 3;

/// How many tasks get their ID in one request. Their descriptions must fit in 1 MiB.
const MARKS_PER_REQUEST: usize = 20;

/// The longest time that one list of completed tasks can span, in days. Todoist takes 3 months.
const COMPLETED_DAYS: i64 = 85;

pub(super) fn deadline() -> Deadline {
    Deadline::after(TIMEOUT)
}

#[derive(Clone)]
pub(super) struct Todoist(Arc<Shared>);

struct Shared {
    files: Files,
    client: Client,
    /// The projects of this back-end, by name.
    projects: Mutex<BTreeMap<String, Project>>,
    reads: Reads,
}

/// What [`CACHE_FILE`] holds.
#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
struct Cache {
    /// The ID of the Todoist project. The cache of another one is not read.
    origin: String,
    /// Asks for the changes after this cache. Every change of the cache changes it.
    token: String,
    /// The ID of the user of the API token.
    me: String,
    /// The names of the people who share projects with the user, by their ID.
    people: BTreeMap<String, String>,
    sections: Vec<Section>,
    /// The tasks of the Todoist project that are not subtasks, whoever they are assigned to.
    items: Vec<Item>,
    /// Their comments.
    notes: Vec<Note>,
    /// The Todoist IDs of the tasks whose comments maestro has not read yet.
    unread: BTreeSet<String>,
    /// The ID of each task that has one, by its Todoist ID.
    ids: BTreeMap<String, String>,
    /// The highest number that an ID had, by prefix. A task that is gone keeps its number.
    highest: BTreeMap<String, i64>,
}

impl Cache {
    /// Takes an answer of Todoist. `completed` are the completed tasks, which a full answer does not
    /// have. Of those, the ones completed before `recent` keep the comments that are known.
    fn take(&mut self, answer: Answer, completed: Vec<Item>, recent: &str) {
        if answer.full_sync {
            // What the answer does not have is gone.
            self.items.clear();
            self.sections.clear();
            self.unread.clear();
        }
        if !answer.user.id.is_empty() {
            self.me = answer.user.id;
        }
        let people = answer.collaborators.into_iter();
        self.people.extend(people.map(|p| (p.id, p.full_name)));
        for section in answer.sections {
            self.sections.retain(|s| s.id != section.id);
            if section.project_id == self.origin && !section.is_deleted && !section.is_archived {
                self.sections.push(section);
            }
        }
        let made: BTreeSet<&String> = answer.temp_id_mapping.values().collect();
        for item in completed.into_iter().chain(answer.items) {
            let known = self.items.iter().any(|i| i.id == item.id);
            self.items.retain(|i| i.id != item.id);
            if item.is_deleted || item.project_id != self.origin || !item.parent_id.is_empty() {
                self.unread.remove(&item.id);
                continue;
            }
            // A task that comes from elsewhere may have comments that no answer brings.
            let brought = if item.checked {
                answer.full_sync && item.completed_at.as_str() < recent
            } else {
                answer.full_sync
            };
            if !known && !brought && !made.contains(&item.id) {
                self.unread.insert(item.id.clone());
            }
            self.items.push(item);
        }
        for note in answer.notes {
            self.put_note(note);
        }
        let items: BTreeSet<&String> = self.items.iter().map(|i| &i.id).collect();
        self.notes.retain(|n| items.contains(&n.item_id));
        if !answer.sync_token.is_empty() {
            self.token = answer.sync_token;
        }
    }

    fn put_note(&mut self, note: Note) {
        self.notes.retain(|n| n.id != note.id);
        if !note.is_deleted {
            self.notes.push(note);
        }
    }

    /// Whether `item` is a task of the user. One that is assigned to another person is not.
    fn mine(&self, item: &Item) -> bool {
        item.responsible_uid.is_empty() || item.responsible_uid == self.me
    }

    /// Returns the tasks of the user that have an ID, each with it.
    fn tasks(&self) -> impl Iterator<Item = (&String, &Item)> {
        let deleted =
            |i: &Item| i.checked && split_mark(&i.description).1.is_some_and(|m| m.deleted);
        self.items
            .iter()
            .filter(move |i| self.mine(i) && !deleted(i))
            .filter_map(|i| Some((self.ids.get(&i.id)?, i)))
    }

    fn find(&self, id: &str) -> Option<&Item> {
        self.tasks().find(|(i, _)| *i == id).map(|(_, item)| item)
    }

    /// Returns the status that the section of `item` stands for.
    fn placed(&self, item: &Item) -> Status {
        let section = self.sections.iter().find(|s| s.id == item.section_id);
        let is = |name: &str| section.is_some_and(|s| s.name.trim().eq_ignore_ascii_case(name));
        if is(BACKLOG) {
            Status::Backlog
        } else if is(IN_PROGRESS) {
            Status::InProgress
        } else {
            Status::Todo
        }
    }

    /// Returns `item` as the task `id` of project `p`.
    fn task(&self, item: &Item, id: &str, p: &Project, agent: Option<AgentCli>) -> Task {
        let text = Text::of(&split_mark(&item.description).0);
        let mut notes: Vec<&Note> = self.notes.iter().filter(|n| n.item_id == item.id).collect();
        notes.sort_by_key(|n| &n.posted_at);
        let done = item.checked.then(|| issue::local_time(&item.completed_at));
        Task {
            id: id.to_owned(),
            title: item
                .content
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            status: if item.checked {
                Status::Done
            } else {
                self.placed(item)
            },
            project: p.name.clone(),
            created: issue::local_time(&item.added_at),
            done: done.flatten(),
            description: text.description,
            checklist: text.checklist,
            comments: notes.into_iter().filter_map(|n| self.comment(n)).collect(),
            agent,
            issue: None,
            link: Some(format!("https://app.todoist.com/app/task/{}", item.id)),
            raw: Vec::new(),
        }
    }

    /// Returns `note` as a comment. One without text, such as a file, is none.
    fn comment(&self, note: &Note) -> Option<Comment> {
        let text = note.content.trim();
        if text.is_empty() {
            return None;
        }
        let author = if note.posted_uid == self.me {
            String::new()
        } else {
            let name = self.people.get(&note.posted_uid);
            name.cloned().unwrap_or_else(|| "unknown".into())
        };
        Some(Comment {
            time: issue::local_time(&note.posted_at)?,
            author,
            text: text.to_owned(),
        })
    }

    /// Returns the ID after the highest one with `prefix`.
    fn next_id(&self, prefix: &str) -> String {
        let highest = self.highest.get(prefix).copied().unwrap_or(0);
        format!("{prefix}-{}", highest.saturating_add(1))
    }

    /// Remembers that `id` is in use.
    fn use_id(&mut self, id: &str) {
        if let Some((prefix, number)) = split_id(id)
            && let Ok(number) = number.parse::<i64>()
        {
            let highest = self.highest.entry(prefix.to_owned()).or_default();
            *highest = number.max(*highest);
        }
    }
}

/// What the line of a description with [`MARK`] says.
#[derive(Debug, PartialEq, Eq)]
struct Mark {
    id: String,
    deleted: bool,
}

/// Returns the text of `description` without the line that has the ID, and what that line says. The
/// last such line counts: the user may have written below it.
fn split_mark(description: &str) -> (String, Option<Mark>) {
    let read = |line: &str| {
        let rest = line.trim().strip_prefix(MARK)?.trim();
        let (id, deleted) = match rest.strip_prefix(DELETED) {
            Some(id) => (id.trim(), true),
            None => (rest, false),
        };
        valid_id(id).then(|| Mark {
            id: id.to_owned(),
            deleted,
        })
    };
    let mut lines: Vec<&str> = description.lines().collect();
    let found = lines.iter().rposition(|line| read(line).is_some());
    let mark = found.and_then(|at| read(lines.remove(at)));
    (lines.join("\n").trim().to_owned(), mark)
}

/// Returns the description that has the text `body` and the ID `id`.
fn with_mark(body: &str, id: &str) -> String {
    format!("{body}\n\n{MARK} {id}").trim_start().to_owned()
}

/// Returns the command that gives `item` the description of [`with_mark`].
fn describe(item: &Item, body: &str, id: &str) -> Command {
    let args = json!({"id": item.id, "description": with_mark(body, id)});
    Command::new("item_update", args)
}

/// Returns the commands that put the task `item`, which a request may be making, in the section of
/// `status` in the project of `cache`. They make the section when there is none.
fn place(cache: &Cache, item: &str, status: &Status) -> Vec<Command> {
    let name = match status {
        Status::Backlog => BACKLOG,
        Status::InProgress => IN_PROGRESS,
        _ => {
            let args = json!({"id": item, "project_id": cache.origin});
            return vec![Command::new("item_move", args)];
        }
    };
    let mut sections = cache.sections.iter();
    let known = sections.find(|s| s.name.trim().eq_ignore_ascii_case(name));
    let mut commands = Vec::new();
    let section = match known {
        Some(section) => section.id.clone(),
        None => {
            let args = json!({"name": name, "project_id": cache.origin});
            let (command, id) = Command::making("section_add", args);
            commands.push(command);
            id
        }
    };
    let args = json!({"id": item, "section_id": section});
    commands.push(Command::new("item_move", args));
    commands
}

/// Returns the commands that give `item` the status `to`. `item_complete` ends a recurring task,
/// which `item_close` would move to its next date.
fn set_status(cache: &Cache, item: &Item, to: &Status) -> Vec<Command> {
    let id = json!({"id": item.id});
    if *to == Status::Done {
        return if item.checked {
            Vec::new()
        } else {
            vec![Command::new("item_complete", id)]
        };
    }
    let mut commands = Vec::new();
    if item.checked {
        commands.push(Command::new("item_uncomplete", id));
    }
    if cache.placed(item) != *to {
        commands.extend(place(cache, &item.id, to));
    }
    commands
}

fn unknown(project: &str, id: &str) -> Error {
    Error::new(
        ErrorKind::NotFound,
        format!("unknown task {id} in project {project}"),
    )
}

/// Returns `time` as Todoist writes times.
fn utc(time: Timestamp) -> String {
    time.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// Removes the caches in the maestro home `home` that are of another user than `me`.
pub(super) fn forget_others(home: &Path, me: &str) -> Result<()> {
    let dir = home.join(TODOIST_DIR);
    if !dir.exists() {
        return Ok(());
    }
    for (project, _) in super::read_dir(&dir)?
        .into_iter()
        .filter(|(_, is_dir)| *is_dir)
    {
        let dir = dir.join(project);
        let _lock = DirLock::new(&dir)?;
        let path = dir.join(CACHE_FILE);
        if path.exists() && read_json::<Cache>(&path)?.me != me {
            fs::remove_file(&path).map_err(|e| Error::path("remove", &path, &e))?;
        }
    }
    Ok(())
}

impl Todoist {
    pub fn new(files: Files, client: Client) -> Todoist {
        Todoist(Arc::new(Shared {
            files,
            client,
            projects: Mutex::default(),
            reads: Reads::default(),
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
            .ok_or_else(|| Error::other(format!("project {name} has no tasks in Todoist")))
    }

    fn dir(&self, project: &str) -> PathBuf {
        self.0.files.home.join(TODOIST_DIR).join(project)
    }

    /// Returns the cache of `p`, or an empty one when there is none yet.
    fn cache(&self, p: &Project) -> Result<Cache> {
        let cache: Cache = read_json(&self.dir(&p.name).join(CACHE_FILE))?;
        if cache.origin == p.todoist_project {
            return Ok(cache);
        }
        Ok(Cache {
            origin: p.todoist_project.clone(),
            ..Cache::default()
        })
    }

    /// Writes the cache of `p`, whose directory is locked.
    fn save(&self, p: &Project, cache: &Cache) -> Result<()> {
        write_json(&self.dir(&p.name).join(CACHE_FILE), cache)
    }

    /// Locks the tasks of `p` and returns the cache. Other processes wait, so that the changes of
    /// two agents to one task follow each other.
    fn lock(&self, p: &Project) -> Result<(DirLock, Cache)> {
        let dir = self.dir(&p.name);
        create_dir_all(&dir)?;
        let lock = DirLock::new(&dir)?;
        Ok((lock, self.cache(p)?))
    }

    /// The agent CLIs of the tasks of project `name`, by Todoist ID.
    fn agents(&self, name: &str) -> AgentClis {
        AgentClis(self.dir(name).join(AGENTS_FILE))
    }

    /// Whether task `id` of `project` is in a file.
    fn in_file(&self, project: &str, id: &str) -> bool {
        self.0.files.path(project, id).exists()
    }

    /// Runs `commands`, and brings `cache` up to date with Todoist. The changes of the commands
    /// before one that fails are in the cache too.
    fn sync(&self, p: &Project, cache: &mut Cache, commands: &[Command]) -> Result<()> {
        let since = match cache.token.as_str() {
            "" => FULL,
            token => token,
        };
        let client = &self.0.client;
        let answer = client.sync(deadline(), since, commands)?;
        let now = super::now(&self.0.files.now).timestamp();
        let mut completed = Vec::new();
        if answer.full_sync {
            completed = self.completed(p, &answer, now)?;
        }
        let checked = answer.check(commands);
        let silent = answer.items.is_empty() && answer.notes.is_empty();
        let recent = utc(now - p.keep_done());
        cache.take(answer, completed, &recent);
        if !commands.is_empty() && silent {
            // The answer to commands should have what they changed. The next one has.
            let answer = client.sync(deadline(), &cache.token, &[])?;
            cache.take(answer, Vec::new(), &recent);
        }
        checked
    }

    /// Returns the completed tasks of `p`, all of them: the next ID follows the highest one.
    fn completed(&self, p: &Project, answer: &Answer, now: Timestamp) -> Result<Vec<Item>> {
        let mut projects = answer.projects.iter();
        let id = &p.todoist_project;
        let Some(project) = projects.find(|t| t.id == *id && !t.is_deleted) else {
            return Err(Error::other(format!(
                "Todoist has no project {id}: maestro login todoist lists the IDs"
            )));
        };
        let day = SignedDuration::from_hours(24);
        let mut until = now + day;
        let start = project.created_at.parse().unwrap_or(until);
        let mut items = Vec::new();
        loop {
            let since = start.max(until - day * COMPLETED_DAYS as i32);
            let client = &self.0.client;
            items.extend(client.completed(deadline(), id, &utc(since), &utc(until))?);
            if since <= start {
                return Ok(items);
            }
            until = since;
        }
    }

    /// Maps the tasks in `cache` to their IDs, and returns the commands for the tasks that need
    /// their line written: a new task, one whose line is gone, one that the user reopened after a
    /// delete, and one whose ID an older task has, such as a copy.
    fn settle(&self, p: &Project, cache: &mut Cache) -> Result<Vec<Command>> {
        // A task that the user dragged here from another project has an ID that is not of here.
        let elsewhere: BTreeSet<String> = {
            let projects = lock(&self.0.projects);
            let others = projects.values().filter(|o| o.name != p.name);
            others.map(|o| o.prefix.clone()).collect()
        };
        let foreign = |id: &str| split_id(id).is_some_and(|(prefix, _)| elsewhere.contains(prefix));

        let mut used: BTreeSet<String> = self.0.files.used_ids(&p.name)?.into_iter().collect();
        for id in &used {
            cache.use_id(id);
        }
        let mut items = cache.items.clone();
        items.sort_by(|a, b| (&a.added_at, &a.id).cmp(&(&b.added_at, &b.id)));
        let mut commands = Vec::new();
        let mut without = Vec::new();
        let mut ids = BTreeMap::new();
        for item in &items {
            let (body, mark) = split_mark(&item.description);
            let before = cache.ids.get(&item.id);
            let own = mark
                .as_ref()
                .map(|m| &m.id)
                .filter(|id| before == Some(id) || !foreign(id))
                .or(before);
            let write = !item.checked && cache.mine(item);
            match own.cloned() {
                Some(id) if used.insert(id.clone()) => {
                    if write && mark.is_none_or(|m| m.deleted || m.id != id) {
                        commands.push(describe(item, &body, &id));
                    }
                    cache.use_id(&id);
                    ids.insert(item.id.clone(), id);
                }
                _ if write => without.push((item, body)),
                _ => {}
            }
        }
        cache.ids = ids;
        for (item, body) in without {
            // The task shows once Todoist has its ID.
            let id = cache.next_id(&p.prefix);
            cache.use_id(&id);
            commands.push(describe(item, &body, &id));
        }
        Ok(commands)
    }

    /// Runs `commands` for `p`, whose directory is locked, and saves `cache` with what changed.
    fn run(&self, p: &Project, cache: &mut Cache, commands: &[Command]) -> Result<()> {
        let ran = self.sync(p, cache, commands);
        // A task that did not get here in a move that failed.
        let origin = &cache.origin;
        cache.items.retain(|i| i.project_id == *origin);
        // The next read of the TUI writes the lines that are missing.
        self.settle(p, cache)?;
        self.save(p, cache)?;
        ran
    }

    /// Locks `p` and returns its cache, up to date with Todoist.
    fn fresh(&self, p: &Project) -> Result<(DirLock, Cache)> {
        let (lock, mut cache) = self.lock(p)?;
        self.run(p, &mut cache, &[])?;
        Ok((lock, cache))
    }

    /// Runs the commands that `change` returns for task `id` as Todoist has it now.
    fn update(
        &self,
        project: &str,
        id: &str,
        change: impl FnOnce(&Cache, &Item, Task) -> Result<Vec<Command>>,
    ) -> Result<()> {
        let p = self.project(project)?;
        if self.cache(&p)?.find(id).is_none() {
            return Err(unknown(project, id));
        }
        (|| {
            let (_lock, mut cache) = self.fresh(&p)?;
            let item = cache.find(id).ok_or_else(|| unknown(project, id))?;
            let commands = change(&cache, item, cache.task(item, id, &p, None))?;
            if commands.is_empty() {
                return Ok(());
            }
            self.run(&p, &mut cache, &commands)
        })()
        .map_err(|e: Error| e.wrap(format_args!("task {id}")))
    }

    /// Makes the changes of `edit`, which has none of the agent, to task `id` of `project`.
    fn edit_text(&self, project: &str, id: &str, edit: &TaskEdit) -> Result<()> {
        self.update(project, id, |cache, item, current| {
            edit.check(&current)?;
            let mut want = current.clone();
            edit.apply(&mut want);
            let mut args = json!({"id": item.id});
            if want.title != current.title {
                args["content"] = json!(want.title);
            }
            if edit.description.is_some() || edit.checklist.is_some() {
                let old = split_mark(&item.description).0;
                let body = issue::edited_body(&old, edit, &want)?;
                if split_mark(&body).1.is_some() {
                    return Err(Error::other(format!(
                        "a line \"{MARK} <ID>\" is for maestro: remove it"
                    )));
                }
                if body != old {
                    args["description"] = json!(with_mark(&body, id));
                }
            }
            let mut commands = match &edit.status {
                Some(status) => set_status(cache, item, &status.to),
                None => Vec::new(),
            };
            if args.as_object().is_some_and(|args| args.len() > 1) {
                let write = Command::new("item_update", args);
                // The text changes while the task is open.
                let at = if want.status == Status::Done {
                    0
                } else {
                    commands.len()
                };
                commands.insert(at, write);
            }
            Ok(commands)
        })
    }

    /// Reads the changes of the tasks of `project` from Todoist into the cache, and gives an ID to
    /// each new task.
    pub fn read(&self, project: &str) -> Result<()> {
        let p = self.project(project)?;
        for _ in 0..READ_TRIES {
            let before = self.cache(&p)?;
            let mut cache = before.clone();
            self.sync(&p, &mut cache, &[])?;
            let mut errs = Vec::new();
            for item in cache.unread.clone() {
                match self.0.client.comments(deadline(), &item) {
                    Ok(notes) => {
                        cache.unread.remove(&item);
                        for mut note in notes {
                            note.item_id.clone_from(&item);
                            cache.put_note(note);
                        }
                    }
                    Err(err) => errs.push(err),
                }
            }

            let (_lock, now) = self.lock(&p)?;
            if now.token != before.token {
                continue;
            }
            let commands = self.settle(&p, &mut cache)?;
            if cache != now {
                self.save(&p, &cache)?;
            }
            for commands in commands.chunks(MARKS_PER_REQUEST) {
                self.run(&p, &mut cache, commands)?;
            }
            return Error::join(errs).map_or(Ok(()), Err);
        }
        // The tasks changed all the time. The cache has those changes, and the next read the rest.
        Ok(())
    }

    /// Waits for the read that a list of `project` started.
    #[cfg(test)]
    pub fn wait(&self, project: &str) {
        self.0.reads.settle(project);
    }
}

impl TaskBackend for Todoist {
    fn ids(&self, project: &str) -> Result<Vec<String>> {
        let mut ids = self.0.files.ids(project)?;
        let cache = self.cache(&self.project(project)?)?;
        ids.extend(cache.tasks().map(|(id, _)| id.clone()));
        Ok(ids)
    }

    /// The tasks come from the cache. Only this method refreshes it, because only the TUI and the
    /// web server, which stay open, call it.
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
        let cached = self.project(project).and_then(|p| {
            let this = self.clone();
            let reads = &self.0.reads;
            errs.extend(reads.when_due(&p, "Todoist tasks of", move |name| this.read(name)));
            let cache = self.cache(&p)?;
            let agents = self.agents(&p.name).all::<String>()?;
            let task =
                |(id, i): (&String, &Item)| cache.task(i, id, &p, agents.get(&i.id).copied());
            Ok(cache.tasks().map(task).collect::<Vec<_>>())
        });
        match cached {
            Ok(cached) => tasks.extend(cached),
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
        let cache = self.cache(&p)?;
        let item = cache.find(id).ok_or_else(|| unknown(project, id))?;
        let agent = self.agents(&p.name).get(&item.id)?;
        Ok(cache.task(item, id, &p, agent))
    }

    /// The agent CLI goes in [`AGENTS_FILE`] once Todoist has made the task.
    fn create(
        &self,
        p: &Project,
        title: &str,
        description: &str,
        status: &Status,
        agent: Option<AgentCli>,
    ) -> Result<Task> {
        let p = self.project(&p.name)?;
        let (_lock, mut cache) = self.fresh(&p)?;
        let id = cache.next_id(&p.prefix);
        let args = json!({
            "content": title,
            "description": with_mark(description, &id),
            "project_id": p.todoist_project,
        });
        let (add, item) = Command::making("item_add", args);
        let mut commands = vec![add];
        match status {
            Status::Done => {
                commands.push(Command::new("item_complete", json!({"id": item})));
            }
            Status::Todo => {}
            _ => commands.extend(place(&cache, &item, status)),
        }
        self.run(&p, &mut cache, &commands)?;
        let made = cache.find(&id).ok_or_else(|| {
            Error::other(format!("Todoist made {id}, but did not answer with it"))
        })?;
        self.agents(&p.name).set(made.id.clone(), agent)?;
        Ok(cache.task(made, &id, &p, agent))
    }

    fn set_status(&self, project: &str, id: &str, status: &Status) -> Result<()> {
        if self.in_file(project, id) {
            return self.0.files.set_status(project, id, status);
        }
        self.update(project, id, |cache, item, _| {
            Ok(set_status(cache, item, status))
        })
    }

    fn set_checked(&self, project: &str, id: &str, n: usize, done: bool) -> Result<()> {
        if self.in_file(project, id) {
            return self.0.files.set_checked(project, id, n, done);
        }
        self.update(project, id, |_, item, _| {
            let old = split_mark(&item.description).0;
            let body = issue::set_checked(&old, n, done)?;
            Ok(if body == old {
                Vec::new()
            } else {
                vec![describe(item, &body, id)]
            })
        })
    }

    fn add_comment(&self, project: &str, id: &str, text: &str) -> Result<()> {
        if self.in_file(project, id) {
            return self.0.files.add_comment(project, id, text);
        }
        let text = text.trim();
        if text.is_empty() {
            return Err(Error::other(format!("task {id}: comment is empty")));
        }
        self.update(project, id, |_, item, _| {
            let args = json!({"item_id": item.id, "content": text});
            Ok(vec![Command::making("note_add", args).0])
        })
    }

    /// The agent CLI changes in [`AGENTS_FILE`], after Todoist has the other changes.
    fn edit(&self, project: &str, id: &str, edit: &TaskEdit) -> Result<()> {
        if self.in_file(project, id) {
            return self.0.files.edit(project, id, edit);
        }
        let p = self.project(project)?;
        let item = match self.cache(&p)?.find(id) {
            Some(item) => item.id.clone(),
            None => return Err(unknown(project, id)),
        };
        let agents = self.agents(&p.name);
        if let Some(agent) = &edit.agent {
            let now = agents.get(&item)?;
            if agent.from != now && agent.to != now {
                return Err(Error::other(format!(
                    "task {id}: the agent changed during the edit"
                )));
            }
        }
        let text = edit.text_only();
        if !text.is_empty() {
            self.edit_text(project, id, &text)?;
        }
        let Some(agent) = &edit.agent else {
            return Ok(());
        };
        let (_lock, _) = self.lock(&p)?;
        agents.set(item, agent.to)
    }

    /// Todoist keeps the comments, the dates and the labels.
    fn move_task(&self, from: &str, id: &str, to: &Project) -> Result<Task> {
        let (from, to) = (self.project(from)?, self.project(&to.name)?);
        // Lock both projects in the order of their names, so two moves in opposite directions
        // cannot wait on each other.
        let ((_a, mut old), (_b, mut new)) = if from.name < to.name {
            let old = self.fresh(&from)?;
            (old, self.fresh(&to)?)
        } else {
            let new = self.fresh(&to)?;
            (self.fresh(&from)?, new)
        };
        let item = old.find(id).ok_or_else(|| unknown(&from.name, id))?.clone();
        let task = old.task(&item, id, &from, None);
        check_movable(&task)?;

        let new_id = new.next_id(&to.prefix);
        let body = split_mark(&item.description).0;
        let mut commands = place(&new, &item.id, &task.status);
        commands.push(describe(&item, &body, &new_id));
        // The answer has the task, but not the comments that it has already.
        let notes = old.notes.iter().filter(|n| n.item_id == item.id);
        new.notes.extend(notes.cloned());
        new.items.push(item.clone());
        self.run(&to, &mut new, &commands)?;
        old.items.retain(|i| i.id != item.id);
        old.ids.remove(&item.id);
        self.save(&from, &old)?;

        let agent = self.agents(&from.name).get(&item.id)?;
        self.agents(&to.name).set(item.id.clone(), agent)?;
        self.agents(&from.name).set(item.id, None)?;
        let made = new
            .find(&new_id)
            .ok_or_else(|| unknown(&to.name, &new_id))?;
        Ok(new.task(made, &new_id, &to, agent))
    }

    /// Todoist cannot bring a deleted task back, so the task is completed, and its line says that
    /// it is deleted. When the user reopens it there, it is a task again.
    fn delete(&self, project: &str, id: &str) -> Result<()> {
        if self.in_file(project, id) {
            return self.0.files.delete(project, id);
        }
        let p = self.project(project)?;
        if self.cache(&p)?.find(id).is_none() {
            return Err(unknown(project, id));
        }
        let (_lock, mut cache) = self.fresh(&p)?;
        let item = cache.find(id).ok_or_else(|| unknown(project, id))?.clone();
        check_deletable(&cache.task(&item, id, &p, None))?;
        let body = split_mark(&item.description).0;
        let commands = [
            describe(&item, &body, &format!("{DELETED} {id}")),
            Command::new("item_complete", json!({"id": item.id})),
        ];
        self.run(&p, &mut cache, &commands)?;
        self.agents(&p.name).set(item.id, None)
    }

    fn file(&self, project: &str, id: &str) -> Option<PathBuf> {
        let path = self.0.files.path(project, id);
        path.exists().then_some(path)
    }
}
