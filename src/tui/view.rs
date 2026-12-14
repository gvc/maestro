//! Renders the screen as styled lines. Every line fits the terminal width.

use jiff::ZonedDateTime;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::model::{DETAIL_ROWS, Model, VIEWS, View, key_of, launchable};
use super::text::{clean, first_line, fit, line_width, span, truncate_line, width};
use super::theme::{Look, Theme, agent_look, status_look};
use crate::store::{Status, Task};

// The column widths of a task row. The title takes the rest of the line.
const MARKER_WIDTH: usize = 2;
const ID_WIDTH: usize = 8;
const PROJECT_WIDTH: usize = 12;
/// "● working", "⠋ launching"
const AGENT_WIDTH: usize = 11;
const DATE_WIDTH: usize = 6;
const COL_GAP: usize = 2;
const MIN_TITLE: usize = 10;

pub(crate) const MARKER: &str = "›";
const DATE_SHORT: &str = "%b %d";
const DATE_LONG: &str = "%b %d %H:%M";

pub(crate) const ADD_PROJECT_HINT: &str = "N new project";
pub(crate) const HELP_HINT: &str = "? keys";
/// Names the empty project filter.
pub(crate) const ALL_PROJECTS: &str = "all projects";
/// Separates the tabs, after their padding.
const TAB_GAP: &str = " ";
/// Sets the project filter apart from the tabs.
const FILTER_GAP: &str = "  ";
const CHOICE_GAP: &str = "  ";
const HINT_GAP: &str = "  ";

/// The task list keys that the hints row leaves out, in this order, when it is too narrow for
/// every key. They are the keys a user knows best, and the key help still lists them.
const HINT_DROPS: [&str; 3] = ["↑↓ select", "q quit", "/ project"];

/// The layout of a task row at one terminal width. A zero width drops the column.
#[derive(Clone, Copy)]
struct Columns {
    title: usize,
    project: usize,
    agent: usize,
    date: usize,
}

/// Fits the columns to `cells`. When the title would get fewer than [`MIN_TITLE`] columns, it
/// drops the project, then the date, then the agent state.
fn columns(cells: usize) -> Columns {
    let mut c = Columns {
        title: 0,
        project: PROJECT_WIDTH,
        agent: AGENT_WIDTH,
        date: DATE_WIDTH,
    };
    let fixed = |c: &Columns| {
        [c.project, c.agent, c.date]
            .iter()
            .filter(|w| **w > 0)
            .fold(MARKER_WIDTH + ID_WIDTH + 1, |n, w| n + COL_GAP + w)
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

impl Model {
    /// The lines of the screen.
    pub(crate) fn screen(&self) -> Vec<Line<'static>> {
        let th = &self.theme;
        let (cells, _) = self.size();
        let mut lines = vec![self.tabs_line(), self.hints_line()];
        let err = self.err_text();
        if !err.is_empty() {
            lines.push(Line::from(span(clean(&format!("error: {err}")), th.danger)));
        }

        let list = self.list_lines(cells);
        let height = self.list_height();
        let shown = list.into_iter().skip(self.offset).take(height);
        let before = lines.len();
        lines.extend(shown);
        lines.resize(before + height, Line::default());

        lines.push(Line::from(span("─".repeat(cells), th.rule)));
        lines.extend(self.detail_lines());
        lines.into_iter().map(|l| truncate_line(l, cells)).collect()
    }

    /// Draws the screen into `buf`.
    pub(crate) fn draw(&self, area: Rect, buf: &mut Buffer) {
        for (y, line) in (area.top()..area.bottom()).zip(self.screen()) {
            buf.set_line(area.x, y, &line, area.width);
        }
    }

    /// Shows the views, the project filter after "/", the key that opens it, and, at the right
    /// end, the keys that add a project and open the key help. When they do not fit, the keys drop
    /// out, N first.
    fn tabs_line(&self) -> Line<'static> {
        let th = &self.theme;
        let mut spans = Vec::new();
        for (i, v) in VIEWS.iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(TAB_GAP));
            }
            let style = if i == self.view { th.tab } else { th.muted };
            spans.push(span(tab_label(v), style));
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

    /// Lists the keys that apply to the selected task. The view keys, N and ? show in the tabs
    /// row.
    fn hints_line(&self) -> Line<'static> {
        let th = &self.theme;
        let view = &VIEWS[self.view];
        if view.stats {
            let row = ["/ project", "↑↓ scroll", "q quit"].join(HINT_GAP);
            return Line::from(span(row, th.muted));
        }
        let mut keys: Vec<String> = vec!["/ project".into(), "↑↓ select".into()];
        if view.new_status.is_some() {
            keys.push("n new".into());
        }
        if let Some(t) = self.selected_task() {
            let launched = self.launches.contains_key(&key_of(t));
            let done = t.status == Status::Done;
            if done {
            } else if launched {
                keys.push("enter focus".into());
            } else if launchable(&t.status) {
                keys.push("enter launch".into());
                keys.push("g grill".into());
            }
            if t.status == Status::InProgress {
                keys.push("d done".into());
            } else if done && launched {
                keys.push("d clean up".into());
            }
            if let Some((key, from, to)) = &view.move_key
                && t.status == *from
            {
                keys.push(format!("{key} {}", status_look(to).word));
            }
            if self.move_refusal(t).is_none() {
                keys.push("P move".into());
            }
            keys.push("e edit".into());
        }
        keys.push("q quit".into());
        let (cells, _) = self.size();
        Line::from(span(fit_hints(keys, cells), th.muted))
    }

    fn list_lines(&self, cells: usize) -> Vec<Line<'static>> {
        let th = &self.theme;
        if VIEWS[self.view].stats {
            return Vec::new();
        }
        if !self.loaded {
            return vec![Line::from(span("Loading…", th.muted))];
        }
        let groups = self.groups();
        if groups.is_empty() {
            return vec![Line::from(span("No tasks", th.muted))];
        }
        let cols = columns(cells);
        let kept = VIEWS[self.view].kept;
        let mut lines = Vec::new();
        for g in groups {
            let look = status_look(&g.status);
            lines.push(Line::from(vec![
                span(look.glyph, th.style(look.role)),
                span(format!(" {}", look.heading), th.text),
                Span::raw(" "),
                span(g.tasks.len().to_string(), th.muted),
            ]));
            for t in g.tasks {
                let date = if kept { &t.done } else { &t.created };
                let key = key_of(t);
                let selected = key == self.selected;
                lines.push(th.row(t, &self.agent_shown(&key), date.as_ref(), cols, selected));
            }
        }
        lines
    }

    /// The agent state a task's row shows: what its hooks wrote, while it is not done.
    fn agent_shown(&self, key: &super::model::TaskKey) -> Look {
        let done = self.task(key).is_some_and(|t| t.status == Status::Done);
        match self.agents.get(key) {
            Some(a) if !done && self.launches.contains_key(key) => agent_look(&a.state),
            _ => Look::default(),
        }
    }

    /// Renders the selected task: title, metadata, work line, last comment.
    fn detail_lines(&self) -> Vec<Line<'static>> {
        let th = &self.theme;
        let Some(t) = self.selected_task() else {
            return vec![Line::default(); DETAIL_ROWS];
        };
        let look = status_look(&t.status);
        let sep = span(" · ", th.muted);
        let mut meta = vec![
            span(clean(&t.id), th.muted),
            sep.clone(),
            span(look.glyph, th.style(look.role)),
            span(format!(" {}", look.word), th.text),
        ];
        if t.status == Status::Done && t.done.is_some() {
            let done = format_time(t.done.as_ref(), DATE_LONG);
            meta.push(span(format!(" {done}"), th.muted));
        }
        meta.push(sep.clone());
        meta.push(span(clean(&t.project), th.muted));
        let agent = self.agent_shown(&key_of(t));
        if !agent.glyph.is_empty() {
            meta.push(sep);
            meta.push(span(agent.glyph, th.style(agent.role)));
            meta.push(span(format!(" {}", clean(&agent.word)), th.text));
        }

        let last = match t.comments.last() {
            None => Line::from(span("No comments", th.muted)),
            Some(c) => Line::from(vec![
                span(format_time(Some(&c.time), DATE_LONG), th.muted),
                Span::raw("  "),
                span(clean(first_line(&c.text)), th.text),
            ]),
        };
        vec![
            Line::from(span(clean(&t.title), th.title)),
            Line::from(meta),
            self.work_line(t),
            last,
        ]
    }

    /// Shows where the task's work is: not launched, its branch, or, for a done task, how its
    /// cleanup goes.
    fn work_line(&self, t: &Task) -> Line<'static> {
        let th = &self.theme;
        let Some(rec) = self.launches.get(&key_of(t)) else {
            return Line::from(span("Not launched", th.muted));
        };
        let sep = span(" · ", th.muted);
        let branch = span(clean(&rec.branch), th.muted);
        if t.status == Status::Done {
            if !rec.cleanup.kept.is_empty() {
                return Line::from(vec![
                    span(
                        clean(&format!("worktree kept: {}", rec.cleanup.kept)),
                        th.text,
                    ),
                    sep,
                    span(clean(&rec.worktree), th.muted),
                ]);
            }
            return Line::from(vec![branch, sep, span("cleanup pending", th.muted)]);
        }
        Line::from(branch)
    }
}

impl Theme {
    /// Renders one task, its agent look (none without a glyph) and date in fixed columns. The
    /// selected row has the theme's surface background on every cell and a bold title.
    fn row(
        &self,
        t: &Task,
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
            (MARKER, self.title.add_modifier(Modifier::BOLD))
        } else {
            (" ", self.text)
        };
        let mut spans = vec![
            cell(mark, MARKER_WIDTH, self.text),
            cell(&t.id, ID_WIDTH, self.muted),
            cell("", 1, self.muted),
            cell(&t.title, cols.title, title),
        ];
        if cols.project > 0 {
            spans.push(gap.clone());
            spans.push(cell(&t.project, cols.project, self.muted));
        }
        if cols.agent > 0 {
            spans.push(gap.clone());
            if agent.glyph.is_empty() {
                spans.push(cell("", cols.agent, self.text));
            } else {
                spans.push(cell(agent.glyph, 1, self.style(agent.role)));
                spans.push(cell(&format!(" {}", agent.word), cols.agent - 1, self.text));
            }
        }
        if cols.date > 0 {
            spans.push(gap);
            let date = format_time(date, DATE_SHORT);
            spans.push(cell(&date, cols.date, self.muted));
        }
        Line::from(spans)
    }
}

/// The text of a view's tab: its key and name, with a space of padding on each side.
fn tab_label(v: &View) -> String {
    format!(" {} {} ", v.key, v.name)
}

/// Joins `keys`, leaving out the keys of [`HINT_DROPS`] one by one until the row fits. A row that
/// still does not fit is cut at the screen edge.
fn fit_hints(mut keys: Vec<String>, cells: usize) -> String {
    let mut row = keys.join(HINT_GAP);
    for drop in HINT_DROPS {
        if width(&row) <= cells {
            break;
        }
        keys.retain(|k| k != drop);
        row = keys.join(HINT_GAP);
    }
    row
}

/// Formats `t` in the zone it was written with; no time is empty.
fn format_time(t: Option<&ZonedDateTime>, layout: &str) -> String {
    t.map(|t| t.strftime(layout).to_string())
        .unwrap_or_default()
}
