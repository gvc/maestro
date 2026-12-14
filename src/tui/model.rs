//! The TUI state and what each message does to it.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use jiff::ZonedDateTime;

use super::key::Key;
use super::theme::{Theme, status_look};
use super::{Cmd, Launcher, Loaded, Msg, Wrote};
use crate::error::Error;
use crate::store::{Agent, Clock, Config, Launch, Project, Status, Store, Task};

/// How often the TUI re-reads the task store.
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

/// The editor that opens task files when `$EDITOR` is empty.
const DEFAULT_EDITOR: &str = "vi";

// The screen size until the terminal reports its own, and when the output is not a terminal.
pub(crate) const DEFAULT_WIDTH: u16 = 80;
pub(crate) const DEFAULT_HEIGHT: u16 = 24;

// The fixed rows around the list: tabs, hints, rule and detail lines.
const HEADER_ROWS: usize = 2;
pub(crate) const DETAIL_ROWS: usize = 4;
const MIN_LIST_ROWS: usize = 1;

/// One tab of the TUI: the task statuses it shows, one group per status, top to bottom, or the
/// stats.
pub(crate) struct View {
    pub key: &'static str,
    pub name: &'static str,
    /// The Stats view: no tasks, the token use of the projects.
    pub stats: bool,
    /// The Done view: the done tasks still in their project's keep period, the most recently done
    /// first.
    pub kept: bool,
    pub groups: &'static [Status],
    /// The status of a task created in this view; `None` when the view creates none.
    pub new_status: Option<Status>,
    /// The key that moves the selected task from one status to another.
    pub move_key: Option<(&'static str, Status, Status)>,
}

/// The tabs. A done task shows in the Tasks view only while it has a launch record: its cleanup is
/// pending, running, or stopped at a worktree with uncommitted work. It shows in the Done view for
/// the keep period of its project, with or without a record.
pub(crate) static VIEWS: [View; 4] = [
    View {
        key: "1",
        name: "Tasks",
        stats: false,
        kept: false,
        groups: &[Status::InProgress, Status::Todo, Status::Done],
        new_status: Some(Status::Todo),
        move_key: Some(("b", Status::Todo, Status::Backlog)),
    },
    View {
        key: "2",
        name: "Backlog",
        stats: false,
        kept: false,
        groups: &[Status::Backlog],
        new_status: Some(Status::Backlog),
        move_key: Some(("t", Status::Backlog, Status::Todo)),
    },
    View {
        key: "3",
        name: "Done",
        stats: false,
        kept: true,
        groups: &[Status::Done],
        new_status: None,
        move_key: None,
    },
    View {
        key: "4",
        name: "Stats",
        stats: true,
        kept: false,
        groups: &[],
        new_status: None,
        move_key: None,
    },
];

/// Identifies a task across projects. The order is by project, then ID.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct TaskKey {
    pub project: String,
    pub id: String,
}

pub(crate) fn key_of(t: &Task) -> TaskKey {
    TaskKey {
        project: t.project.clone(),
        id: t.id.clone(),
    }
}

/// The tasks of one status in the current view and filter.
pub(crate) struct Group<'a> {
    pub status: Status,
    pub tasks: Vec<&'a Task>,
}

/// The TUI state. It reads the store on a timer. Writes run in commands and are followed by a
/// fresh read.
pub struct Model {
    pub(crate) store: Store,
    pub(crate) config: Vec<Project>,
    pub(crate) interval: Duration,
    #[allow(dead_code)] // Used by the e key.
    pub(crate) editor: String,
    #[allow(dead_code)] // Used by the launch keys.
    pub(crate) launcher: Option<Arc<dyn Launcher>>,
    /// The Midori mode that matches the terminal background: dark until the terminal reports a
    /// light one.
    pub(crate) theme: Theme,
    pub(crate) tasks: Vec<Task>,
    pub(crate) agents: HashMap<TaskKey, Agent>,
    pub(crate) launches: BTreeMap<TaskKey, Launch>,
    pub(crate) now: Clock,
    pub(crate) load_err: Option<String>,
    pub(crate) loaded: bool,
    /// Counts finished writes. A read requested before the last write finished is stale and
    /// dropped.
    pub(crate) generation: u64,
    /// The error of the last key or write. The next key press clears it.
    pub(crate) action_err: Option<String>,
    pub(crate) view: usize,
    /// A project name; empty shows every project.
    pub(crate) filter: String,
    pub(crate) selected: TaskKey,
    /// The index of the selected task in `rows()`.
    pub(crate) sel_index: usize,
    /// The first list line on screen.
    pub(crate) offset: usize,
    pub(crate) width: u16,
    pub(crate) height: u16,
}

impl Model {
    /// Returns the TUI model for the store. The project filter offers the projects of `cfg` and of
    /// every task on disk; new tasks go to projects of `cfg`, and only their tasks launch.
    /// `editor` is the `$EDITOR` command line. No launcher refuses launches.
    pub fn new(
        store: Store,
        cfg: Config,
        editor: &str,
        launcher: Option<Arc<dyn Launcher>>,
    ) -> Model {
        let editor = if editor.trim().is_empty() {
            DEFAULT_EDITOR
        } else {
            editor
        };
        Model {
            store,
            config: cfg.projects,
            interval: REFRESH_INTERVAL,
            editor: editor.into(),
            launcher,
            theme: Theme::new(true),
            tasks: Vec::new(),
            agents: HashMap::new(),
            launches: BTreeMap::new(),
            now: Arc::new(ZonedDateTime::now),
            load_err: None,
            loaded: false,
            generation: 0,
            action_err: None,
            view: 0,
            filter: String::new(),
            selected: TaskKey::default(),
            sel_index: 0,
            offset: 0,
            width: 0,
            height: 0,
        }
    }

    /// Loads the tasks, starts the refresh timer and asks the terminal for its background color,
    /// which picks the theme mode.
    pub fn init(&self) -> Vec<Cmd> {
        vec![self.load(true), Cmd::QueryBackground]
    }

    fn load(&self, tick: bool) -> Cmd {
        let store = self.store.clone();
        let generation = self.generation;
        Cmd::run(move || {
            let (tasks, err) = store.list();
            let (agents, agent_err) = store.agents();
            let (launches, launch_err) = store.launches();
            let errs: Vec<Error> = [err, agent_err, launch_err].into_iter().flatten().collect();
            Msg::Loaded(Box::new(Loaded {
                tasks,
                agents,
                launches,
                err: Error::join(errs).map(|e| e.to_string()),
                generation,
                tick,
            }))
        })
    }

    /// Handles a message and returns the work it asks for.
    pub fn update(&mut self, msg: Msg) -> Vec<Cmd> {
        let mut cmds = Vec::new();
        match msg {
            Msg::Size(width, height) => (self.width, self.height) = (width, height),
            Msg::Background { dark } => self.theme = Theme::new(dark),
            // The terminal may have switched between dark and light while another window had
            // focus.
            Msg::Focus => cmds.push(Cmd::QueryBackground),
            Msg::Key(key) => {
                self.action_err = None;
                cmds = self.press(&key);
            }
            Msg::Paste(_) => {}
            Msg::Tick => return vec![self.load(true)],
            Msg::Loaded(loaded) => {
                if loaded.tick {
                    cmds.push(Cmd::After(self.interval, Msg::Tick));
                }
                // A read from before the last write finished is stale.
                if loaded.generation >= self.generation {
                    self.apply(*loaded);
                }
            }
            Msg::Wrote(wrote) => {
                let Wrote { err } = *wrote;
                self.generation += 1;
                if err.is_some() {
                    self.action_err = err;
                }
                cmds.push(self.load(false));
            }
        }
        self.clamp_scroll();
        cmds
    }

    fn apply(&mut self, loaded: Loaded) {
        self.tasks = loaded.tasks;
        self.load_err = loaded.err;
        self.loaded = true;
        self.agents = loaded
            .agents
            .into_iter()
            .map(|a| {
                let key = TaskKey {
                    project: a.project.clone(),
                    id: a.id.clone(),
                };
                (key, a)
            })
            .collect();
        self.launches = loaded
            .launches
            .into_iter()
            .map(|l| {
                let key = TaskKey {
                    project: l.project.clone(),
                    id: l.id.clone(),
                };
                (key, l)
            })
            .collect();
        if !self.filter.is_empty() && !self.projects().contains(&self.filter) {
            self.filter.clear();
        }
        self.reselect(self.sel_index);
    }

    fn press(&mut self, key: &Key) -> Vec<Cmd> {
        match key.name.as_str() {
            "q" | "ctrl+c" => return vec![Cmd::Quit],
            "esc" => self.set_filter(""),
            "up" | "k" => self.move_by(-1),
            "down" | "j" => self.move_by(1),
            name => {
                if let Some(i) = VIEWS.iter().position(|v| v.key == name) {
                    self.set_view(i);
                }
            }
        }
        Vec::new()
    }

    /// The sorted names of the configured projects and of the projects that hold tasks.
    pub(crate) fn projects(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .config
            .iter()
            .map(|p| p.name.clone())
            .chain(self.tasks.iter().map(|t| t.project.clone()))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// The configured project named `name`.
    pub(crate) fn project(&self, name: &str) -> Option<&Project> {
        self.config.iter().find(|p| p.name == name)
    }

    /// The non-empty groups of the current view, in view order. Inside a group, tasks keep the
    /// store order: project, then ID number. The Done view lists the most recently done first.
    pub(crate) fn groups(&self) -> Vec<Group<'_>> {
        let view = &VIEWS[self.view];
        let mut groups = Vec::new();
        for status in view.groups {
            let mut tasks: Vec<&Task> = self
                .tasks
                .iter()
                .filter(|t| t.status == *status)
                .filter(|t| self.filter.is_empty() || t.project == self.filter)
                .filter(|t| *status != Status::Done || self.lists_done(t))
                .collect();
            if view.kept {
                tasks.sort_by(|a, b| b.done.cmp(&a.done));
            }
            if !tasks.is_empty() {
                groups.push(Group {
                    status: status.clone(),
                    tasks,
                });
            }
        }
        groups
    }

    /// Whether the current view lists done task `t`: the Done view while `t` is kept, the Tasks
    /// view while `t` has a launch record.
    fn lists_done(&self, t: &Task) -> bool {
        if VIEWS[self.view].kept {
            return self.kept(t);
        }
        self.launches.contains_key(&key_of(t))
    }

    /// Whether done task `t` is inside its project's keep period. A project missing from
    /// `config.yml` keeps its tasks for the default period.
    fn kept(&self, t: &Task) -> bool {
        let keep = match self.project(&t.project) {
            Some(p) => p.keep_done(),
            None => Project::default().keep_done(),
        };
        let Some(done) = &t.done else {
            return false;
        };
        (self.now)().timestamp().duration_since(done.timestamp()) < keep
    }

    /// The selectable tasks in screen order.
    fn rows(&self) -> Vec<TaskKey> {
        self.groups()
            .iter()
            .flat_map(|g| g.tasks.iter().map(|t| key_of(t)))
            .collect()
    }

    /// The loaded task `k`.
    pub(crate) fn task(&self, k: &TaskKey) -> Option<&Task> {
        self.tasks
            .iter()
            .find(|t| t.project == k.project && t.id == k.id)
    }

    /// The selected task.
    pub(crate) fn selected_task(&self) -> Option<&Task> {
        self.rows()
            .contains(&self.selected)
            .then(|| self.task(&self.selected))
            .flatten()
    }

    /// Keeps the selected task when it is still listed. Otherwise it selects the row at index
    /// `fallback`, clamped to the list.
    fn reselect(&mut self, fallback: usize) {
        let rows = self.rows();
        if let Some(i) = rows.iter().position(|k| *k == self.selected) {
            self.sel_index = i;
            return;
        }
        self.sel_index = fallback.min(rows.len().saturating_sub(1));
        self.selected = rows.get(self.sel_index).cloned().unwrap_or_default();
    }

    /// Moves the selection by `delta` rows, or, in the Stats view, scrolls the table by `delta`
    /// lines.
    fn move_by(&mut self, delta: isize) {
        if VIEWS[self.view].stats {
            self.offset = self.offset.saturating_add_signed(delta);
            return;
        }
        self.reselect(self.sel_index);
        let rows = self.rows();
        if rows.is_empty() {
            return;
        }
        self.sel_index = self
            .sel_index
            .saturating_add_signed(delta)
            .min(rows.len() - 1);
        self.selected = rows[self.sel_index].clone();
    }

    fn set_view(&mut self, i: usize) {
        if i == self.view {
            return;
        }
        (self.view, self.offset) = (i, 0);
        self.reselect(0);
    }

    /// Shows the tasks of project `name` only, or of every project when `name` is empty. A change
    /// of filter scrolls to the top.
    pub(crate) fn set_filter(&mut self, name: &str) {
        if name == self.filter {
            return;
        }
        self.filter = name.into();
        self.offset = 0;
        self.reselect(0);
    }

    /// Why task `t` cannot move to another project, or `None` when it can: it is todo or backlog,
    /// not launched, and another project is configured. A launched task's worktree, branch and
    /// agent belong to its ID, which the move changes.
    pub(crate) fn move_refusal(&self, t: &Task) -> Option<String> {
        if !launchable(&t.status) {
            let word = status_look(&t.status).word;
            return Some(format!(
                "{} is {word}: only todo and backlog tasks change project",
                t.id
            ));
        }
        if self.launches.contains_key(&key_of(t)) {
            return Some(format!(
                "{} is launched: only tasks not launched change project",
                t.id
            ));
        }
        if !self.config.iter().any(|p| p.name != t.project) {
            return Some("no other project in config.yml: N adds one".into());
        }
        None
    }

    pub(crate) fn size(&self) -> (usize, usize) {
        let or = |v: u16, default: u16| usize::from(if v == 0 { default } else { v });
        (
            or(self.width, DEFAULT_WIDTH),
            or(self.height, DEFAULT_HEIGHT),
        )
    }

    pub(crate) fn list_height(&self) -> usize {
        let (_, height) = self.size();
        let mut rows = HEADER_ROWS + 1 + DETAIL_ROWS;
        if !self.err_text().is_empty() {
            rows += 1;
        }
        height.saturating_sub(rows).max(MIN_LIST_ROWS)
    }

    /// The action error and the load error on one line, or an empty string.
    pub(crate) fn err_text(&self) -> String {
        [&self.action_err, &self.load_err]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n")
            .replace('\n', "; ")
    }

    /// Moves the list window so the selected row is visible, with its group heading when it is the
    /// first row of its group.
    fn clamp_scroll(&mut self) {
        let height = self.list_height();
        if VIEWS[self.view].stats {
            self.offset = 0;
            return;
        }
        let mut line = None;
        let mut total = 0;
        let mut first = false;
        for g in self.groups() {
            total += 1; // the heading
            for (i, t) in g.tasks.iter().enumerate() {
                if key_of(t) == self.selected {
                    line = Some(total);
                    first = i == 0;
                }
                total += 1;
            }
        }
        if let Some(line) = line {
            let top = if line > 0 && first { line - 1 } else { line };
            if top < self.offset {
                self.offset = top;
            }
            if line >= self.offset + height {
                self.offset = line + 1 - height;
            }
        }
        self.offset = self.offset.min(total.saturating_sub(height));
    }
}

pub(crate) fn launchable(s: &Status) -> bool {
    matches!(s, Status::Todo | Status::Backlog)
}
