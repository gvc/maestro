//! Tests of how the new-task dialog looks. The tests of the form cover what its keys do.

use std::fs;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::write::work;
use super::*;
use crate::tui::theme::Theme;

const LOOKS: [bool; 2] = [false, true];

fn open_dialog(width: u16, height: u16, cyber: bool) -> (TempDir, Store, Model) {
    let (dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, width, height);
    m.cyber.on = cyber;
    m.theme = m.cyber.theme(true);
    press(&mut m, &["n"]);
    (dir, s, m)
}

/// The first and the last line of the dialog on screen, and the first column and the one after it.
fn place(m: &Model) -> (usize, usize, usize, usize) {
    let lines = screen(m);
    let corner = |c: [char; 2]| {
        let at = |l: &String| l.chars().position(|x| c.contains(&x));
        let found = lines
            .iter()
            .enumerate()
            .find_map(|(y, l)| Some((y, at(l)?)));
        found.unwrap_or_else(|| panic!("no {c:?} in {lines:#?}"))
    };
    let ((top, left), (bottom, right)) = (corner(['╭', '┏']), corner(['╯', '┛']));
    (top, bottom, left, right + 1)
}

#[test]
fn the_dialog_is_in_the_middle_and_holds_still() {
    for (w, h) in [(80, 24), (120, 40), (200, 60), (60, 20), (48, 18)] {
        let (_dir, _s, mut m) = open_dialog(w, h, false);
        let at = place(&m);
        let (top, bottom, left, right) = at;
        let (above, below) = (top, usize::from(h) - 1 - bottom);
        assert!(above.abs_diff(below) <= 1, "{w}x{h}: {above} and {below}");
        let after = usize::from(w) - right;
        assert!(left.abs_diff(after) <= 1, "{w}x{h}: {left} and {after}");

        // Neither an error nor a long text moves it.
        press(&mut m, &["enter"]);
        index_of(&screen(&m), "title is required");
        assert_eq!(place(&m), at, "{w}x{h} with an error");
        for _ in 0..2 {
            type_text(&mut m, &"word ".repeat(120));
            assert_eq!(place(&m), at, "{w}x{h} with a long text");
            press(&mut m, &["tab"]);
        }
        check_widths(&m, w.into(), h.into());
    }
}

#[test]
fn the_dialog_dims_the_page_and_keeps_its_text() {
    for cyber in LOOKS {
        let (_dir, _s, mut m) = open_dialog(120, 40, cyber);
        m.update(Msg::Blur);
        let over = m.snapshot();
        let mut dialog = m.dialog().unwrap().area;
        // A wide character that the left edge cuts in half goes.
        (dialog.x, dialog.width) = (dialog.x - 1, dialog.width + 1);
        press(&mut m, &["esc"]);
        let page = m.snapshot();
        for at in page.area.positions() {
            if dialog.contains(at) {
                continue;
            }
            let mut dimmed = page[at].clone();
            m.theme.dim(&mut dimmed);
            assert_eq!(over[at], dimmed, "{at:?}");
            assert_ne!(over[at].bg, page[at].bg, "{at:?}");
        }
    }
}

/// Every size draws without a panic, in both looks, with the cursor on the screen or hidden.
#[test]
fn the_dialog_fits_every_size() {
    for cyber in LOOKS {
        for (w, h) in [
            (1, 1),
            (3, 2),
            (7, 30),
            (12, 4),
            (24, 10),
            (30, 8),
            (47, 23),
            (64, 14),
            (300, 5),
        ] {
            let (_dir, _s, mut m) = open_dialog(w, h, cyber);
            for keys in [&["enter"][..], &["tab"], &["tab"], &["tab"]] {
                press(&mut m, keys);
                type_text(&mut m, "a long text of some words 日本語");
                for l in &screen(&m)[..h.into()] {
                    assert!(width(l) <= w.into(), "{w}x{h}: {l:?}");
                }
                let area = Rect::new(0, 0, w, h);
                if let Some((x, y)) = m.draw(area, &mut Buffer::empty(area)) {
                    assert!(x < w && y < h, "{w}x{h}: cursor at {x}, {y}");
                }
            }
        }
    }
}

/// The terminal can change its size before maestro gets the news.
#[test]
fn the_dialog_draws_on_a_screen_that_shrank() {
    for cyber in LOOKS {
        let (_dir, _s, m) = open_dialog(200, 60, cyber);
        for (w, h) in [(20, 60), (200, 4), (1, 1), (57, 30)] {
            let area = Rect::new(0, 0, w, h);
            m.draw(area, &mut Buffer::empty(area));
        }
    }
}

#[test]
fn a_narrow_dialog_has_shorter_buttons_then_fewer() {
    let tests = [
        (
            80,
            "Create enter   Create and launch ctrl+enter   Cancel esc",
        ),
        (60, "Create enter   Launch ctrl+enter   Cancel esc"),
        (40, "Create enter   Launch ctrl+enter"),
        (30, "Create enter"),
    ];
    for (w, want) in tests {
        let (_dir, _s, m) = open_dialog(w, 24, false);
        let lines = screen(&m);
        let line = &lines[index_of(&lines, "Create enter")];
        let got = line.split('│').nth(1).unwrap().trim();
        assert_eq!(got, want, "width {w}");
    }
}

/// The error of a read stays on the page, and that of a key shows in the dialog.
#[test]
fn the_dialog_shows_only_its_own_error() {
    let (_dir, s, mut m) = open_dialog(120, 40, false);
    fs::write(s.task_path("maestro", "MAE-9"), "no front matter\n").unwrap();
    refresh(&mut m);
    press(&mut m, &["enter"]);
    let lines = screen(&m);
    assert!(lines[2].starts_with("error: ") && lines[2].contains("MAE-9"));
    assert!(!lines[2].contains("title is required"), "{:?}", lines[2]);
    index_of(&lines, "│  title is required ");
    press(&mut m, &["x"]);
    not_on_screen(&m, "title is required");
}

/// With no room for a line of its own, the error takes the place of the buttons.
#[test]
fn an_error_shows_on_a_short_screen() {
    // Just the rows of the dialog with one line of text each.
    let (_dir, _s, mut m) = open_dialog(60, 12, false);
    index_of(&screen(&m), "Create enter");
    press(&mut m, &["enter"]);
    index_of(&screen(&m), "│  title is required ");
    not_on_screen(&m, "Create enter");
}

#[test]
fn a_long_error_takes_three_lines_at_most() {
    let (_dir, _s, mut m) = open_dialog(60, 24, false);
    m.action_err = Some("word ".repeat(80));
    let lines = screen(&m);
    let shown: Vec<_> = lines.iter().filter(|l| l.contains("word word")).collect();
    assert_eq!(shown.len(), 3);
    assert!(shown[2].contains('…'), "{shown:?}");
}

#[test]
fn the_dialog_says_that_it_saves() {
    let (_dir, _s, mut m) = open_dialog(80, 24, false);
    type_text(&mut m, "Trim the log");
    let create = work(m.update(key("enter")));
    index_of(&screen(&m), "Saving…");
    not_on_screen(&m, "Create enter");
    m.update(create);
    assert!(!m.form.open());
}

/// The texts of a field and of a button pass WCAG AA in both looks and modes.
#[test]
fn the_fields_and_the_buttons_have_contrast() {
    for dark in [true, false] {
        for th in [Theme::new(dark), Theme::cyber(dark)] {
            let band = th.dialog.bg.unwrap_or(th.palette.page);
            for (style, bg) in [
                (th.text, th.input),
                (th.muted, th.input),
                (th.accent, th.input),
                (th.kbd, th.input),
                (th.danger, th.palette.page),
                (th.dialog, band),
                (th.kbd, band),
                (th.muted, band),
            ] {
                let ratio = super::cyber::contrast(style.fg.unwrap(), bg);
                assert!(ratio >= 4.5, "dark {dark}: {style:?} on {bg:?}: {ratio:.2}");
            }
        }
    }
}
