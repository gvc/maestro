//! What the web server knows about the tasks, and what it does with them. The board reads the store
//! every second and checks the launched tasks as the TUI does, with the rules that the TUI uses.
//!
//! While a TUI is open, it marks merged tasks done and cleans up done tasks. The board does that only
//! while none is.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use jiff::Timestamp;
use tokio::sync::watch;

use super::page::Page;
use crate::error::{Error, ErrorKind};
use crate::exec::{self, Deadline};
use crate::gh;
use crate::launch::Launcher;
use crate::plugin::{Plugin, Plugins};
use crate::review;
use crate::rules::{self, Busy, Delete, Done, Facts, Start};
use crate::store::{
    Agent, AgentCli, CHECKLIST_HEADING, Launch, Look, PluginSetting, Project, ProjectEdit, Status,
    Store, Task, TaskEdit,
};
use crate::watch::{
    AgentCheck, CHECK_TIMEOUT, CLEANUP_TIMEOUT, FOCUS_TIMEOUT, LAUNCH_TIMEOUT, MERGE_TIMEOUT,
    Merge, PR_TIMEOUT, PrState, SHOW_TIMEOUT, SKILL_TIMEOUT, SLEEP_TIMEOUT, SkillCheck,
};

/// How often the board reads the store.
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

/// A task: its project and its ID.
pub(super) type Key = (String, String);

pub(super) fn key_of(t: &Task) -> Key {
    (t.project.clone(), t.id.clone())
}

fn key_of_launch(rec: &Launch) -> Key {
    (rec.project.clone(), rec.id.clone())
}

/// Why the board did not do what the user asked for.
#[derive(Debug)]
pub(super) enum Failure {
    /// The task or the project does not exist.
    NotFound(String),
    /// A rule does not allow it now.
    Refused(String),
    /// It was tried and failed.
    Failed(String),
}

impl From<Error> for Failure {
    fn from(err: Error) -> Failure {
        match err.kind() {
            ErrorKind::NotFound | ErrorKind::InvalidId => Failure::NotFound(err.to_string()),
            _ => Failure::Failed(err.to_string()),
        }
    }
}

pub(super) type Outcome<T = ()> = Result<T, Failure>;

/// The error of `verb` on task `id`, as the TUI words it.
fn failed(verb: &str, id: &str) -> impl Fn(Error) -> Failure {
    move |err| Failure::Failed(format!("{verb} {id}: {err}"))
}

/// The last read of the store, the last checks, and what runs now.
pub(super) struct State {
    pub store: Store,
    pub look: Look,
    pub config: Vec<Project>,
    /// The `plugins:` of `config.yml` that the back-ends were opened with.
    settings: BTreeMap<String, PluginSetting>,
    pub tasks: Vec<Task>,
    pub agents: HashMap<Key, Agent>,
    pub launches: BTreeMap<Key, Launch>,
    /// Why a part of the last read failed.
    pub load_err: Option<String>,
    pub launching: HashSet<Key>,
    pub resuming: HashSet<Key>,
    pub merging: HashMap<Key, Merge>,
    /// The last checks, and the tasks and projects whose check has not returned.
    pub checks: HashMap<Key, AgentCheck>,
    checking: HashSet<Key>,
    pub prs: HashMap<Key, PrState>,
    pr_checking: HashSet<Key>,
    /// The plugins that are on. Each read of the store reads them again.
    pub plugins: Plugins,
    pub skills: HashMap<String, SkillCheck>,
    skill_checking: HashSet<String>,
    /// The done tasks whose cleanup runs, and those whose cleanup ran here, with its error. A task
    /// in `cleanups` is not cleaned up again on its own.
    pub cleaning: HashSet<Key>,
    pub cleanups: HashMap<Key, Option<String>>,
    /// The last PR page of each task.
    pages: HashMap<Key, String>,
}

impl State {
    fn new(store: Store) -> State {
        State {
            store,
            look: Look::default(),
            config: Vec::new(),
            settings: BTreeMap::new(),
            tasks: Vec::new(),
            agents: HashMap::new(),
            launches: BTreeMap::new(),
            load_err: None,
            launching: HashSet::new(),
            resuming: HashSet::new(),
            merging: HashMap::new(),
            checks: HashMap::new(),
            checking: HashSet::new(),
            prs: HashMap::new(),
            pr_checking: HashSet::new(),
            plugins: Plugins::builtin(),
            skills: HashMap::new(),
            skill_checking: HashSet::new(),
            cleaning: HashSet::new(),
            cleanups: HashMap::new(),
            pages: HashMap::new(),
        }
    }

    fn task(&self, id: &str) -> Outcome<&Task> {
        let task = self.tasks.iter().find(|t| t.id == id);
        task.ok_or_else(|| Failure::NotFound(format!("unknown task {id}")))
    }

    pub fn project(&self, name: &str) -> Option<&Project> {
        self.config.iter().find(|p| p.name == name)
    }

    fn known_project(&self, name: &str) -> Outcome<&Project> {
        self.project(name)
            .ok_or_else(|| Failure::NotFound(format!("project {name} is not in config.yml")))
    }

    /// What the rules need to know about task `t`.
    pub fn facts<'a>(&'a self, t: &'a Task) -> Facts<'a> {
        let k = key_of(t);
        let launch = self.launches.get(&k);
        let busy = if self.launching.contains(&k) {
            Some(Busy::Launching)
        } else if self.resuming.contains(&k) {
            Some(Busy::Resuming)
        } else if self.merging.contains_key(&k) {
            Some(Busy::Merging)
        } else {
            None
        };
        Facts {
            task: t,
            project: self.project(&t.project),
            launch,
            busy,
            agent: self.agents.get(&k),
            stopped: launch.and_then(|rec| self.checks.get(&k)?.stopped(rec)),
            pr: self.prs.get(&k).map(|s| s.pr.as_ref()),
            cleaning: self.cleaning.contains(&k),
        }
    }

    /// Why the agents of task `t` cannot start with `plugin`, or `None` when they have the skill
    /// that it needs.
    pub fn lacks(&self, t: &Task, plugin: &Plugin) -> Option<String> {
        let p = self.project(&t.project)?;
        let check = self.skills.get(&p.name);
        if rules::can_use(check, p, plugin) {
            return None;
        }
        let why = rules::skill_problem(check, p, plugin)
            .unwrap_or_else(|| format!("the agents of {} have no {} skill", p.name, plugin.skill));
        Some(format!("{}: {why}", t.id))
    }

    /// Whether task `k` is done, or gone.
    fn over(&self, k: &Key) -> bool {
        let task = self.tasks.iter().find(|t| t.project == k.0 && t.id == k.1);
        task.is_none_or(|t| t.status == Status::Done)
    }

    /// Takes the result of a PR check, unless a later one came first.
    fn take_pr(&mut self, k: &Key, state: PrState) {
        if self.prs.get(k).is_some_and(|last| last.at > state.at) {
            return;
        }
        if self.merging.get(k).is_some_and(|m| m.seen_by(&state)) {
            self.merging.remove(k);
        }
        self.prs.insert(k.clone(), state);
    }
}

/// The tasks and what the server does with them. Its methods block while programs such as git and gh
/// run.
pub(super) struct Board {
    launcher: Launcher,
    /// The command that brings the Rex app to the front. Empty runs none.
    show_rex: Vec<String>,
    state: Mutex<State>,
    /// One read of the store at a time, so an old read never replaces a new one.
    reading: Mutex<()>,
    /// The last page, as JSON.
    page: watch::Sender<Arc<str>>,
}

impl Board {
    pub fn new(launcher: Launcher, show_rex: Vec<String>) -> Arc<Board> {
        let board = Board {
            state: Mutex::new(State::new(launcher.store.clone())),
            launcher,
            show_rex,
            reading: Mutex::new(()),
            page: watch::Sender::new("".into()),
        };
        board.refresh();
        Arc::new(board)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // Each change of the state is whole, so a panic of another thread leaves it usable.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    /// The last page, and those that follow.
    pub fn pages(&self) -> watch::Receiver<Arc<str>> {
        self.page.subscribe()
    }

    /// Reads the store every second, and does the work that is due, until the process ends.
    pub fn run(self: &Arc<Board>) {
        loop {
            self.tick();
            thread::sleep(REFRESH_INTERVAL);
        }
    }

    /// Reads the store, then starts the checks that are due and, while no TUI is open, the cleanups.
    /// Each runs on a thread.
    pub fn tick(self: &Arc<Board>) {
        self.refresh();
        self.check_agents();
        self.check_prs();
        self.check_skills();
        if !self.launcher.store.tui_open() {
            self.start_cleanups();
        }
    }

    /// Reads the projects, the tasks and the records, and publishes the page when it changed.
    pub fn refresh(&self) {
        let _one_at_a_time = self.reading.lock().unwrap_or_else(|e| e.into_inner());
        let config = self.state().store.config();
        let home = Some(self.launcher.store.home.as_path());
        // Without the settings of config.yml, the plugins stay as they are.
        let plugins = match &config {
            Ok(config) => Some(Plugins::load(home, &config.plugins)),
            Err(err) if err.kind() == ErrorKind::NotExist => {
                Some(Plugins::load(home, &Default::default()))
            }
            Err(_) => None,
        };
        let mut errs: Vec<Error> = plugins
            .as_ref()
            .and_then(Plugins::err)
            .into_iter()
            .collect();
        let store = {
            let mut st = self.state();
            match config {
                Ok(config) if config.projects != st.config || config.plugins != st.settings => {
                    st.store.open_backends(&config);
                    st.config = config.projects;
                    st.settings = config.plugins;
                }
                Ok(_) => {}
                Err(err) if err.kind() == ErrorKind::NotExist => {}
                Err(err) => errs.insert(0, err),
            }
            if let Some(plugins) = plugins {
                st.plugins = plugins;
            }
            st.store.clone()
        };
        let (tasks, err) = store.list();
        let (agents, agents_err) = store.agents();
        let (launches, launches_err) = store.launches();
        let look = store.look().unwrap_or_default();
        errs.extend([err, agents_err, launches_err].into_iter().flatten());

        let mut st = self.state();
        st.load_err = Error::join(errs).map(|e| e.to_string());
        st.look = look;
        st.tasks = tasks;
        st.agents = agents
            .into_iter()
            .map(|a| ((a.project.clone(), a.id.clone()), a))
            .collect();
        st.launches = launches
            .into_iter()
            .map(|l| (key_of_launch(&l), l))
            .collect();
        // A task that is cleaned up starts afresh with a new record.
        let State {
            launches,
            cleanups,
            checks,
            prs,
            pages,
            ..
        } = &mut *st;
        cleanups.retain(|k, _| launches.contains_key(k));
        checks.retain(|k, _| launches.contains_key(k));
        prs.retain(|k, _| launches.contains_key(k));
        pages.retain(|k, _| launches.contains_key(k));
        let over: Vec<Key> = st.merging.keys().filter(|k| st.over(k)).cloned().collect();
        for k in over {
            st.merging.remove(&k);
        }
        self.publish(&st);
    }

    /// Sends the page of `st` to the browsers when it differs from the last one.
    fn publish(&self, st: &State) {
        let page = Page::new(st, self.now());
        let json: Arc<str> = match serde_json::to_string(&page) {
            Ok(json) => json.into(),
            Err(_) => return, // the page has nothing that JSON cannot hold
        };
        self.page.send_if_modified(|last| {
            let changed = *last != json;
            if changed {
                *last = json;
            }
            changed
        });
    }

    /// Changes the state and publishes the page.
    fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let mut st = self.state();
        let out = change(&mut st);
        self.publish(&st);
        out
    }

    fn check_agents(self: &Arc<Board>) {
        let now = self.now();
        let mut st = self.state();
        let due: Vec<Launch> = st
            .launches
            .iter()
            .filter(|(k, rec)| {
                !st.over(k)
                    && !st.launching.contains(*k)
                    && !st.resuming.contains(*k)
                    && !st.checking.contains(*k)
                    && AgentCheck::due(st.checks.get(*k), rec, now)
            })
            .map(|(_, rec)| rec.clone())
            .collect();
        if due.is_empty() {
            return;
        }
        st.checking.extend(due.iter().map(key_of_launch));
        drop(st);
        let board = Arc::clone(self);
        thread::spawn(move || {
            for rec in due {
                let mut check = AgentCheck::start(&rec, now);
                match board.launcher.check(Deadline::after(CHECK_TIMEOUT), &rec) {
                    Ok(found) => check.check = found,
                    Err(e) => check.err = Some(e.to_string()),
                }
                let k = key_of_launch(&rec);
                board.change(|st| {
                    st.checking.remove(&k);
                    st.checks.insert(k, check);
                });
            }
        });
    }

    fn check_prs(self: &Arc<Board>) {
        let now = self.now();
        let mut st = self.state();
        let due: Vec<(Launch, PrState)> = st
            .launches
            .iter()
            .filter(|(k, rec)| {
                let merge = st.merging.get(*k);
                !st.over(k)
                    && !rec.is_temp()
                    && !st.pr_checking.contains(*k)
                    && merge != Some(&Merge::Running)
                    && (merge.is_some() || PrState::due(st.prs.get(*k), st.agents.get(*k), now))
            })
            .map(|(k, rec)| (rec.clone(), PrState::start(st.agents.get(k), now)))
            .collect();
        if due.is_empty() {
            return;
        }
        st.pr_checking
            .extend(due.iter().map(|(rec, _)| key_of_launch(rec)));
        drop(st);
        let board = Arc::clone(self);
        thread::spawn(move || {
            for (rec, state) in due {
                let k = key_of_launch(&rec);
                let merged = board.check_pr(&rec, state);
                board.state().pr_checking.remove(&k);
                // An open TUI sees the merge too, and marks the task done itself.
                if merged && !board.launcher.store.tui_open() {
                    let _ = board.mark_done(&rec.id);
                }
            }
        });
    }

    /// Runs the PR check `state` of the launched task, and reports whether its PR is merged and the
    /// task is not done yet.
    fn check_pr(&self, rec: &Launch, mut state: PrState) -> bool {
        match self.launcher.pr(Deadline::after(PR_TIMEOUT), rec) {
            Ok(pr) => state.pr = pr,
            Err(e) => state.err = Some(e.to_string()),
        }
        let k = key_of_launch(rec);
        let merged = state.merged();
        self.change(|st| {
            st.take_pr(&k, state);
            merged && !st.over(&k)
        })
    }

    fn check_skills(self: &Arc<Board>) {
        let now = self.now();
        let mut st = self.state();
        let skills = st.plugins.skills();
        let due: Vec<Project> = st
            .config
            .iter()
            .filter(|p| {
                !st.skill_checking.contains(&p.name)
                    && SkillCheck::due(st.skills.get(&p.name), p, &skills, now)
            })
            .cloned()
            .collect();
        st.skill_checking.extend(due.iter().map(|p| p.name.clone()));
        drop(st);
        // Each project has its own thread, so a slow check holds up no other.
        for p in due {
            let (board, skills) = (Arc::clone(self), skills.clone());
            thread::spawn(move || {
                let deadline = Deadline::after(SKILL_TIMEOUT);
                let (found, err) = board.launcher.skills(deadline, &p, &skills);
                let check = SkillCheck {
                    found,
                    sought: skills,
                    err: err.map(|e| e.to_string()),
                    at: now,
                    repo: p.repo,
                    claude_config_dir: p.claude_config_dir,
                };
                board.change(|st| {
                    st.skill_checking.remove(&p.name);
                    st.skills.insert(p.name, check);
                });
            });
        }
    }

    /// Cleans up each done task that has a launch record and that the board has not cleaned up yet.
    fn start_cleanups(self: &Arc<Board>) {
        let due: Vec<String> = {
            let st = self.state();
            st.tasks
                .iter()
                .filter(|t| {
                    let k = key_of(t);
                    t.status == Status::Done
                        && st.launches.contains_key(&k)
                        && !st.cleanups.contains_key(&k)
                        && !st.cleaning.contains(&k)
                })
                .map(|t| t.id.clone())
                .collect()
        };
        for id in due {
            let board = Arc::clone(self);
            thread::spawn(move || board.clean_up(&id, false));
        }
    }

    // What the user asks for. Each call returns when it is done, and the page shows it then.

    /// Shows the agent tab of the task, resumes its agent, or launches it, with the plugin named
    /// `plugin` if one is given. An agent that slept then shows its new tab.
    pub fn start(&self, id: &str, plugin: Option<&str>) -> Outcome {
        let (start, wakes, k, rec, project, plugin) = self.change(|st| {
            let t = st.task(id)?;
            let plugin =
                match plugin {
                    Some(name) => Some(st.plugins.get(name).cloned().ok_or_else(|| {
                        Failure::Refused(format!("no plugin named {name} is on"))
                    })?),
                    None => None,
                };
            let facts = st.facts(t);
            let start = facts.start(plugin.as_ref()).map_err(Failure::Refused)?;
            let wakes = facts.asleep();
            let k = key_of(t);
            let rec = st.launches.get(&k).cloned();
            let project = st.project(&t.project).cloned();
            if let Some(why) = plugin.as_ref().and_then(|plugin| st.lacks(t, plugin)) {
                return Err(Failure::Refused(why));
            }
            match start {
                Start::Focus => {}
                Start::Resume => drop(st.resuming.insert(k.clone())),
                Start::Launch => drop(st.launching.insert(k.clone())),
            }
            Ok::<_, Failure>((start, wakes, k, rec, project, plugin))
        })?;
        let deadline = Deadline::after(LAUNCH_TIMEOUT);
        let ran = match (start, rec, project) {
            (Start::Focus, Some(rec), _) => self.focus(&rec),
            (Start::Resume, _, Some(p)) => self
                .launcher
                .resume(deadline, &p, id)
                .map_err(failed("resume", id))
                .and_then(|rec| if wakes { self.focus(&rec) } else { Ok(()) }),
            (Start::Launch, _, Some(p)) => match &plugin {
                Some(plugin) => self.launcher.launch_with(deadline, &p, id, plugin),
                None => self.launcher.launch(deadline, &p, id),
            }
            .map(drop)
            .map_err(failed("launch", id)),
            // The rules ask for the record or the project.
            _ => Ok(()),
        };
        if start != Start::Focus {
            let mut st = self.state();
            st.launching.remove(&k);
            st.resuming.remove(&k);
            st.checks.remove(&k);
            drop(st);
            self.refresh();
        }
        ran
    }

    fn focus(&self, rec: &Launch) -> Outcome {
        let deadline = Deadline::after(FOCUS_TIMEOUT);
        self.launcher
            .focus(deadline, rec)
            .map_err(failed("focus", &rec.id))?;
        // The browser has the focus of the computer, so Rex shows the tab behind it.
        if let Some((program, args)) = self.show_rex.split_first() {
            let mut open = Command::new(program);
            let _ = exec::output(open.args(args), deadline);
        }
        Ok(())
    }

    /// Puts the agent of the task to sleep. One that may be in the middle of a turn sleeps only when
    /// the user is `sure`.
    pub fn sleep(&self, id: &str, sure: bool) -> Outcome {
        let rec = {
            let st = self.state();
            let t = st.task(id)?;
            let ask = st.facts(t).sleep().map_err(Failure::Refused)?;
            if ask && !sure {
                return Err(Failure::Refused(format!("{id} is not ready")));
            }
            st.launches.get(&key_of(t)).cloned()
        };
        if let Some(rec) = rec {
            self.launcher
                .sleep(Deadline::after(SLEEP_TIMEOUT), &rec)
                .map_err(failed("sleep", id))?;
            self.state().checks.remove(&key_of_launch(&rec));
        }
        self.refresh();
        Ok(())
    }

    /// Saves the look of maestro, which every open web page takes.
    pub fn set_look(&self, look: Look) -> Outcome {
        let store = self.state().store.clone();
        let saved = store.set_look(look);
        self.refresh();
        saved.map_err(|err| Failure::Failed(format!("save the look: {err}")))
    }

    /// Returns the HTML page of the task's PR in `look`, in the dark or the light mode.
    pub fn pr_page(&self, id: &str, look: Look, dark: bool) -> Outcome<String> {
        let (k, rec, pr, page) = {
            let st = self.state();
            let t = st.task(id)?;
            let (rec, pr) = st.facts(t).pr().map_err(Failure::Refused)?;
            let k = key_of(t);
            let current = |page: &&String| review::is_current(page, pr, &t.comments, look);
            let page = st.pages.get(&k).filter(current).cloned();
            (k, rec.clone(), pr.clone(), page)
        };
        let page = match page {
            Some(page) => page,
            None => {
                let deadline = Deadline::after(SHOW_TIMEOUT);
                let page = self
                    .launcher
                    .pr_page(deadline, &rec, &pr, look)
                    .map_err(failed("PR of", id))?;
                self.state().pages.insert(k, page.clone());
                page
            }
        };
        Ok(review::in_mode(&page, dark))
    }

    /// Merges the PR of the task, whose last commit is `head` on the user's page. A merged PR makes
    /// the task done.
    pub fn merge(&self, id: &str, head: &str) -> Outcome {
        let (k, rec, pr) = self.change(|st| {
            let t = st.task(id)?;
            let (rec, pr) = st.facts(t).merge().map_err(Failure::Refused)?;
            if pr.head_ref_oid != head {
                return Err(Failure::Refused(format!(
                    "{id}: PR #{} has new commits: read them first",
                    pr.number
                )));
            }
            let (k, rec, pr): (Key, Launch, gh::Pr) = (key_of(t), rec.clone(), pr.clone());
            st.merging.insert(k.clone(), Merge::Running);
            Ok((k, rec, pr))
        })?;
        let deadline = Deadline::after(MERGE_TIMEOUT);
        if let Err(err) = self.launcher.merge(deadline, &rec, &pr) {
            self.change(|st| {
                st.merging.remove(&k);
                st.prs.remove(&k); // check it again
            });
            return Err(failed("merge", id)(err));
        }
        // With a merge queue, the PR is still open, and the regular checks see the merge later.
        let state = {
            let mut st = self.state();
            let now = self.now();
            st.merging.insert(k.clone(), Merge::Returned(now));
            PrState::start(st.agents.get(&k), now)
        };
        if self.check_pr(&rec, state) {
            self.mark_done(id)?;
        }
        Ok(())
    }

    fn mark_done(&self, id: &str) -> Outcome {
        let store = self.state().store.clone();
        let done = store.set_status(id, Status::Done);
        self.refresh();
        done.map_err(failed("done", id))
    }

    /// Marks the in-progress task done. Its cleanup follows, here or in the open TUI.
    pub fn done(&self, id: &str) -> Outcome {
        {
            let st = self.state();
            match st.facts(st.task(id)?).done() {
                Ok(Done::Mark) => {}
                Ok(Done::CleanUp) => return Err(Failure::Refused(format!("{id} is done"))),
                Err(why) => return Err(Failure::Refused(why)),
            }
        }
        self.mark_done(id)
    }

    /// Deletes the worktree that the cleanup of the done task kept, with its changes, and finishes
    /// the cleanup.
    pub fn discard(&self, id: &str) -> Outcome {
        {
            let st = self.state();
            match st.facts(st.task(id)?).delete() {
                Ok(Delete::Worktree) => {}
                Ok(Delete::Task) => {
                    return Err(Failure::Refused(format!("{id} has no kept worktree")));
                }
                Err(why) => return Err(Failure::Refused(why)),
            }
        }
        self.clean_up(id, true)
    }

    /// Runs the cleanup of the done task. With `discard`, it removes the worktree with its
    /// uncommitted changes.
    pub fn clean_up(&self, id: &str, discard: bool) -> Outcome {
        let (k, project) = self.change(|st| {
            let t = st.task(id)?;
            if st.facts(t).done().map_err(Failure::Refused)? != Done::CleanUp {
                return Err(Failure::Refused(format!("{id} is not done")));
            }
            let k = key_of(t);
            let Some(project) = st.project(&t.project).cloned() else {
                let why = format!(
                    "project {} is not in config.yml: add it to clean up its tasks",
                    t.project
                );
                st.cleanups.insert(k, Some(why.clone()));
                return Err(Failure::Refused(why));
            };
            st.cleaning.insert(k.clone());
            Ok((k, project))
        })?;
        let deadline = Deadline::after(CLEANUP_TIMEOUT);
        let cleaned = if discard {
            self.launcher.discard(deadline, &project, id)
        } else {
            self.launcher.cleanup(deadline, &project, id)
        };
        let err = cleaned.err().map(|e| e.to_string());
        {
            let mut st = self.state();
            st.cleaning.remove(&k);
            st.cleanups.insert(k.clone(), err.clone());
        }
        self.refresh();
        // Without a record there is nothing left to clean up: an open TUI was faster.
        match err {
            Some(err) if self.state().launches.contains_key(&k) => {
                Err(Failure::Failed(format!("clean up {id}: {err}")))
            }
            _ => Ok(()),
        }
    }

    /// Deletes the todo or backlog task.
    pub fn delete(&self, id: &str) -> Outcome {
        let (store, project) = {
            let st = self.state();
            let t = st.task(id)?;
            match st.facts(t).delete() {
                Ok(Delete::Task) => {}
                Ok(Delete::Worktree) => return Err(Failure::Refused(format!("{id} is done"))),
                Err(why) => return Err(Failure::Refused(why)),
            }
            (st.store.clone(), t.project.clone())
        };
        let deleted = store.delete_task(&project, id);
        self.refresh();
        deleted.map_err(failed("delete", id))
    }

    /// Makes a task with the open items `checklist` and returns its ID.
    pub fn create(
        &self,
        project: &str,
        title: &str,
        description: &str,
        checklist: &[String],
        status: Status,
        agent: Option<AgentCli>,
    ) -> Outcome<String> {
        let (store, project) = {
            let st = self.state();
            let p = st.known_project(project)?;
            if p.archived {
                return Err(Failure::Refused(format!("project {project} is archived")));
            }
            (st.store.clone(), p.clone())
        };
        if !rules::launchable(&status) {
            let word = rules::status_word(&status);
            return Err(Failure::Refused(format!("a new task cannot be {word}")));
        }
        // A task file and an issue have the checklist in their text.
        let mut text = description.trim().to_owned();
        if !checklist.is_empty() {
            text += &format!("\n\n{CHECKLIST_HEADING}\n\n");
            for item in checklist {
                let words: Vec<&str> = item.split_whitespace().collect();
                text += &format!("- [ ] {}\n", words.join(" "));
            }
        }
        let task = store.create_with(&project, title, &text, status, agent)?;
        self.refresh();
        Ok(task.id)
    }

    /// Saves the user's changes of the title, the description, the checklist and the agent CLI. A
    /// task that launches, or has launched, keeps its CLI.
    pub fn edit(&self, id: &str, edit: &TaskEdit) -> Outcome {
        if edit.agent.as_ref().is_some_and(|c| c.from != c.to) {
            let st = self.state();
            let k = key_of(st.task(id)?);
            if st.launching.contains(&k) || st.launches.contains_key(&k) {
                return Err(Failure::Refused(format!(
                    "{id} is launched: its agent keeps its CLI"
                )));
            }
        }
        let store = self.store_of(id)?;
        let edited = store.edit_task(id, edit);
        self.refresh();
        edited.map_err(failed("edit", id))
    }

    /// Moves a todo task to the backlog, or a backlog task to todo.
    pub fn set_status(&self, id: &str, to: Status) -> Outcome {
        let store = {
            let st = self.state();
            let from = match to {
                Status::Todo => Status::Backlog,
                Status::Backlog => Status::Todo,
                _ => return Err(Failure::Refused("want todo or backlog".into())),
            };
            rules::change_status(st.task(id)?, &from, &to).map_err(Failure::Refused)?;
            st.store.clone()
        };
        let set = store.set_status(id, to);
        self.refresh();
        set.map_err(failed("move", id))
    }

    /// Ticks or clears item `n` of the checklist, counting from 1, which has the text `text` on the
    /// user's page.
    pub fn check(&self, id: &str, n: usize, text: &str, done: bool) -> Outcome {
        let store = self.store_of(id)?;
        let items = store.get(id)?.checklist;
        let item = n.checked_sub(1).and_then(|i| items.get(i));
        if item.is_none_or(|item| item.text != text) {
            self.refresh();
            return Err(Failure::Refused(format!("the checklist of {id} changed")));
        }
        let set = store.set_checked(id, n, done);
        self.refresh();
        set.map_err(failed("check", id))
    }

    pub fn comment(&self, id: &str, text: &str) -> Outcome {
        let store = self.store_of(id)?;
        let added = store.add_comment(id, text);
        self.refresh();
        added.map_err(failed("comment", id))
    }

    /// Moves the task to project `to` and returns its new ID.
    pub fn move_task(&self, id: &str, to: &str) -> Outcome<String> {
        let (store, from, to) = {
            let st = self.state();
            let t = st.task(id)?;
            st.facts(t)
                .change_project(&st.config)
                .map_err(Failure::Refused)?;
            let project = st.known_project(to)?;
            if !rules::takes(project, t) {
                return Err(Failure::Refused(format!("{id} cannot move to {to}")));
            }
            (st.store.clone(), t.project.clone(), project.clone())
        };
        let moved = store.move_task(&from, id, &to);
        self.refresh();
        Ok(moved.map_err(failed("move", id))?.id)
    }

    /// The store, when it has the task.
    fn store_of(&self, id: &str) -> Outcome<Store> {
        let st = self.state();
        st.task(id)?;
        Ok(st.store.clone())
    }

    pub fn add_project(&self, p: Project) -> Outcome {
        let name = p.name.clone();
        let store = self.state().store.clone();
        let added = store.add_project(p);
        self.refresh();
        added.map(drop).map_err(failed("add project", &name))
    }

    pub fn edit_project(&self, name: &str, edit: ProjectEdit) -> Outcome {
        let store = {
            let st = self.state();
            st.known_project(name)?;
            if edit.archived == Some(true)
                && let Some((_, id)) = st.launching.iter().find(|(project, _)| project == name)
            {
                return Err(Failure::Refused(format!("{id} is launching")));
            }
            st.store.clone()
        };
        let edited = store.edit_project(name, edit);
        self.refresh();
        edited.map(drop).map_err(failed("edit", name))
    }
}
