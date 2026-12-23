//! The Projects view: the projects of `config.yml`, where the user adds a project, changes one, and
//! archives or restores one.

use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::form::{EDIT_REPO, Form, Kind};
use super::input::Input;
use super::model::{DETAIL_ROWS, Model, TaskKey, VIEWS};
use super::stats::fit_right;
use super::text::{clean, fit, span, width};
use super::theme::{Look, project_look, status_look};
use super::view::{COL_GAP, ID_WIDTH, MARKER_WIDTH};
use super::{Cmd, Msg, Wrote};
use crate::launch::DEFAULT_MODEL;
use crate::store::{AgentCli, Config, Project, ProjectEdit, Status};

// The column widths of a project row. The repo takes the rest of the line.
const MIN_NAME: usize = 10;
const MAX_NAME: usize = 24;
const MIN_REPO: usize = 12;
/// "12 open"
const OPEN_WIDTH: usize = 8;

/// The layout of a project row at one terminal width. A zero width drops the column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ProjectColumns {
    pub(super) name: usize,
    pub(super) repo: usize,
    pub(super) open: usize,
}

/// Fits the columns to `cells`, for names of at most `widest` columns. A narrow screen drops the
/// repo, then the number of open tasks.
pub(super) fn project_columns(cells: usize, widest: usize) -> ProjectColumns {
    let room = cells.saturating_sub(MARKER_WIDTH + ID_WIDTH + 1);
    let name = widest.clamp(MIN_NAME, MAX_NAME);
    let open = if room >= MIN_NAME + COL_GAP + OPEN_WIDTH {
        OPEN_WIDTH
    } else {
        0
    };
    let room = room - if open > 0 { COL_GAP + open } else { 0 };
    match room.checked_sub(name + COL_GAP) {
        Some(repo) if repo >= MIN_REPO => ProjectColumns { name, repo, open },
        _ => ProjectColumns {
            name: room.max(1),
            repo: 0,
            open,
        },
    }
}

/// Identifies the row of project `name` in the Projects view. No task has an empty ID.
pub(super) fn project_key(name: &str) -> TaskKey {
    TaskKey {
        project: name.into(),
        id: String::new(),
    }
}

impl Model {
    /// The projects of `config.yml` that the filter shows, as the active and the archived ones. An
    /// empty group is left out.
    pub(super) fn project_groups(&self) -> Vec<(Look, Vec<&Project>)> {
        let shown = self
            .config
            .iter()
            .filter(|p| self.filter.is_empty() || p.name == self.filter);
        let (archived, active): (Vec<&Project>, Vec<&Project>) = shown.partition(|p| p.archived);
        [
            (project_look(false), active),
            (project_look(true), archived),
        ]
        .into_iter()
        .filter(|(_, projects)| !projects.is_empty())
        .collect()
    }

    /// The selected project of the Projects view.
    pub(crate) fn selected_project(&self) -> Option<&Project> {
        let shown = VIEWS[self.view].projects
            && self
                .list_line(&project_key(&self.selected.project))
                .is_some();
        shown
            .then(|| self.project(&self.selected.project))
            .flatten()
    }

    /// Whether `config.yml` marks project `name` as archived.
    pub(super) fn archived(&self, name: &str) -> bool {
        self.project(name).is_some_and(|p| p.archived)
    }

    /// The columns of the project rows on a list of `cells` columns.
    pub(super) fn project_cols(&self, cells: usize) -> ProjectColumns {
        let names = self.config.iter().map(|p| width(&p.name));
        project_columns(cells, names.max().unwrap_or(0))
    }

    /// The row of project `p`. The selected row has the theme's surface background on every cell.
    pub(super) fn project_row(&self, p: &Project, cols: ProjectColumns) -> Line<'static> {
        let th = &self.theme;
        let selected = self.selected == project_key(&p.name);
        let cell = |text: String, mut style: ratatui::style::Style| {
            if selected {
                style = style.bg(th.surface);
            }
            span(text, style)
        };
        let second = if selected && self.cyber.on {
            th.muted.fg(th.palette.ink2)
        } else {
            th.muted
        };
        let code = if self.cyber.on { th.key } else { th.muted };
        let name = match (selected, p.archived) {
            (true, _) => th.title.add_modifier(Modifier::BOLD),
            (false, true) => th.muted,
            (false, false) => th.text,
        };
        let mark = if selected { th.marker } else { " " };
        let gap = cell(" ".repeat(COL_GAP), th.text);
        let mut spans = vec![
            cell(fit(mark, MARKER_WIDTH), th.mark),
            cell(fit(&clean(&p.prefix), ID_WIDTH + 1), code),
            cell(fit(&clean(&p.name), cols.name), name),
        ];
        if cols.repo > 0 {
            let repo = clean(&self.store.tilde(&p.repo));
            spans.extend([gap.clone(), cell(fit(&repo, cols.repo), second)]);
        }
        if cols.open > 0 {
            let open = format!("{} open", self.count(p, |s| *s != Status::Done));
            spans.extend([gap, cell(fit_right(&open, cols.open), second)]);
        }
        Line::from(spans)
    }

    /// How many tasks of project `p` have a status that `counts` takes.
    fn count(&self, p: &Project, counts: impl Fn(&Status) -> bool) -> usize {
        let tasks = self.tasks.iter().filter(|t| t.project == p.name);
        tasks.filter(|t| counts(&t.status)).count()
    }

    /// The details of the selected project: its name, its folders, its other settings, and its tasks.
    /// The cyber look shows the prefix in the line above the details.
    pub(super) fn project_detail_lines(&self) -> Vec<Line<'static>> {
        let th = &self.theme;
        let Some(p) = self.selected_project() else {
            return vec![Line::default(); DETAIL_ROWS];
        };
        let joined =
            |parts: Vec<Vec<Span<'static>>>| Line::from(parts.join(&span(" · ", th.muted)));
        let muted = |text: String| vec![span(clean(&text), th.muted)];

        let mut place = Vec::new();
        if !self.cyber.on {
            place.push(muted(p.prefix.clone()));
        }
        let look = project_look(p.archived);
        place.push(vec![
            span(look.glyph, th.style(look.role)),
            span(format!(" {}", look.word), th.text),
        ]);
        if p.is_temp() {
            place.push(muted("built-in".into()));
        }
        place.push(muted(self.store.tilde(&p.repo)));
        if !p.claude_config_dir.is_empty() {
            let dir = self.store.tilde(&p.claude_config_dir);
            place.push(muted(format!("Claude dir {dir}")));
        }

        // Claude Code agents get a model of maestro's. Another CLI has a default of its own.
        let mut settings = Vec::new();
        if p.agent != AgentCli::Claude {
            settings.push(muted(p.agent.title().into()));
        }
        let model = match (p.model.as_str(), p.agent) {
            ("", AgentCli::Claude) => DEFAULT_MODEL,
            (model, _) => model,
        };
        if !model.is_empty() {
            settings.push(muted(format!("model {model}")));
        }
        if !p.permission_mode.is_empty() {
            settings.push(muted(format!("permissions {}", p.permission_mode)));
        }
        let days = p.keep_done().as_hours() / 24;
        let unit = if days == 1 { "day" } else { "days" };
        settings.push(muted(format!("done tasks stay {days} {unit}")));

        let mut tasks = Vec::new();
        for s in [
            Status::InProgress,
            Status::Todo,
            Status::Backlog,
            Status::Done,
        ] {
            let n = self.count(p, |t| *t == s);
            if n > 0 {
                let look = status_look(&s);
                tasks.push(vec![
                    span(look.glyph, th.style(look.role)),
                    span(format!(" {n} {}", look.word), th.text),
                ]);
            }
        }
        if tasks.is_empty() {
            tasks.push(muted("No tasks".into()));
        }
        vec![
            Line::from(span(clean(&p.name), th.title)),
            joined(place),
            joined(settings),
            joined(tasks),
        ]
    }

    /// Opens the form that changes the selected project, with its values in the fields.
    pub(super) fn open_edit_form(&mut self) {
        let Some(p) = self.selected_project() else {
            return;
        };
        let days = if p.keep_done_days > 0 {
            p.keep_done_days.to_string()
        } else {
            String::new()
        };
        let values = [
            self.store.tilde(&p.repo),
            p.prefix.clone(),
            p.agent.name().to_owned(),
            self.store.tilde(&p.claude_config_dir),
            p.permission_mode.clone(),
            p.model.clone(),
            days,
        ];
        let mut form = Form::new(Kind::EditProject, None);
        form.task = project_key(&p.name);
        // The built-in project keeps its folder.
        form.fixed = p.is_temp().then_some(EDIT_REPO);
        form.inputs = values
            .iter()
            .map(|value| Input {
                value: value.clone(),
                pos: value.len(),
                ..Input::default()
            })
            .collect();
        form.opened = values.into();
        self.form = form;
    }

    /// Writes the changed fields of the edit form to `config.yml` in a command.
    pub(super) fn submit_edit(&mut self) -> Vec<Cmd> {
        let form = &self.form;
        let changed =
            |i: usize| (form.value(i) != form.opened[i]).then(|| form.value(i).to_string());
        let [repo, prefix, agent, dir, permissions, model, days] = std::array::from_fn(changed);
        let keep_done_days = match days.as_deref() {
            None => None,
            Some("") => Some(0),
            Some(text) => match text.parse() {
                Ok(days) => Some(days),
                Err(_) => {
                    self.action_err = Some("keep done must be a number of days".into());
                    return Vec::new();
                }
            },
        };
        if repo.as_deref() == Some("") {
            self.action_err = Some("repo is required".into());
            return Vec::new();
        }
        let edit = ProjectEdit {
            repo,
            prefix: prefix.map(|p| p.to_uppercase()),
            agent: agent.and_then(|name| AgentCli::parse(&name).ok()),
            claude_config_dir: dir,
            permission_mode: permissions,
            model,
            keep_done_days,
            archived: None,
        };
        let name = self.form.task.project.clone();
        self.form.busy = true;
        vec![self.write_project(name, edit, "edit", true)]
    }

    /// Archives the selected project, or restores an archived one, in a command.
    pub(super) fn archive_selected(&mut self) -> Vec<Cmd> {
        let Some(p) = self.selected_project() else {
            return Vec::new();
        };
        let (name, archived) = (p.name.clone(), !p.archived);
        if let Some(k) = self.launching.iter().find(|k| k.project == name) {
            self.action_err = Some(format!("{} is launching", k.id));
            return Vec::new();
        }
        let edit = ProjectEdit {
            archived: Some(archived),
            ..ProjectEdit::default()
        };
        let verb = if archived { "archive" } else { "restore" };
        vec![self.write_project(name, edit, verb, false)]
    }

    /// Changes the entry of project `name`. `verb` names the change in its error, and `submit` is
    /// set for the change of a form.
    fn write_project(
        &self,
        name: String,
        edit: ProjectEdit,
        verb: &'static str,
        submit: bool,
    ) -> Cmd {
        let store = self.store.clone();
        Cmd::run(move || {
            let wrote = match store.edit_project(&name, edit) {
                Ok(cfg) => Wrote {
                    submit,
                    project: Some(name),
                    config: cfg.projects,
                    ..Wrote::default()
                },
                Err(e) => Wrote {
                    submit,
                    err: Some(format!("{verb} {name}: {e}")),
                    ..Wrote::default()
                },
            };
            Msg::Wrote(Box::new(wrote))
        })
    }

    /// Takes the projects that `config.yml` has now. The plugins that it turns off are those of
    /// the last read.
    pub(super) fn set_config(&mut self, config: Vec<Project>) {
        // The IDs of issues have the prefix of the project, and a back-end plugin may be off.
        let plugins = self.config_read.as_ref().map(|c| c.plugins.clone());
        self.store.open_backends(&Config {
            projects: config.clone(),
            plugins: plugins.unwrap_or_default(),
        });
        self.config = config;
        self.stats.at = None;
    }

    /// Takes the config of a write that added or changed project `name`. After a form, the Projects
    /// view selects the project. The other views filter by it: only a new project comes from there,
    /// it has no tasks yet, and n now preselects it.
    pub(super) fn take_config(&mut self, config: Vec<Project>, name: String, submit: bool) {
        self.set_config(config);
        if !VIEWS[self.view].projects {
            if submit {
                self.filter = name;
                self.offset = 0;
            }
            return;
        }
        if submit {
            if !self.filter.is_empty() {
                self.set_filter(&name);
            }
            self.selected = project_key(&name);
        }
        if self.archived(&self.filter) {
            self.set_filter("");
        }
        self.reselect(self.sel_index);
    }
}
