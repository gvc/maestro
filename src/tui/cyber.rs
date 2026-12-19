//! The cyber look, which `c` turns on and off. It shows the facts of the plain look and the
//! progress of the checklists, with a frame, idle motion and effects. At rest it follows *Ghost in
//! the Shell*. An event plays a short effect, with words from there, from the books of William
//! Gibson or from *Blade Runner*.
//!
//! Two timers move it. The effects of events run on the frame timer of the [animations](super::anim)
//! and end on their own. The idle motion has a slow timer, which stops while another window has
//! focus.

mod draw;

use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Span;

use super::anim::frames_of;
use super::model::{Model, TaskKey, wrote_result};
use super::text::span;
use super::theme::Theme;
use super::{Cmd, Msg};
use crate::gh;
use crate::store::{Agent, AgentState, Look, Task};

// A smaller screen has no frame, so the tasks get its cells.
const FRAME_WIDTH: usize = 64;
const FRAME_HEIGHT: usize = 14;

/// The width of the gauge of a checklist in the details.
pub(super) const DETAIL_GAUGE_WIDTH: usize = 8;

/// The time between two steps of the idle motion.
const IDLE_STEP: u64 = 100;
/// The same while the light runs along the bottom edge: it moves faster than the rest.
const LIGHT_STEP: u64 = 33;
/// The light starts once in this time, in milliseconds, and takes [`LIGHT_RUN`].
const LIGHT_PERIOD: u64 = 7000;
const LIGHT_RUN: u64 = 1500;

/// What the strip of a launch or a resume can say. The agent does not run yet, so the words only
/// announce it. No text here or below is wider than 20 columns, so that it fits next to the ID on a
/// narrow screen.
pub(crate) const LAUNCH_WORDS: &[&str] = &[
    // Gibson.
    "JACK IN",
    "TRODES ON",
    "PUNCH DECK",
    "BOOT THE ONO-SENDAI",
    "SLOT THE ICEBREAKER",
    "WAKE THE CONSTRUCT",
    "LEAVE THE MEAT",
    "LEAVING CHIBA CITY",
    // Ghost in the Shell.
    "DIVE INTO THE NET",
    "BOOT THE CYBERBRAIN",
    "WAKE THE TACHIKOMA",
    "SECTION 9, MOVE OUT",
    // Blade Runner.
    "BEGIN VOIGHT-KAMPFF",
    "WAKE THE NEXUS-6",
    "ENHANCE 224 TO 176",
    "NEW LIFE OFF-WORLD",
];
/// What the strip of an agent that started can say.
pub(crate) const STARTED_WORDS: &[&str] = &[
    // Gibson.
    "STRAYLIGHT RUN",
    "THROUGH THE ICE",
    "ICEBREAKER RUNNING",
    "KUANG ELEVEN LIVE",
    "CONSTRUCT ONLINE",
    "SIMSTIM LINK OPEN",
    "WINTERMUTE IS AWAKE",
    "BODILESS EXULTATION",
    // Ghost in the Shell.
    "GHOST ONLINE",
    "GHOST IN THE SHELL",
    "STAND ALONE COMPLEX",
    "TACHIKOMA DEPLOYED",
    // Blade Runner.
    "CELLS INTERLINKED",
    "NEXUS-6 ACTIVE",
    "SPINNER IN THE AIR",
    "C-BEAMS GLITTER",
];
/// What the strip of a done task can say.
pub(crate) const DONE_WORDS: &[&str] = &[
    // Gibson.
    "JACK OUT",
    "ICE BROKEN",
    "CLEAN RUN",
    "PAID IN NEW YEN",
    "CHROME IS BURNED",
    "BACK TO THE SPRAWL",
    // Ghost in the Shell.
    "THE NET IS VAST",
    "SECTION 9 OUT",
    "THE SHELL IS EMPTY",
    // Blade Runner.
    "TEARS IN RAIN",
    "REPLICANT RETIRED",
    "UNICORN FOLDED",
];
/// What it can also say when the PR of the task is merged. *Neuromancer* and *Ghost in the Shell*
/// both end with a merge.
pub(crate) const MERGED_WORDS: &[&str] = &["I'M THE MATRIX, CASE", "ONE WITH THE NET"];

/// The state of the cyber look.
pub(crate) struct Cyber {
    pub on: bool,
    /// Whether maestro has focus. True until the terminal says otherwise, as some never do.
    pub focus: bool,
    /// The clock of the idle motion, in milliseconds. It stands while nothing moves.
    pub clock: u64,
    /// A step of the idle motion is due.
    timer: bool,
    /// What the last events still show.
    pub effects: Vec<Effect>,
    launch_words: Words,
    started_words: Words,
    done_words: Words,
}

/// The words that the strip of an event said last.
#[derive(Default)]
struct Words(&'static str);

impl Words {
    /// Picks some of `lists` at random, but never the same twice in a row. The lists hold at least
    /// two together.
    fn pick(&mut self, lists: &[&[&'static str]]) -> &'static str {
        let mut words = lists.concat();
        words.retain(|w| *w != self.0);
        self.0 = words[random(words.len())];
        self.0
    }
}

/// A random number from 0 up to `end`.
fn random(end: usize) -> usize {
    // A fresh RandomState is randomly keyed: its hash of nothing is a random number.
    (RandomState::new().hash_one(()) % end as u64) as usize
}

/// An effect and the frame it is at.
pub(crate) struct Effect {
    pub kind: Kind,
    pub frame: usize,
}

pub(crate) enum Kind {
    /// The words of an event across the list, then what the event is about.
    Strip {
        words: &'static str,
        about: String,
        tone: Tone,
    },
    /// The row of a task lights up.
    Flash { key: TaskKey, tone: Tone },
    /// The row that a done task left breaks up: the screen line, and the row as it was.
    Burst { line: usize, row: Buffer },
    /// The error line is noise for a moment.
    Glitch,
    /// The list and the details of another view turn from noise to text.
    Decode,
    /// The new look replaces the old screen from top to bottom.
    Sweep { old: Buffer },
}

/// The color of an effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Cool,
    Gold,
    Orange,
    Moss,
    Neon,
}

impl Kind {
    /// The number of frames the effect takes.
    pub fn frames(&self) -> usize {
        match self {
            Kind::Strip { .. } => const { frames_of(1100) },
            // A question waits for the user, so its light stays longest.
            Kind::Flash { tone, .. } if *tone == Tone::Orange => const { frames_of(900) },
            Kind::Flash { .. } => const { frames_of(600) },
            Kind::Burst { .. } => const { frames_of(420) },
            Kind::Glitch => const { frames_of(380) },
            Kind::Decode => const { frames_of(220) },
            Kind::Sweep { .. } => const { frames_of(450) },
        }
    }

    /// Whether `new` takes the place of this effect instead of playing beside it.
    fn gives_way(&self, new: &Kind) -> bool {
        match (self, new) {
            (Kind::Flash { key, .. }, Kind::Flash { key: new, .. }) => key == new,
            (Kind::Burst { .. }, Kind::Burst { .. }) => false,
            _ => std::mem::discriminant(self) == std::mem::discriminant(new),
        }
    }
}

impl Cyber {
    pub fn new(look: Look) -> Cyber {
        Cyber {
            on: look == Look::Cyber,
            focus: true,
            clock: 0,
            timer: false,
            effects: Vec::new(),
            launch_words: Words::default(),
            started_words: Words::default(),
            done_words: Words::default(),
        }
    }

    /// The theme of the look that is on.
    pub fn theme(&self, dark: bool) -> Theme {
        if self.on {
            Theme::cyber(dark)
        } else {
            Theme::new(dark)
        }
    }

    /// Whether the idle motion runs.
    pub fn moving(&self) -> bool {
        self.on && self.focus
    }

    /// How far the light is along the bottom edge, from 0 to 1, while it runs.
    pub fn light(&self) -> Option<f64> {
        let at = self.clock % LIGHT_PERIOD;
        let start = LIGHT_PERIOD - LIGHT_RUN;
        (self.moving() && at >= start).then(|| (at - start) as f64 / LIGHT_RUN as f64)
    }

    fn step(&self) -> u64 {
        if self.light().is_some() {
            LIGHT_STEP
        } else {
            IDLE_STEP
        }
    }

    /// Returns the timer of the next step of the idle motion, unless one runs.
    pub fn idle(&mut self) -> Option<Cmd> {
        if self.timer || !self.moving() {
            return None;
        }
        self.timer = true;
        Some(Cmd::After(Duration::from_millis(self.step()), Msg::Idle))
    }

    /// Moves the idle motion one step on.
    pub fn tick(&mut self) {
        self.timer = false;
        if self.moving() {
            self.clock += self.step();
        }
    }

    /// Moves the effects one frame on.
    pub fn advance(&mut self) {
        for e in &mut self.effects {
            e.frame += 1;
        }
        self.effects.retain(|e| e.frame < e.kind.frames());
    }

    /// Starts an effect. The plain look has none.
    fn play(&mut self, kind: Kind) {
        if self.on {
            self.effects.retain(|e| !e.kind.gives_way(&kind));
            self.effects.push(Effect { kind, frame: 0 });
        }
    }
}

/// How many items of the checklist of `t` are done, and how many it has; `None` without one.
pub(super) fn progress(t: &Task) -> Option<(usize, usize)> {
    let done = t.checklist.iter().filter(|i| i.done).count();
    (!t.checklist.is_empty()).then_some((done, t.checklist.len()))
}

impl Theme {
    /// A checklist as a gauge of `cells` cells. It is full only when every item is done, and empty
    /// only when none is.
    pub(super) fn gauge(&self, done: usize, all: usize, cells: usize) -> [Span<'static>; 2] {
        let full = match done {
            0 => 0,
            n if n == all => cells,
            n => ((n * cells + all / 2) / all).clamp(1, cells - 1),
        };
        let style = if done == all { self.done } else { self.key };
        [
            span("▰".repeat(full), style),
            span("▱".repeat(cells - full), style.fg(self.palette.faint)),
        ]
    }
}

impl Model {
    /// Turns the cyber look on or off and saves the choice. The new look sweeps over the old one.
    pub(super) fn switch_look(&mut self) -> Vec<Cmd> {
        let old = self.snapshot();
        self.cyber.on = !self.cyber.on;
        self.theme = self.cyber.theme(self.theme.dark);
        self.cyber.effects = vec![Effect {
            kind: Kind::Sweep { old },
            frame: 0,
        }];
        let look = if self.cyber.on {
            Look::Cyber
        } else {
            Look::Plain
        };
        let store = self.store.clone();
        vec![Cmd::run(move || {
            let saved = store.set_look(look);
            wrote_result(saved.err().map(|e| format!("save the look: {e}")))
        })]
    }

    /// The screen as it is now.
    pub(super) fn snapshot(&self) -> Buffer {
        let (width, height) = self.size();
        let area = Rect::new(0, 0, width as u16, height as u16);
        let mut buf = Buffer::empty(area);
        self.draw(area, &mut buf);
        buf
    }

    /// Whether the screen has a frame.
    pub(super) fn framed(&self) -> bool {
        let (width, height) = self.size();
        self.cyber.on && width >= FRAME_WIDTH && height >= FRAME_HEIGHT
    }

    /// The column where the rows of the list start.
    pub(super) fn list_left(&self) -> usize {
        usize::from(self.framed())
    }

    /// The width of a row of the list. In the frame, a blank column sets it apart from the right
    /// edge.
    pub(super) fn list_cells(&self) -> usize {
        self.size().0 - if self.framed() { 3 } else { 0 }
    }

    /// The width of the details, and of a form in their place.
    pub(super) fn bottom_cells(&self) -> usize {
        self.size().0 - if self.framed() { 4 } else { 0 }
    }

    /// Whether the key help has a frame: only when its columns still fit side by side in it.
    fn help_framed(&self) -> bool {
        self.framed() && self.theme.help_width(&self.plugins) + 4 <= self.size().0
    }

    /// The width of the key help.
    pub(super) fn help_cells(&self) -> usize {
        self.size().0 - if self.help_framed() { 4 } else { 0 }
    }

    /// The rows that the cyber look takes from the key help: its heading, and the bottom of the
    /// frame.
    pub(super) fn help_frame_rows(&self) -> usize {
        usize::from(self.cyber.on) + usize::from(self.help_framed())
    }

    /// Shows that task `k` launches, or that its agent resumes.
    pub(super) fn show_launch(&mut self, k: &TaskKey) {
        let words = self.cyber.launch_words.pick(&[LAUNCH_WORDS]);
        self.cyber.play(Kind::Strip {
            words,
            about: k.id.clone(),
            tone: Tone::Cool,
        });
    }

    /// Shows that the agent of task `k` started.
    pub(super) fn show_started(&mut self, k: &TaskKey) {
        let words = self.cyber.started_words.pick(&[STARTED_WORDS]);
        self.cyber.play(Kind::Strip {
            words,
            about: format!("{} RUNNING", k.id),
            tone: Tone::Gold,
        });
        self.flash(k, Tone::Gold);
    }

    /// Shows that task `k` is done. It runs before the model takes the read that says so, while the
    /// row is still on screen.
    pub(super) fn show_done(&mut self, k: &TaskKey) {
        if !self.cyber.on {
            return;
        }
        if let Some(line) = self.row_line(k) {
            let screen = self.snapshot();
            let area = Rect::new(0, line as u16, screen.area.width, 1).intersection(screen.area);
            let mut row = Buffer::empty(area);
            for at in area.positions() {
                row[at] = screen[at].clone();
            }
            self.cyber.play(Kind::Burst { line, row });
        }
        let pr = self.prs.get(k).and_then(|s| s.pr.as_ref());
        let merged = pr.is_some_and(|pr| pr.state == gh::STATE_MERGED);
        let (word, lists): (_, &[_]) = if merged {
            ("MERGED", &[DONE_WORDS, MERGED_WORDS])
        } else {
            ("DONE", &[DONE_WORDS])
        };
        let words = self.cyber.done_words.pick(lists);
        self.cyber.play(Kind::Strip {
            words,
            about: format!("{} {word}", k.id),
            tone: Tone::Moss,
        });
    }

    /// Lights up the rows of the agents that wait for the user, or got ready, since the last read.
    /// `next` is the new read.
    pub(super) fn show_agents(&mut self, next: &[Agent]) {
        if !self.loaded || !self.cyber.on {
            return;
        }
        for a in next {
            let key = TaskKey {
                project: a.project.clone(),
                id: a.id.clone(),
            };
            let was = self.agents.get(&key).map(|old| &old.state);
            match a.state {
                AgentState::Waiting if was != Some(&AgentState::Waiting) => {
                    self.flash(&key, Tone::Orange);
                }
                // The first state of an agent is ready too. Its start has an effect already.
                AgentState::Ready if was.is_some_and(|s| *s != AgentState::Ready) => {
                    self.flash(&key, Tone::Moss);
                }
                _ => {}
            }
        }
    }

    /// Shows that the error line has a new text: `before` is its last one.
    pub(super) fn show_error(&mut self, before: &str) {
        let err = self.err_text();
        if !err.is_empty() && err != before {
            self.cyber.play(Kind::Glitch);
        }
    }

    /// Shows that another view is open.
    pub(super) fn show_view(&mut self) {
        self.cyber.play(Kind::Decode);
    }

    fn flash(&mut self, k: &TaskKey, tone: Tone) {
        self.cyber.play(Kind::Flash {
            key: k.clone(),
            tone,
        });
    }
}

#[cfg(test)]
impl Model {
    /// The lines of the screen in the look that is on.
    pub(crate) fn screen(&self) -> Vec<ratatui::text::Line<'static>> {
        if !self.cyber.on && self.cyber.effects.is_empty() && !self.form.kind.dialog() {
            return self.render().0;
        }
        let buf = self.snapshot();
        let cells = usize::from(buf.area.width);
        let line = |row: &[ratatui::buffer::Cell]| {
            let mut spans = Vec::new();
            let mut skip = 0;
            for cell in row {
                if skip == 0 {
                    skip = super::text::width(cell.symbol());
                    spans.push(span(cell.symbol(), cell.style()));
                }
                skip = skip.saturating_sub(1);
            }
            ratatui::text::Line::from(spans)
        };
        buf.content().chunks(cells).map(line).collect()
    }
}
