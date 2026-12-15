//! Ports of `internal/tui/help_test.go`.

use std::sync::Arc;

use super::stats::{FakeUsage, open_stats, stats_reports};
use super::*;
use crate::tui::form::TASK_TITLE;
use crate::tui::help::COLUMNS;
use crate::tui::theme::MIDORI_DARK;

/// Whether `line` is the first line of the key help at 80 columns: the titles of its two columns.
fn is_help_title(line: &str) -> bool {
    line.strip_prefix("List")
        .is_some_and(|rest| rest.starts_with(' ') && rest.trim_start() == "Forms")
}

/// Whether `text` shows `keys`, spaces, then `does`.
fn shows(text: &str, keys: &str, does: &str) -> bool {
    text.match_indices(keys).any(|(at, _)| {
        let rest = &text[at + keys.len()..];
        rest.starts_with(' ') && rest.trim_start_matches(' ').starts_with(does)
    })
}

// go: internal/tui TestQuestionMarkShowsEveryKey
#[test]
fn test_question_mark_shows_every_key() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["?"]);
    let lines = screen(&m);
    assert_eq!(lines[1], "keys · esc close");
    assert!(is_help_title(&lines[2]), "first help line = {:?}", lines[2]);
    let text = lines.join("\n");
    for (title, keys) in COLUMNS.iter().flat_map(|c| c.iter()) {
        index_of(&lines, title);
        for (keys, does) in keys.iter() {
            assert!(
                shows(&text, keys, does),
                "no line shows {keys:?} {does:?}:\n{text}"
            );
        }
    }
    // The help takes the list and the detail area.
    not_on_screen(&m, "MAE-2");
    not_on_screen(&m, "─");
    check_widths(&m, 80, 24);
    super::theme::check_colors(&m, &MIDORI_DARK);
}

// go: internal/tui TestKeyHelpCloses
#[test]
fn test_key_help_closes() {
    let (_dir, s, cfg) = fixture();
    for k in ["?", "esc", "q"] {
        let mut m = open(&s, &cfg, 80, 24);
        press(&mut m, &["?"]);
        let cmds = m.update(key(k));
        assert!(cmds.is_empty(), "{k} did more than close the help");
        assert!(selected_line(&m).contains("MAE-2"), "after {k}");
    }
}

// go: internal/tui TestKeyHelpIgnoresOtherKeys
#[test]
fn test_key_help_ignores_other_keys() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(
        &mut m,
        &[
            "?", "n", "N", "P", "d", "m", "2", "right", "down", "enter", "?",
        ],
    );
    assert!(
        !m.form.open() && m.confirm.is_none(),
        "a key reached the list"
    );
    assert_eq!((m.view, m.filter.as_str()), (0, ""));
    assert!(selected_line(&m).contains("MAE-2"));

    press(&mut m, &["?"]);
    let cmds = m.update(key("ctrl+c"));
    assert!(matches!(cmds[..], [Cmd::Quit]), "ctrl+c does not quit");
}

// go: internal/tui TestKeyHelpScrollsWhenItDoesNotFit
#[test]
fn test_key_help_scrolls_when_it_does_not_fit() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 50, 16);
    press(&mut m, &["?"]);
    let lines = screen(&m);
    assert_eq!(lines[1], "keys · ↑↓ scroll  esc close");
    assert_eq!(lines[2], "List", "one column from the top");
    let last = |m: &Model| screen(m).pop().unwrap();
    const END: &str = "any other key  cancel";

    for _ in 0..50 {
        press(&mut m, &["down"]);
        check_widths(&m, 50, 16);
    }
    assert!(last(&m).ends_with(END), "last line = {:?}", last(&m));
    // The help stopped at its last line, so one key moves it back.
    press(&mut m, &["up"]);
    assert!(!last(&m).ends_with(END), "up did not move the help");
    press(&mut m, &["k", "j"]);
    assert!(!last(&m).ends_with(END), "k then j moved past one line");
    press(&mut m, &["j"]);
    assert!(last(&m).ends_with(END));

    // A taller screen shows the whole help from the top.
    m.update(Msg::Size(80, 24));
    assert!(is_help_title(&screen(&m)[2]));
    check_widths(&m, 80, 24);

    // The help opens again at its top.
    let mut m = open(&s, &cfg, 50, 16);
    press(&mut m, &["?", "down", "down", "?", "?"]);
    assert_eq!(screen(&m)[2], "List");
}

// go: internal/tui TestTabsRowShowsTheHelpKey
#[test]
fn test_tabs_row_shows_the_help_key() {
    let (_dir, s, cfg) = fixture();
    let tabs = format!("{VIEW_TABS}/ all projects");
    let both = "N new project  ? keys";
    let tests = [
        (93, tabs_row("all projects", 93)),
        (92, format!("{tabs}  {both}")),
        (
            91,
            format!("{tabs}{}? keys", " ".repeat(91 - tabs.len() - 6)),
        ),
        (77, format!("{tabs}  ? keys")),
        (76, tabs.clone()),
        (69, tabs.clone()),
    ];
    for (cells, want) in tests {
        let m = open(&s, &cfg, cells, 24);
        assert_eq!(screen(&m)[0], want, "width {cells}");
        check_widths(&m, cells.into(), 24);
    }
}

// go: internal/tui TestQuestionMarkTypesInForm
#[test]
fn test_question_mark_types_in_form() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n", "?"]);
    assert_eq!(m.form.value(TASK_TITLE), "?");
    assert!(!m.help, "? in the form opened the help");
}

// go: internal/tui TestKeyHelpFromTheStatsView
#[test]
fn test_key_help_from_the_stats_view() {
    let f = Arc::new(FakeUsage::new(stats_reports()));
    let mut p = open_stats(&f, 80, 24);
    let stats_hints = screen(&p.m)[1].clone();
    p.press("?");
    assert_eq!(screen(&p.m)[1], "keys · esc close");
    assert!(is_help_title(&screen(&p.m)[2]));
    check_widths(&p.m, 80, 24);
    p.press("esc");
    assert_eq!(screen(&p.m)[1], stats_hints);
}
