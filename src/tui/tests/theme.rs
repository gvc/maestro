//! Ports of `internal/tui/theme_test.go`.

use ratatui::style::Color;

use super::*;
use crate::tui::run::is_dark;
use crate::tui::theme::{MIDORI_DARK, MIDORI_LIGHT, Palette, Theme};

/// Fails when the screen sets a color that is not in `p`, and not one of them behind a dialog.
pub(super) fn check_colors(m: &Model, p: &Palette) {
    let allowed = [
        p.surface,
        p.ink,
        p.muted,
        p.faint,
        p.green,
        p.moss,
        p.gold,
        p.red,
        p.tab_bg,
        p.tab_fg,
        p.badge_bg,
        p.badge_fg,
        p.flight_bg(),
    ];
    for line in m.screen() {
        for span in &line.spans {
            for color in [span.style.fg, span.style.bg].into_iter().flatten() {
                if color == Color::Reset {
                    continue; // the terminal's own
                }
                let dimmed = |c: &Color| m.theme.dimmed(*c) == color;
                assert!(
                    allowed.contains(&color) || allowed.iter().chain([&p.page]).any(dimmed),
                    "color {color:?} of {:?} is not in the palette",
                    span.content
                );
            }
        }
    }
}

fn check(m: &Model, mode: &str, p: &Palette) {
    check_colors(m, p);
    let row = &m.screen()[index_of(&screen(m), "MAE-2")]; // selected
    let has = |fg: Option<Color>, bg: Option<Color>| {
        row.spans
            .iter()
            .any(|s| (fg.is_none() || s.style.fg == fg) && (bg.is_none() || s.style.bg == bg))
    };
    assert!(
        has(None, Some(p.surface)) && has(Some(p.ink), None),
        "{mode}: selected row = {row:?}"
    );
}

/// The theme is Midori dark until the terminal reports a light background, and follows the
/// terminal when it switches back.
// go: internal/tui TestThemeFollowsTerminalBackground
#[test]
fn test_theme_follows_terminal_background() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    check(&m, "no report", &MIDORI_DARK);

    let report = |rgb: [u8; 3]| {
        let [r, g, b] = rgb.map(|c| u16::from(c) * 257);
        Msg::Background {
            dark: is_dark(r, g, b),
        }
    };
    m.update(report([0xe7, 0xe4, 0xd6])); // Midori light page
    check(&m, "light terminal", &MIDORI_LIGHT);

    m.update(report([0x0c, 0x14, 0x10])); // Midori dark page
    check(&m, "dark terminal", &MIDORI_DARK);
}

/// A badge in flight is the landing badge at 60% over the terminal's background: dimmer, with the
/// same text.
#[test]
fn test_flight_is_a_transparent_badge() {
    for (dark, bg) in [
        (true, Color::Rgb(0x29, 0xa1, 0x48)),
        (false, Color::Rgb(0x9f, 0xd7, 0x8b)),
    ] {
        let th = Theme::new(dark);
        assert_eq!(th.flight, th.badge.bg(bg), "dark: {dark}");
    }
}

/// Init and focus ask the terminal for its background color, so a theme switch made in another
/// window shows when maestro gets focus back.
// go: internal/tui TestBackgroundColorRequests
#[test]
fn test_background_color_requests() {
    let (_dir, s, cfg) = fixture();
    let mut m = Model::new(s, cfg, "", None);
    let asks = |cmds: &[Cmd]| cmds.iter().any(|c| matches!(c, Cmd::QueryBackground));
    assert!(
        asks(&m.init()),
        "init does not ask for the background color"
    );
    assert!(
        asks(&m.update(Msg::Focus)),
        "focus does not ask for the background color"
    );

    let mut out = Vec::new();
    crate::tui::run(m, std::io::Cursor::new("q"), &mut out).unwrap();
    assert!(
        String::from_utf8_lossy(&out).contains("\x1b[?1004h"),
        "the screen does not ask for focus reports"
    );
}
