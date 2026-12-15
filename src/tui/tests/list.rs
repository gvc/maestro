//! Ports of `internal/tui/model_test.go`.

use std::fs;
use std::sync::Arc;

use jiff::SignedDuration;

use super::*;
use crate::tui::theme::MARKER;
use crate::tui::theme::{MIDORI_DARK, Theme};

/// Whether screen line `i` holds a span of exactly `text` in `style`.
fn styled(m: &Model, i: usize, text: &str, style: ratatui::style::Style) -> bool {
    m.screen()[i]
        .spans
        .iter()
        .any(|s| s.content == text && s.style == style)
}

// go: internal/tui TestTasksViewGroupsByStatus
#[test]
fn test_tasks_view_groups_by_status() {
    let (_dir, s, cfg) = fixture();
    let m = open(&s, &cfg, 80, 24);
    let lines = screen(&m);
    assert!(
        lines[0].starts_with(VIEW_TABS),
        "tabs line = {:?}",
        lines[0]
    );
    assert!(lines[1].starts_with("/ project"), "hints = {:?}", lines[1]);
    let order = ["◐ In progress 1", "MAE-2", "○ Todo 2", "MAE-1 ", "WOR-1"]
        .map(|want| index_of(&lines, want));
    assert!(order.is_sorted(), "order: {order:?}");
    not_on_screen(&m, "MAE-3");
    not_on_screen(&m, "MAE-4");
    check_widths(&m, 80, 24);
}

// go: internal/tui TestBacklogView
#[test]
fn test_backlog_view() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["2"]);
    index_of(&screen(&m), "◌ Backlog 1");
    assert!(selected_line(&m).contains("MAE-3"));
    not_on_screen(&m, "MAE-1 ");
    let tab = Theme::new(true).tab;
    assert!(
        styled(&m, 0, " 2 Backlog ", tab),
        "Backlog tab is not active"
    );
    press(&mut m, &["1"]);
    assert!(selected_line(&m).contains("MAE-2"));
}

// go: internal/tui TestProjectFilter
#[test]
fn test_project_filter() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    assert_eq!(screen(&m)[0], tabs_row("all projects", 80));

    filter_to(&mut m, "maestro");
    assert!(styled(&m, 0, "maestro", m.theme.accent));
    not_on_screen(&m, "WOR-1");
    index_of(&screen(&m), "MAE-1 ");

    filter_to(&mut m, "quiet");
    assert_eq!(screen(&m)[2], "No tasks");
    assert_eq!(screen(&m)[1], "/ project  ↑↓ select  n new  q quit");

    filter_to(&mut m, "workbench");
    not_on_screen(&m, "MAE-");
    assert!(selected_line(&m).contains("WOR-1"));

    press(&mut m, &["esc"]);
    assert_eq!(screen(&m)[0], tabs_row("all projects", 80));
}

// go: internal/tui TestFilterKeepsSelectionWhenVisible
#[test]
fn test_filter_keeps_selection_when_visible() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down", "down"]); // WOR-1
    filter_to(&mut m, "workbench");
    assert!(selected_line(&m).contains("WOR-1"));
}

fn walk(keys: [&str; 2]) {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    let [down, up] = keys;
    let steps = [
        (None, "MAE-2"),
        (Some(down), "MAE-1"),
        (Some(down), "WOR-1"),
        (Some(down), "WOR-1"),
        (Some(up), "MAE-1"),
        (Some(up), "MAE-2"),
        (Some(up), "MAE-2"),
    ];
    for (k, want) in steps {
        if let Some(k) = k {
            press(&mut m, &[k]);
        }
        assert!(selected_line(&m).contains(want), "after {k:?}: want {want}");
    }
}

// go: internal/tui TestSelectionMovesAndClamps
#[test]
fn test_selection_moves_and_clamps() {
    walk(["down", "up"]);
}

// go: internal/tui TestVimKeysMoveSelection
#[test]
fn test_vim_keys_move_selection() {
    walk(["j", "k"]);
}

// go: internal/tui TestVimKeysTypeInForm
#[test]
fn test_vim_keys_type_in_form() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n", "j", "k"]);
    assert_eq!(m.form.value(0), "jk");
}

// go: internal/tui TestDetailArea
#[test]
fn test_detail_area() {
    let (_dir, mut s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    let lines = screen(&m);
    assert_eq!(lines[lines.len() - 5], "─".repeat(80));
    assert_eq!(
        detail(&m),
        [
            "Fix the login redirect",
            "MAE-2 · ◐ in progress · maestro",
            "Not launched",
            "No comments"
        ]
    );
    assert!(styled(&m, 20, "Fix the login redirect", m.theme.title));

    s.add_comment("MAE-2", "Started on it").unwrap();
    s.now = Some(Arc::new(|| {
        fixed_now()
            .checked_add(SignedDuration::from_mins(90))
            .unwrap()
    }));
    s.add_comment(
        "MAE-2",
        "\nPR opened: https://example.test/pr/3\n\nDetails follow.",
    )
    .unwrap();
    refresh(&mut m);
    assert_eq!(
        screen(&m)[23],
        "Dec 08 20:00  PR opened: https://example.test/pr/3"
    );
}

// go: internal/tui TestTruncationAt80Columns
#[test]
fn test_truncation_at_80_columns() {
    let (_dir, s) = new_store();
    let long = "Refactor the session handling code ".repeat(4);
    create(&s, &maestro(), &long, Status::Todo);
    create(
        &s,
        &project("a-very-long-project-name", "AVE"),
        "短い修正をする 日本語のタイトルがとても長い場合のテスト用の文字列",
        Status::Todo,
    );
    let mut m = open(&s, &Config::default(), 80, 24);
    let lines = screen(&m);

    let row = &lines[index_of(&lines, "AVE-1")];
    assert!(row.contains("a-very-long…"), "project column: {row:?}");
    let row = &lines[index_of(&lines, "MAE-1")];
    assert_eq!(width(row), 80, "{row:?}");
    assert_eq!(
        row,
        "  MAE-1    Refactor the session handling code Refactor th…  maestro       Dec 08"
    );
    check_widths(&m, 80, 24);

    press(&mut m, &["down"]); // MAE-1
    let title = &detail(&m)[0];
    assert!(title.ends_with('…'), "long detail title not cut: {title:?}");
    check_widths(&m, 80, 24);
}

// go: internal/tui TestNarrowTerminalDropsColumns
#[test]
fn test_narrow_terminal_drops_columns() {
    let (_dir, s, cfg) = fixture();
    let m = open(&s, &cfg, 24, 12);
    check_widths(&m, 24, 12);
    let row = selected_line(&m);
    assert!(
        !row.contains("maestro") && !row.contains("Dec 08"),
        "24 columns: {row:?}"
    );
    let m = open(&s, &cfg, 42, 12);
    check_widths(&m, 42, 12);
    let row = selected_line(&m);
    assert!(
        !row.contains("maestro") && row.contains("Dec 08"),
        "42 columns: {row:?}"
    );
}

/// Whether the selected row has the surface background on every cell.
fn selected_row_has_surface(m: &Model) -> bool {
    let row = &m.screen()[index_of(&screen(m), MARKER)];
    row.spans
        .iter()
        .all(|s| s.style.bg == Some(MIDORI_DARK.surface))
}

// go: internal/tui TestOnlyMidoriColors
#[test]
fn test_only_midori_colors() {
    let (_dir, s, cfg) = fixture();
    let m = open(&s, &cfg, 80, 24);
    s.set_status("MAE-3", Status::Done).unwrap();
    super::theme::check_colors(&m, &MIDORI_DARK);
    assert!(selected_row_has_surface(&m));
}

// go: internal/tui TestRefreshKeepsSelectedTask
#[test]
fn test_refresh_keeps_selected_task() {
    let (_dir, s) = new_store();
    for title in ["One", "Two", "Three"] {
        create(&s, &maestro(), title, Status::Todo);
    }
    let mut m = open(&s, &Config::default(), 80, 24);
    press(&mut m, &["down"]);
    assert!(selected_line(&m).contains("MAE-2"));

    create(&s, &project("alpha", "ALP"), "Sorts first", Status::Todo);
    s.set_status("MAE-3", Status::InProgress).unwrap();
    refresh(&mut m);

    let lines = screen(&m);
    index_of(&lines, "ALP-1");
    index_of(&lines, "◐ In progress 1");
    assert!(selected_line(&m).contains("MAE-2"));
    // The filter offers alpha, which has tasks but no config.
    filter_to(&mut m, "alpha");
    assert_eq!(screen(&m)[0], tabs_row("alpha", 80));
}

// go: internal/tui TestRefreshWhenSelectedTaskLeaves
#[test]
fn test_refresh_when_selected_task_leaves() {
    let (_dir, s) = new_store();
    for title in ["One", "Two", "Three"] {
        create(&s, &maestro(), title, Status::Todo);
    }
    let mut m = open(&s, &Config::default(), 80, 24);
    press(&mut m, &["down"]);
    s.set_status("MAE-2", Status::Backlog).unwrap();
    refresh(&mut m);
    finish(&mut m); // MAE-2 flies to the Backlog tab
    assert!(
        selected_line(&m).contains("MAE-3"),
        "want MAE-3 at the same index"
    );
}

// go: internal/tui TestScrollKeepsSelectionVisible
#[test]
fn test_scroll_keeps_selection_visible() {
    let (_dir, s) = new_store();
    let letter = |i: u8| format!("Task {}", char::from(b'A' + i));
    for i in 0..20 {
        create(&s, &maestro(), &letter(i), Status::Todo);
    }
    const HEIGHT: u16 = 12; // 5 list lines
    let mut m = open(&s, &Config::default(), 80, HEIGHT);
    for i in 0..19 {
        press(&mut m, &["down"]);
        check_widths(&m, 80, HEIGHT.into());
        assert!(selected_line(&m).contains(&letter(i + 1)), "step {i}");
    }
    for _ in 0..19 {
        press(&mut m, &["up"]);
    }
    assert_eq!(screen(&m)[2], "○ Todo 20");
}

/// Each group has a blank line above and below its tasks, unless the screen is too short for it.
#[test]
fn test_groups_have_padding() {
    let (_dir, s, cfg) = fixture();
    let first_cells = |m: &Model| -> Vec<String> {
        let list = &screen(m)[2..2 + m.list_height()];
        let cells = |l: &String| l.chars().take(7).collect::<String>().trim_end().into();
        list.iter().map(cells).collect()
    };
    let mut m = open(&s, &cfg, 80, 20);
    let want = [
        "◐ In pr",
        "",
        "› MAE-2",
        "",
        "○ Todo",
        "",
        "  MAE-1",
        "  WOR-1",
        "",
    ];
    assert_eq!(first_cells(&m)[..9], want);

    m.update(Msg::Size(80, 19));
    let want = ["◐ In pr", "› MAE-2", "○ Todo", "  MAE-1", "  WOR-1", ""];
    assert_eq!(first_cells(&m)[..6], want);
}

/// The first task of a group scrolls its heading into view, and the last one the padding below it.
#[test]
fn test_scroll_shows_the_padding() {
    let (_dir, s) = new_store();
    for i in 0..40 {
        let status = if i < 20 {
            Status::InProgress
        } else {
            Status::Todo
        };
        create(&s, &maestro(), "Task", status);
    }
    let mut m = open(&s, &Config::default(), 80, 24);
    let list = |m: &Model| screen(m)[2..2 + m.list_height()].to_vec();

    press(&mut m, &["down"; 19]);
    let lines = list(&m);
    assert!(lines[15].starts_with("› MAE-20 "), "{lines:#?}");
    assert_eq!(lines[16], "");
    press(&mut m, &["down"; 20]);
    let lines = list(&m);
    assert!(lines[15].starts_with("› MAE-40 "), "{lines:#?}");
    assert_eq!(lines[16], "");

    press(&mut m, &["up"; 19]);
    let lines = list(&m);
    assert_eq!(lines[..2], ["○ Todo 20", ""]);
    assert!(lines[2].starts_with("› MAE-21 "), "{lines:#?}");
    press(&mut m, &["up"; 20]);
    let lines = list(&m);
    assert_eq!(lines[..2], ["◐ In progress 20", ""]);
    assert!(lines[2].starts_with("› MAE-1 "), "{lines:#?}");
}

// go: internal/tui TestBrokenTaskFileShowsError
#[test]
fn test_broken_task_file_shows_error() {
    let (_dir, s, cfg) = fixture();
    let bad = s.task_path("maestro", "MAE-9");
    fs::write(bad, "no front matter\n").unwrap();
    let m = open(&s, &cfg, 80, 24);
    let lines = screen(&m);
    assert!(lines[2].starts_with("error: task MAE-9"), "{:?}", lines[2]);
    assert_eq!(m.screen()[2].spans[0].style.fg, Some(MIDORI_DARK.red));
    index_of(&lines, "MAE-2");
    check_widths(&m, 80, 24);
}

// go: internal/tui TestControlCharactersAreNotRendered
#[test]
fn test_control_characters_are_not_rendered() {
    let (_dir, s) = new_store();
    let path = s.task_path("maestro", "MAE-1");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let task = "---\ntitle: \"Evil \\e[2J\\ttitle\"\nstatus: todo\nproject: maestro\n---\n";
    fs::write(path, task).unwrap();
    let m = open(&s, &Config::default(), 80, 24);
    let lines = screen(&m);
    assert!(
        !lines.iter().any(|l| l.contains(['\x1b', '\t'])),
        "control characters reached the screen: {lines:?}"
    );
    index_of(&lines, "Evil  [2J title");
}

// go: internal/tui TestQuit
#[test]
fn test_quit() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    for k in ["q", "ctrl+c"] {
        let cmds = m.update(key(k));
        assert!(matches!(cmds[..], [Cmd::Quit]), "{k} does not quit");
    }
}

// go: internal/tui TestBeforeFirstLoad
#[test]
fn test_before_first_load() {
    let (_dir, s, cfg) = fixture();
    let m = Model::new(s, cfg, "", None);
    assert_eq!(screen(&m)[2], "Loading…");
    check_widths(&m, 80, 24);
}

/// A terminal too short for the header, the rule and one list row leaves the closed form a
/// negative room. The form must not shrink then.
// go: internal/tui TestTinyTerminal
#[test]
fn test_tiny_terminal() {
    for height in 1..=6 {
        let (_dir, s, cfg) = fixture();
        let mut m = open(&s, &cfg, 80, height);
        press(&mut m, &["down", "up", "n", "esc"]);
        let _ = m.screen();
    }
}
