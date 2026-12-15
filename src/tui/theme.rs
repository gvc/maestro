//! The Midori colors and the looks of statuses, agent states and pull requests.

use ratatui::style::{Color, Modifier, Style};

use crate::gh;
use crate::store::{AgentState, Status};

/// The Midori colors the TUI uses. Midori is the theme in `~/code/dotfiles`
/// (`midori/midori.toml`). maestro cannot read that file, so the values below are copies: change
/// them there first, then here.
pub(crate) struct Palette {
    /// The terminal's background. maestro does not draw it, but mixes it into the flying badge.
    pub page: Color,
    /// Background of the selected row.
    pub surface: Color,
    /// Default text.
    pub ink: Color,
    /// Secondary text: IDs, dates, hints.
    pub muted: Color,
    /// Rules and other secondary marks.
    pub faint: Color,
    /// Accent.
    pub green: Color,
    /// Done, ready, merged.
    pub moss: Color,
    /// Working.
    pub gold: Color,
    /// Errors.
    pub red: Color,
    // The active tab, as Midori's tmux active window: selection and neon in the dark mode, green
    // and page in the light mode.
    pub tab_bg: Color,
    pub tab_fg: Color,
    // A flying task badge and the tab or row it lands on, as Midori's tmux session badge: neon
    // and page in the dark mode, spring and ink in the light mode.
    pub badge_bg: Color,
    pub badge_fg: Color,
}

/// The opacity of a flying badge's background, in percent. At 50% the badge text falls under
/// WCAG AA in the dark mode.
const FLIGHT_OPACITY: u32 = 60;

impl Palette {
    /// The background of a badge in flight: the badge background, partly transparent. A terminal
    /// cell has no alpha, so this is the opaque color that shows over the page.
    pub fn flight_bg(&self) -> Color {
        mix(self.badge_bg, self.page, FLIGHT_OPACITY)
    }
}

/// The color of `over` at `opacity` percent on top of `under`.
fn mix(over: Color, under: Color, opacity: u32) -> Color {
    let (Color::Rgb(r, g, b), Color::Rgb(ur, ug, ub)) = (over, under) else {
        return over;
    };
    let part = |over: u8, under: u8| {
        ((u32::from(over) * opacity + u32::from(under) * (100 - opacity)) / 100) as u8
    };
    Color::Rgb(part(r, ur), part(g, ug), part(b, ub))
}

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

// Every text color passes WCAG AA (4.5:1) on the Midori page and surface; faint passes 3:1. The
// tab text passes it on the tab background, and the badge text on the badge background.

/// "Phosphor", Neo-Tokyo at night.
pub(crate) const MIDORI_DARK: Palette = Palette {
    page: rgb(0x0c1410),
    surface: rgb(0x15221b),
    ink: rgb(0xcfe3d4),
    muted: rgb(0x7a9a86),
    faint: rgb(0x557461),
    green: rgb(0x3fd49a),
    moss: rgb(0xa8d468),
    gold: rgb(0xf2b84b),
    red: rgb(0xff4d5e),
    tab_bg: rgb(0x1f4a33),
    tab_fg: rgb(0x3dff6e),
    badge_bg: rgb(0x3dff6e),
    badge_fg: rgb(0x0c1410),
};

/// "Meadow", the Shire in summer.
pub(crate) const MIDORI_LIGHT: Palette = Palette {
    page: rgb(0xe7e4d6),
    surface: rgb(0xddd9c7),
    ink: rgb(0x33372a),
    muted: rgb(0x5b5f4c),
    faint: rgb(0x767961),
    green: rgb(0x1c6941),
    moss: rgb(0x416620),
    gold: rgb(0x77580a),
    red: rgb(0xac2e39),
    tab_bg: rgb(0x1c6941),
    tab_fg: rgb(0xe7e4d6),
    badge_bg: rgb(0x6fcf5a),
    badge_fg: rgb(0x33372a),
};

/// The style of each color role. The terminal keeps its own background, so the mode must match
/// it: a dark terminal gets the dark mode.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Theme {
    pub text: Style,
    pub muted: Style,
    pub rule: Style,
    pub accent: Style,
    pub title: Style,
    pub danger: Style,
    pub done: Style,
    pub working: Style,
    /// The active tab, and a lit tab or row as it fades.
    pub tab: Style,
    /// The tab or row a task lands on.
    pub badge: Style,
    /// A task on its way to a tab or its row: the badge look, partly transparent.
    pub flight: Style,
    /// The background of the selected row.
    pub surface: Color,
}

impl Theme {
    /// Returns the dark or light mode of Midori.
    pub fn new(dark: bool) -> Theme {
        let p = if dark { MIDORI_DARK } else { MIDORI_LIGHT };
        let fg = |color| Style::new().fg(color);
        let chip = |bg, text| fg(text).bg(bg).add_modifier(Modifier::BOLD);
        Theme {
            text: fg(p.ink),
            muted: fg(p.muted),
            rule: fg(p.faint),
            accent: fg(p.green),
            title: fg(p.ink).add_modifier(Modifier::BOLD),
            danger: fg(p.red),
            done: fg(p.moss),
            working: fg(p.gold),
            tab: chip(p.tab_bg, p.tab_fg),
            badge: chip(p.badge_bg, p.badge_fg),
            flight: chip(p.flight_bg(), p.badge_fg),
            surface: p.surface,
        }
    }

    /// The style of a glyph role.
    pub fn style(&self, role: Role) -> Style {
        match role {
            Role::Done => self.done,
            Role::Working => self.working,
            Role::Accent => self.accent,
            Role::Text => self.text,
        }
    }
}

/// The color role of a status glyph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Role {
    #[default]
    Text,
    Done,
    /// Reserved for the working agent state.
    Working,
    /// The spinner of a task that launches or resumes.
    Accent,
}

/// How a status shows on screen: always a glyph and a word, never color alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Look {
    pub glyph: &'static str,
    /// Lower case, for metadata.
    pub word: String,
    /// Capitalized, for group headings.
    pub heading: String,
    pub role: Role,
}

fn look(glyph: &'static str, word: impl Into<String>, role: Role) -> Look {
    Look {
        glyph,
        word: word.into(),
        heading: String::new(),
        role,
    }
}

pub(crate) fn status_look(s: &Status) -> Look {
    let (glyph, word, heading, role) = match s {
        Status::Backlog => ("◌", "backlog", "Backlog", Role::Text),
        Status::Todo => ("○", "todo", "Todo", Role::Text),
        Status::InProgress => ("◐", "in progress", "In progress", Role::Text),
        Status::Done => ("✓", "done", "Done", Role::Done),
        other => ("?", other.as_str(), other.as_str(), Role::Text),
    };
    Look {
        heading: heading.into(),
        ..look(glyph, word, role)
    }
}

/// The agent state shown for a launched task whose agent pane is gone from Rex. Hooks never write
/// it.
pub(crate) const AGENT_STOPPED: &str = "stopped";

/// How an agent state shows on screen. Waiting and stopped have no color role, so they keep the
/// text color.
pub(crate) fn agent_look(a: &AgentState) -> Look {
    match a.as_str() {
        "working" => look("●", "working", Role::Working),
        "waiting" => look("◆", "waiting", Role::Text),
        "ready" => look("✓", "ready", Role::Done),
        AGENT_STOPPED => look("■", "stopped", Role::Text),
        other => look("?", other, Role::Text),
    }
}

/// How a pull request state shows on screen.
pub(crate) fn pr_look(pr: &gh::Pr) -> Look {
    match pr.state.as_str() {
        gh::STATE_OPEN if pr.is_draft => look("◌", "draft", Role::Text),
        gh::STATE_OPEN => look("○", "open", Role::Text),
        gh::STATE_MERGED => look("✓", "merged", Role::Done),
        gh::STATE_CLOSED => look("✕", "closed", Role::Text),
        other => look("?", other.to_lowercase(), Role::Text),
    }
}
