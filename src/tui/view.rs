//! Renders the screen as styled lines. Every line fits the terminal width.

use jiff::ZonedDateTime;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::actions::Question;
use super::anim::Target;
use super::cyber::{DETAIL_GAUGE_WIDTH, progress};
use super::form::{
    EDIT_CLAUDE_DIR, EDIT_MODEL, EDIT_PERMISSIONS, EDIT_PREFIX, FORM_LABEL_WIDTH, FORM_VALUE_COL,
    Kind, PROJECT_CLAUDE_DIR, PROJECT_NAME, PROJECT_PERMISSIONS, PROJECT_PREFIX, field_width,
};
use super::model::{DETAIL_ROWS, ListLine, Model, VIEWS, View, key_of};
use super::text::{ELLIPSIS, clean, first_line, fit, line_width, span, truncate_line, width};
use super::theme::{Look, Theme, pr_look, status_look};
use crate::gh;
use crate::rules::{Delete, launchable};
use crate::store::{AgentCli, Project, Status, Task, default_prefix};

// The column widths of a task row. The title takes the rest of the line.
pub(super) const MARKER_WIDTH: usize = 2;
pub(super) const ID_WIDTH: usize = 8;
/// The icon of an issue is one cell wide. A font may draw it wider, over the blank cell.
const ISSUE_WIDTH: usize = 2;
const PROJECT_WIDTH: usize = 12;
/// "● working", "⠋ launching"
const AGENT_WIDTH: usize = 11;
const DATE_WIDTH: usize = 6;
pub(super) const COL_GAP: usize = 2;
const MIN_TITLE: usize = 10;

pub(super) const DATE_SHORT: &str = "%b %d";
pub(super) const DATE_LONG: &str = "%b %d %H:%M";

pub(crate) const ADD_PROJECT_HINT: &str = "N new project";
pub(crate) const HELP_HINT: &str = "? keys";
/// Names the empty project filter.
pub(crate) const ALL_PROJECTS: &str = "all projects";
/// Separates the tabs, after their padding.
pub(super) const TAB_GAP: &str = " ";
/// Sets the project filter apart from the tabs.
pub(super) const FILTER_GAP: &str = "  ";
pub(super) const CHOICE_GAP: &str = "  ";
pub(super) const HINT_GAP: &str = "  ";

/// The keys of the task list, then those of the forms, that the hints row leaves out, in this
/// order, when it is too narrow for every key. They are the keys a user knows best and those that
/// are seldom needed, and the key help still lists them.
const HINT_DROPS: [&str; 8] = [
    "↑↓ select",
    "q quit",
    "D delete",
    "/ project",
    "o github",
    "←/→ cursor",
    "tab field",
    "type filter",
];
/// Sets what the hints row is about apart from its keys.
pub(super) const ABOUT_GAP: &str = " · ";

/// The layout of a task row at one terminal width. A zero width drops the column.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) struct Columns {
    /// The icon of an issue, with the blank cell after it.
    pub(super) issue: usize,
    pub(super) agent: usize,
    pub(super) title: usize,
    pub(super) project: usize,
    pub(super) date: usize,
}

/// Fits the columns to `cells`. The agent state has a column only when a listed task has one
/// (`agents`): it sits before the title, so a blank one would push every title away from its ID.
/// When the title would get fewer than [`MIN_TITLE`] columns, it drops the project, then the date,
/// then the agent state.
///
/// Issues have a column for their icon only when the list has one (`issues`), so a list of task files
/// keeps its layout. It never drops: it tells the tasks apart.
pub(super) fn columns(cells: usize, agents: bool, issues: bool) -> Columns {
    let mut c = Columns {
        issue: if issues { ISSUE_WIDTH } else { 0 },
        agent: if agents { AGENT_WIDTH } else { 0 },
        title: 0,
        project: PROJECT_WIDTH,
        date: DATE_WIDTH,
    };
    let fixed = |c: &Columns| {
        [c.agent, c.project, c.date]
            .iter()
            .filter(|w| **w > 0)
            .fold(MARKER_WIDTH + ID_WIDTH + 1 + c.issue, |n, w| {
                n + COL_GAP + w
            })
    };
    let narrow = |c: &Columns| cells < fixed(c) + MIN_TITLE;
    if narrow(&c) {
        c.project = 0;
    }
    if narrow(&c) {
        c.date = 0;
    }
    if narrow(&c) {
        c.agent = 0;
    }
    c.title = cells.saturating_sub(fixed(&c)).max(1);
    c
}

/// The hints row: what the screen asks or edits, when it does, and the keys that work, each with
/// what it does, as "n new".
pub(super) struct Hints {
    pub(super) about: String,
    pub(super) keys: Vec<String>,
}

impl Model {
    /// The lines of the plain look, and the column and line of the terminal cursor, which shows
    /// only in a text field of the form below the list.
    pub(crate) fn render(&self) -> (Vec<Line<'static>>, Option<(u16, u16)>) {
        let th = &self.theme;
        let (cells, _) = self.size();
        let mut lines = vec![self.tabs_line(), self.hints_line()];
        let err = self.err_text();
        if !err.is_empty() {
            lines.push(Line::from(span(clean(&format!("error: {err}")), th.danger)));
        }
        let fit_screen = |mut lines: Vec<Line<'static>>| {
            self.draw_flights(&mut lines, cells);
            lines.into_iter().map(|l| truncate_line(l, cells)).collect()
        };

        if self.help {
            let rows = self.help_rows();
            let before = lines.len();
            let help = th.help_lines(cells, &self.plugins).into_iter();
            lines.extend(help.skip(self.help_top).take(rows));
            lines.resize(before + rows, Line::default());
            return (fit_screen(lines), None);
        }

        let height = self.list_height();
        let before = lines.len();
        let list = self.list_lines(cells).into_iter();
        lines.extend(list.skip(self.offset).take(height));
        lines.resize(before + height, Line::default());

        lines.push(Line::from(span("─".repeat(cells), th.rule)));
        let mut cursor = None;
        if self.form.below() {
            let (form, at) = self.form_lines(cells);
            cursor = at.map(|(x, y)| {
                let x = x.min(cells.saturating_sub(1));
                (x as u16, (lines.len() + y) as u16)
            });
            let bottom = lines.len() + self.bottom_rows();
            lines.extend(form);
            lines.resize(lines.len().max(bottom), Line::default());
        } else {
            lines.extend(self.detail_lines());
        }
        (fit_screen(lines), cursor)
    }

    /// Draws the screen into `buf`, in the look that is on, and returns where the cursor shows.
    pub(crate) fn draw(&self, area: Rect, buf: &mut Buffer) -> Option<(u16, u16)> {
        let cursor = if self.cyber.on {
            self.draw_cyber(area, buf)
        } else {
            let (lines, cursor) = self.render();
            for (y, line) in (area.top()..area.bottom()).zip(lines) {
                buf.set_line(area.x, y, &line, area.width);
            }
            cursor
        };
        let cursor = match self.dialog() {
            Some(dialog) => self.draw_dialog(&dialog, area, buf),
            None => cursor,
        };
        self.draw_sweep(area, buf);
        cursor
    }

    /// The form below the rule: a text field takes one line per wrapped line, as many as
    /// `form_rows` gives it, and the project picker one line. Also the cursor column and line in
    /// the focused field.
    pub(super) fn form_lines(&self, cells: usize) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
        let th = &self.theme;
        let form = &self.form;
        let rows = self.form_rows();
        let room = cells.saturating_sub(FORM_VALUE_COL);
        let mut lines = Vec::new();
        let mut cursor = None;
        for (i, field) in form.kind.fields().iter().enumerate() {
            let focused = i == form.focus;
            let (mark, style) = if focused {
                (th.marker, th.field)
            } else {
                (" ", th.muted)
            };
            let label = [
                span(fit(mark, MARKER_WIDTH), th.mark),
                span(fit(field.label, FORM_LABEL_WIDTH), style),
            ];
            if field.picker {
                let (value, x) = self.picker_value(i, focused, room);
                if focused {
                    cursor = Some((FORM_VALUE_COL + x, lines.len()));
                }
                lines.push(Line::from_iter(label.into_iter().chain(value)));
                continue;
            }
            if field.agent {
                // No cursor: the field has no text to edit.
                let value = self.agent_value(focused, room);
                lines.push(Line::from_iter(label.into_iter().chain(value)));
                continue;
            }
            let input = &form.inputs[i];
            let (shown, x, y, _) = input.boxed(field_width(field, room), rows[i]);
            if focused {
                cursor = Some((FORM_VALUE_COL + x, lines.len() + y));
            }
            if input.value.is_empty() {
                let placeholder = span(self.placeholder(i), th.muted);
                lines.push(Line::from_iter(label.into_iter().chain([placeholder])));
                continue;
            }
            let text_style = if form.fixed == Some(i) {
                th.muted
            } else {
                th.text
            };
            for (j, text) in shown.into_iter().enumerate() {
                let text = span(text, text_style);
                lines.push(if j == 0 {
                    Line::from_iter(label.clone().into_iter().chain([text]))
                } else {
                    Line::from(vec![Span::raw(" ".repeat(FORM_VALUE_COL)), text])
                });
            }
        }
        (lines, cursor)
    }

    /// The muted text of empty field `i`. The prefix of a project shows the default it gets from
    /// the name. The fields that only Claude Code reads say so when the project runs another CLI,
    /// and the model says whose default it gets.
    pub(super) fn placeholder(&self, i: usize) -> String {
        let form = &self.form;
        let name = match form.kind {
            Kind::Project if i == PROJECT_PREFIX => form.value(PROJECT_NAME),
            Kind::EditProject if i == EDIT_PREFIX => &form.task.project,
            _ => "",
        };
        let prefix = default_prefix(name);
        if !prefix.is_empty() {
            return format!("default {prefix}");
        }
        let agent = form.agent().unwrap_or_default();
        let claude_only = match form.kind {
            Kind::Project => [PROJECT_CLAUDE_DIR, PROJECT_PERMISSIONS].contains(&i),
            Kind::EditProject => [EDIT_CLAUDE_DIR, EDIT_PERMISSIONS].contains(&i),
            _ => false,
        };
        if claude_only && agent != AgentCli::Claude {
            return format!("unused: {} reads it", AgentCli::Claude.title());
        }
        if form.kind == Kind::EditProject && i == EDIT_MODEL && agent != AgentCli::Claude {
            return format!("optional, default {}'s", agent.title());
        }
        form.kind.fields()[i].placeholder.into()
    }

    /// The value of the agent CLI field of the form. Focused, it shows every CLI with the choice in
    /// the accent color. Otherwise it shows the choice alone, and in the task form whether it is
    /// the project's.
    pub(super) fn agent_value(&self, focused: bool, cells: usize) -> Vec<Span<'static>> {
        let th = &self.theme;
        let form = &self.form;
        let chosen = form.agent().unwrap_or_default();
        if focused {
            let titles: Vec<String> = AgentCli::ALL.iter().map(|c| c.title().into()).collect();
            let active = AgentCli::ALL.iter().position(|c| *c == chosen).unwrap_or(0);
            return th.choices(&titles, active, cells);
        }
        let mut value = vec![span(chosen.title(), th.accent)];
        let project = form.project.and_then(|i| self.config.get(i));
        if form.kind == Kind::Task && project.is_some_and(|p| p.agent == chosen) {
            value.push(span(" · the project's", th.muted));
        }
        value
    }

    /// The value of project field `i` of the form in `cells` cells. Focused, it shows the filter
    /// text, then the matching projects with the choice in the accent color, and returns the
    /// cursor column in the filter text. Otherwise it shows the choice alone.
    pub(super) fn picker_value(
        &self,
        i: usize,
        focused: bool,
        cells: usize,
    ) -> (Vec<Span<'static>>, usize) {
        let th = &self.theme;
        let form = &self.form;
        let input = &form.inputs[i];
        let projects = self.picker_options();
        if !focused {
            let value = match form.project {
                Some(p) => vec![span(clean(&project_option(&projects[p])), th.accent)],
                None => vec![
                    span(clean(&input.value), th.text),
                    span(" · no match", th.danger),
                ],
            };
            return (value, 0);
        }
        let (shown, cursor, _) = input.layout(field_width(&form.kind.fields()[i], cells));
        let room = cells.saturating_sub(width(&shown) + CHOICE_GAP.len());
        let mut value = vec![span(shown, th.text), Span::raw(CHOICE_GAP)];
        let matches = self.picker_matches();
        if matches.is_empty() {
            value.push(span("no match", th.muted));
            return (value, cursor);
        }
        let options: Vec<String> = matches
            .iter()
            .map(|m| project_option(&projects[*m]))
            .collect();
        let active = matches
            .iter()
            .position(|m| Some(*m) == form.project)
            .unwrap_or(0);
        value.extend(th.choices(&options, active, room));
        (value, cursor)
    }

    /// The name that each view's tab shows. When the names leave no room for the project filter,
    /// only the open view keeps its name, and the others show their key.
    pub(super) fn tab_names(&self) -> [&'static str; VIEWS.len()] {
        let filter = if self.filter.is_empty() {
            ALL_PROJECTS
        } else {
            &self.filter
        };
        let tabs: usize = VIEWS.iter().map(|v| width(&tab_label(v, v.name))).sum();
        let gaps = width(TAB_GAP) * (VIEWS.len() - 1) + width(FILTER_GAP);
        let fits = tabs + gaps + width("/ ") + width(&clean(filter)) <= self.size().0;
        std::array::from_fn(|i| {
            if fits || i == self.view {
                VIEWS[i].name
            } else {
                ""
            }
        })
    }

    /// Shows the views, the project filter after "/", the key that opens it, and, at the right
    /// end, the keys that add a project and open the key help. When they do not fit, the keys drop
    /// out, N first.
    fn tabs_line(&self) -> Line<'static> {
        let th = &self.theme;
        let mut spans = Vec::new();
        for (i, (v, name)) in VIEWS.iter().zip(self.tab_names()).enumerate() {
            if i > 0 {
                spans.push(Span::raw(TAB_GAP));
            }
            let style = self
                .lit_style(&Target::Tab(i))
                .unwrap_or(if i == self.view { th.tab } else { th.muted });
            spans.push(span(tab_label(v, name), style));
        }
        spans.push(Span::raw(FILTER_GAP));
        spans.push(span("/ ", th.muted));
        spans.push(if self.filter.is_empty() {
            span(ALL_PROJECTS, th.muted)
        } else {
            span(clean(&self.filter), th.accent)
        });
        let mut line = Line::from(spans);

        let (cells, _) = self.size();
        let used = line_width(&line);
        let both = format!("{ADD_PROJECT_HINT}{CHOICE_GAP}{HELP_HINT}");
        for hint in [both.as_str(), HELP_HINT] {
            if used + CHOICE_GAP.len() + width(hint) <= cells {
                line.push_span(Span::raw(" ".repeat(cells - used - width(hint))));
                line.push_span(span(hint, th.muted));
                break;
            }
        }
        line
    }

    /// The hints row of the plain look.
    fn hints_line(&self) -> Line<'static> {
        let th = &self.theme;
        let Hints { about, keys } = self.hints();
        let keys = keys.join(HINT_GAP);
        if self.confirm.is_some() {
            return Line::from(vec![
                span(about, th.text),
                span(format!("{ABOUT_GAP}{keys}"), th.muted),
            ]);
        }
        let row = if about.is_empty() {
            keys
        } else {
            format!("{about}{ABOUT_GAP}{keys}")
        };
        Line::from(span(row, th.muted))
    }

    /// The keys of the open form that move around in it and choose the project.
    pub(super) fn field_keys(&self) -> Vec<&'static str> {
        let mut keys = Vec::new();
        if self.form.kind.fields().len() > 1 {
            keys.push("tab field");
        }
        if self.form.field().picker {
            keys.extend(["type filter", "←/→ project"]);
        } else if self.form.field().agent {
            keys.push("←/→ agent");
        } else {
            keys.push("←/→ cursor");
        }
        keys
    }

    /// The keys that apply now: to the question, the form below the list, the key help, the Stats
    /// view, or the selected project or task. The view keys, N and ? show in the tabs row. The
    /// new-task dialog has its own keys, and the page behind it keeps these.
    pub(super) fn hints(&self) -> Hints {
        let view = &VIEWS[self.view];
        let form = &self.form;
        if let Some(question) = &self.confirm {
            let (text, yes) = match question {
                Question::Merge { pr, .. } => {
                    let method = gh::MERGE_METHOD.trim_start_matches('-');
                    (format!("merge PR #{} with {method}?", pr.number), "y merge")
                }
                Question::Done { key, launched } => {
                    let tab = if *launched { " and close its tab" } else { "" };
                    (format!("mark {} done{tab}?", key.id), "y done")
                }
                Question::Discard { key } => (
                    format!("delete {}'s worktree and changes?", key.id),
                    "y delete",
                ),
                Question::Delete { key, issue } => (
                    match issue {
                        None => format!("delete {}?", key.id),
                        Some(i) if i.mine => {
                            format!("delete {} and close issue #{}?", key.id, i.number)
                        }
                        Some(i) => format!(
                            "take {} off your list? issue #{} stays open",
                            key.id, i.number
                        ),
                    },
                    "y delete",
                ),
                Question::Sleep { key } => {
                    (format!("{} is not ready: sleep anyway?", key.id), "y sleep")
                }
            };
            return Hints {
                about: clean(&text),
                keys: vec![yes.into(), "n cancel".into()],
            };
        }
        if form.below() {
            let (name, submit) = match form.kind {
                Kind::Project => ("new project".into(), "enter create"),
                Kind::EditProject => (format!("edit {}", form.task.project), "enter save"),
                Kind::Move => (format!("move {}", form.task.id), "enter move"),
                _ => ("filter by project".into(), "enter apply"),
            };
            let mut keys = self.field_keys();
            keys.extend([submit, "esc cancel"]);
            let keys = keys.into_iter().map(String::from).collect();
            let about = clean(&name);
            let (cells, _) = self.size();
            let room = cells.saturating_sub(width(&about) + width(ABOUT_GAP));
            return Hints {
                about,
                keys: fit_hints(keys, room),
            };
        }
        if self.help {
            let mut keys = vec!["esc close".into()];
            if self
                .theme
                .help_lines(self.help_cells(), &self.plugins)
                .len()
                > self.help_rows()
            {
                keys.insert(0, "↑↓ scroll".into());
            }
            return Hints {
                about: "keys".into(),
                keys,
            };
        }
        if view.stats {
            return Hints {
                about: String::new(),
                keys: vec!["/ project".into(), "↑↓ scroll".into(), "q quit".into()],
            };
        }
        let mut keys: Vec<String> = vec!["/ project".into(), "↑↓ select".into()];
        if view.new_status.is_some() || view.projects {
            keys.push("n new".into());
        }
        if let Some(p) = self.selected_project() {
            let archive = if p.archived { "a restore" } else { "a archive" };
            keys.extend(["e edit".into(), archive.into()]);
        }
        if let Some(t) = self.selected_task() {
            let k = key_of(t);
            let launched = self.launches.contains_key(&k);
            let stopped = self.stopped(&k);
            let asleep = self.asleep(&k);
            let done = t.status == Status::Done;
            let launching = self.launching.contains(&k) || self.resuming.contains(&k);
            match stopped {
                _ if done || launching => {}
                Some(c) if c.worktree_missing => {}
                Some(_) => keys.push("enter resume".into()),
                None if asleep => keys.push("enter resume".into()),
                None if launched => keys.push("enter focus".into()),
                None if launchable(&t.status) => {
                    keys.push("enter launch".into());
                    if let Some(project) = self.project(&t.project) {
                        for plugin in self.plugins.iter() {
                            if self.can_use(project, plugin) {
                                keys.push(format!("{} {}", plugin.key, plugin.label));
                            }
                        }
                    }
                }
                None => {}
            }
            let pr = self.prs.get(&k).and_then(|s| s.pr.as_ref());
            if let Some(pr) = pr.filter(|_| launched && !done) {
                keys.extend(["p pr".into(), "o github".into()]);
                if pr.state == gh::STATE_OPEN && !pr.is_draft && !self.merging.contains_key(&k) {
                    keys.push("m merge".into());
                }
            }
            if t.status == Status::InProgress && !launching {
                if launched && !asleep && stopped.is_none_or(|c| !c.worktree_missing) {
                    keys.push("s sleep".into());
                }
                keys.push("d done".into());
            } else if done && launched && !self.cleaning.contains(&k) {
                keys.push("d clean up".into());
                if self.keeps_worktree(t) {
                    keys.push("D delete worktree".into());
                }
            }
            if let Some((key, from, to)) = &view.move_key
                && t.status == *from
            {
                keys.push(format!("{key} {}", status_look(to).word));
            }
            if self.move_refusal(t).is_none() {
                keys.push("P move".into());
            }
            if self.facts(t).delete() == Ok(Delete::Task) {
                keys.push("D delete".into());
            }
            keys.push("e edit".into());
        }
        keys.push("q quit".into());
        let (cells, _) = self.size();
        Hints {
            about: String::new(),
            keys: fit_hints(keys, cells),
        }
    }

    fn list_lines(&self, cells: usize) -> Vec<Line<'static>> {
        let th = &self.theme;
        if VIEWS[self.view].stats {
            return self.stats_lines(cells);
        }
        if !self.loaded {
            return vec![Line::from(span("Loading…", th.muted))];
        }
        let list = self.list();
        if list.is_empty() {
            return vec![Line::from(span(self.empty_note(), th.muted))];
        }
        let projects = self.project_cols(cells);
        let agents = self.lists_agents(&list);
        let cols = columns(cells, agents, lists_issues(&list));
        let kept = VIEWS[self.view].kept;
        let draw = |line| match line {
            ListLine::Heading(look, count) => Line::from(vec![
                span(look.glyph, th.style(look.role)),
                span(format!(" {}", look.heading), th.text),
                Span::raw(" "),
                span(count.to_string(), th.muted),
            ]),
            ListLine::Blank => Line::default(),
            ListLine::Project(p) => self.project_row(p, projects),
            ListLine::Task(t) => {
                let date = if kept { &t.done } else { &t.created };
                let key = key_of(t);
                let selected = key == self.selected;
                let (icon, agent) = (self.issue_icon(t), self.agent_shown(&key));
                let row = th.row(t, icon, &agent, date.as_ref(), cols, selected);
                let Some(lit) = self.lit_style(&Target::Row(key)) else {
                    return row;
                };
                // A new task's row, lit after its badge landed.
                let plain: String = row.spans.iter().map(|s| s.content.as_ref()).collect();
                Line::from(span(plain, lit))
            }
        };
        list.into_iter().map(draw).collect()
    }

    /// What an empty list says.
    pub(super) fn empty_note(&self) -> String {
        if !VIEWS[self.view].projects {
            "No tasks".into()
        } else if self.filter.is_empty() {
            "No projects".into()
        } else {
            clean(&format!("{} is not in config.yml", self.filter))
        }
    }

    /// The icon of task `t`: that of an issue, or none.
    pub(super) fn issue_icon(&self, t: &Task) -> &'static str {
        if t.issue.is_some() {
            self.issue_icon
        } else {
            ""
        }
    }

    /// Whether a task of `list` shows the state of an agent.
    pub(super) fn lists_agents(&self, list: &[ListLine]) -> bool {
        list.iter().any(
            |l| matches!(l, ListLine::Task(t) if !self.agent_shown(&key_of(t)).glyph.is_empty()),
        )
    }

    /// Renders the selected task: title, metadata, work line, last comment. The cyber look shows
    /// the ID in the line above the details, and has room for the checklist.
    pub(super) fn detail_lines(&self) -> Vec<Line<'static>> {
        let th = &self.theme;
        if VIEWS[self.view].stats {
            return self.stats_detail_lines();
        }
        if VIEWS[self.view].projects {
            return self.project_detail_lines();
        }
        let Some(t) = self.selected_task() else {
            return vec![Line::default(); DETAIL_ROWS];
        };
        let look = status_look(&t.status);
        let sep = span(" · ", th.muted);
        let mut meta = Vec::new();
        if !self.cyber.on {
            meta.extend([span(clean(&t.id), th.muted), sep.clone()]);
        }
        meta.extend([
            span(look.glyph, th.style(look.role)),
            span(format!(" {}", look.word), th.text),
        ]);
        if t.status == Status::Done && t.done.is_some() {
            let done = format_time(t.done.as_ref(), DATE_LONG);
            meta.push(span(format!(" {done}"), th.muted));
        }
        meta.push(sep.clone());
        meta.push(span(clean(&t.project), th.muted));
        // Claude Code goes without saying.
        let cli = self.task_cli(t);
        if cli != AgentCli::Claude {
            meta.extend([sep.clone(), span(cli.title(), th.muted)]);
        }
        if self.launches.get(&key_of(t)).is_some_and(|rec| rec.auto) {
            meta.extend([sep.clone(), span("auto-started", th.muted)]);
        }
        let agent = self.agent_shown(&key_of(t));
        if !agent.glyph.is_empty() {
            meta.push(sep.clone());
            meta.push(span(agent.glyph, th.style(agent.role)));
            meta.push(span(format!(" {}", clean(&agent.word)), th.text));
        }
        if self.cyber.on
            && let Some((done, all)) = progress(t)
        {
            meta.push(sep);
            meta.extend(th.gauge(done, all, DETAIL_GAUGE_WIDTH));
            meta.push(span(format!(" {done}/{all}"), th.text));
        }
        if let Some(issue) = &t.issue {
            // Half an address is of no use.
            let used: usize = meta.iter().map(|s| width(&s.content)).sum();
            let url = clean(&issue.url);
            let fits = used + width(" · ") + width(&url) <= self.bottom_cells();
            let text = if fits {
                url
            } else {
                format!("#{}", issue.number)
            };
            meta.extend([span(" · ", th.muted), span(text, th.muted)]);
        }
        if let Some(link) = &t.link {
            let used: usize = meta.iter().map(|s| width(&s.content)).sum();
            let url = clean(link);
            // Half an address is of no use.
            let fits = used + width(" · ") + width(&url) <= self.bottom_cells();
            let text = if fits { url } else { "in Todoist".into() };
            meta.extend([span(" · ", th.muted), span(text, th.muted)]);
        }

        let last = match t.comments.last() {
            None => Line::from(span("No comments", th.muted)),
            Some(c) => {
                let by = match c.author.as_str() {
                    "" => String::new(),
                    login => format!("@{}: ", clean(login)),
                };
                Line::from(vec![
                    span(format_time(Some(&c.time), DATE_LONG), th.muted),
                    Span::raw("  "),
                    span(by, th.muted),
                    span(clean(first_line(&c.text)), th.text),
                ])
            }
        };
        vec![
            Line::from(span(clean(&t.title), th.title)),
            Line::from(meta),
            self.work_line(t),
            last,
        ]
    }

    /// Shows where the task's work is: not launched, its branch, its pull request with number,
    /// state and URL, that the diff loads, what is left of a stopped agent's worktree, or, for a
    /// done task, how its cleanup goes. A temp task shows its folder in place of the branch, and
    /// has no pull request.
    fn work_line(&self, t: &Task) -> Line<'static> {
        let th = &self.theme;
        let k = key_of(t);
        let Some(rec) = self.launches.get(&k) else {
            return Line::from(span("Not launched", th.muted));
        };
        let sep = span(" · ", th.muted);
        let branch = if rec.is_temp() {
            span(clean(&self.store.tilde(&rec.worktree)), th.muted)
        } else {
            span(clean(&rec.branch), th.muted)
        };
        let failed =
            |text: String| Line::from(vec![branch.clone(), sep.clone(), span(text, th.danger)]);
        if t.status == Status::Done {
            let note = |text| Line::from(vec![branch.clone(), sep.clone(), span(text, th.muted)]);
            if self.cleaning.contains(&k) {
                return note("cleaning up");
            }
            if let Some(Some(err)) = self.cleanups.get(&k) {
                return failed(clean(&format!("cleanup failed: {err}")));
            }
            if !rec.cleanup.kept.is_empty() {
                let kept = clean(&format!("worktree kept: {}", rec.cleanup.kept));
                let worktree = span(clean(&rec.worktree), th.muted);
                return Line::from(vec![span(kept, th.text), sep.clone(), worktree]);
            }
            return note("cleanup pending");
        }
        let state = self.prs.get(&k);
        if self.showing.contains(&k)
            && let Some(pr) = state.and_then(|s| s.pr.as_ref())
        {
            let loading = span("loading the diff", th.muted);
            let number = span(format!("PR #{}", pr.number), th.text);
            return Line::from(vec![number, sep, loading]);
        }
        if let Some(check) = self.checks.get(&k)
            && check.pane == rec.rex
            && let Some(err) = &check.err
        {
            return failed(clean(&format!("agent check failed: {err}")));
        }
        if let Some(check) = self.stopped(&k) {
            if check.worktree_missing {
                let text = clean(&format!("{} missing: {}", rec.place(), rec.worktree));
                return Line::from(span(text, th.danger));
            }
            if rec.is_temp() {
                return Line::from(branch);
            }
            let mut spans = vec![branch, sep.clone(), th.changes_text(check.changes)];
            if let Some(pr) = state
                .filter(|s| s.err.is_none())
                .and_then(|s| s.pr.as_ref())
            {
                let look = pr_look(pr);
                spans.extend([
                    sep,
                    span(format!("PR #{} ", pr.number), th.text),
                    span(look.glyph, th.style(look.role)),
                    span(format!(" {}", look.word), th.text),
                ]);
            }
            return Line::from(spans);
        }
        let Some(state) = state else {
            return Line::from(branch);
        };
        if let Some(err) = &state.err {
            return failed(clean(&format!("PR check failed: {err}")));
        }
        let Some(pr) = &state.pr else {
            return Line::from(vec![branch, sep, span("no PR", th.muted)]);
        };
        let look = pr_look(pr);
        Line::from(vec![
            span(format!("PR #{}", pr.number), th.text),
            sep.clone(),
            span(look.glyph, th.style(look.role)),
            span(format!(" {}", look.word), th.text),
            sep,
            span(clean(&pr.url), th.muted),
        ])
    }
}

impl Theme {
    /// How many files in a worktree have changes that are not committed.
    fn changes_text(&self, n: usize) -> Span<'static> {
        match n {
            0 => span("no uncommitted changes", self.muted),
            1 => span("1 uncommitted file", self.text),
            n => span(format!("{n} uncommitted files"), self.text),
        }
    }
}

impl Theme {
    /// Renders one task, its icon, its agent look (none without a glyph) and date in fixed columns. The
    /// selected row has the theme's surface background on every cell and a bold title.
    fn row(
        &self,
        t: &Task,
        icon: &str,
        agent: &Look,
        date: Option<&ZonedDateTime>,
        cols: Columns,
        selected: bool,
    ) -> Line<'static> {
        let cell = |s: &str, cells: usize, mut style: ratatui::style::Style| {
            if selected {
                style = style.bg(self.surface);
            }
            span(fit(&clean(s), cells), style)
        };
        let gap = cell("", COL_GAP, self.text);
        let (mark, title) = if selected {
            (self.marker, self.title.add_modifier(Modifier::BOLD))
        } else {
            (" ", self.text)
        };
        let mut spans = vec![
            cell(mark, MARKER_WIDTH, self.text),
            cell(&t.id, ID_WIDTH, self.muted),
            cell("", 1, self.muted),
        ];
        if cols.issue > 0 {
            spans.push(cell(icon, cols.issue, self.muted));
        }
        if cols.agent > 0 {
            if agent.glyph.is_empty() {
                spans.push(cell("", cols.agent, self.text));
            } else {
                spans.push(cell(agent.glyph, 1, self.style(agent.role)));
                spans.push(cell(&format!(" {}", agent.word), cols.agent - 1, self.text));
            }
            spans.push(gap.clone());
        }
        spans.push(cell(&t.title, cols.title, title));
        if cols.project > 0 {
            spans.push(gap.clone());
            spans.push(cell(&t.project, cols.project, self.muted));
        }
        if cols.date > 0 {
            spans.push(gap);
            let date = format_time(date, DATE_SHORT);
            spans.push(cell(&date, cols.date, self.muted));
        }
        Line::from(spans)
    }
}

impl Theme {
    /// The entries of the project field side by side, the active one in the accent color. When
    /// they do not fit in `cells`, it drops entries from the start, shown as "…", until the
    /// active one fits. The caller cuts the line's end.
    fn choices(&self, entries: &[String], active: usize, cells: usize) -> Vec<Span<'static>> {
        // Whether entries from..=active fit, after "…" when cut.
        let fits = |from: usize| {
            let cut = if from > 0 {
                width(ELLIPSIS) + CHOICE_GAP.len()
            } else {
                0
            };
            let shown: usize = entries[from..=active]
                .iter()
                .map(|e| width(&clean(e)))
                .sum();
            cut + shown + CHOICE_GAP.len() * (active - from) <= cells
        };
        let mut start = 0;
        while start < active && !fits(start) {
            start += 1;
        }
        let mut spans = Vec::new();
        if start > 0 {
            spans.push(span(ELLIPSIS, self.muted));
        }
        for (i, entry) in entries.iter().enumerate().skip(start) {
            if !spans.is_empty() {
                spans.push(Span::raw(CHOICE_GAP));
            }
            let style = if i == active { self.accent } else { self.muted };
            spans.push(span(clean(entry), style));
        }
        spans
    }
}

/// Whether `list` has a task that is an issue.
pub(super) fn lists_issues(list: &[ListLine]) -> bool {
    list.iter()
        .any(|l| matches!(l, ListLine::Task(t) if t.issue.is_some()))
}

/// A project in the project field: prefix, then name. The filter form's first entry, with no
/// name, is All; a project that is not in `config.yml` has no prefix.
fn project_option(p: &Project) -> String {
    if p.name.is_empty() {
        ALL_PROJECTS.into()
    } else if p.prefix.is_empty() {
        p.name.clone()
    } else {
        format!("{} {}", p.prefix, p.name)
    }
}

/// The text of a view's tab: its key and `name`, if any, with a space of padding on each side.
pub(super) fn tab_label(v: &View, name: &str) -> String {
    if name.is_empty() {
        return format!(" {} ", v.key);
    }
    format!(" {} {name} ", v.key)
}

/// Leaves out the keys of [`HINT_DROPS`] one by one until the row of `keys` fits. A row that still
/// does not fit is cut at the screen edge.
pub(super) fn fit_hints(mut keys: Vec<String>, cells: usize) -> Vec<String> {
    for drop in HINT_DROPS {
        if width(&keys.join(HINT_GAP)) <= cells {
            break;
        }
        keys.retain(|k| k != drop);
    }
    keys
}

/// Formats `t` in the zone it was written with; no time is empty.
pub(super) fn format_time(t: Option<&ZonedDateTime>, layout: &str) -> String {
    t.map(|t| t.strftime(layout).to_string())
        .unwrap_or_default()
}
