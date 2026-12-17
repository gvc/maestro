//! The Midori colors and the looks of statuses, agent states and pull requests.

use ratatui::style::{Color, Modifier, Style};

use crate::gh;
use crate::rules::{pr_word, status_word};
use crate::store::{AgentState, Status};

/// The Midori colors the TUI uses. Midori is the theme in `~/code/dotfiles`
/// (`midori/midori.toml`). maestro cannot read that file, so the values below are copies: change
/// them there first, then here.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Palette {
    /// The terminal's background. maestro does not draw it, but mixes it into the flying badge and
    /// into the colors of the cyber look.
    pub page: Color,
    /// Background of the selected row.
    pub surface: Color,
    /// Background of the selected row in the cyber look, mixed into the page.
    pub selection: Color,
    /// Default text.
    pub ink: Color,
    /// Secondary text on the selected row of the cyber look.
    pub ink2: Color,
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
    // The cyber look only. `neon` is for marks, not for text: the dark mode's neon, and the light
    // mode's UI accent, green.
    pub neon: Color,
    /// Frames, headings, IDs and keys.
    pub cool: Color,
    /// Waiting.
    pub orange: Color,
    /// Stopped.
    pub earth: Color,
    // The active tab, as Midori's tmux active window: selection and neon in the dark mode, green
    // and page in the light mode.
    pub tab_bg: Color,
    pub tab_fg: Color,
    // A flying task badge and the tab or row it lands on, as Midori's tmux session badge: neon
    // and page in the dark mode, spring and ink in the light mode.
    pub badge_bg: Color,
    pub badge_fg: Color,
}

pub(crate) const MARKER: &str = "›";
/// Not U+25B6, which some terminals draw as an emoji.
const CYBER_MARKER: &str = "►";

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
pub(crate) fn mix(over: Color, under: Color, opacity: u32) -> Color {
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
    selection: rgb(0x1f4a33),
    ink: rgb(0xcfe3d4),
    ink2: rgb(0xa9c4b2),
    muted: rgb(0x7a9a86),
    faint: rgb(0x557461),
    green: rgb(0x3fd49a),
    moss: rgb(0xa8d468),
    gold: rgb(0xf2b84b),
    red: rgb(0xff4d5e),
    neon: rgb(0x3dff6e),
    cool: rgb(0x4fd2e6),
    orange: rgb(0xff9440),
    earth: rgb(0xd4775c),
    tab_bg: rgb(0x1f4a33),
    tab_fg: rgb(0x3dff6e),
    badge_bg: rgb(0x3dff6e),
    badge_fg: rgb(0x0c1410),
};

/// "Meadow", the Shire in summer.
pub(crate) const MIDORI_LIGHT: Palette = Palette {
    page: rgb(0xe7e4d6),
    surface: rgb(0xddd9c7),
    selection: rgb(0xc5d5b6),
    ink: rgb(0x33372a),
    ink2: rgb(0x474b39),
    muted: rgb(0x5b5f4c),
    faint: rgb(0x767961),
    green: rgb(0x1c6941),
    moss: rgb(0x416620),
    gold: rgb(0x77580a),
    red: rgb(0xac2e39),
    neon: rgb(0x1c6941),
    cool: rgb(0x2c628a),
    orange: rgb(0x95460e),
    earth: rgb(0x874f35),
    tab_bg: rgb(0x1c6941),
    tab_fg: rgb(0xe7e4d6),
    badge_bg: rgb(0x6fcf5a),
    badge_fg: rgb(0x33372a),
};

/// The style of each color role. The terminal keeps its own background, so the mode must match
/// it: a dark terminal gets the dark mode.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Theme {
    pub palette: Palette,
    pub dark: bool,
    pub text: Style,
    pub muted: Style,
    /// The rule above the details, and the frame of the cyber look.
    pub rule: Style,
    pub accent: Style,
    pub title: Style,
    pub danger: Style,
    pub done: Style,
    pub working: Style,
    pub waiting: Style,
    pub stopped: Style,
    pub spinner: Style,
    /// The titles of the key help.
    pub heading: Style,
    /// The keys of the key help.
    pub key: Style,
    /// The mark of the selected row and of the focused field, and how it looks.
    pub marker: &'static str,
    pub mark: Style,
    /// The label of the focused field.
    pub field: Style,
    /// The active tab, and a lit tab or row as it fades.
    pub tab: Style,
    /// The tab or row a task lands on.
    pub badge: Style,
    /// A task on its way to a tab or its row: the badge look, partly transparent.
    pub flight: Style,
    /// The background of the selected row.
    pub surface: Color,
    // The new-task dialog.
    /// Its name, and the background of that line.
    pub dialog: Style,
    /// The background of a field and of a button.
    pub input: Color,
    /// The edges of the focused field.
    pub focus: Style,
    /// The key of a button or a hint.
    pub kbd: Style,
    /// How much darker the page behind it is, in percent.
    pub veil: u32,
}

impl Theme {
    /// Returns the dark or light mode of Midori.
    pub fn new(dark: bool) -> Theme {
        let p = if dark { MIDORI_DARK } else { MIDORI_LIGHT };
        let fg = |color| Style::new().fg(color);
        let chip = |bg, text| fg(text).bg(bg).add_modifier(Modifier::BOLD);
        Theme {
            palette: p,
            dark,
            text: fg(p.ink),
            muted: fg(p.muted),
            rule: fg(p.faint),
            accent: fg(p.green),
            title: fg(p.ink).add_modifier(Modifier::BOLD),
            danger: fg(p.red),
            done: fg(p.moss),
            working: fg(p.gold),
            waiting: fg(p.ink),
            stopped: fg(p.ink),
            spinner: fg(p.green),
            heading: fg(p.ink).add_modifier(Modifier::BOLD),
            key: fg(p.ink),
            marker: MARKER,
            mark: fg(p.ink),
            field: fg(p.muted),
            tab: chip(p.tab_bg, p.tab_fg),
            badge: chip(p.badge_bg, p.badge_fg),
            flight: chip(p.flight_bg(), p.badge_fg),
            surface: p.surface,
            dialog: fg(p.ink).add_modifier(Modifier::BOLD),
            input: p.surface,
            focus: fg(p.green),
            kbd: fg(p.muted),
            veil: 45,
        }
    }

    /// Returns the cyber look of the dark or light mode.
    pub fn cyber(dark: bool) -> Theme {
        let plain = Theme::new(dark);
        let p = plain.palette;
        let fg = |color| Style::new().fg(color);
        let (frame, row) = if dark { (38, 50) } else { (50, 55) };
        // The web page has 12% behind a name. On the light page, the cool text needs less for AA.
        let shade = mix(p.cool, p.page, 8);
        Theme {
            rule: fg(mix(p.cool, p.page, frame)),
            waiting: fg(p.orange),
            stopped: fg(p.earth),
            spinner: fg(p.cool),
            heading: fg(p.cool).add_modifier(Modifier::BOLD),
            key: fg(p.cool),
            marker: CYBER_MARKER,
            mark: fg(p.neon),
            field: fg(p.cool).add_modifier(Modifier::BOLD),
            surface: mix(p.selection, p.page, row),
            dialog: fg(p.cool).bg(shade).add_modifier(Modifier::BOLD),
            input: shade,
            focus: fg(p.cool),
            kbd: fg(p.cool),
            veil: 55,
            ..plain
        }
    }

    /// The style of a glyph role.
    pub fn style(&self, role: Role) -> Style {
        match role {
            Role::Done => self.done,
            Role::Working => self.working,
            Role::Waiting => self.waiting,
            Role::Stopped => self.stopped,
            Role::Spinner => self.spinner,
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
    Waiting,
    Stopped,
    /// The spinner of a task that launches or resumes.
    Spinner,
}

/// The icon of an issue in a terminal whose font is not known: GitHub's icon of an open issue looks
/// like it.
pub(crate) const ISSUE_ICON: &str = "⊙";
/// The icon of an issue in Rex: the GitHub mark of Nerd Fonts, `nf-oct-mark_github`.
pub(crate) const GITHUB_ICON: &str = "\u{f408}";

/// How a status shows on screen: always a glyph and a word, never color alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Look {
    pub glyph: &'static str,
    /// Lower case, for metadata.
    pub word: String,
    /// Capitalized, for group headings.
    pub heading: String,
    /// The heading in Japanese, which the cyber look shows too. Empty when there is none.
    pub japanese: &'static str,
    pub role: Role,
}

fn look(glyph: &'static str, word: impl Into<String>, role: Role) -> Look {
    Look {
        glyph,
        word: word.into(),
        heading: String::new(),
        japanese: "",
        role,
    }
}

pub(crate) fn status_look(s: &Status) -> Look {
    let (glyph, heading, japanese, role) = match s {
        Status::Backlog => ("◌", "Backlog", "保留", Role::Text),
        Status::Todo => ("○", "Todo", "未着手", Role::Text),
        Status::InProgress => ("◐", "In progress", "進行中", Role::Text),
        Status::Done => ("✓", "Done", "完了", Role::Done),
        other => ("?", other.as_str(), "", Role::Text),
    };
    Look {
        heading: heading.into(),
        japanese,
        ..look(glyph, status_word(s), role)
    }
}

/// How a project shows on screen, in the heading of its group and in its details.
pub(crate) fn project_look(archived: bool) -> Look {
    let (glyph, word, heading, japanese) = if archived {
        ("◌", "archived", "Archived", "保管中")
    } else {
        ("●", "active", "Active", "稼働中")
    };
    Look {
        heading: heading.into(),
        japanese,
        ..look(glyph, word, Role::Text)
    }
}

/// The agent state shown for a launched task whose agent pane is gone from Rex. Hooks never write
/// it.
pub(crate) const AGENT_STOPPED: &str = "stopped";

/// How a sleeping agent shows on screen, in its row and in the heading of its group.
pub(crate) fn asleep_look() -> Look {
    Look {
        heading: "Sleeping".into(),
        japanese: "睡眠中",
        ..look("☾", "sleeping", Role::Text)
    }
}

/// How an agent state shows on screen. Waiting and stopped have a color in the cyber look only; the
/// plain look keeps them in the text color.
pub(crate) fn agent_look(a: &AgentState) -> Look {
    match a.as_str() {
        "working" => look("●", "working", Role::Working),
        "waiting" => look("◆", "waiting", Role::Waiting),
        "ready" => look("✓", "ready", Role::Done),
        AGENT_STOPPED => look("■", "stopped", Role::Stopped),
        other => look("?", other, Role::Text),
    }
}

/// How a pull request state shows on screen.
pub(crate) fn pr_look(pr: &gh::Pr) -> Look {
    let (glyph, role) = match pr.state.as_str() {
        gh::STATE_OPEN if pr.is_draft => ("◌", Role::Text),
        gh::STATE_OPEN => ("○", Role::Text),
        gh::STATE_MERGED => ("✓", Role::Done),
        gh::STATE_CLOSED => ("✕", Role::Text),
        _ => ("?", Role::Text),
    };
    look(glyph, pr_word(pr), role)
}
