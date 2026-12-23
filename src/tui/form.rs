//! The forms: new task, new project, edit a project, move a task, filter by project. The new-task
//! form is a [dialog](super::dialog) over the page. The others replace the detail area.
//!
//! The task and project forms choose the agent CLI. A new task's follows its project until the
//! user chooses another.

use super::fuzzy::match_projects;
use super::input::{Input, graphemes, wrap};
use super::key::Key;
use super::model::{MIN_LIST_ROWS, Model, TaskKey, VIEWS, key_of};
use super::text::clean;
use super::{Cmd, Msg, Wrote};
use crate::error::quote;
use crate::rules::takes;
use crate::store::{AgentCli, Project, Status};

/// Which form is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    None,
    /// New task: title, description, project.
    Task,
    /// New project: one `config.yml` entry.
    Project,
    /// Change the `config.yml` entry of a project.
    EditProject,
    /// Move a task to another project.
    Move,
    /// Filter the views by project.
    Filter,
}

/// One line of a form.
pub(crate) struct Field {
    pub label: &'static str,
    pub placeholder: &'static str,
    /// The project field of the task, move and filter forms. Its text filters the projects, and
    /// ←/→ choose among the matches.
    pub picker: bool,
    /// The agent CLI field of the task and project forms. Its text is the name of a CLI, which
    /// ←/→ change; typing does not.
    pub agent: bool,
}

const fn text_field(label: &'static str, placeholder: &'static str) -> Field {
    Field {
        label,
        placeholder,
        picker: false,
        agent: false,
    }
}

const fn picker_field(label: &'static str) -> Field {
    Field {
        label,
        placeholder: "",
        picker: true,
        agent: false,
    }
}

const fn agent_field() -> Field {
    Field {
        label: "Agent",
        placeholder: "",
        picker: false,
        agent: true,
    }
}

// The fields of the task form, in focus order.
pub(crate) const TASK_TITLE: usize = 0;
pub(crate) const TASK_DESCRIPTION: usize = 1;
pub(crate) const TASK_PROJECT: usize = 2;

// The fields of the project form, in focus order.
pub(crate) const PROJECT_NAME: usize = 0;
pub(crate) const PROJECT_REPO: usize = 1;
pub(crate) const PROJECT_PREFIX: usize = 2;
pub(crate) const PROJECT_CLAUDE_DIR: usize = 4;
pub(crate) const PROJECT_PERMISSIONS: usize = 5;

// Fields of the edit form. `Model::open_edit_form` has the order of its fields.
pub(crate) const EDIT_REPO: usize = 0;
pub(crate) const EDIT_PREFIX: usize = 1;
pub(crate) const EDIT_CLAUDE_DIR: usize = 3;
pub(crate) const EDIT_PERMISSIONS: usize = 4;
pub(crate) const EDIT_MODEL: usize = 5;

/// The one field of the move form, and of the filter form.
const ONLY_FIELD: usize = 0;

static TASK_FIELDS: [Field; 4] = [
    text_field("Title", "required"),
    text_field("Description", "optional"),
    picker_field("Project"),
    agent_field(),
];

// The prefix placeholder shows the default prefix once a name is typed.
static PROJECT_FIELDS: [Field; 6] = [
    text_field("Name", "required"),
    text_field("Repo", "required, e.g. ~/code/app"),
    text_field("Prefix", "optional"),
    agent_field(),
    text_field("Claude dir", "optional, e.g. ~/.claude-work"),
    text_field("Permissions", "optional, e.g. acceptEdits"),
];

// The name is not here: it cannot change.
static EDIT_FIELDS: [Field; 7] = [
    text_field("Repo", "required, e.g. ~/code/app"),
    text_field("Prefix", "optional"),
    agent_field(),
    text_field("Claude dir", "optional, e.g. ~/.claude-work"),
    text_field("Permissions", "optional, e.g. acceptEdits"),
    text_field("Model", "optional, default opus"),
    text_field("Keep done", "optional, days in the Done view, default 7"),
];

static MOVE_FIELDS: [Field; 1] = [picker_field("Move to")];

static FILTER_FIELDS: [Field; 1] = [picker_field("Project")];

impl Kind {
    pub fn fields(self) -> &'static [Field] {
        match self {
            Kind::None => &[],
            Kind::Task => &TASK_FIELDS,
            Kind::Project => &PROJECT_FIELDS,
            Kind::EditProject => &EDIT_FIELDS,
            Kind::Move => &MOVE_FIELDS,
            Kind::Filter => &FILTER_FIELDS,
        }
    }

    /// Whether the form is a dialog over the page.
    pub fn dialog(self) -> bool {
        self == Kind::Task
    }
}

/// The open form, if any.
#[derive(Clone, Debug, Default)]
pub(crate) struct Form {
    pub kind: Kind,
    /// Set while the create command runs.
    pub busy: bool,
    pub focus: usize,
    /// One per field of the kind.
    pub inputs: Vec<Input>,
    /// The chosen project of the task, move and filter forms: an index into the config, or into
    /// `options` in the filter form. `None` when no project matches the filter text.
    pub project: Option<usize>,
    /// The choice while the filter text is empty.
    pub unfiltered: Option<usize>,
    /// Task form only: the status of the new task.
    pub status: Option<Status>,
    /// Move form: the task to move. Its own project is not offered. Edit form: the project.
    pub task: TaskKey,
    /// Edit form only: the text of each field when the form opened. Only a changed field is
    /// written.
    pub opened: Vec<String>,
    /// Filter form only: the entries it offers, All first, as they were when it opened.
    pub options: Vec<Project>,
    /// Filter form only: the project filter to restore on esc.
    pub before: String,
    /// Task form only: whether the user chose the agent CLI. Until then, it is the project's.
    pub agent_chosen: bool,
    /// Edit form only: the field whose text cannot change, as the repo of the built-in project.
    pub fixed: Option<usize>,
}

impl Form {
    /// Returns a form of `kind` with no text, whose project is `project`. Its agent CLI, if it has
    /// that field, is the default one.
    pub fn new(kind: Kind, project: Option<usize>) -> Form {
        let mut form = Form {
            kind,
            inputs: vec![Input::default(); kind.fields().len()],
            project,
            unfiltered: project,
            ..Form::default()
        };
        form.set_agent(AgentCli::default());
        form
    }

    pub fn open(&self) -> bool {
        self.kind != Kind::None
    }

    /// Whether the form is open and takes the place of the details.
    pub fn below(&self) -> bool {
        self.open() && !self.kind.dialog()
    }

    /// The focused field.
    pub fn field(&self) -> &'static Field {
        &self.kind.fields()[self.focus]
    }

    /// The index of the project field, when the form has one.
    pub fn picker(&self) -> Option<usize> {
        self.kind.fields().iter().position(|f| f.picker)
    }

    /// The text of field `i`, trimmed.
    pub fn value(&self, i: usize) -> &str {
        self.inputs[i].value.trim()
    }

    /// The index of the agent CLI field, when the form has one.
    fn agent_field(&self) -> Option<usize> {
        self.kind.fields().iter().position(|f| f.agent)
    }

    /// The agent CLI of the form, when it has that field.
    pub fn agent(&self) -> Option<AgentCli> {
        let i = self.agent_field()?;
        AgentCli::parse(self.value(i)).ok()
    }

    /// Makes `cli` the agent CLI of the form, when it has that field.
    pub fn set_agent(&mut self, cli: AgentCli) {
        if let Some(i) = self.agent_field() {
            self.inputs[i] = Input {
                value: cli.name().into(),
                ..Input::default()
            };
        }
    }

    /// Moves the agent CLI of the form by `delta` among the CLIs, wrapping around.
    fn cycle_agent(&mut self, delta: isize) {
        let at = self.agent().unwrap_or_default();
        let i = AgentCli::ALL.iter().position(|c| *c == at).unwrap_or(0) as isize;
        let next = (i + delta).rem_euclid(AgentCli::ALL.len() as isize) as usize;
        self.set_agent(AgentCli::ALL[next]);
        self.agent_chosen = true;
    }

    /// Moves the focus by `delta`, wrapping around.
    fn move_focus(&mut self, delta: isize) {
        let n = self.kind.fields().len() as isize;
        self.focus = (self.focus as isize + delta).rem_euclid(n) as usize;
    }

    /// Puts typed or pasted text at the cursor of the focused field. Every field is one line:
    /// line breaks become spaces, and so do control characters.
    pub fn insert(&mut self, s: &str) {
        if self.fixed == Some(self.focus) {
            return;
        }
        let s = clean(&s.replace("\r\n", " "));
        self.inputs[self.focus].insert(&s);
    }

    /// Deletes text of the focused field: backspace the grapheme before the cursor, alt+backspace
    /// the word before it, alt+delete the word after it. ctrl+w and alt+d are the word deletes of
    /// terminals that send Option+Delete as ^W and Option+Fn+Delete as Esc d.
    fn erase(&mut self, key: &str) {
        if self.fixed == Some(self.focus) {
            return;
        }
        let input = &mut self.inputs[self.focus];
        match key {
            "backspace" => input.delete_back(),
            "alt+backspace" | "ctrl+w" => input.delete_word_back(),
            "alt+delete" | "alt+d" => input.delete_word_forward(),
            _ => {}
        }
    }

    /// Moves the cursor of the focused field: left and right by one grapheme, alt+left and
    /// alt+right by one word, ctrl+a and ctrl+e to the start and the end. alt+b and alt+f are the
    /// word moves of terminals that send Option+arrow as Esc b and Esc f. On the project picker,
    /// left and right choose the project instead, so the caller sends only the others.
    fn move_cursor(&mut self, key: &str) {
        let input = &mut self.inputs[self.focus];
        match key {
            "left" => input.left(),
            "right" => input.right(),
            "alt+left" | "alt+b" => input.word_left(),
            "alt+right" | "alt+f" => input.word_right(),
            "ctrl+a" => input.home(),
            "ctrl+e" => input.end(),
            _ => {}
        }
    }
}

/// The widest line of a text field: longer text wraps.
pub(crate) const WRAP_WIDTH: usize = 80;

// The layout of a form below the list: marker, label column, then the value.
pub(crate) const FORM_LABEL_WIDTH: usize = 13; // "Description" and a gap
pub(crate) const FORM_VALUE_COL: usize = 2 + FORM_LABEL_WIDTH;

/// The most lines a text field takes. A longer field scrolls with its cursor.
pub(crate) const MAX_FIELD_ROWS: usize = 6;

/// The width of a field's text in a value of `room` cells, less one cell for the cursor after the
/// text. A text field wraps at [`WRAP_WIDTH`] columns, or sooner on a narrow screen. The project
/// picker gives its filter text half the room and its matches the rest.
pub(crate) fn field_width(field: &Field, room: usize) -> usize {
    if field.picker {
        return (room / 2).saturating_sub(1).max(1);
    }
    room.saturating_sub(1).clamp(1, WRAP_WIDTH)
}

/// Whether the key holds a modifier other than shift.
fn chord(key: &Key) -> bool {
    ["ctrl+", "alt+", "meta+", "hyper+", "super+"]
        .iter()
        .any(|m| key.name.starts_with(m))
}

impl Model {
    /// Handles a key while the form is open.
    pub(crate) fn form_key(&mut self, key: &Key) -> Vec<Cmd> {
        let name = key.name.as_str();
        if name == "ctrl+c" {
            return vec![Cmd::Quit];
        }
        if self.form.busy {
            return Vec::new();
        }
        match name {
            "esc" => {
                if self.form.kind == Kind::Filter {
                    let before = self.form.before.clone();
                    self.set_filter(&before);
                }
                self.form = Form::default();
            }
            "enter" => return self.submit_form(),
            "ctrl+enter" if self.form.kind == Kind::Task => return self.submit_task(true),
            "tab" | "down" => self.form.move_focus(1),
            "shift+tab" | "up" => self.form.move_focus(-1),
            "left" | "right" => {
                let delta = if name == "left" { -1 } else { 1 };
                if self.form.field().picker {
                    self.cycle_project(delta);
                } else if self.form.field().agent {
                    self.form.cycle_agent(delta);
                } else {
                    self.form.move_cursor(name);
                }
            }
            // The agent field has no text to edit.
            _ if self.form.field().agent => {}
            "alt+left" | "alt+right" | "alt+b" | "alt+f" | "ctrl+a" | "ctrl+e" => {
                self.form.move_cursor(name);
            }
            "backspace" | "alt+backspace" | "ctrl+w" | "alt+delete" | "alt+d" => {
                self.form.erase(name);
                self.refilter();
            }
            _ => {
                if !chord(key) {
                    self.form.insert(&key.text);
                    self.refilter();
                }
            }
        }
        Vec::new()
    }

    /// Stores where each field of the form starts on screen, so the next screen scrolls from
    /// there.
    pub(crate) fn scroll_form(&mut self) {
        let room = self.value_cells();
        let rows = self.form_rows();
        for (i, field) in self.form.kind.fields().iter().enumerate() {
            let input = &mut self.form.inputs[i];
            let cells = field_width(field, room);
            if field.picker {
                input.start = input.layout(cells).2;
            } else if !field.agent {
                input.top = input.boxed(cells, rows[i]).3;
            }
        }
    }

    /// The width of the value of a field, with the cell for the cursor.
    pub(crate) fn value_cells(&self) -> usize {
        match self.dialog() {
            Some(dialog) => dialog.value_cells(),
            None => self.bottom_cells().saturating_sub(FORM_VALUE_COL),
        }
    }

    /// The number of lines each field of the open form takes: one per wrapped line of a text
    /// field, up to [`MAX_FIELD_ROWS`], and one for the project picker. When the form does not fit
    /// above the list's last row, the other fields give up lines first, the longest first, then
    /// the focused one, down to one line each. The dialog shares out its own lines. Empty with no
    /// form open.
    pub(crate) fn form_rows(&self) -> Vec<usize> {
        let form = &self.form;
        if !form.open() {
            return Vec::new();
        }
        if let Some(dialog) = self.dialog() {
            return dialog.rows.to_vec();
        }
        let (_, height) = self.size();
        let room = self.value_cells();
        let mut rows: Vec<usize> = form
            .kind
            .fields()
            .iter()
            .zip(&form.inputs)
            .map(|(field, input)| {
                if field.picker || field.agent {
                    return 1;
                }
                let cells = field_width(field, room);
                wrap(&input.value, &graphemes(&input.value), cells)
                    .len()
                    .min(MAX_FIELD_ROWS)
            })
            .collect();
        let taken = self.fixed_rows() + MIN_LIST_ROWS;
        let free = height as isize - taken as isize;
        let mut total: usize = rows.iter().sum();
        while total as isize > free {
            // The longest of the other fields, the first among equals.
            let mut longest: Option<usize> = None;
            for (i, r) in rows.iter().enumerate() {
                if i != form.focus && *r > 1 && longest.is_none_or(|j| *r > rows[j]) {
                    longest = Some(i);
                }
            }
            let j = match longest {
                Some(j) => j,
                None if rows[form.focus] > 1 => form.focus,
                None => break,
            };
            rows[j] -= 1;
            total -= 1;
        }
        rows
    }

    /// Chooses the form's project again after its filter text changed: the best match, or, with no
    /// filter, the unfiltered choice.
    pub(crate) fn refilter(&mut self) {
        if !self.form.open() || !self.form.field().picker {
            return;
        }
        let Some(picker) = self.form.picker() else {
            return;
        };
        self.form.project = if self.form.value(picker).is_empty() {
            self.form.unfiltered
        } else {
            self.picker_matches().first().copied()
        };
        self.follow_project_agent();
        self.preview_filter();
    }

    /// Gives the task form the agent CLI of its project, until the user chooses one.
    fn follow_project_agent(&mut self) {
        if self.form.kind != Kind::Task || self.form.agent_chosen {
            return;
        }
        if let Some(p) = self.form.project.and_then(|i| self.config.get(i)) {
            let cli = p.agent;
            self.form.set_agent(cli);
        }
    }

    /// Moves the form's project choice by `delta` among the projects that match its filter,
    /// wrapping around.
    fn cycle_project(&mut self, delta: isize) {
        let matches = self.picker_matches();
        let Some(picker) = self.form.picker() else {
            return;
        };
        if matches.is_empty() {
            return;
        }
        let i = matches
            .iter()
            .position(|m| Some(*m) == self.form.project)
            .unwrap_or(0);
        let next = (i as isize + delta).rem_euclid(matches.len() as isize);
        self.form.project = Some(matches[next as usize]);
        if self.form.value(picker).is_empty() {
            self.form.unfiltered = self.form.project;
        }
        self.follow_project_agent();
        self.preview_filter();
    }

    /// The projects the form's project field offers: the filter form's options, or the configured
    /// projects.
    pub(crate) fn picker_options(&self) -> &[Project] {
        match self.form.kind {
            Kind::Filter => &self.form.options,
            _ => &self.config,
        }
    }

    /// The indexes in [`Model::picker_options`] of the projects that match the filter text of the
    /// form's project field, best first. A task does not go to an archived project, and the move
    /// form leaves out the task's own project.
    pub(crate) fn picker_matches(&self) -> Vec<usize> {
        let Some(picker) = self.form.picker() else {
            return Vec::new();
        };
        let mut matches = match_projects(&self.form.inputs[picker].value, self.picker_options());
        if self.form.kind != Kind::Filter {
            matches.retain(|i| !self.config[*i].archived);
        }
        if self.form.kind == Kind::Move {
            let task = self.task(&self.form.task);
            matches.retain(|i| task.is_some_and(|t| takes(&self.config[*i], t)));
        }
        matches
    }

    /// Opens the form that filters the views by project. It offers every project of the filter,
    /// the configured ones and those with tasks on disk, and starts on All.
    pub(crate) fn open_filter_form(&mut self) {
        // All, then the projects. A project with tasks on disk and no config has no prefix.
        let mut options = vec![Project::default()];
        for name in self.projects() {
            options.push(self.project(&name).cloned().unwrap_or(Project {
                name,
                ..Project::default()
            }));
        }
        let mut form = Form::new(Kind::Filter, Some(0));
        form.options = options;
        form.before = self.filter.clone();
        self.form = form;
        self.preview_filter();
    }

    /// Shows the filter form's choice in the views while the form is open. With no match, the
    /// views keep the last choice.
    fn preview_filter(&mut self) {
        if self.form.kind != Kind::Filter {
            return;
        }
        if let Some(i) = self.form.project {
            let name = self.form.options[i].name.clone();
            self.set_filter(&name);
        }
    }

    /// Creates the task or project of the form, or moves its task, in a command. The form stays
    /// open, ignoring keys, until the write finishes.
    fn submit_form(&mut self) -> Vec<Cmd> {
        match self.form.kind {
            Kind::None => Vec::new(),
            Kind::Project => self.submit_project(),
            Kind::EditProject => self.submit_edit(),
            Kind::Move => self.submit_move(),
            Kind::Filter => {
                if self.form.project.is_none() {
                    let text = self.form.value(ONLY_FIELD);
                    self.action_err = Some(format!("no project matches {}", quote(text)));
                } else {
                    self.form = Form::default(); // the preview already set the filter
                }
                Vec::new()
            }
            Kind::Task => self.submit_task(false),
        }
    }

    /// Creates the task of the form in a command. With `launch`, the new task launches at once.
    fn submit_task(&mut self, launch: bool) -> Vec<Cmd> {
        let title = self.form.value(TASK_TITLE).to_string();
        if title.is_empty() {
            self.action_err = Some("title is required".into());
            return Vec::new();
        }
        let Some(project) = self.form.project else {
            let text = self.form.value(TASK_PROJECT);
            self.action_err = Some(format!("no project matches {}", quote(text)));
            return Vec::new();
        };
        let Some(status) = self.form.status.clone() else {
            return Vec::new();
        };
        if launch && self.launcher.is_none() {
            self.action_err = Some("launching is not set up".into());
            return Vec::new();
        }
        self.form.busy = true;
        let store = self.store.clone();
        let project = self.config[project].clone();
        let description = self.form.inputs[TASK_DESCRIPTION].value.clone();
        // The project's CLI makes no override: the task follows the project.
        let agent = self.form.agent();
        vec![Cmd::run(move || {
            let made = store.create_with(&project, &title, &description, status, agent);
            let task = made.as_ref().ok().map(key_of);
            Msg::Wrote(Box::new(Wrote {
                submit: true,
                start: task.clone().filter(|_| launch),
                task,
                err: made.err().map(|e| e.to_string()),
                ..Wrote::default()
            }))
        })]
    }

    /// Moves the task of the move form to the chosen project in a command. The task gets the ID of
    /// its new project.
    fn submit_move(&mut self) -> Vec<Cmd> {
        let Some(to) = self.form.project else {
            let text = self.form.value(ONLY_FIELD);
            self.action_err = Some(format!("no project matches {}", quote(text)));
            return Vec::new();
        };
        self.form.busy = true;
        let store = self.store.clone();
        let task = self.form.task.clone();
        let to = self.config[to].clone();
        vec![Cmd::run(move || {
            let moved = store.move_task(&task.project, &task.id, &to);
            Msg::Wrote(Box::new(Wrote {
                submit: true,
                task: moved.as_ref().ok().map(key_of),
                err: moved.err().map(|e| format!("move {}: {e}", task.id)),
                ..Wrote::default()
            }))
        })]
    }

    /// Adds the project of the form to `config.yml` in a command.
    fn submit_project(&mut self) -> Vec<Cmd> {
        let project = Project {
            name: self.form.value(PROJECT_NAME).into(),
            repo: self.form.value(PROJECT_REPO).into(),
            prefix: self.form.value(PROJECT_PREFIX).to_uppercase(),
            agent: self.form.agent().unwrap_or_default(),
            claude_config_dir: self.form.value(PROJECT_CLAUDE_DIR).into(),
            permission_mode: self.form.value(PROJECT_PERMISSIONS).into(),
            ..Project::default()
        };
        if project.name.is_empty() {
            self.action_err = Some("name is required".into());
            return Vec::new();
        }
        if project.repo.is_empty() {
            self.action_err = Some("repo is required".into());
            return Vec::new();
        }
        self.form.busy = true;
        let store = self.store.clone();
        vec![Cmd::run(move || {
            let name = project.name.clone();
            let wrote = match store.add_project(project) {
                Ok(cfg) => Wrote {
                    submit: true,
                    project: Some(name),
                    config: cfg.projects,
                    ..Wrote::default()
                },
                Err(e) => Wrote {
                    submit: true,
                    err: Some(format!("add project {name}: {e}")),
                    ..Wrote::default()
                },
            };
            Msg::Wrote(Box::new(wrote))
        })]
    }

    /// Opens the new-task form for the status of the active view. The Done, Stats and Projects views
    /// have none.
    pub(crate) fn open_form(&mut self) {
        let Some(status) = VIEWS[self.view].new_status.clone() else {
            return;
        };
        if self.config.is_empty() {
            self.action_err = Some("no projects in config.yml: N adds one".into());
            return;
        }
        let Some(project) = self.preselected_project() else {
            self.action_err = Some("every project is archived: 5, then a restores one".into());
            return;
        };
        let mut form = Form::new(Kind::Task, Some(project));
        form.status = Some(status);
        self.form = form;
        self.follow_project_agent();
    }

    /// The index in the config of the filter's project, else of the selected task's project, else
    /// of the first one. `None` when every project is archived.
    fn preselected_project(&self) -> Option<usize> {
        let selected = self.selected_task().map(|t| t.project.as_str());
        [Some(self.filter.as_str()), selected]
            .into_iter()
            .flatten()
            .find_map(|name| {
                let named = |p: &Project| p.name == name && !p.archived;
                self.config.iter().position(named)
            })
            .or_else(|| self.config.iter().position(|p| !p.archived))
    }

    /// Opens the form that moves the selected task to another project.
    pub(crate) fn open_move_form(&mut self) {
        let Some(task) = self.selected_task() else {
            return;
        };
        if let Some(refusal) = self.move_refusal(task) {
            self.action_err = Some(refusal);
            return;
        }
        let key = key_of(task);
        let other = self.config.iter().position(|p| takes(p, task));
        let mut form = Form::new(Kind::Move, other);
        form.task = key;
        self.form = form;
    }
}
