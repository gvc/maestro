//! The Stats view: the token use and cost of the Claude Code sessions of each project's repo.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::ZonedDateTime;
use ratatui::text::{Line, Span};

use super::model::Model;
use super::text::{clean, fit, span, width};
use super::view::{COL_GAP, MARKER_WIDTH};
use super::{Cmd, Msg, UsageReader};
use crate::error::Error;
use crate::filepath;
use crate::store::Project;
use crate::usage::{Report, Usage};

/// How often the Stats view reads the transcripts again while it shows.
pub(crate) const STATS_INTERVAL: Duration = Duration::from_secs(10);

/// The last read of the token use of the projects.
#[derive(Default)]
pub(crate) struct StatsState {
    /// The token use of the projects' repos in each Claude config folder.
    pub reports: BTreeMap<String, Report>,
    pub err: Option<String>,
    /// When the last read started; `None` makes a read due.
    pub at: Option<ZonedDateTime>,
    pub reading: bool,
    /// A read finished.
    pub read: bool,
}

/// The reader of the Stats view and the default Claude config folder.
#[derive(Clone)]
pub(crate) struct UsageSource {
    pub reader: Arc<dyn UsageReader>,
    pub claude_dir: String,
}

pub(super) struct StatsRow {
    pub name: String,
    pub usage: Usage,
}

#[derive(Clone)]
pub(super) struct StatsColumn {
    pub label: &'static str,
    pub width: usize,
    pub value: fn(&Usage) -> String,
}

/// What the Stats view shows: why there is no table, or the table.
pub(super) enum StatsView {
    Note(String),
    Table(StatsTable),
}

pub(super) struct StatsTable {
    pub columns: Vec<StatsColumn>,
    /// The width of the names, less the indent of the rows.
    pub name_width: usize,
    pub lines: Vec<StatsLine>,
}

pub(super) enum StatsLine {
    Heading(String),
    Row(StatsRow),
    Total(StatsRow),
}

fn columns() -> Vec<StatsColumn> {
    vec![
        StatsColumn {
            label: "Sessions",
            width: 8,
            value: |u| u.sessions.to_string(),
        },
        StatsColumn {
            label: "Input",
            width: 6,
            value: |u| format_count(u.input),
        },
        StatsColumn {
            label: "Output",
            width: 6,
            value: |u| format_count(u.output),
        },
        StatsColumn {
            label: "Cache write",
            width: 11,
            value: |u| format_count(u.cache_write),
        },
        StatsColumn {
            label: "Cache read",
            width: 10,
            value: |u| format_count(u.cache_read),
        },
        StatsColumn {
            label: "Tokens",
            width: 6,
            value: |u| format_count(u.tokens()),
        },
        StatsColumn {
            label: "Cost",
            width: 10,
            value: format_cost,
        },
    ]
}

/// The order in which narrow screens drop the columns: the least telling first. Tokens and Cost
/// stay.
const STATS_DROP: [&str; 5] = ["Input", "Sessions", "Cache write", "Cache read", "Output"];

const MIN_STATS_NAME: usize = 10;
const MAX_STATS_NAME: usize = 24;

/// The columns that fit in `cells` next to a name column of `want` columns, and the width of the
/// name column: `want`, or less on a narrow screen once every column it may drop is gone.
fn stats_layout(cells: usize, want: usize) -> (Vec<StatsColumn>, usize) {
    let want = want.clamp(MIN_STATS_NAME, MAX_STATS_NAME);
    let mut cols = columns();
    let room = |cols: &[StatsColumn]| {
        let used: usize = cols.iter().map(|c| COL_GAP + c.width).sum();
        cells as isize - MARKER_WIDTH as isize - used as isize
    };
    for label in STATS_DROP {
        if room(&cols) >= want as isize {
            break;
        }
        cols.retain(|c| c.label != label);
    }
    let name = room(&cols).min(want as isize).max(1) as usize;
    (cols, name)
}

/// Pads `s` on the left to `cells` columns, cut with an ellipsis when longer.
pub(super) fn fit_right(s: &str, cells: usize) -> String {
    let s = fit(s, cells);
    let trimmed = s.trim_end_matches(' ');
    format!("{}{trimmed}", " ".repeat(s.len() - trimmed.len()))
}

/// Writes a token count in at most four characters and a unit: 950, 9.5k, 95k, 950k, 9.5M.
pub(super) fn format_count(n: i64) -> String {
    if n < 1000 {
        return n.to_string();
    }
    let mut v = n as f64;
    for unit in ["k", "M", "B"] {
        v /= 1000.0;
        if v < 9.95 {
            return format!("{v:.1}{unit}");
        }
        if v < 999.5 {
            return format!("{v:.0}{unit}");
        }
    }
    format!("{:.1}T", v / 1000.0)
}

/// Writes a cost in US dollars with cents and thousands separators. It starts with "≥" when some
/// tokens have no price.
pub(super) fn format_cost(u: &Usage) -> String {
    let cents = (u.cost * 100.0).round() as i64;
    let digits = (cents / 100).to_string();
    let mut grouped = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(d);
    }
    let s = format!("${grouped}.{:02}", cents % 100);
    if u.unpriced.is_empty() {
        s
    } else {
        format!("≥{s}")
    }
}

impl Model {
    /// Sets the reader of the Stats view. `claude_dir` is the Claude config folder of the agents
    /// of projects that set no `claude_config_dir`. Without a reader, the Stats view stays empty.
    pub fn with_usage(mut self, reader: Arc<dyn UsageReader>, claude_dir: &str) -> Model {
        self.usage = Some(UsageSource {
            reader,
            claude_dir: claude_dir.into(),
        });
        self
    }

    /// Starts a read of the transcripts when the Stats view shows, no read runs, and the last one
    /// started [`STATS_INTERVAL`] ago or more.
    pub(crate) fn read_stats(&mut self) -> Option<Cmd> {
        let source = self.usage.clone()?;
        if !super::model::VIEWS[self.view].stats || self.stats.reading {
            return None;
        }
        let now = (self.now)();
        if self.stats.read
            && let Some(at) = &self.stats.at
            && now.timestamp().duration_since(at.timestamp()).as_nanos()
                < STATS_INTERVAL.as_nanos() as i128
        {
            return None;
        }
        self.stats.reading = true;
        self.stats.at = Some(now);
        let mut repos: Vec<String> = self.config.iter().map(|p| p.repo.clone()).collect();
        repos.sort();
        repos.dedup();
        let configs = self.claude_dirs();
        Some(Cmd::run(move || {
            let mut reports = BTreeMap::new();
            let mut errs = Vec::new();
            for c in configs {
                let (rep, err) = source.reader.read(&c, &repos);
                if let Some(e) = err {
                    errs.push(e.wrap(format!("read {c}")));
                }
                reports.insert(c, rep);
            }
            Msg::Stats(reports, Error::join(errs).map(|e| e.to_string()))
        }))
    }

    /// The Claude config folder of the agents of `p`.
    fn claude_dir_of(&self, p: &Project) -> String {
        if !p.claude_config_dir.is_empty() {
            return p.claude_config_dir.clone();
        }
        self.usage
            .as_ref()
            .map(|u| u.claude_dir.clone())
            .unwrap_or_default()
    }

    /// The Claude config folder of every configured project and the default one, sorted.
    fn claude_dirs(&self) -> Vec<String> {
        let mut dirs = Vec::new();
        if let Some(u) = self.usage.as_ref().filter(|u| !u.claude_dir.is_empty()) {
            dirs.push(filepath::clean(&u.claude_dir));
        }
        for p in &self.config {
            let d = self.claude_dir_of(p);
            if !d.is_empty() {
                dirs.push(filepath::clean(&d));
            }
        }
        dirs.sort();
        dirs.dedup();
        dirs
    }

    /// The rows of the Stats view: one per project and one per Claude config folder, each sorted
    /// by cost, highest first. With every project shown, a config's row holds all of its sessions
    /// in the projects, and `total` is true. With the filter on one project, the config rows
    /// split that project's use.
    fn stats_table(&self) -> (Vec<StatsRow>, Vec<StatsRow>, bool) {
        let reports = &self.stats.reports;
        let shown: Vec<&Project> = if self.filter.is_empty() {
            self.config.iter().collect()
        } else {
            self.project(&self.filter).into_iter().collect()
        };
        let mut projects = Vec::new();
        for p in &shown {
            let mut u = Usage::default();
            for rep in reports.values() {
                if let Some(d) = rep.dirs.get(&p.repo) {
                    u.add(d);
                }
            }
            projects.push(StatsRow {
                name: p.name.clone(),
                usage: u,
            });
        }
        let mut configs = Vec::new();
        for dir in self.claude_dirs() {
            let rep = reports.get(&dir);
            let mut u = rep.map(|r| r.total.clone()).unwrap_or_default();
            if !self.filter.is_empty() {
                u = Usage::default();
                for p in &shown {
                    if let Some(d) = rep.and_then(|r| r.dirs.get(&p.repo)) {
                        u.add(d);
                    }
                }
            }
            configs.push(StatsRow {
                name: self.tilde(&dir),
                usage: u,
            });
        }
        let by_cost = |a: &StatsRow, b: &StatsRow| {
            b.usage
                .cost
                .partial_cmp(&a.usage.cost)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.name.cmp(&b.name))
        };
        projects.sort_by(by_cost);
        configs.sort_by(by_cost);
        (projects, configs, self.filter.is_empty())
    }

    /// Writes `path` with "~" for the user's home folder.
    pub(super) fn tilde(&self, path: &str) -> String {
        let home = &self.store.user_home;
        if home.is_empty() {
            return path.into();
        }
        if path == home {
            return "~".into();
        }
        match path.strip_prefix(&format!("{home}/")) {
            Some(rest) => format!("~/{rest}"),
            None => path.into(),
        }
    }

    /// The Stats view in `cells` columns: the projects, the Claude config folders, and the total.
    /// The names get `margin` cells more than the widest heading.
    pub(super) fn stats_view(&self, cells: usize, margin: usize) -> StatsView {
        if self.usage.is_none() {
            return StatsView::Note("Stats are not set up".into());
        }
        if !self.filter.is_empty() && self.project(&self.filter).is_none() {
            return StatsView::Note(clean(&format!(
                "{} is not in config.yml: it has no repo to read stats for",
                self.filter
            )));
        }
        if !self.stats.read {
            return StatsView::Note("Reading transcripts…".into());
        }
        let (projects, configs, total) = self.stats_table();
        let mut config_heading = "Claude configs".to_string();
        if !self.filter.is_empty() {
            config_heading.push_str(&format!(" · {}", self.filter));
        }
        // Rows are indented under the headings and the total.
        let mut want = projects
            .iter()
            .chain(&configs)
            .map(|r| width(&r.name))
            .max()
            .unwrap_or(0);
        for h in ["Projects", config_heading.as_str(), "Total"] {
            want = want.max((width(h) + margin).saturating_sub(MARKER_WIDTH));
        }
        let (columns, name_width) = stats_layout(cells, want);
        let mut sum = Usage::default();
        for r in &configs {
            sum.add(&r.usage);
        }
        let mut lines = vec![StatsLine::Heading("Projects".into())];
        lines.extend(projects.into_iter().map(StatsLine::Row));
        lines.push(StatsLine::Heading(config_heading));
        lines.extend(configs.into_iter().map(StatsLine::Row));
        if total {
            lines.push(StatsLine::Total(StatsRow {
                name: "Total".into(),
                usage: sum,
            }));
        }
        StatsView::Table(StatsTable {
            columns,
            name_width,
            lines,
        })
    }

    /// The lines of the Stats view in the plain look. A section heading carries the column labels.
    pub(crate) fn stats_lines(&self, cells: usize) -> Vec<Line<'static>> {
        let th = &self.theme;
        let StatsTable {
            columns,
            name_width,
            lines,
        } = match self.stats_view(cells, 0) {
            StatsView::Note(text) => return vec![Line::from(span(text, th.muted))],
            StatsView::Table(table) => table,
        };
        let heading = |name: &str| {
            let mut spans = vec![span(fit(&clean(name), MARKER_WIDTH + name_width), th.text)];
            for c in &columns {
                let text = format!("{}{}", " ".repeat(COL_GAP), fit_right(c.label, c.width));
                spans.push(span(text, th.muted));
            }
            Line::from(spans)
        };
        let row = |r: &StatsRow, indent: usize, name_style| {
            let name = fit(&clean(&r.name), MARKER_WIDTH + name_width - indent);
            let mut spans: Vec<Span<'static>> =
                vec![Span::raw(" ".repeat(indent)), span(name, name_style)];
            for c in &columns {
                let text = format!(
                    "{}{}",
                    " ".repeat(COL_GAP),
                    fit_right(&(c.value)(&r.usage), c.width)
                );
                spans.push(span(text, th.text));
            }
            Line::from(spans)
        };
        lines
            .iter()
            .map(|line| match line {
                StatsLine::Heading(name) => heading(name),
                StatsLine::Row(r) => row(r, MARKER_WIDTH, th.text),
                StatsLine::Total(r) => row(r, 0, th.title),
            })
            .collect()
    }

    /// The lines below the Stats table: what the numbers count, when they were read, and any read
    /// error or model without a price.
    pub(crate) fn stats_detail_lines(&self) -> Vec<Line<'static>> {
        let th = &self.theme;
        let status = if let Some(err) = &self.stats.err {
            span(
                clean(&format!("stats: {}", err.replace('\n', "; "))),
                th.danger,
            )
        } else if let (true, Some(at)) = (self.stats.read, &self.stats.at) {
            span(format!("Read at {}", at.strftime("%H:%M:%S")), th.muted)
        } else {
            span("", th.muted)
        };
        let mut unpriced = Usage::default();
        for rep in self.stats.reports.values() {
            unpriced.add(&Usage {
                unpriced: rep.total.unpriced.clone(),
                ..Usage::default()
            });
        }
        let missing = if unpriced.unpriced.is_empty() {
            span("", th.muted)
        } else {
            span(
                clean(&format!(
                    "No price for {}: a cost marked ≥ leaves out their tokens",
                    unpriced.unpriced.join(", ")
                )),
                th.danger,
            )
        };
        vec![
            Line::from(span(
                "Tokens and cost of the Claude Code sessions in each project's repo",
                th.title,
            )),
            Line::from(span(
                "Cost at Anthropic API list prices: a Claude subscription bills its own way",
                th.muted,
            )),
            Line::from(status),
            Line::from(missing),
        ]
    }
}
