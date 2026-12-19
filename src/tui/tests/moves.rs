//! Ports of `internal/tui/move_test.go` and `filter_test.go`.

use std::fs;

use super::write::{chosen, task_files};
use super::*;
use crate::store::Launch;

/// The error row, or an empty string.
pub(super) fn err_line(m: &Model) -> String {
    screen(m)
        .into_iter()
        .find(|l| l.starts_with("error: "))
        .unwrap_or_default()
}

// go: internal/tui TestPKeyMovesATodoTaskToAnotherProject
#[test]
fn test_p_key_moves_a_todo_task_to_another_project() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down"]); // MAE-1, todo
    let before = fs::read_to_string(s.task_path("maestro", "MAE-1")).unwrap();

    press(&mut m, &["P"]);
    assert_eq!(
        screen(&m)[1],
        "move MAE-1 · type filter  ←/→ project  enter move  esc cancel"
    );
    // The task's own project is not offered.
    assert_eq!(detail(&m)[0], "› Move to        QUI quiet  WOR workbench");
    check_widths(&m, 80, 24);

    press(&mut m, &["right"]); // workbench
    press_run(&mut m, "enter");
    assert!(!m.form.open(), "form still open after the move");
    assert!(!s.task_path("maestro", "MAE-1").exists());
    let want = before.replacen("project: maestro\n", "project: workbench\n", 1);
    assert_eq!(
        fs::read_to_string(s.task_path("workbench", "WOR-2")).unwrap(),
        want
    );
    assert_eq!(m.filter, "", "All stays");
    assert!(selected_line(&m).contains("WOR-2"));
    assert_eq!(detail(&m)[1], "WOR-2 · ○ todo · workbench");
    not_on_screen(&m, "MAE-1 ");
    check_widths(&m, 80, 24);
}

// go: internal/tui TestPKeyMovesABacklogTaskAndTheFilterFollows
#[test]
fn test_p_key_moves_a_backlog_task_and_the_filter_follows() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["2"]);
    filter_to(&mut m, "maestro"); // Backlog: MAE-3
    press(&mut m, &["P"]);
    assert_eq!(chosen(&m), "quiet", "the first other project");
    type_text(&mut m, "wor");
    assert_eq!(detail(&m)[0], "› Move to      wor  WOR workbench");
    press_run(&mut m, "enter");
    let task = s.get("WOR-2").unwrap();
    assert_eq!(task.status, Status::Backlog);
    assert_eq!(task.title, "Try a dark theme");
    assert_eq!((m.filter.as_str(), m.view), ("workbench", 1));
    assert!(selected_line(&m).contains("WOR-2"));
}

// go: internal/tui TestMoveFormFilterAndCancel
#[test]
fn test_move_form_filter_and_cancel() {
    let (_dir, s, cfg) = fixture();
    let before = task_files(&s);
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down", "P"]); // MAE-1

    type_text(&mut m, "mae"); // its own project only
    assert_eq!(detail(&m)[0], "› Move to      mae  no match");
    assert!(m.update(key("enter")).is_empty(), "enter ran a command");
    assert_eq!(err_line(&m), "error: no project matches \"mae\"");
    press(&mut m, &["backspace", "backspace", "backspace", "left"]); // wraps to workbench
    assert_eq!(chosen(&m), "workbench");

    press(&mut m, &["esc"]);
    assert!(!m.form.open());
    assert!(selected_line(&m).contains("MAE-1"));
    assert_eq!(task_files(&s), before);
}

// go: internal/tui TestPKeyRefusals
#[test]
fn test_p_key_refusals() {
    let (_dir, s, cfg) = fixture();
    s.create_launch(&Launch {
        project: "workbench".into(),
        id: "WOR-1".into(),
        branch: "dev/inbox".into(),
        ..Launch::default()
    })
    .unwrap();
    let only = Config {
        projects: cfg.projects[..1].to_vec(), // maestro
        ..Config::default()
    };
    let tests: [(&Config, &[&str], &str); 3] = [
        (
            &cfg,
            &[],
            "error: MAE-2 is in progress: only todo and backlog tasks change project",
        ),
        (
            &cfg,
            &["down", "down"],
            "error: WOR-1 is launched: only tasks not launched change project",
        ),
        (
            &only,
            &["down"],
            "error: no other project in config.yml: N adds one",
        ),
    ];
    for (cfg, keys, want) in tests {
        let mut m = open(&s, cfg, 80, 24);
        press(&mut m, keys);
        assert!(!screen(&m)[1].contains("P move"), "hints offer P");
        press(&mut m, &["P"]);
        assert!(!m.form.open(), "P opened the move form");
        assert_eq!(err_line(&m), want);
        check_widths(&m, 80, 24);
    }
}

// go: internal/tui TestMoveFailureKeepsTheFormOpen
#[test]
fn test_move_failure_keeps_the_form_open() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 100, 24); // wide enough for the error
    press(&mut m, &["down", "P"]); // MAE-1
    // The task starts while the form is open.
    s.set_status("MAE-1", Status::InProgress).unwrap();
    press_run(&mut m, "enter");
    assert!(m.form.open() && !m.form.busy, "want the form open and idle");
    assert_eq!(
        err_line(&m),
        "error: move MAE-1: MAE-1 is in-progress: only todo and backlog tasks change project"
    );
    s.get("MAE-1").unwrap();
    check_widths(&m, 100, 24);
}

// go: internal/tui TestSlashFiltersEveryViewByProject
#[test]
fn test_slash_filters_every_view_by_project() {
    let (_dir, s, cfg) = fixture();
    create(
        &s,
        &project("alpha", "ALP"),
        "Tasks on disk, no config",
        Status::Todo,
    );
    let mut m = open(&s, &cfg, 80, 24);

    press(&mut m, &["/"]);
    assert!(m.form.open(), "/ opened no form");
    assert_eq!(
        screen(&m)[1],
        "filter by project · type filter  ←/→ project  enter apply  esc cancel"
    );
    assert_eq!(
        detail(&m)[0],
        "› Project        all projects  alpha  MAE maestro  QUI quiet  WOR workbench"
    );

    // Each letter filters the list at once.
    type_text(&mut m, "wor");
    assert_eq!(screen(&m)[0], tabs_row("workbench", 80));
    let accent = m.theme.accent;
    assert!(
        m.screen()[0]
            .spans
            .iter()
            .any(|sp| sp.content == "workbench" && sp.style == accent),
        "filter is not the accent color"
    );
    index_of(&screen(&m), "WOR-1");
    not_on_screen(&m, "MAE-");

    // enter keeps the filter, in every view.
    press(&mut m, &["enter"]);
    assert!(!m.form.open());
    assert_eq!(m.filter, "workbench");
    press(&mut m, &["2"]);
    assert_eq!(screen(&m)[2], "No tasks");
    press(&mut m, &["1"]);

    // esc in the form puts the old filter back.
    press(&mut m, &["/"]);
    type_text(&mut m, "mae");
    assert_eq!(m.filter, "maestro");
    press(&mut m, &["esc"]);
    assert!(!m.form.open());
    assert_eq!(m.filter, "workbench");

    // A project with tasks but no config can be chosen.
    press(&mut m, &["/"]);
    type_text(&mut m, "alp");
    press(&mut m, &["enter"]);
    assert_eq!(m.filter, "alpha");
    index_of(&screen(&m), "ALP-1");

    // With no match, the list keeps the last choice and enter refuses.
    press(&mut m, &["/"]);
    type_text(&mut m, "zzz");
    assert_eq!(detail(&m)[0], "› Project      zzz  no match");
    press(&mut m, &["enter"]);
    assert!(m.form.open());
    assert_eq!(err_line(&m), "error: no project matches \"zzz\"");

    // Empty, the field chooses all projects; ← and → step through them.
    press(&mut m, &["backspace", "backspace", "backspace"]);
    assert_eq!(m.filter, "");
    press(&mut m, &["right", "right"]);
    assert_eq!(m.filter, "maestro");
    press(&mut m, &["enter"]);
    not_on_screen(&m, "WOR-1");
    check_widths(&m, 80, 24);

    // ← and → in the list leave the filter alone; esc shows every project again.
    press(&mut m, &["left", "right", "right"]);
    assert_eq!(m.filter, "maestro");
    press(&mut m, &["esc"]);
    assert_eq!(m.filter, "");
    index_of(&screen(&m), "WOR-1");
}
