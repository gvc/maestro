//! The TUI state and what each message does to it.

use std::collections::{BTreeMap, HashMap};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use jiff::ZonedDateTime;

use super::actions::Question;
use super::cyber::Cyber;
use super::form::{Form, Kind};
use super::key::Key;
use super::projects::project_key;
use super::theme::{GITHUB_ICON, ISSUE_ICON, Look, Theme, asleep_look, status_look};
use super::{Cmd, Launcher, Loaded, Msg, Wrote};
use crate::error::{Error, ErrorKind};
use crate::plugin::Plugins;
use crate::rules;
use crate::store::{Agent, AgentCli, Clock, Config, Launch, Project, Status, Store, Task};
use crate::watch::{AgentCheck, Merge, PrState, SkillCheck};

/// How often the TUI re-reads the task store.
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

/// The editor that opens task files when `$EDITOR` is empty.
const DEFAULT_EDITOR: &str = "vi";

// The screen size until the terminal reports its own, and when the output is not a terminal.
pub(crate) const DEFAULT_WIDTH: u16 = 80;
pub(crate) const DEFAULT_HEIGHT: u16 = 24;

// The fixed rows around the list: tabs, hints, rule and detail lines.
pub(crate) const HEADER_ROWS: usize = 2;
pub(crate) const DETAIL_ROWS: usize = 4;
pub(crate) const MIN_LIST_ROWS: usize = 1;

/// A screen with fewer rows than this has no blank lines around the tasks of a group: the tasks get
/// them.
const PADDED_HEIGHT: usize = 20;

/// One tab of the TUI: the task statuses it shows, one group per status, top to bottom, the stats,
/// or the projects. The in-progress tasks whose agent sleeps get a group of their own, right under
/// the rest.
pub(crate) struct View {
    pub key: &'static str,
    pub name: &'static str,
    /// The Stats view: no tasks, the token use of the projects.
    pub stats: bool,
    /// The Done view: the done tasks still in their project's keep period, the most recently done
    /// first.
    pub kept: bool,
    /// The Projects view: the projects of `config.yml` in place of tasks.
    pub projects: bool,
    pub groups: &'static [Status],
    /// The status of a task created in this view; `None` when the view creates none.
    pub new_status: Option<Status>,
    /// The key that moves the selected task from one status to another.
    pub move_key: Option<(&'static str, Status, Status)>,
}

/// The tabs. A done task shows in the Tasks view only while it has a launch record: its cleanup is
/// pending, running, or stopped at a worktree with uncommitted work. It shows in the Done view for
/// the keep period of its project, with or without a record.
pub(crate) static VIEWS: [View; 5] = [
    View {
        key: "1",
        name: "Tasks",
        stats: false,
        kept: false,
        projects: false,
        groups: &[Status::InProgress, Status::Todo, Status::Done],
        new_status: Some(Status::Todo),
        move_key: Some(("b", Status::Todo, Status::Backlog)),
    },
    View {
        key: "2",
        name: "Backlog",
        stats: false,
        kept: false,
        projects: false,
        groups: &[Status::Backlog],
        new_status: Some(Status::Backlog),
        move_key: Some(("t", Status::Backlog, Status::Todo)),
    },
    View {
        key: "3",
        name: "Done",
        stats: false,
        kept: true,
        projects: false,
        groups: &[Status::Done],
        new_status: None,
        move_key: None,
    },
    View {
        key: "4",
        name: "Stats",
        stats: true,
        kept: false,
        projects: false,
        groups: &[],
        new_status: None,
        move_key: None,
    },
    View {
        key: "5",
        name: "Projects",
        stats: false,
        kept: false,
        projects: true,
        groups: &[],
        new_status: None,
        move_key: None,
    },
];

/// Identifies a task across projects. The order is by project, then ID. A row of the Projects view
/// has the key of its project, with no ID.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TaskKey {
    pub(crate) project: String,
    pub(crate) id: String,
}

pub(crate) fn key_of(t: &Task) -> TaskKey {
    TaskKey {
        project: t.project.clone(),
        id: t.id.clone(),
    }
}

/// The tasks of one status in the current view and filter, or the sleeping ones among them.
pub(crate) struct Group<'a> {
    /// The glyph and the heading over the tasks.
    pub look: Look,
    pub tasks: Vec<&'a Task>,
}

/// A line of the task list.
pub(crate) enum ListLine<'a> {
    /// The heading of a group, and the number of its tasks.
    Heading(Look, usize),
    /// The padding above the first task of a group and below the last one.
    Blank,
    Task(&'a Task),
    Project(&'a Project),
}

impl ListLine<'_> {
    /// Identifies the row of a task or a project. The other lines have no key.
    pub(crate) fn key(&self) -> Option<TaskKey> {
        match self {
            ListLine::Heading(..) | ListLine::Blank => None,
            ListLine::Task(t) => Some(key_of(t)),
            ListLine::Project(p) => Some(project_key(&p.name)),
        }
    }
}

/// The TUI state. It reads the store on a timer. Writes run in commands and are followed by a
/// fresh read.
pub struct Model {
    pub(crate) store: Store,
    pub(crate) config: Vec<Project>,
    /// The projects and the plugin settings as the last read of `config.yml` had them. The TUI
    /// starts with those of the first read, so only a later one can change them.
    pub(super) config_read: Option<Config>,
    pub(crate) interval: Duration,
    pub(crate) editor: String,
    pub(crate) launcher: Option<Arc<dyn Launcher>>,
    /// Marks the tasks that are GitHub issues.
    pub(crate) issue_icon: &'static str,
    /// The Midori mode that matches the terminal background: dark until the terminal reports a
    /// light one. Its styles are those of the look that is on.
    pub(crate) theme: Theme,
    pub(crate) cyber: Cyber,
    pub(crate) tasks: Vec<Task>,
    pub(crate) agents: HashMap<TaskKey, Agent>,
    pub(crate) launches: BTreeMap<TaskKey, Launch>,
    pub(crate) now: Clock,
    /// The tasks whose launch, or resume, has not returned yet, and the spinner frame they show;
    /// `spin_timer` is set while the timer of the next frame runs.
    pub(crate) launching: Vec<TaskKey>,
    pub(crate) resuming: Vec<TaskKey>,
    pub(crate) spin_frame: usize,
    pub(crate) spin_timer: bool,
    /// The last agent check of each launched task, and the tasks whose check has not returned.
    pub(crate) checks: HashMap<TaskKey, AgentCheck>,
    pub(crate) agent_checking: Vec<TaskKey>,
    /// The plugins that are on. Each load reads them again with the projects.
    pub(crate) plugins: Plugins,
    /// The last skill check of each project, by name, and the projects whose check has not
    /// returned.
    pub(crate) skills: HashMap<String, SkillCheck>,
    pub(crate) skill_checking: Vec<String>,
    /// The last PR check of each launched task, and the tasks whose check has not returned.
    pub(crate) prs: HashMap<TaskKey, PrState>,
    pub(crate) pr_checking: Vec<TaskKey>,
    /// The tasks whose PR merges, until a PR check sees the outcome.
    pub(crate) merging: HashMap<TaskKey, Merge>,
    /// The tasks whose PR is about to show beside the list.
    pub(crate) showing: Vec<TaskKey>,
    pub(crate) confirm: Option<Question>,
    /// The done tasks whose cleanup has not returned, and those whose cleanup ran in this session,
    /// with its error. A task in `cleanups` is not cleaned up again on its own: d tries again, and
    /// D also deletes a worktree with uncommitted changes.
    pub(crate) cleaning: Vec<TaskKey>,
    pub(crate) cleanups: HashMap<TaskKey, Option<String>>,
    /// The reader of the Stats view, and the last read.
    /// The badges on their way to a tab or a row, the tabs and rows lit after a landing, and the
    /// task the form created, until a read shows it and its flight starts.
    pub(crate) flights: Vec<super::anim::Flight>,
    pub(crate) lights: Vec<super::anim::Light>,
    pub(crate) created: Option<super::anim::Creation>,
    pub(crate) usage: Option<super::stats::UsageSource>,
    pub(crate) stats: super::stats::StatsState,
    pub(crate) load_err: Option<String>,
    pub(crate) loaded: bool,
    /// Counts finished writes. A read requested before the last write finished is stale and
    /// dropped.
    pub(crate) generation: u64,
    /// The error of the last key or write. The next key press clears it.
    pub(crate) action_err: Option<String>,
    pub(crate) form: Form,
    /// The key help replaces the list while it is open; `help_top` is its first line on screen.
    pub(crate) help: bool,
    pub(crate) help_top: usize,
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
        // A look that cannot be read is the plain one. The next c writes the file again.
        let cyber = Cyber::new(store.look().unwrap_or_default());
        Model {
            store,
            config: cfg.projects,
            config_read: None,
            interval: REFRESH_INTERVAL,
            editor: editor.into(),
            launcher,
            issue_icon: ISSUE_ICON,
            theme: cyber.theme(true),
            cyber,
            tasks: Vec::new(),
            agents: HashMap::new(),
            launches: BTreeMap::new(),
            now: Arc::new(ZonedDateTime::now),
            launching: Vec::new(),
            resuming: Vec::new(),
            spin_frame: 0,
            spin_timer: false,
            checks: HashMap::new(),
            agent_checking: Vec::new(),
            plugins: Plugins::builtin(),
            skills: HashMap::new(),
            skill_checking: Vec::new(),
            prs: HashMap::new(),
            pr_checking: Vec::new(),
            merging: HashMap::new(),
            showing: Vec::new(),
            confirm: None,
            cleaning: Vec::new(),
            cleanups: HashMap::new(),
            flights: Vec::new(),
            lights: Vec::new(),
            created: None,
            usage: None,
            stats: Default::default(),
            load_err: None,
            loaded: false,
            generation: 0,
            action_err: None,
            form: Form::default(),
            help: false,
            help_top: 0,
            view: 0,
            filter: String::new(),
            selected: TaskKey::default(),
            sel_index: 0,
            offset: 0,
            width: 0,
            height: 0,
        }
    }

    /// Draws for Rex, which has the icons of Nerd Fonts whatever the font of the user is. A program
    /// cannot ask a terminal which icons it has, so the others get a common character.
    pub fn in_rex(mut self) -> Model {
        self.issue_icon = GITHUB_ICON;
        self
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
            let (config, config_err) = match store.config() {
                Ok(config) => (Some(config), None),
                Err(err) if err.kind() == ErrorKind::NotExist => (None, None),
                Err(err) => (None, Some(err)),
            };
            // Without the settings of config.yml, the plugins stay as they are.
            let plugins = config_err.is_none().then(|| {
                let settings = config.as_ref().map(|c| &c.plugins);
                Plugins::load(Some(&store.home), settings.unwrap_or(&Default::default()))
            });
            let plugins_err = plugins.as_ref().and_then(Plugins::err);
            let errs = [err, agent_err, launch_err, config_err, plugins_err];
            let errs: Vec<Error> = errs.into_iter().flatten().collect();
            Msg::Loaded(Box::new(Loaded {
                tasks,
                agents,
                launches,
                config,
                plugins,
                err: Error::join(errs).map(|e| e.to_string()),
                generation,
                tick,
            }))
        })
    }

    /// Handles a message and returns the work it asks for.
    pub fn update(&mut self, msg: Msg) -> Vec<Cmd> {
        let mut cmds = Vec::new();
        let animating = self.animating();
        let err = self.err_text();
        match msg {
            Msg::Size(width, height) => (self.width, self.height) = (width, height),
            Msg::Background { dark } => self.theme = self.cyber.theme(dark),
            Msg::Focus => {
                self.cyber.focus = true;
                // The terminal may have switched between dark and light while another window had
                // focus.
                cmds.push(Cmd::QueryBackground);
            }
            Msg::Blur => self.cyber.focus = false,
            Msg::Idle => self.cyber.tick(),
            Msg::Key(key) => {
                self.action_err = None;
                if self.form.open() {
                    cmds = self.form_key(&key);
                    self.scroll_form();
                } else if let Some(question) = self.confirm.take() {
                    // y answers yes; any other key cancels.
                    match key.name.as_str() {
                        "ctrl+c" => return vec![Cmd::Quit],
                        "y" => cmds = self.answer(question),
                        _ => {}
                    }
                } else if self.help {
                    cmds = self.help_key(&key);
                } else {
                    cmds = self.press(&key);
                }
            }
            Msg::Paste(text) => {
                if self.form.open() && !self.form.busy {
                    self.form.insert(&text);
                    self.refilter();
                    self.scroll_form();
                }
            }
            Msg::Tick => return vec![self.load(true)],
            Msg::Loaded(loaded) => {
                if loaded.tick {
                    cmds.push(Cmd::After(self.interval, Msg::Tick));
                }
                // A read from before the last write finished is stale.
                if loaded.generation >= self.generation {
                    let anim = self.animate(&loaded.tasks);
                    self.apply(*loaded);
                    cmds.extend(self.check_prs());
                    cmds.extend(self.check_agents());
                    cmds.extend(self.check_skills());
                    cmds.extend(self.start_cleanups());
                    cmds.extend(self.read_stats());
                    cmds.extend(anim);
                }
            }
            Msg::Checks(results) => self.checked(results),
            Msg::Prs(results) => cmds = self.pr_checked(results),
            Msg::Skills(project, check) => {
                self.skill_checking.retain(|p| *p != project);
                self.skills.insert(project, *check);
            }
            Msg::Spin => cmds = self.turn(),
            Msg::Frame => cmds.extend(self.advance()),
            Msg::Stats(reports, err) => {
                (self.stats.reports, self.stats.err) = (reports, err);
                (self.stats.reading, self.stats.read) = (false, true);
            }
            Msg::Edited(draft, err) => {
                let store = self.store.clone();
                cmds.push(Cmd::run(move || {
                    wrote_result(store.save_draft(&draft, err).err().map(|e| e.to_string()))
                }));
            }
            Msg::Wrote(mut wrote) => {
                let start = wrote.start.take();
                let anim = self.wrote(*wrote);
                cmds.push(self.load(false));
                cmds.extend(anim);
                if let Some(k) = start {
                    cmds.extend(self.launch(k, None));
                    cmds.extend(self.spin());
                }
            }
        }
        self.clamp_scroll();
        self.show_error(&err);
        if !animating && self.animating() && !cmds.iter().any(|c| matches!(c, Cmd::Frame)) {
            cmds.push(Cmd::Frame);
        }
        cmds.extend(self.cyber.idle());
        cmds
    }

    fn wrote(&mut self, wrote: Wrote) -> Option<Cmd> {
        let mut anim = None;
        self.generation += 1;
        let failed = wrote.err.is_some();
        if failed {
            self.action_err = wrote.err;
        }
        if let Some(k) = wrote.launch {
            self.launching.retain(|x| *x != k);
            if !failed {
                self.show_started(&k);
            }
        }
        if let Some(k) = wrote.resume {
            if !failed {
                self.show_started(&k);
            }
            self.resuming.retain(|x| *x != k);
            self.checks.remove(&k); // check the agent in its new tab
        }
        if let Some(k) = wrote.slept {
            self.checks.remove(&k); // the next one counts the changes in its worktree
        }
        if let Some(k) = wrote.shown {
            self.showing.retain(|x| *x != k);
        }
        if let Some(k) = wrote.merged {
            if failed {
                self.merging.remove(&k);
                self.prs.remove(&k); // check it again
            } else if let Some(merge) = self.merging.get_mut(&k) {
                *merge = Merge::Returned((self.now)().timestamp());
            }
        }
        if let Some(k) = wrote.cleaned {
            self.cleaning.retain(|x| *x != k);
            self.cleanups.insert(k, wrote.clean_err);
        }
        if wrote.submit {
            self.form.busy = false;
        }
        if failed {
            return None;
        }
        match wrote.project {
            Some(project) => {
                if wrote.submit {
                    self.form = Form::default();
                }
                self.take_config(wrote.config, project, wrote.submit);
            }
            None if !wrote.submit => {}
            None => {
                if let Some(dialog) = self.dialog()
                    && let Some(task) = &wrote.task
                {
                    // The badge leaves the dialog's title field once a read shows the task. A
                    // refresh read may have shown it already.
                    self.created = Some(super::anim::Creation {
                        key: task.clone(),
                        from: dialog.title_at(),
                    });
                    anim = self.animate(&self.tasks.clone());
                }
                self.form = Form::default();
                if let Some(task) = wrote.task {
                    if !self.filter.is_empty() && self.filter != task.project {
                        self.filter.clone_from(&task.project);
                    }
                    self.selected = task;
                }
            }
        }
        anim
    }

    fn apply(&mut self, loaded: Loaded) {
        let rows = self.rows();
        let was_put_away = self.put_away(&self.selected);
        match (&self.config_read, loaded.config) {
            (None, config) => self.config_read = Some(config.unwrap_or_default()),
            // An open form names its project by its place in the config, so a change waits for it.
            (Some(last), Some(config)) if *last != config && !self.form.open() => {
                let projects = config.projects.clone();
                self.config_read = Some(config);
                self.set_config(projects);
            }
            _ => {}
        }
        if let Some(plugins) = loaded.plugins {
            self.plugins = plugins;
        }
        self.show_agents(&loaded.agents);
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
        // A task cleaned up starts afresh with a new record.
        self.cleanups.retain(|k, _| self.launches.contains_key(k));
        // Nothing checks the PR of a done task, or of one without a record.
        let tasks = &self.tasks;
        self.merging.retain(|k, _| {
            let done = |t: &Task| t.status == Status::Done && key_of(t) == *k;
            self.launches.contains_key(k) && !tasks.iter().any(done)
        });
        if !was_put_away && self.put_away(&self.selected) {
            self.select_neighbor(&rows);
        }
        self.reselect(self.sel_index);
    }

    /// Whether task `k` is done or its agent sleeps: the user is finished with it for now.
    fn put_away(&self, k: &TaskKey) -> bool {
        self.asleep(k) || self.task(k).is_some_and(|t| t.status == Status::Done)
    }

    /// Selects the row that was below the selected one in `before`, the rows of the last read, or
    /// the one above it when there is none below. Rows that left the list since are skipped. The
    /// selection stays when no other row is left.
    fn select_neighbor(&mut self, before: &[TaskKey]) {
        let Some(i) = before.iter().position(|k| *k == self.selected) else {
            return;
        };
        let rows = self.rows();
        let mut near = before[i + 1..].iter().chain(before[..i].iter().rev());
        if let Some(k) = near.find(|k| rows.contains(k)) {
            self.selected = k.clone();
        }
    }

    fn press(&mut self, key: &Key) -> Vec<Cmd> {
        match key.name.as_str() {
            "q" | "ctrl+c" => return vec![Cmd::Quit],
            "?" => (self.help, self.help_top) = (true, 0),
            "/" => self.open_filter_form(),
            "esc" => self.set_filter(""),
            "n" if VIEWS[self.view].projects => self.form = Form::new(Kind::Project, None),
            "n" => self.open_form(),
            "N" => self.form = Form::new(Kind::Project, None),
            "P" => self.open_move_form(),
            "e" if VIEWS[self.view].projects => self.open_edit_form(),
            "e" => return self.edit_selected(),
            "a" => return self.archive_selected(),
            "enter" => {
                let mut cmds = self.start_selected(None);
                cmds.extend(self.spin());
                return cmds;
            }
            "p" => return self.show_pr_selected(),
            "o" => return self.browse_pr_selected(),
            "m" => self.ask_merge(),
            "s" => return self.sleep_selected(),
            "d" => return self.done_selected(),
            "D" => self.delete_selected(),
            "c" => return self.switch_look(),
            "up" | "k" => self.move_by(-1),
            "down" | "j" => self.move_by(1),
            name => {
                if let Some(plugin) = self.plugins.by_key(name).cloned() {
                    let mut cmds = self.start_selected(Some(plugin));
                    cmds.extend(self.spin());
                    return cmds;
                }
                if VIEWS[self.view]
                    .move_key
                    .as_ref()
                    .is_some_and(|(key, ..)| *key == name)
                {
                    return self.move_selected();
                }
                if let Some(i) = VIEWS.iter().position(|v| v.key == name) {
                    self.set_view(i);
                }
                return self.read_stats().into_iter().collect();
            }
        }
        Vec::new()
    }

    fn help_key(&mut self, key: &Key) -> Vec<Cmd> {
        match key.name.as_str() {
            "ctrl+c" => return vec![Cmd::Quit],
            "?" | "esc" | "q" => self.help = false,
            "up" | "k" => self.help_top = self.help_top.saturating_sub(1),
            "down" | "j" => self.help_top += 1,
            _ => {}
        }
        Vec::new()
    }

    /// Moves the selected task with the active view's move key.
    fn move_selected(&mut self) -> Vec<Cmd> {
        let Some((_, from, to)) = VIEWS[self.view].move_key.clone() else {
            return Vec::new();
        };
        let Some(t) = self.selected_task() else {
            return Vec::new();
        };
        if let Err(refusal) = rules::change_status(t, &from, &to) {
            self.action_err = Some(refusal);
            return Vec::new();
        }
        let store = self.store.clone();
        let id = t.id.clone();
        vec![Cmd::run(move || {
            wrote_result(store.set_status(&id, to).err().map(|e| e.to_string()))
        })]
    }

    /// Opens the selected task in the editor: its file, or a copy when it has none. The TUI suspends
    /// until the editor exits, then saves the copy and reads the store again.
    fn edit_selected(&mut self) -> Vec<Cmd> {
        let Some(t) = self.selected_task() else {
            return Vec::new();
        };
        let draft = match self.store.draft(&t.project, &t.id) {
            Ok(draft) => draft,
            Err(err) => {
                self.action_err = Some(format!("edit: {err}"));
                return Vec::new();
            }
        };
        // Through sh, so the command line may carry arguments, with the path as its last one.
        let mut editor = Command::new("sh");
        editor
            .arg("-c")
            .arg(format!("{} \"$1\"", self.editor))
            .arg("sh")
            .arg(&draft.path);
        let done = |err: Option<String>| {
            let err = err.map(|e| format!("editor: {e}"));
            if draft.is_copy() {
                Msg::Edited(Box::new(draft), err)
            } else {
                wrote_result(err)
            }
        };
        vec![Cmd::Exec(editor, Box::new(done))]
    }

    /// The sorted names of the configured projects and of the projects that hold tasks, without the
    /// archived ones.
    pub(crate) fn projects(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .config
            .iter()
            .map(|p| p.name.clone())
            .chain(self.tasks.iter().map(|t| t.project.clone()))
            .filter(|name| !self.archived(name))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// The configured project named `name`.
    pub(crate) fn project(&self, name: &str) -> Option<&Project> {
        self.config.iter().find(|p| p.name == name)
    }

    /// The agent CLI of task `t`: the one its agent runs, once launched, else its own or its
    /// project's.
    pub(crate) fn task_cli(&self, t: &Task) -> AgentCli {
        if let Some(rec) = self.launches.get(&key_of(t)) {
            return rec.agent;
        }
        match self.project(&t.project) {
            Some(p) => t.agent_cli(p),
            None => t.agent.unwrap_or_default(),
        }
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
                .filter(|t| !self.hidden(t))
                .filter(|t| *status != Status::Done || self.lists_done(t))
                .collect();
            if view.kept {
                tasks.sort_by(|a, b| b.done.cmp(&a.done));
            }
            let (asleep, awake): (Vec<&Task>, Vec<&Task>) =
                tasks.into_iter().partition(|t| self.asleep(&key_of(t)));
            for (look, tasks) in [(status_look(status), awake), (asleep_look(), asleep)] {
                if !tasks.is_empty() {
                    groups.push(Group { look, tasks });
                }
            }
        }
        groups
    }

    /// The lines of the list, those off screen too: the groups one below the other. Each has a blank
    /// line above and below its tasks, unless the screen is too short for it.
    pub(crate) fn list(&self) -> Vec<ListLine<'_>> {
        let (_, height) = self.size();
        let padding = || (height >= PADDED_HEIGHT).then_some(ListLine::Blank);
        let mut lines = Vec::new();
        if VIEWS[self.view].projects {
            for (look, projects) in self.project_groups() {
                lines.push(ListLine::Heading(look, projects.len()));
                lines.extend(padding());
                lines.extend(projects.into_iter().map(ListLine::Project));
                lines.extend(padding());
            }
            return lines;
        }
        for g in self.groups() {
            lines.push(ListLine::Heading(g.look, g.tasks.len()));
            lines.extend(padding());
            lines.extend(g.tasks.into_iter().map(ListLine::Task));
            lines.extend(padding());
        }
        lines
    }

    /// Whether `t` is hidden because its project is archived. A launched task always shows: its
    /// agent may run.
    fn hidden(&self, t: &Task) -> bool {
        self.archived(&t.project) && !self.launches.contains_key(&key_of(t))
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
        rules::kept(t, self.project(&t.project), (self.now)().timestamp())
    }

    /// The selectable rows in screen order.
    fn rows(&self) -> Vec<TaskKey> {
        self.list().iter().filter_map(ListLine::key).collect()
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

    /// Keeps the selected row when it is still listed. Otherwise it selects the row at index
    /// `fallback`, clamped to the list.
    pub(super) fn reselect(&mut self, fallback: usize) {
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
        self.show_view();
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

    /// Why task `t` cannot move to another project, or `None` when it can.
    pub(crate) fn move_refusal(&self, t: &Task) -> Option<String> {
        self.facts(t).change_project(&self.config).err()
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
        height
            .saturating_sub(self.fixed_rows() + self.bottom_rows())
            .max(MIN_LIST_ROWS)
    }

    /// The number of rows that are neither list nor details: the header rows, the error line, the
    /// rule, and the bottom of the frame that the cyber look draws.
    pub(crate) fn fixed_rows(&self) -> usize {
        let err = usize::from(!self.err_text().is_empty());
        HEADER_ROWS + err + 1 + usize::from(self.framed())
    }

    /// The number of lines below the rule: the detail lines, or the form there when its fields take
    /// more.
    pub(crate) fn bottom_rows(&self) -> usize {
        if !self.form.below() {
            return DETAIL_ROWS;
        }
        self.form_rows().iter().sum::<usize>().max(DETAIL_ROWS)
    }

    /// The number of lines the key help gets: the screen less the header rows and the error line.
    pub(crate) fn help_rows(&self) -> usize {
        let (_, height) = self.size();
        let err = usize::from(!self.err_text().is_empty());
        height
            .saturating_sub(HEADER_ROWS + err + self.help_frame_rows())
            .max(1)
    }

    /// The action error and the load error on one line, or an empty string. While the new-task
    /// dialog is open, it shows the action error itself.
    pub(crate) fn err_text(&self) -> String {
        let action = self.action_err.as_ref();
        [
            action.filter(|_| !self.form.kind.dialog()),
            self.load_err.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n")
        .replace('\n', "; ")
    }

    /// Moves the list window so the selected row is visible, with its group heading when it is the
    /// first row of its group, and with the padding below when it is the last one.
    fn clamp_scroll(&mut self) {
        if self.help {
            let last = self
                .theme
                .help_lines(self.help_cells(), &self.plugins)
                .len()
                .saturating_sub(self.help_rows());
            self.help_top = self.help_top.min(last);
        }
        let height = self.list_height();
        if VIEWS[self.view].stats {
            let (width, _) = self.size();
            let last = self.stats_lines(width).len().saturating_sub(height);
            self.offset = self.offset.min(last);
            return;
        }
        let lines = self.list();
        let total = lines.len();
        let mut offset = self.offset;
        if let Some(line) = self.list_line(&self.selected) {
            let above = lines[..line]
                .iter()
                .rposition(|l| !matches!(l, ListLine::Blank));
            let top = above
                .filter(|i| matches!(lines[*i], ListLine::Heading(..)))
                .unwrap_or(line);
            let padded = matches!(lines.get(line + 1), Some(ListLine::Blank));
            let bottom = line + usize::from(padded);
            // In a window too short for all of them, the row goes before the heading, and the
            // heading before the padding.
            offset = offset
                .max((bottom + 1).saturating_sub(height))
                .min(top)
                .max((line + 1).saturating_sub(height));
        }
        self.offset = offset.min(total.saturating_sub(height));
    }
}

/// The message of a write that only reports its error.
pub(super) fn wrote_result(err: Option<String>) -> Msg {
    Msg::Wrote(Box::new(Wrote {
        err,
        ..Wrote::default()
    }))
}
