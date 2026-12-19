//! Draws the cyber look on the cells of the screen.
//!
//! ```text
//! ▌1 TASKS▐  2   3   4   5   / all projects  ? keys
//! / project  ↑↓ select  n new
//! ┏━ ◐ IN PROGRESS 1 ━━━━━━━━━━━━━━━━━━━━━━━━━━━━ 進行中 ━┓
//! ┃                                                       ┃
//! ┃► MAE-2    ● working    ▰▰▱▱▱  Fix the login redirect  ┃
//! ┃                                                       ┃
//! ┣━ MAE-2 ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┫
//! ┃ Fix the login redirect                                ┃
//! ┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━ 電脳 ━┛
//! ```

use std::f64::consts::PI;
use std::ops::Range;

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;

use super::{Effect, Kind, Tone, progress};
use crate::store::{AgentState, Task};
use crate::tui::anim::{FPS, Target};
use crate::tui::model::{HEADER_ROWS, ListLine, Model, VIEWS, key_of};
use crate::tui::projects::project_key;
use crate::tui::stats::{StatsLine, StatsTable, StatsView, fit_right};
use crate::tui::text::{clean, fit, line_width, span, truncate, truncate_line, width};
use crate::tui::theme::{Palette, Role, Theme, mix};
use crate::tui::view::{
    ABOUT_GAP, ADD_PROJECT_HINT, ALL_PROJECTS, CHOICE_GAP, COL_GAP, Columns, DATE_SHORT,
    FILTER_GAP, HELP_HINT, HINT_GAP, Hints, ID_WIDTH, MARKER_WIDTH, TAB_GAP, columns, format_time,
    lists_issues, tab_label,
};

/// The width of the gauge of a checklist in a row.
const GAUGE_WIDTH: usize = 5;
/// The gauges leave the list before the titles get narrower than this.
const GAUGE_MIN_TITLE: usize = 18;
/// The width of the cost bars of the Stats view, which only a wide screen has room for.
const COST_BAR_WIDTH: usize = 14;
/// The cells of a heading of the Stats view besides its text: the line before it, and a blank on
/// each side.
const HEADING_MARGIN: usize = 3;
/// A screen narrower than this shows no Japanese headings.
const JAPANESE_WIDTH: usize = 48;

/// "Cyberbrain", the word of *Ghost in the Shell*.
const CYBERBRAIN: &str = " 電脳 ";

// What the noise is made of: single sounds of half-width katakana, which say nothing, and hex
// digits where there is no Japanese.
const KATAKANA: &[&str] = &[
    "ｱ", "ｲ", "ｳ", "ｴ", "ｵ", "ｶ", "ｷ", "ｸ", "ｹ", "ｺ", "ｻ", "ｼ", "ｽ", "ｾ", "ｿ", "ﾀ", "ﾁ", "ﾂ", "ﾃ",
    "ﾄ", "ﾅ", "ﾆ", "ﾇ", "ﾈ", "ﾉ", "ﾊ", "ﾋ", "ﾌ", "ﾍ", "ﾎ", "ﾏ", "ﾐ", "ﾑ", "ﾒ", "ﾓ", "ﾔ", "ﾕ", "ﾖ",
    "ﾗ", "ﾘ", "ﾙ", "ﾚ", "ﾛ", "ﾜ", "ﾝ",
];
const HEX: &[&str] = &[
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "A", "B", "C", "D", "E", "F",
];

/// The cells of the frame. The noise leaves them alone.
const FRAME: [&str; 8] = ["━", "┃", "┏", "┓", "┗", "┛", "┣", "┫"];

impl Tone {
    fn color(self, p: &Palette) -> Color {
        match self {
            Tone::Cool => p.cool,
            Tone::Gold => p.gold,
            Tone::Orange => p.orange,
            Tone::Moss => p.moss,
            Tone::Neon => p.neon,
        }
    }
}

impl Effect {
    /// The share of the effect that is over, from 0 to 1.
    fn progress(&self) -> f64 {
        self.frame as f64 / self.kind.frames() as f64
    }

    fn ms(&self) -> u64 {
        self.frame as u64 * 1000 / FPS
    }
}

/// A number from 0 up to 1 that looks random and is the same for the same arguments.
fn noise(a: usize, b: usize, c: usize) -> f64 {
    let mut h = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (c as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    for _ in 0..2 {
        h = (h ^ (h >> 32)).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    }
    (h >> 32) as f64 / (1u64 << 32) as f64
}

/// `over` at `share`, from 0 to 1, on top of `under`.
fn blend(over: Color, under: Color, share: f64) -> Color {
    mix(over, under, (share.clamp(0.0, 1.0) * 100.0).round() as u32)
}

/// Draws on the cells of `area`. What falls outside is left out.
struct Canvas<'a> {
    buf: &'a mut Buffer,
    area: Rect,
}

impl Canvas<'_> {
    fn cell(&mut self, x: usize, y: usize) -> Option<&mut Cell> {
        let x = self.area.x.checked_add(u16::try_from(x).ok()?)?;
        let y = self.area.y.checked_add(u16::try_from(y).ok()?)?;
        let at = Position { x, y };
        self.area.contains(at).then(|| self.buf.cell_mut(at))?
    }

    fn symbol(&mut self, x: usize, y: usize) -> String {
        self.cell(x, y)
            .map_or_else(String::new, |c| c.symbol().into())
    }

    /// Puts `symbol` in a cell. Half of a wide character cannot stay on screen: when the cell is
    /// the second half of one, the first half goes.
    fn put(&mut self, x: usize, y: usize, symbol: &str, style: Style) {
        if x > 0
            && let Some(before) = self.cell(x - 1, y)
            && width(before.symbol()) > 1
        {
            before.set_symbol(" ");
        }
        if let Some(cell) = self.cell(x, y) {
            cell.set_symbol(symbol).set_style(style);
        }
    }

    /// Writes `line` from column `x`, cut to `cells`, and returns the column after it. A cell keeps
    /// the background that `line` does not set.
    fn line(&mut self, x: usize, y: usize, line: Line<'static>, cells: usize) -> usize {
        let mut at = x;
        for s in truncate_line(line, cells).spans {
            for g in s.content.graphemes(true) {
                let w = width(g);
                if w > 0 {
                    self.put(at, y, g, s.style);
                }
                // The other half of a wide character is blank.
                for half in at + 1..at + w {
                    if let Some(cell) = self.cell(half, y) {
                        cell.set_symbol(" ").set_style(s.style);
                    }
                }
                at += w;
            }
        }
        at
    }

    fn text(&mut self, x: usize, y: usize, text: &str, style: Style) -> usize {
        self.line(x, y, Line::from(span(text, style)), usize::MAX)
    }

    /// Gives the cells of `from..to` on a line a background.
    fn fill(&mut self, from: usize, to: usize, y: usize, color: Color) {
        for x in from..to {
            if let Some(cell) = self.cell(x, y) {
                cell.set_bg(color);
            }
        }
    }

    fn clear(&mut self, from: usize, to: usize, y: usize) {
        for x in from..to {
            self.put(x, y, " ", Style::new());
            if let Some(cell) = self.cell(x, y) {
                cell.reset();
            }
        }
    }
}

impl Model {
    /// Draws the cyber look in `area` and returns where the cursor shows.
    pub(crate) fn draw_cyber(&self, area: Rect, buf: &mut Buffer) -> Option<(u16, u16)> {
        let (cells, rows) = self.size();
        let c = &mut Canvas { buf, area };
        c.line(0, 0, self.cyber_tabs(), cells);
        c.line(0, 1, self.cyber_hints(), cells);
        let mut top = HEADER_ROWS;
        if !self.err_text().is_empty() {
            self.draw_error(c, top, cells);
            top += 1;
        }
        let framed = self.framed();
        if self.help {
            self.draw_help(c, top, cells, rows);
            self.draw_flights_on(c, cells);
            return None;
        }

        let bottom = top + self.list_height();
        if framed {
            self.draw_sides(c, top, rows - 1, cells);
        }
        let blank = if VIEWS[self.view].stats {
            self.draw_stats(c, top, cells)
        } else {
            self.draw_groups(c, top, cells)
        };
        self.draw_rule(c, bottom, cells, '┣', '┫');
        self.draw_caption(c, bottom);
        let left = if framed { 2 } else { 0 };
        let mut cursor = None;
        let lines = if self.form.below() {
            let (lines, at) = self.form_lines(self.bottom_cells());
            cursor = at.map(|(x, y)| {
                let x = (left + x).min(cells.saturating_sub(1));
                (x as u16, (bottom + 1 + y) as u16)
            });
            lines
        } else {
            self.detail_lines()
        };
        for (i, line) in lines.into_iter().enumerate() {
            c.line(left, bottom + 1 + i, line, self.bottom_cells());
        }
        if framed {
            self.draw_foot(c, rows - 1, cells);
        }
        self.draw_light(c, if framed { rows - 1 } else { bottom }, cells);

        for e in &self.cyber.effects {
            match &e.kind {
                Kind::Decode => {
                    self.draw_decode(c, e, top..bottom, cells);
                    self.draw_decode(c, e, bottom + 1..rows, cells);
                }
                Kind::Burst { line, row } => draw_burst(c, e, *line, row, self.theme.dark),
                _ => {}
            }
        }
        // After the effects above, which would take its characters for text.
        if self.cyber.moving() {
            self.draw_rain(c, blank, bottom, cells);
        }
        self.draw_flights_on(c, cells);
        for e in &self.cyber.effects {
            if let Kind::Strip { words, about, tone } = &e.kind {
                self.draw_strip(c, e, (words, about, *tone), top..bottom);
            }
        }
        cursor
    }

    /// The text of the plain tabs row with the names in upper case, so each tab keeps its place.
    /// The active tab has bright edges.
    fn cyber_tabs(&self) -> Line<'static> {
        let th = &self.theme;
        let mut spans = Vec::new();
        for (i, (v, name)) in VIEWS.iter().zip(self.tab_names()).enumerate() {
            if i > 0 {
                spans.push(Span::raw(TAB_GAP));
            }
            let name = name.to_uppercase();
            if let Some(lit) = self.lit_style(&Target::Tab(i)) {
                spans.push(span(tab_label(v, &name), lit));
            } else if i == self.view {
                spans.extend(self.chip(&format!("{} {name}", v.key)));
            } else {
                let label = tab_label(v, &name);
                let (key, name) = label.split_at(1 + v.key.len());
                spans.extend([span(key, th.key), span(name, th.muted)]);
            }
        }
        spans.extend([Span::raw(FILTER_GAP), span("/ ", th.key)]);
        spans.push(if self.filter.is_empty() {
            span(ALL_PROJECTS, th.muted)
        } else {
            span(clean(&self.filter), th.accent)
        });
        let mut line = Line::from(spans);
        let (cells, _) = self.size();
        let used = line_width(&line);
        for hints in [&[ADD_PROJECT_HINT, HELP_HINT][..], &[HELP_HINT]] {
            let hints = self.key_spans(hints);
            let w: usize = hints.iter().map(|s| width(&s.content)).sum();
            if used + CHOICE_GAP.len() + w <= cells {
                line.push_span(Span::raw(" ".repeat(cells - used - w)));
                line.spans.extend(hints);
                break;
            }
        }
        line
    }

    /// `text` as a block of the tab color, with a cell on each side: the active tab, or the first
    /// button of a dialog. Those cells are bright edges in the cyber look.
    pub(in crate::tui) fn chip(&self, text: &str) -> [Span<'static>; 3] {
        let th = &self.theme;
        let edge = if th.dark {
            th.palette.neon
        } else {
            th.palette.badge_bg
        };
        let [left, right] = if self.cyber.on {
            ["▌", "▐"]
        } else {
            [" "; 2]
        };
        [
            span(left, th.tab.fg(edge)),
            span(text, th.tab),
            span(right, th.tab.fg(edge)),
        ]
    }

    /// The text of the plain hints row, with the keys in color. A question stands out.
    fn cyber_hints(&self) -> Line<'static> {
        let th = &self.theme;
        let Hints { about, keys } = self.hints();
        let mut spans = Vec::new();
        if !about.is_empty() {
            let style = if self.confirm.is_some() {
                th.waiting.add_modifier(Modifier::BOLD)
            } else {
                th.muted
            };
            spans.extend([span(about, style), span(ABOUT_GAP, th.muted)]);
        }
        spans.extend(self.key_spans(&keys));
        Line::from(spans)
    }

    /// `hints`, as "n new", side by side: each key in color, and what it does muted.
    pub(in crate::tui) fn key_spans(&self, hints: &[impl AsRef<str>]) -> Vec<Span<'static>> {
        let th = &self.theme;
        let mut spans = Vec::new();
        for (i, hint) in hints.iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(HINT_GAP));
            }
            let (key, does) = hint.as_ref().split_once(' ').unwrap_or((hint.as_ref(), ""));
            spans.extend([span(key, th.kbd), span(format!(" {does}"), th.muted)]);
        }
        spans
    }

    fn draw_error(&self, c: &mut Canvas, y: usize, cells: usize) {
        let th = &self.theme;
        let text = clean(&format!("▲ error: {}", self.err_text()));
        let style = th.danger.add_modifier(Modifier::BOLD);
        c.line(0, y, Line::from(span(text, style)), cells);
        let mut glitch = self.cyber.effects.iter();
        let Some(e) = glitch.find(|e| matches!(e.kind, Kind::Glitch)) else {
            return;
        };
        let step = (e.ms() / 40) as usize;
        for x in 0..cells {
            if noise(x, step, 3) < 0.35 * (1.0 - e.progress()) && width(&c.symbol(x, y)) == 1 {
                let color = if noise(x, step, 4) < 0.5 {
                    th.palette.cool
                } else {
                    th.palette.red
                };
                c.put(x, y, self.random(x, y, e), Style::new().fg(color));
            }
        }
    }

    /// A symbol of the noise for a cell, which changes as the effect runs.
    fn random(&self, x: usize, y: usize, e: &Effect) -> &'static str {
        pick(self.theme.dark, noise(x, y, (e.ms() / 60) as usize))
    }

    /// A line of the frame from edge to edge, with its corners when the screen has a frame.
    fn draw_rule(&self, c: &mut Canvas, y: usize, cells: usize, left: char, right: char) {
        let rule = if self.framed() {
            format!("{left}{}{right}", "━".repeat(cells - 2))
        } else {
            "━".repeat(cells)
        };
        c.text(0, y, &rule, self.theme.rule);
    }

    fn draw_sides(&self, c: &mut Canvas, from: usize, to: usize, cells: usize) {
        for y in from..to {
            c.text(0, y, "┃", self.theme.rule);
            c.text(cells - 1, y, "┃", self.theme.rule);
        }
    }

    /// The bottom of the frame.
    fn draw_foot(&self, c: &mut Canvas, y: usize, cells: usize) {
        self.draw_rule(c, y, cells, '┗', '┛');
        if self.theme.dark {
            let x = cells - 2 - width(CYBERBRAIN);
            c.text(
                x,
                y,
                CYBERBRAIN,
                self.theme.rule.fg(self.theme.palette.faint),
            );
        }
    }

    /// The column where the text of a heading starts in a line of the frame.
    fn heading_left(&self) -> usize {
        1 + self.list_left()
    }

    /// Names what the lines below the list show: the form there, or the selected project or task.
    fn draw_caption(&self, c: &mut Canvas, y: usize) {
        let text = if self.form.below() {
            self.hints().about.to_uppercase()
        } else if VIEWS[self.view].stats {
            return;
        } else if let Some(p) = self.selected_project() {
            clean(&p.prefix)
        } else {
            match self.selected_task() {
                Some(t) => clean(&t.id),
                None => return,
            }
        };
        c.text(
            self.heading_left(),
            y,
            &format!(" {text} "),
            self.theme.heading,
        );
    }

    fn draw_help(&self, c: &mut Canvas, top: usize, cells: usize, rows: usize) {
        self.draw_rule(
            c,
            top,
            cells,
            if self.help_framed() { '┏' } else { '━' },
            if self.help_framed() { '┓' } else { '━' },
        );
        c.text(self.heading_left(), top, " KEYS ", self.theme.heading);
        let mut left = 0;
        if self.help_framed() {
            self.draw_sides(c, top + 1, rows - 1, cells);
            self.draw_foot(c, rows - 1, cells);
            self.draw_light(c, rows - 1, cells);
            left = 2;
        }
        let lines = self
            .theme
            .help_lines(self.help_cells(), &self.plugins)
            .into_iter();
        let shown = lines.skip(self.help_top).take(self.help_rows());
        for (i, line) in shown.enumerate() {
            c.line(left, top + 1 + i, line, self.help_cells());
        }
    }

    /// Draws a heading of the list in a line of the frame. The first line on screen closes the
    /// frame at the top.
    fn draw_heading(
        &self,
        c: &mut Canvas,
        y: usize,
        top: usize,
        cells: usize,
        text: Line<'static>,
    ) {
        let (left, right) = if y == top {
            ('┏', '┓')
        } else {
            ('┣', '┫')
        };
        self.draw_rule(c, y, cells, left, right);
        let x = self.heading_left();
        c.line(x, y, text, cells.saturating_sub(2 * x));
    }

    /// Draws the visible lines of the list from line `top` and returns the line after them.
    fn draw_groups(&self, c: &mut Canvas, top: usize, cells: usize) -> usize {
        let th = &self.theme;
        let note = |text: &str| Line::from(span(format!(" {text} "), th.muted));
        if !self.loaded {
            self.draw_heading(c, top, top, cells, note("LOADING…"));
            return top + 1;
        }
        let list = self.list();
        if list.is_empty() {
            let empty = self.empty_note().to_uppercase();
            self.draw_heading(c, top, top, cells, note(&empty));
            return top + 1;
        }
        let agents = self.lists_agents(&list);
        let gauges = list
            .iter()
            .any(|l| matches!(l, ListLine::Task(t) if progress(t).is_some()));
        let (cols, gauges) = cyber_columns(self.list_cells(), agents, lists_issues(&list), gauges);
        let projects = self.project_cols(self.list_cells());

        let mut y = top;
        for line in list.iter().skip(self.offset).take(self.list_height()) {
            match line {
                ListLine::Heading(look, count) => {
                    let glyph = if look.role == Role::Done {
                        th.done
                    } else {
                        th.key
                    };
                    let heading = Line::from(vec![
                        span(format!(" {} ", look.glyph), glyph),
                        span(clean(&look.heading).to_uppercase(), th.heading),
                        span(format!(" {count} "), th.text.fg(th.palette.ink2)),
                    ]);
                    let used = self.heading_left() + line_width(&heading);
                    self.draw_heading(c, y, top, cells, heading);
                    let name = format!(" {} ", look.japanese);
                    let x = cells.saturating_sub(self.heading_left() + width(&name));
                    if th.dark && cells >= JAPANESE_WIDTH && width(&name) > 2 && x > used {
                        c.text(x, y, &name, th.rule.fg(th.palette.faint));
                    }
                }
                ListLine::Blank => {}
                ListLine::Task(t) => self.draw_row(c, y, t, cols, gauges),
                ListLine::Project(p) => {
                    let left = self.list_left();
                    if self.selected == project_key(&p.name) {
                        c.fill(left, self.size().0 - left, y, th.surface);
                    }
                    c.line(left, y, self.project_row(p, projects), self.list_cells());
                }
            }
            y += 1;
        }
        y
    }

    /// Draws the row of task `t`: the cells of the plain row, and the gauge of its checklist.
    fn draw_row(&self, c: &mut Canvas, y: usize, t: &Task, cols: Columns, gauges: bool) {
        let th = &self.theme;
        let p = &th.palette;
        let key = key_of(t);
        let selected = key == self.selected;
        let left = self.list_left();
        let light = self.row_light(&key, selected);
        if let Some(bg) = light.or(selected.then_some(th.surface)) {
            c.fill(left, self.size().0 - left, y, bg);
        }
        let second = if selected || light.is_some() {
            th.muted.fg(p.ink2)
        } else {
            th.muted
        };

        let mut x = left;
        if selected {
            c.text(x, y, th.marker, th.mark);
        }
        x += MARKER_WIDTH;
        c.text(x, y, &fit(&clean(&t.id), ID_WIDTH), th.key);
        x += ID_WIDTH + 1;
        if cols.issue > 0 {
            c.text(x, y, self.issue_icon(t), second);
            x += cols.issue;
        }
        if cols.agent > 0 {
            let agent = self.agent_shown(&key);
            if !agent.glyph.is_empty() {
                c.text(x, y, agent.glyph, self.agent_glyph(agent.role));
                let word = if agent.role == Role::Waiting {
                    th.waiting
                } else {
                    th.text
                };
                c.text(x + 2, y, &fit(&clean(&agent.word), cols.agent - 2), word);
                if agent.role == Role::Working {
                    self.draw_shimmer(c, x + 2, y, width(&agent.word));
                }
            }
            x += cols.agent + COL_GAP;
        }
        if gauges {
            if let Some((done, all)) = progress(t) {
                let gauge = th.gauge(done, all, GAUGE_WIDTH);
                c.line(x, y, Line::from(gauge.to_vec()), GAUGE_WIDTH);
            }
            x += GAUGE_WIDTH + COL_GAP;
        }
        let title = if selected { th.title } else { th.text };
        c.text(x, y, &fit(&clean(&t.title), cols.title), title);
        x += cols.title;
        if cols.project > 0 {
            x += COL_GAP;
            c.text(x, y, &fit(&clean(&t.project), cols.project), second);
            x += cols.project;
        }
        if cols.date > 0 {
            let date = if VIEWS[self.view].kept {
                &t.done
            } else {
                &t.created
            };
            x += COL_GAP;
            c.text(x, y, &format_time(date.as_ref(), DATE_SHORT), second);
        }
    }

    /// The background of task `key`'s row while an event lights it up.
    fn row_light(&self, key: &super::TaskKey, selected: bool) -> Option<Color> {
        let p = &self.theme.palette;
        let flash = self.cyber.effects.iter().find_map(|e| match &e.kind {
            Kind::Flash { key: k, tone } if k == key => Some((*tone, e.progress())),
            _ => None,
        });
        let at = Target::Row(key.clone());
        let landed = self.lights.iter().find(|l| l.at == at);
        let landed = landed.map(|l| (Tone::Neon, 1.0 - l.left as f64 / at.motion().lit as f64));
        let (tone, over) = landed.or(flash)?;
        let base = if selected { self.theme.surface } else { p.page };
        // It fades in two beats.
        let beat = 0.75 + 0.25 * (over * PI * 4.0).cos();
        Some(blend(tone.color(p), base, 0.45 * (1.0 - over) * beat))
    }

    /// The glyph of a working agent breathes, and that of a waiting one blinks.
    fn agent_glyph(&self, role: Role) -> Style {
        let th = &self.theme;
        let p = &th.palette;
        let style = th.style(role);
        let t = self.cyber.clock;
        match role {
            _ if !self.cyber.moving() => style,
            Role::Working => {
                let wave = (t as f64 / 420.0).cos() / 2.0 + 0.5;
                style.fg(blend(p.gold, p.page, 0.55 + 0.45 * wave))
            }
            Role::Waiting if t / 600 % 2 == 1 => style.fg(blend(p.orange, p.page, 0.45)),
            _ => style,
        }
    }

    /// Lights the letters of a working agent's state one after the other.
    fn draw_shimmer(&self, c: &mut Canvas, x: usize, y: usize, letters: usize) {
        let i = (self.cyber.clock / 100 % 26) as usize;
        if self.cyber.moving()
            && i < letters
            && let Some(cell) = c.cell(x + i, y)
        {
            cell.set_fg(self.theme.palette.gold);
        }
    }

    /// Draws the visible lines of the Stats view from line `top` and returns the line after them.
    fn draw_stats(&self, c: &mut Canvas, top: usize, cells: usize) -> usize {
        let th = &self.theme;
        let table = match self.stats_view(self.list_cells(), HEADING_MARGIN) {
            StatsView::Note(text) => {
                let text = Line::from(span(format!(" {text} "), th.muted));
                self.draw_heading(c, top, top, cells, text);
                return top + 1;
            }
            StatsView::Table(table) => table,
        };
        let StatsTable {
            columns,
            name_width,
            lines,
        } = &table;
        let left = self.list_left();
        let names = left + MARKER_WIDTH + name_width;
        let used = names + columns.iter().map(|c| COL_GAP + c.width).sum::<usize>();
        let bars = used + COL_GAP + COST_BAR_WIDTH <= left + self.list_cells();
        let costs = lines.iter().filter_map(|l| match l {
            StatsLine::Total(r) | StatsLine::Row(r) => Some(r.usage.cost),
            StatsLine::Heading(_) => None,
        });
        let highest = costs.fold(0.0, f64::max);

        let mut y = top;
        for line in lines.iter().skip(self.offset).take(self.list_height()) {
            let (row, name_style) = match line {
                StatsLine::Heading(name) => {
                    let text = format!(" {} ", clean(name).to_uppercase());
                    let text = truncate(&text, name_width + 1);
                    let text = Line::from(span(text, th.heading));
                    self.draw_heading(c, y, top, cells, text);
                    let mut x = names;
                    for col in columns {
                        x += COL_GAP + col.width;
                        let label = format!(" {} ", col.label);
                        c.text(x + 1 - width(&label), y, &label, th.muted);
                    }
                    y += 1;
                    continue;
                }
                StatsLine::Row(r) => (r, th.text),
                StatsLine::Total(r) => (r, th.title),
            };
            let name = fit(&clean(&row.name), *name_width);
            c.text(left + MARKER_WIDTH, y, &name, name_style);
            let mut x = names;
            for col in columns {
                x += COL_GAP;
                let style = if col.label == "Cost" {
                    th.working
                } else {
                    th.text
                };
                let value = fit_right(&(col.value)(&row.usage), col.width);
                c.text(x, y, &value, style);
                x += col.width;
            }
            if bars && highest > 0.0 {
                let share = row.usage.cost / highest;
                let mut full = (share * COST_BAR_WIDTH as f64).round() as usize;
                if row.usage.cost > 0.0 {
                    full = full.max(1);
                }
                let bar = Line::from(vec![
                    span("▰".repeat(full), th.key),
                    span(
                        "▱".repeat(COST_BAR_WIDTH.saturating_sub(full)),
                        th.rule.fg(th.palette.faint),
                    ),
                ]);
                c.line(x + COL_GAP, y, bar, COST_BAR_WIDTH);
            }
            y += 1;
        }
        y
    }

    /// Drops faint characters through the blank cells below the list: more of them while more
    /// agents work.
    fn draw_rain(&self, c: &mut Canvas, from: usize, to: usize, cells: usize) {
        const TAIL: usize = 4;
        let p = &self.theme.palette;
        let height = to.saturating_sub(from);
        if height < 2 {
            return;
        }
        let working = self.agents.iter().filter(|(k, a)| {
            a.state == AgentState::Working
                && self.task(k).is_some()
                && self.stopped(k).is_none()
                && !self.asleep(k)
        });
        let share = 0.08 + 0.048 * working.count().min(4) as f64;
        let left = self.list_left();
        let cycle = height + TAIL + 14;
        for x in left + 1..cells.saturating_sub(left + 1) {
            let pace = 260.0 * (0.8 + 0.7 * noise(x, 7, 0));
            let tick =
                (self.cyber.clock as f64 / pace) as usize + (noise(x, 3, 0) * 500.0) as usize;
            let (run, at) = (tick / cycle, tick % cycle);
            if noise(x, run, 1) > share {
                continue;
            }
            for k in 0..TAIL.min(at + 1) {
                let y = from + at - k;
                if y < to && c.symbol(x, y) == " " {
                    let fade = 0.34 * (1.0 - k as f64 / TAIL as f64);
                    let color = blend(p.green, p.page, fade);
                    let symbol = pick(self.theme.dark, noise(x, y, run));
                    c.put(x, y, symbol, Style::new().fg(color));
                }
            }
        }
    }

    /// Runs a light along line `y` of the frame now and then.
    fn draw_light(&self, c: &mut Canvas, y: usize, cells: usize) {
        const REACH: isize = 4;
        let th = &self.theme;
        let Some(at) = self.cyber.light() else { return };
        let head = (at * (cells as f64 + 10.0)) as isize - 5;
        for i in -REACH..=REACH {
            let Ok(x) = usize::try_from(head + i) else {
                continue;
            };
            let color = if th.dark {
                th.palette.neon
            } else {
                th.palette.cool
            };
            if let Some(cell) = c.cell(x, y)
                && FRAME.contains(&cell.symbol())
            {
                let share = 1.0 - i.abs() as f64 / (REACH + 1) as f64;
                let under = th.rule.fg.unwrap_or(color);
                cell.set_fg(blend(color, under, share));
            }
        }
    }

    /// Turns the noise on `lines` into their text, from left to right.
    fn draw_decode(&self, c: &mut Canvas, e: &Effect, lines: Range<usize>, cells: usize) {
        let left = self.list_left();
        for y in lines {
            for x in left..cells - left {
                let symbol = c.symbol(x, y);
                let order = noise(x, y, 5) * 0.75 + x as f64 / cells as f64 * 0.25;
                if order > e.progress()
                    && symbol != " "
                    && width(&symbol) == 1
                    && !FRAME.contains(&symbol.as_str())
                {
                    let style = Style::new().fg(self.theme.palette.faint);
                    c.put(x, y, self.random(x, y, e), style);
                }
            }
        }
    }

    /// Draws the badges in flight, each with a trail.
    fn draw_flights_on(&self, c: &mut Canvas, cells: usize) {
        let p = &self.theme.palette;
        let trail = if self.theme.dark { p.neon } else { p.badge_bg };
        for f in &self.flights {
            let badge = f.badge();
            let Some((x, y)) = self.flight_at(f, f.frame, cells) else {
                continue;
            };
            // The farthest from the badge first, so the nearer ones cover it.
            for (i, shade) in ["░", "▒", "▓"].into_iter().enumerate() {
                let behind = 3 - i;
                let Some(frame) = f.frame.checked_sub(2 * behind) else {
                    continue;
                };
                if let Some((x, y)) = self.flight_at(f, frame, cells) {
                    let w = width(&badge).saturating_sub(1 + 2 * behind).max(2);
                    let color = blend(trail, p.page, 0.5 - 0.13 * (behind - 1) as f64);
                    c.text(x, y, &shade.repeat(w), Style::new().fg(color));
                }
            }
            c.text(x, y, &badge, self.theme.flight);
        }
    }

    /// Opens the words of an event across the list, and closes them. They lie in the middle between
    /// the first line of `list`, its top heading, and the rule below it. They take three lines, or
    /// one on a small screen.
    fn draw_strip(
        &self,
        c: &mut Canvas,
        e: &Effect,
        (words, about, tone): (&str, &str, Tone),
        list: Range<usize>,
    ) {
        const OPEN: f64 = 110.0;
        let th = &self.theme;
        let p = &th.palette;
        let (cells, _) = self.size();
        let left = self.list_left();
        let room = cells - 2 * left;
        let big = list.len() >= 5 && room >= width(words) + width(about) + 8;
        let height = if big { 3 } else { 1 };
        let free = list.len().saturating_sub(height);
        // The heading takes one line of the list, so an odd rest goes below the words.
        let top = list.start + free.div_ceil(2);

        let (ms, all) = (e.ms() as f64, (e.kind.frames() as u64 * 1000 / FPS) as f64);
        let open = (ms / OPEN).min((all - ms) / OPEN).clamp(0.0, 1.0);
        let w = ((room as f64 * open).round() as usize).max(2).min(room);
        let x = left + (room - w) / 2;
        let color = tone.color(p);
        let bg = blend(color, p.page, if th.dark { 0.2 } else { 0.25 });
        for y in top..top + height {
            c.clear(x, x + w, y);
            c.fill(x, x + w, y, bg);
        }
        if big {
            c.text(x, top, &"▀".repeat(w), Style::new().fg(color));
            c.text(x, top + 2, &"▄".repeat(w), Style::new().fg(color));
        }
        if open < 1.0 {
            return;
        }

        // The words come out of the noise from left to right.
        let y = top + height / 2;
        let typed = ((ms - OPEN) / 14.0) as usize;
        let shown: String = words
            .chars()
            .enumerate()
            .map(|(i, ch)| match ch {
                ' ' => " ".into(),
                ch if i < typed => ch.to_string(),
                _ => self.random(i, y, e).to_string(),
            })
            .collect();
        let bold = th.title;
        let color = if th.dark { bold.fg(color) } else { bold };
        let gap = if big { "   " } else { " " };
        let line = Line::from(vec![
            span(shown, color),
            span(format!("{gap}{about}"), bold),
        ]);
        let x = left + room.saturating_sub(line_width(&line)) / 2;
        c.line(x, y, line, room);
    }

    /// Draws what is left of the old screen below the line that the new look has reached.
    pub(crate) fn draw_sweep(&self, area: Rect, buf: &mut Buffer) {
        let th = &self.theme;
        let p = &th.palette;
        let mut sweeps = self.cyber.effects.iter();
        let Some((e, old)) = sweeps.find_map(|e| match &e.kind {
            Kind::Sweep { old } => Some((e, old)),
            _ => None,
        }) else {
            return;
        };
        let (cells, rows) = self.size();
        let at = (e.progress() * (rows + 2) as f64) as usize;
        let c = &mut Canvas { buf, area };
        for y in 0..rows {
            for x in 0..cells {
                if y > at {
                    let before = old.cell((x as u16, y as u16)).cloned();
                    if let (Some(cell), Some(before)) = (c.cell(x, y), before) {
                        *cell = before;
                    }
                } else if y + 3 > at && noise(x, y, 1) < 0.5 {
                    let symbol = c.symbol(x, y);
                    if symbol != " " && width(&symbol) == 1 {
                        c.put(x, y, self.random(x, y, e), Style::new().fg(p.neon));
                    }
                }
            }
            if y == at {
                c.clear(0, cells, y);
                c.fill(0, cells, y, p.badge_bg);
            }
        }
    }
}

/// A symbol of the noise: `at` is from 0 up to 1.
fn pick(dark: bool, at: f64) -> &'static str {
    let set = if dark { KATAKANA } else { HEX };
    set[((at * set.len() as f64) as usize).min(set.len() - 1)]
}

/// The columns of a row of `cells`, and whether the gauges have one. The gauges are the first to
/// go on a narrow screen: they leave before they take the project or the date, or most of the title.
fn cyber_columns(cells: usize, agents: bool, issues: bool, gauges: bool) -> (Columns, bool) {
    let all = columns(cells, agents, issues);
    if gauges {
        let less = columns(cells.saturating_sub(GAUGE_WIDTH + COL_GAP), agents, issues);
        let same = (less.agent, less.project, less.date) == (all.agent, all.project, all.date);
        if same && less.title >= GAUGE_MIN_TITLE {
            return (less, true);
        }
    }
    (all, false)
}

/// Breaks up the row that a done task left. What the list shows there now comes through.
fn draw_burst(c: &mut Canvas, e: &Effect, y: usize, row: &Buffer, dark: bool) {
    let p = Theme::cyber(dark).palette;
    let over = e.progress() * 1.2;
    for (x, old) in row.content().iter().enumerate() {
        let order = noise(x, y, 9);
        let frame = FRAME.contains(&old.symbol());
        if frame || width(old.symbol()) > 1 || order < over - 0.35 {
            continue;
        }
        if order >= over {
            c.put(x, y, old.symbol(), old.style());
        } else if old.symbol() != " " {
            let symbol = pick(dark, noise(x, y, (e.ms() / 60) as usize));
            c.put(x, y, symbol, Style::new().fg(p.neon));
        }
    }
}
