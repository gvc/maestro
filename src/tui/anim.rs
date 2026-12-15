//! The animations. When a task moves to another tab while its row is on screen, a badge with the
//! glyph of its new status and its ID flies from the row to that tab, partly transparent, and the
//! tab lights up in full color when the badge lands: todo and in-progress tasks go to Tasks,
//! backlog tasks to Backlog, done tasks to Done. When the row is not on screen, the tab lights up
//! at once. A task created with the form flies, faster, from the form's title line to its row, and
//! the row lights up.

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::Cmd;
use super::model::{HEADER_ROWS, Model, TaskKey, VIEWS, key_of};
use super::text::{clean, span, width};
use super::theme::status_look;
use crate::store::{Status, Task};

/// The frame rate of the animations and of the renderer.
pub(crate) const FPS: u64 = 60;
/// The time between two frames.
pub(crate) const FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / FPS);

/// The timing of a flight, in frames: the flight, then the frames its target stays lit: in the
/// badge look, then, for the last `fade` frames, in the tab look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Motion {
    pub flight: usize,
    pub lit: usize,
    pub fade: usize,
}

/// The number of frames in `ms` milliseconds.
pub(super) const fn frames_of(ms: u64) -> usize {
    (ms * 1_000_000 / FRAME_INTERVAL.as_nanos() as u64) as usize
}

/// A task that moves to another tab: half a second of flight, then 0.6 s of lit tab.
pub(crate) const TAB_MOTION: Motion = Motion {
    flight: frames_of(500),
    lit: frames_of(600),
    fade: frames_of(200),
};

/// A task the form created. It takes half the time of [`TAB_MOTION`]: tasks are created often, and
/// a slow flight would tire.
pub(crate) const ROW_MOTION: Motion = Motion {
    flight: frames_of(250),
    lit: frames_of(300),
    fade: frames_of(100),
};

/// Where a flight lands and what lights up then: the tab of a view, or the row of a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Tab(usize),
    Row(TaskKey),
}

impl Target {
    pub(super) fn motion(&self) -> Motion {
        match self {
            Target::Tab(_) => TAB_MOTION,
            Target::Row(_) => ROW_MOTION,
        }
    }
}

/// A badge on its way from the left edge of a screen line to its target.
#[derive(Clone, Debug)]
pub(crate) struct Flight {
    pub id: String,
    /// The glyph of the task's new status.
    pub glyph: &'static str,
    /// The screen line it left.
    pub from: usize,
    pub to: Target,
    /// 0 where it left, `flight - 1` on the target.
    pub frame: usize,
}

impl Flight {
    pub(super) fn badge(&self) -> String {
        format!(" {} {} ", self.glyph, clean(&self.id))
    }
}

/// A target lit after a landing, and the frames it stays lit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Light {
    pub at: Target,
    pub left: usize,
}

/// A task the form created, waiting for a read of the store to show it. Its badge then flies from
/// line `from`, the form's title line.
#[derive(Clone, Debug)]
pub(crate) struct Creation {
    pub key: TaskKey,
    pub from: usize,
}

/// The time to the next frame boundary of the clock, so the frames keep their pace whatever time
/// each one takes to draw. Go's `time.Truncate` counts from the zero time, year 1.
pub(crate) fn until_next_frame() -> Duration {
    const ZERO_TIME_TO_UNIX_SECS: u128 = 62_135_596_800;
    let since_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let since_zero = since_unix + ZERO_TIME_TO_UNIX_SECS * 1_000_000_000;
    let step = FRAME_INTERVAL.as_nanos();
    Duration::from_nanos((step - since_zero % step) as u64)
}

/// The index of the Done view in [`VIEWS`].
fn done_view() -> usize {
    VIEWS.iter().position(|v| v.kept).unwrap_or(0)
}

/// The view whose tab a task of status `s` goes to: Done for a done task, which also stays in the
/// Tasks view until its cleanup, else the first view that groups `s`.
fn tab_of(s: &Status) -> Option<usize> {
    if *s == Status::Done {
        return Some(done_view());
    }
    VIEWS.iter().position(|v| v.groups.contains(s))
}

impl Model {
    /// Whether an animation runs: a badge flies, a target is lit, or the cyber look shows an event.
    pub(crate) fn animating(&self) -> bool {
        !self.flights.is_empty() || !self.lights.is_empty() || !self.cyber.effects.is_empty()
    }

    /// Starts the animations that `next`, a new read of the store, brings: the flight of each task
    /// that moved to another tab, and of the task the form created. It runs before the model takes
    /// `next`, so a row is where the screen shows it. It returns the timer of the first frame when
    /// no animation runs yet.
    pub(crate) fn animate(&mut self, next: &[Task]) -> Option<Cmd> {
        let running = self.animating();
        self.animate_moves(next);
        self.animate_creation(next);
        (!running && self.animating()).then_some(Cmd::Frame)
    }

    /// Starts the flight of each task that `next` shows in another tab than the last read did.
    /// When its row is not on screen, the tab lights up at once.
    fn animate_moves(&mut self, next: &[Task]) {
        if !self.loaded {
            return; // the first read: no task moved on screen
        }
        let was: HashMap<TaskKey, Status> = self
            .tasks
            .iter()
            .map(|t| (key_of(t), t.status.clone()))
            .collect();
        for t in next {
            let k = key_of(t);
            let Some(old) = was.get(&k) else { continue };
            if t.status == Status::Done && *old != Status::Done {
                self.show_done(&k);
            }
            let Some(to) = tab_of(&t.status) else {
                continue;
            };
            if Some(to) == tab_of(old) {
                continue;
            }
            match self.row_line(&k) {
                Some(y) => self.fly(Flight {
                    id: t.id.clone(),
                    glyph: status_look(&t.status).glyph,
                    from: y,
                    to: Target::Tab(to),
                    frame: 0,
                }),
                None => self.light(Target::Tab(to)),
            }
        }
    }

    /// Starts the flight of the task the form created once `next` holds it.
    fn animate_creation(&mut self, next: &[Task]) {
        let Some(c) = self.created.clone() else {
            return;
        };
        let Some(t) = next.iter().find(|t| key_of(t) == c.key) else {
            return;
        };
        self.created = None;
        self.fly(Flight {
            id: t.id.clone(),
            glyph: status_look(&t.status).glyph,
            from: c.from,
            to: Target::Row(c.key),
            frame: 0,
        });
    }

    fn fly(&mut self, f: Flight) {
        self.flights.push(f);
    }

    /// Lights `at` for the lit frames of its motion, from the start again when it is lit already.
    pub(crate) fn light(&mut self, at: Target) {
        self.lights.retain(|l| l.at != at);
        let left = at.motion().lit;
        self.lights.push(Light { at, left });
    }

    /// Moves the animations one frame on. A flight that reaches its target lights it up. A flight
    /// to a row that left the screen ends. It returns the timer of the next frame while an
    /// animation runs.
    pub(crate) fn advance(&mut self) -> Option<Cmd> {
        let mut lights = Vec::new();
        for mut l in std::mem::take(&mut self.lights) {
            l.left -= 1;
            if l.left > 0 {
                lights.push(l);
            }
        }
        self.lights = lights;
        let mut flights = Vec::new();
        for mut f in std::mem::take(&mut self.flights) {
            if let Target::Row(k) = &f.to
                && self.row_line(k).is_none()
            {
                continue;
            }
            f.frame += 1;
            if f.frame < f.to.motion().flight {
                flights.push(f);
            } else {
                self.light(f.to);
            }
        }
        self.flights = flights;
        self.cyber.advance();
        self.animating().then_some(Cmd::Frame)
    }

    /// The look of target `at` while it is lit: the badge look, then the tab look as it fades.
    pub(crate) fn lit_style(&self, at: &Target) -> Option<Style> {
        let l = self.lights.iter().find(|l| l.at == *at)?;
        Some(if l.left > at.motion().fade {
            self.theme.badge
        } else {
            self.theme.tab
        })
    }

    /// The line of the list that holds task `k`, and the number of lines of the list.
    pub(crate) fn list_line(&self, k: &TaskKey) -> (Option<usize>, usize) {
        let mut line = None;
        let mut total = 0;
        for g in self.groups() {
            total += 1; // heading
            for t in g.tasks {
                if key_of(t) == *k {
                    line = Some(total);
                }
                total += 1;
            }
        }
        (line, total)
    }

    /// The screen line of task `k`'s row, or `None` when the row is not on screen.
    pub(crate) fn row_line(&self, k: &TaskKey) -> Option<usize> {
        if self.help || VIEWS[self.view].stats {
            return None;
        }
        let line = self.list_line(k).0?;
        if line < self.offset || line >= self.offset + self.list_height() {
            return None;
        }
        let mut y = HEADER_ROWS + line - self.offset;
        if !self.err_text().is_empty() {
            y += 1;
        }
        Some(y)
    }

    /// The screen line of the open form's first line.
    pub(crate) fn form_line(&self) -> usize {
        let mut y = HEADER_ROWS + self.list_height() + 1; // the rule
        if !self.err_text().is_empty() {
            y += 1;
        }
        y
    }

    /// Where a badge `w` columns wide ends its flight to `at`: centered on a tab, or at the left
    /// edge of a row. `None` when the row is not on screen.
    fn landing(&self, at: &Target, w: usize) -> Option<(isize, isize)> {
        match at {
            Target::Row(k) => Some((self.list_left() as isize, self.row_line(k)? as isize)),
            Target::Tab(i) => {
                let (x, tab_w) = tab_span(*i);
                Some((x + (tab_w as isize - w as isize) / 2, 0))
            }
        }
    }

    /// Draws each badge in flight over the screen lines. It leaves the left edge of its line and
    /// ends on its target, slow at both ends.
    pub(crate) fn draw_flights(&self, lines: &mut [Line<'static>], cells: usize) {
        for f in &self.flights {
            let badge = f.badge();
            let Some((x, y)) = self.flight_at(f, f.frame, cells) else {
                continue;
            };
            if y < lines.len() {
                let line = std::mem::take(&mut lines[y]);
                lines[y] = overlay(line, x, span(badge, self.theme.flight));
            }
        }
    }

    /// The column and the screen line of badge `f` at `frame`, or `None` when the row it flies to
    /// is not on screen.
    pub(super) fn flight_at(
        &self,
        f: &Flight,
        frame: usize,
        cells: usize,
    ) -> Option<(usize, usize)> {
        let w = width(&f.badge());
        let (to_x, to_y) = self.landing(&f.to, w)?;
        let t = ease(frame as f64 / (f.to.motion().flight - 1) as f64);
        let x = lerp(0, to_x, t).min(cells as isize - w as isize).max(0);
        let y = lerp(f.from as isize, to_y, t).max(0);
        Some((x as usize, y as usize))
    }
}

/// The first column and the width of view `i`'s tab.
pub(crate) fn tab_span(i: usize) -> (isize, usize) {
    let label = |v: &super::model::View| width(&format!(" {} {} ", v.key, v.name));
    let x: usize = VIEWS[..i].iter().map(|v| label(v) + 1).sum();
    (x as isize, label(&VIEWS[i]))
}

/// Maps time `t`, from 0 to 1, to the share of the path covered: a sine ease in and out. A
/// steeper curve keeps the badge still on the grid of cells for frames at each end.
pub(crate) fn ease(t: f64) -> f64 {
    (1.0 - (std::f64::consts::PI * t).cos()) / 2.0
}

/// The whole number a share `t` of the way from `a` to `b`.
fn lerp(a: isize, b: isize, t: f64) -> isize {
    a + ((b - a) as f64 * t).round() as isize
}

/// The cells of `spans` from column `from` up to column `to`. A wide character that does not fit
/// whole is left out.
fn cols(spans: &[Span<'static>], from: usize, to: usize) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    let mut col = 0;
    for s in spans {
        let mut text = String::new();
        for c in s.content.chars() {
            let w = width(c.encode_utf8(&mut [0; 4]));
            if col >= from && col + w <= to {
                text.push(c);
            }
            col += w;
        }
        if !text.is_empty() {
            out.push(Span::styled(text, s.style));
        }
    }
    out
}

/// Draws `s` over `line` from column `x`. The cells of `line` before `x` and after `s` stay, with
/// their styles; a line shorter than `x` gets spaces.
pub(crate) fn overlay(line: Line<'static>, x: usize, s: Span<'static>) -> Line<'static> {
    let left = cols(&line.spans, 0, x);
    let left_w: usize = left.iter().map(|s| width(&s.content)).sum();
    let right = cols(&line.spans, x + width(&s.content), usize::MAX);
    let mut spans = left;
    spans.push(Span::raw(" ".repeat(x.saturating_sub(left_w))));
    spans.push(s);
    spans.extend(right);
    Line::from(spans)
}
