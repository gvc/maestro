//! The new-task dialog, in the style of the one of the web page: a box in the middle of the screen,
//! over the dimmed page, with a label above each field and the buttons at the bottom.
//!
//! ```text
//! ╭──────────────────────────────────────────────────────────╮
//! │  New todo task                                tab field  │
//! │                                                          │
//! │  Title                                                   │
//! │  ▌Fix the login redirect                              ▐  │
//! │                                                          │
//! │  Description                                             │
//! │   optional                                               │
//! │                                                          │
//! │  Project                                                 │
//! │   MAE maestro                                            │
//! │                                                          │
//! │  Agent                                                   │
//! │   Claude Code · the project's                            │
//! │                                                          │
//! │   Create enter   Launch ctrl+enter   Cancel esc          │
//! ╰──────────────────────────────────────────────────────────╯
//! ```

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use super::form::{MAX_FIELD_ROWS, TASK_DESCRIPTION, TASK_TITLE, WRAP_WIDTH, field_width};
use super::input::{graphemes, wrap};
use super::model::Model;
use super::text::{clean, line_width, span, truncate_line, width};
use super::theme::{Theme, mix, status_look};
use super::view::{HINT_GAP, fit_hints};

/// The lines of the title and the description together: one for the title, and as many for the
/// description as a field below the list has at most. A longer title takes lines from the
/// description, and so does an error, so the dialog holds still while the user types.
const TEXT_ROWS: usize = 1 + MAX_FIELD_ROWS;
/// The other lines: the frame, the name of the dialog, the labels, the project, the agent and the
/// buttons.
const FIXED_ROWS: usize = 10;
/// The blank lines between the parts.
const GAPS: usize = 5;
/// A screen with fewer rows has no blank lines in the dialog: the text gets them. With this many,
/// a line of the page shows above and below it.
const ROOMY_HEIGHT: usize = FIXED_ROWS + GAPS + TEXT_ROWS + 2;

/// The columns of the page that show on each side, on a screen of at least [`ROOMY_WIDTH`].
const MARGIN: usize = 2;
const ROOMY_WIDTH: usize = 48;
/// The blank columns between the frame and what is in it.
const PAD: usize = 2;
/// The frame and the blanks, on both sides.
const SIDES: usize = 2 * (1 + PAD);
/// The edge on each side of a field.
const EDGES: usize = 2;
/// The widest dialog. The lines of its fields have one more cell, for the cursor.
const MAX_WIDTH: usize = WRAP_WIDTH + 1 + EDGES + SIDES;

/// An error has at most this many lines.
const MAX_ERROR_ROWS: usize = 3;

/// Where the dialog is on the screen, and how its lines are shared out.
pub(super) struct Dialog {
    /// The box, with its frame.
    pub area: Rect,
    /// Whether it has blank lines between its parts.
    gaps: bool,
    /// The lines of the text of each field.
    pub rows: [usize; 4],
    /// The lines of the error. None when the screen has no room for them: the error then takes the
    /// place of the buttons.
    error: Vec<String>,
}

impl Dialog {
    /// The width of what is in the frame.
    fn inner(&self) -> usize {
        usize::from(self.area.width).saturating_sub(SIDES)
    }

    /// The width of the value of a field, with the cell for the cursor.
    pub fn value_cells(&self) -> usize {
        self.inner().saturating_sub(EDGES)
    }

    /// The column and the line of the screen where the title field starts: below the frame, the
    /// name of the dialog and the label.
    pub fn title_at(&self) -> (usize, usize) {
        let (x, y) = (usize::from(self.area.x), usize::from(self.area.y));
        (x + 1 + PAD, y + 3 + usize::from(self.gaps))
    }
}

impl Model {
    /// The new-task dialog, when it is open.
    pub(super) fn dialog(&self) -> Option<Dialog> {
        if !self.form.kind.dialog() {
            return None;
        }
        let (cells, height) = self.size();
        let margin = if cells < ROOMY_WIDTH { 0 } else { MARGIN };
        let gaps = height >= ROOMY_HEIGHT;
        let fixed = FIXED_ROWS + if gaps { GAPS } else { 0 };
        let mut text = height.saturating_sub(fixed).clamp(2, TEXT_ROWS);
        let (w, h) = ((cells - 2 * margin).min(MAX_WIDTH), fixed + text);
        let (x, y) = ((cells - w) / 2, height.saturating_sub(h) / 2);
        let mut dialog = Dialog {
            area: Rect::new(x as u16, y as u16, w as u16, h as u16),
            gaps,
            rows: [1; 4],
            error: Vec::new(),
        };

        if let Some(err) = &self.action_err {
            let gap = usize::from(gaps);
            let most = MAX_ERROR_ROWS.min(text.saturating_sub(2 + gap));
            dialog.error = error_lines(err, dialog.inner(), most);
            if !dialog.error.is_empty() {
                text -= dialog.error.len() + gap;
            }
        }

        let wrapped = |i: usize| {
            let value = &self.form.inputs[i].value;
            let cells = field_width(&self.form.kind.fields()[i], dialog.value_cells());
            let lines = wrap(value, &graphemes(value), cells).len();
            lines.min(MAX_FIELD_ROWS)
        };
        // The title gives up lines only to a description that the user writes.
        let description = if self.form.focus == TASK_DESCRIPTION {
            wrapped(TASK_DESCRIPTION)
        } else {
            1
        };
        let title = wrapped(TASK_TITLE).min(text.saturating_sub(description).max(1));
        dialog.rows[TASK_TITLE] = title;
        dialog.rows[TASK_DESCRIPTION] = text - title;
        Some(dialog)
    }

    /// Dims the page and draws `dialog` over it. Returns where the cursor shows.
    pub(super) fn draw_dialog(
        &self,
        dialog: &Dialog,
        area: Rect,
        buf: &mut Buffer,
    ) -> Option<(u16, u16)> {
        for at in area.positions() {
            self.theme.dim(&mut buf[at]);
        }
        let (lines, (x, y)) = self.dialog_lines(dialog);
        let (left, top) = (area.x + dialog.area.x, area.y + dialog.area.y);
        // The terminal can have a new size that the model does not know yet, so `area` can be
        // smaller than the screen of the dialog.
        let shown = Rect {
            x: left,
            y: top,
            ..dialog.area
        }
        .intersection(area);
        for at in shown.positions() {
            buf[at].reset();
        }
        for (y, line) in (top..area.bottom()).zip(lines) {
            // Half of a wide character cannot stay on screen.
            if let Some(before) = left.checked_sub(1).and_then(|x| buf.cell_mut((x, y)))
                && width(before.symbol()) > 1
            {
                before.set_symbol(" ");
            }
            buf.set_line(left, y, &line, shown.width);
        }
        let at = Position::new(left + x as u16, top + y as u16);
        area.contains(at).then_some((at.x, at.y))
    }

    /// The lines of `dialog`, and the column and line of the cursor in them.
    fn dialog_lines(&self, dialog: &Dialog) -> (Vec<Line<'static>>, (usize, usize)) {
        let th = &self.theme;
        let form = &self.form;
        let inner = dialog.inner();
        let mut body = vec![self.dialog_title(inner)];
        let mut cursor = (0, 0);
        let gap = |body: &mut Vec<Line<'static>>| {
            if dialog.gaps {
                body.push(Line::default());
            }
        };
        for (i, field) in form.kind.fields().iter().enumerate() {
            let focused = i == form.focus;
            gap(&mut body);
            let label = if focused { th.field } else { th.muted };
            body.push(Line::from(span(field.label, label)));

            let cells = dialog.value_cells();
            let (mut lines, x, y) = if field.picker {
                let (value, x) = self.picker_value(i, focused, cells);
                (vec![Line::from(value)], x, 0)
            } else if field.agent {
                (vec![Line::from(self.agent_value(focused, cells))], 0, 0)
            } else {
                let input = &form.inputs[i];
                let (shown, x, y, _) = input.boxed(field_width(field, cells), dialog.rows[i]);
                let text = |s| Line::from(span(s, th.text));
                (shown.into_iter().map(text).collect(), x, y)
            };
            if !field.picker && !field.agent && form.inputs[i].value.is_empty() {
                lines = vec![Line::from(span(self.placeholder(i), th.muted))];
            }
            lines.resize(dialog.rows[i], Line::default());
            if focused {
                // After the frame and the blanks on the left, and the edge of the field.
                cursor = (1 + PAD + 1 + x, 1 + body.len() + y);
            }
            body.extend(lines.into_iter().map(|l| th.input_line(l, cells, focused)));
        }
        if !dialog.error.is_empty() {
            gap(&mut body);
            let line = |text: &String| Line::from(span(text.clone(), th.danger));
            body.extend(dialog.error.iter().map(line));
        }
        gap(&mut body);
        body.push(match &self.action_err {
            Some(err) if dialog.error.is_empty() => Line::from(span(clean(err), th.danger)),
            _ => self.dialog_buttons(inner),
        });

        let [corners, sides] = if self.cyber.on {
            [["┏", "━", "┓"], ["┗", "━", "┛"]]
        } else {
            [["╭", "─", "╮"], ["╰", "─", "╯"]]
        };
        let side = if self.cyber.on { "┃" } else { "│" };
        let edge = |[left, line, right]: [&str; 3]| {
            let line = line.repeat(usize::from(dialog.area.width).saturating_sub(2));
            Line::from(span(format!("{left}{line}{right}"), th.rule))
        };
        let mut lines = vec![edge(corners)];
        for (i, line) in body.into_iter().enumerate() {
            // The name of the dialog has a band of color from side to side.
            let band = if i == 0 { th.dialog.bg } else { None };
            let line = fill(line, inner, band);
            let pad = span(" ".repeat(PAD), background(band));
            let mut spans = vec![span(side, th.rule), pad.clone()];
            spans.extend(line.spans);
            spans.extend([pad, span(side, th.rule)]);
            lines.push(Line::from(spans));
        }
        lines.push(edge(sides));
        (lines, cursor)
    }

    /// The name of the dialog, and at the right end the keys of the focused field. The buttons
    /// have the other keys.
    fn dialog_title(&self, cells: usize) -> Line<'static> {
        let th = &self.theme;
        let status = self.form.status.as_ref().map(|s| status_look(s).word);
        let mut name = format!("New {} task", status.unwrap_or_default());
        if self.cyber.on {
            name = name.to_uppercase();
        }
        let free = cells.saturating_sub(width(&name));
        let keys = self.field_keys().into_iter().map(String::from).collect();
        let keys = fit_hints(keys, free.saturating_sub(width(HINT_GAP)));
        let used = width(&keys.join(HINT_GAP));
        let mut line = Line::from(span(name, th.dialog));
        if used + width(HINT_GAP) <= free {
            line.push_span(Span::raw(" ".repeat(free - used)));
            line.spans.extend(self.key_spans(&keys));
        }
        line
    }

    /// The buttons, each with its key. A narrow dialog has shorter names, then fewer buttons.
    fn dialog_buttons(&self, cells: usize) -> Line<'static> {
        const CREATE: (&str, &str) = ("Create", "enter");
        const CANCEL: (&str, &str) = ("Cancel", "esc");
        const FULL: [(&str, &str); 3] = [CREATE, ("Create and launch", "ctrl+enter"), CANCEL];
        const SHORT: [(&str, &str); 3] = [CREATE, ("Launch", "ctrl+enter"), CANCEL];
        let th = &self.theme;
        if self.form.busy {
            // No key works until the write ends.
            return Line::from(span(" Saving… ", th.muted.bg(th.input)));
        }
        let draw = |buttons: &[(&str, &str)]| {
            let mut spans = Vec::new();
            for (i, (name, key)) in buttons.iter().enumerate() {
                if i == 0 {
                    spans.extend(self.chip(&format!("{name} {key}")));
                    continue;
                }
                spans.extend([
                    Span::raw(" "),
                    span(format!(" {name} "), th.text.bg(th.input)),
                    span(format!("{key} "), th.kbd.bg(th.input)),
                ]);
            }
            Line::from(spans)
        };
        [&FULL[..], &SHORT, &SHORT[..2]]
            .into_iter()
            .map(draw)
            .find(|line| line_width(line) <= cells)
            .unwrap_or_else(|| draw(&SHORT[..1]))
    }
}

impl Theme {
    /// Makes a cell of the page look as it does under a dark veil. A terminal cell has no alpha, so
    /// a cell with the terminal's own background gets a darker Midori page.
    pub(super) fn dim(&self, cell: &mut ratatui::buffer::Cell) {
        let p = &self.palette;
        let under = |color, own| if color == Color::Reset { own } else { color };
        let (fg, bg) = (under(cell.fg, p.ink), under(cell.bg, p.page));
        cell.set_fg(self.dimmed(fg)).set_bg(self.dimmed(bg));
    }

    /// `color` under the veil of the dialog.
    pub(super) fn dimmed(&self, color: Color) -> Color {
        mix(Color::Rgb(0, 0, 0), color, self.veil)
    }

    /// One line of a field: its text on the background of the field, with bright edges when it has
    /// the focus.
    fn input_line(&self, line: Line<'static>, cells: usize, focused: bool) -> Line<'static> {
        let [left, right] = if focused { ["▌", "▐"] } else { [" ", " "] };
        let edge = self.focus.bg(self.input);
        let mut spans = vec![span(left, edge)];
        spans.extend(fill(line, cells, Some(self.input)).spans);
        spans.push(span(right, edge));
        Line::from(spans)
    }
}

/// `err` in at most `most` lines of `cells`. The last one ends with an ellipsis when it is longer.
fn error_lines(err: &str, cells: usize, most: usize) -> Vec<String> {
    let err = clean(err);
    let gs = graphemes(&err);
    let lines = wrap(&err, &gs, cells.max(1));
    let cut = lines.len() > most;
    let mut shown = Vec::new();
    for (i, l) in lines.iter().take(most).enumerate() {
        let last = cut && i + 1 == most;
        let end = if last { gs.len() } else { l.end };
        let text: String = gs[l.start..end]
            .iter()
            .map(|g| &err[g.start..g.end])
            .collect();
        shown.push(super::text::truncate(text.trim_end(), cells));
    }
    shown
}

fn background(color: Option<Color>) -> Style {
    Style {
        bg: color,
        ..Style::new()
    }
}

/// `line` cut or filled to `cells`, on the background `color`.
fn fill(line: Line<'static>, cells: usize, color: Option<Color>) -> Line<'static> {
    let mut line = truncate_line(line, cells);
    let blank = cells.saturating_sub(line_width(&line));
    line.push_span(Span::raw(" ".repeat(blank)));
    if color.is_some() {
        for s in &mut line.spans {
            s.style.bg = color;
        }
    }
    line
}
