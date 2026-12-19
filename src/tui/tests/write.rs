//! Ports of `internal/tui/write_test.go`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::input::many_projects;
use super::*;
use crate::store::EDITS_DIR;
use crate::store::memory::MemoryTasks;
use crate::tui::form::{FORM_VALUE_COL, Kind, TASK_DESCRIPTION, TASK_PROJECT, TASK_TITLE};
use crate::tui::theme::MIDORI_DARK;
use crate::tui::view::{HINT_GAP, fit_hints};

pub(super) fn task_files(s: &Store) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for dir in fs::read_dir(s.home.join("projects")).unwrap() {
        for file in fs::read_dir(dir.unwrap().path()).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_some_and(|e| e == "md") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// Where the terminal cursor shows in a form below the list, in columns of a field's text and screen
/// lines.
pub(super) fn cursor_is(m: &Model, x: usize, y: usize) {
    let want = Some(((FORM_VALUE_COL + x) as u16, y as u16));
    assert_eq!(m.render().1, want, "cursor");
}

fn title(m: &Model) -> &str {
    &m.form.inputs[TASK_TITLE].value
}

fn description(m: &Model) -> &str {
    &m.form.inputs[TASK_DESCRIPTION].value
}

pub(super) fn chosen(m: &Model) -> &str {
    &m.config[m.form.project.unwrap()].name
}

// go: internal/tui TestFitHintsDropsKnownKeysFirst
#[test]
fn test_fit_hints_drops_known_keys_first() {
    let keys = [
        "/ project",
        "↑↓ select",
        "n new",
        "enter launch",
        "g grill",
        "e edit",
        "q quit",
    ];
    let all = keys.join(HINT_GAP);
    let tests = [
        (all.len() + 10, all.as_str()),
        (width(&all), all.as_str()),
        (
            width(&all) - 1,
            "/ project  n new  enter launch  g grill  e edit  q quit",
        ),
        (50, "/ project  n new  enter launch  g grill  e edit"),
        (40, "n new  enter launch  g grill  e edit"),
        (10, "n new  enter launch  g grill  e edit"), // cut at the screen edge
    ];
    for (cells, want) in tests {
        let keys = keys.map(String::from).to_vec();
        assert_eq!(fit_hints(keys, cells).join(HINT_GAP), want, "width {cells}");
    }
}

// go: internal/tui TestHintsListTheKeysOfTheSelectedTask
#[test]
fn test_hints_list_the_keys_of_the_selected_task() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    let hints = |m: &Model| screen(m)[1].clone();
    // MAE-2, in progress, not launched.
    assert_eq!(
        hints(&m),
        "/ project  ↑↓ select  n new  d done  e edit  q quit"
    );
    press(&mut m, &["down"]); // MAE-1, todo: too many keys for 80 columns with ↑↓ and q
    assert_eq!(
        hints(&m),
        "/ project  n new  enter launch  g grill  b backlog  P move  D delete  e edit"
    );
    check_widths(&m, 80, 24);
    press(&mut m, &["2"]);
    assert_eq!(
        hints(&m),
        "/ project  n new  enter launch  g grill  t todo  P move  D delete  e edit"
    );
    press(&mut m, &["n"]); // the dialog has its own keys
    let dialog = |m: &Model, text: &str| {
        let lines = screen(m);
        let line = lines[index_of(&lines, text)].clone();
        let line = line.split('│').nth(1).unwrap().trim().to_string();
        line.split("  ")
            .filter(|s| !s.is_empty())
            .map(|s| s.trim().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        dialog(&m, "New backlog task"),
        ["New backlog task", "tab field", "←/→ cursor"]
    );
    assert_eq!(
        dialog(&m, "Create"),
        ["Create enter", "Create and launch ctrl+enter", "Cancel esc"]
    );
    press(&mut m, &["shift+tab", "shift+tab"]);
    assert_eq!(
        dialog(&m, "New backlog task"),
        [
            "New backlog task",
            "tab field",
            "type filter",
            "←/→ project"
        ]
    );
    press(&mut m, &["esc", "N"]);
    assert_eq!(
        hints(&m),
        "new project · tab field  ←/→ cursor  enter create  esc cancel"
    );
}

// go: internal/tui TestCreateTaskFromForm
#[test]
fn test_create_task_from_form() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    let page = detail(&m);
    press(&mut m, &["n"]);
    let row = |text: &str| format!("▌{text:<68}▐");
    assert_eq!(field(&m, "Title"), [row("required")]);
    assert_eq!(field(&m, "Description")[0], " optional");
    assert_eq!(field(&m, "Project"), [" MAE maestro"]);
    type_text(&mut m, "Add a create form");
    press(&mut m, &["tab"]);
    type_text(&mut m, "One line about it.");
    press(&mut m, &["tab"]);
    assert_eq!(
        field(&m, "Project"),
        [row("  MAE maestro  QUI quiet  WOR workbench")]
    );
    press(&mut m, &["right", "tab"]); // project quiet, then the agent
    assert_eq!(field(&m, "Agent"), [row("Claude Code  Codex  opencode")]);
    press(&mut m, &["tab"]); // around to the title
    assert_eq!(field(&m, "Agent"), [" Claude Code · the project's"]);
    assert_eq!(field(&m, "Title"), [row("Add a create form")]);
    assert_eq!(field(&m, "Description")[0], " One line about it.");
    assert_eq!(field(&m, "Project"), [" QUI quiet"]);
    // The page behind the dialog stays as it was.
    assert_eq!(detail(&m)[3].trim_end(), page[3]);
    check_widths(&m, 80, 24);
    press_run(&mut m, "enter");

    let data = fs::read_to_string(s.task_path("quiet", "QUI-1")).unwrap();
    assert_eq!(
        data,
        "---\ntitle: Add a create form\nstatus: todo\nproject: quiet\ncreated: 2026-12-08T18:30:00-03:00\n---\n\nOne line about it.\n"
    );
    assert!(!m.form.open(), "form still open after create");
    assert!(selected_line(&m).contains("QUI-1"));
    assert_eq!(detail(&m)[1], "QUI-1 · ○ todo · quiet");
    check_widths(&m, 80, 24);
}

// go: internal/tui TestCreateInBacklogView
#[test]
fn test_create_in_backlog_view() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["2", "n"]);
    type_text(&mut m, "Someday");
    press_run(&mut m, "enter");
    let task = s.get("MAE-5").unwrap();
    assert_eq!(task.status, Status::Backlog);
    assert_eq!(
        (
            task.title.as_str(),
            task.project.as_str(),
            task.description.as_str()
        ),
        ("Someday", "maestro", "")
    );
    index_of(&screen(&m), "◌ Backlog 2");
    assert!(selected_line(&m).contains("MAE-5"));
}

// go: internal/tui TestFormPreselectsProject
#[test]
fn test_form_preselects_project() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down", "down", "n"]); // WOR-1 selected, filter All
    assert_eq!(chosen(&m), "workbench", "the selected task's project");

    let mut m = open(&s, &cfg, 80, 24);
    filter_to(&mut m, "quiet"); // no tasks
    press(&mut m, &["n"]);
    assert_eq!(chosen(&m), "quiet");
    assert_eq!(field(&m, "Project"), [" QUI quiet"]);

    // Change the project in the form: the filter follows the new task.
    type_text(&mut m, "Elsewhere");
    press(&mut m, &["shift+tab", "shift+tab", "left"]); // maestro
    press_run(&mut m, "enter");
    assert_eq!(m.filter, "maestro");
    assert!(selected_line(&m).contains("Elsewhere"));
}

// go: internal/tui TestFormPreselectsFirstWhenFilterIsNotConfigured
#[test]
fn test_form_preselects_first_when_filter_is_not_configured() {
    let (_dir, s, mut cfg) = fixture();
    cfg.projects.remove(0); // quiet, workbench; maestro only on disk
    let mut m = open(&s, &cfg, 80, 24);
    filter_to(&mut m, "maestro");
    press(&mut m, &["n"]);
    assert_eq!(m.filter, "maestro");
    assert_eq!(chosen(&m), "quiet", "the first configured project");
}

// go: internal/tui TestFormRequiresTitleAndCancels
#[test]
fn test_form_requires_title_and_cancels() {
    let (_dir, s, cfg) = fixture();
    let before = task_files(&s);
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n"]);
    type_text(&mut m, "   ");
    assert!(
        m.update(key("enter")).is_empty(),
        "blank title ran a command"
    );
    let lines = screen(&m);
    let error = index_of(&lines, "│  title is required ");
    assert!(error < index_of(&lines, "Create enter"), "{lines:#?}");
    assert!(m.form.open(), "form closed on a blank title");
    check_widths(&m, 80, 24);

    press(&mut m, &["esc"]);
    assert!(!m.form.open(), "esc did not close the form");
    not_on_screen(&m, "title is required");
    assert_eq!(detail(&m)[0], "Fix the login redirect");
    assert_eq!(task_files(&s), before);
}

// go: internal/tui TestFormTakesListKeysAsText
#[test]
fn test_form_takes_list_keys_as_text() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n"]);
    for k in ["q", "1", "2", "n", "N", "P", "e", "b", "t"] {
        assert!(
            m.update(key(k)).is_empty(),
            "{k:?} in the form ran a command"
        );
    }
    type_text(&mut m, " x");
    assert_eq!(title(&m), "q12nNPebt x");
    assert_eq!((m.view, m.form.kind), (0, Kind::Task));
    let cmds = m.update(key("ctrl+c"));
    assert!(matches!(cmds[..], [Cmd::Quit]), "ctrl+c does not quit");
}

// go: internal/tui TestFormFocusAndEditing
#[test]
fn test_form_focus_and_editing() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n", "shift+tab", "shift+tab"]);
    assert_eq!(m.form.focus, TASK_PROJECT, "shift+tab twice from title");
    press(&mut m, &["up", "up", "down"]);
    assert_eq!(m.form.focus, TASK_DESCRIPTION);
    press(&mut m, &["down"]);
    type_text(&mut m, "wor");
    press(&mut m, &["backspace", "backspace", "backspace"]);
    assert_eq!(m.form.inputs[TASK_PROJECT].value, "");
    assert_eq!(m.form.project, Some(0), "after clearing the filter");
    press(&mut m, &["down", "down"]); // past the agent, around to the title
    type_text(&mut m, "café👍🏽");
    press(&mut m, &["backspace"]);
    assert_eq!(title(&m), "café");
    m.update(Msg::Paste(" line one\r\nline\ttwo\n".into()));
    assert_eq!(title(&m), "café line one line two ");
    assert_eq!(description(&m), "");
    press(&mut m, &["left", "alt+left"]); // on a text field: the cursor moves, not the project
    assert_eq!(m.form.project, Some(0));
    press(&mut m, &["up", "up", "alt+right", "alt+left"]);
    assert_eq!(m.form.project, Some(0), "alt+arrows on the project field");
}

// go: internal/tui TestFormCursorMoves
#[test]
fn test_form_cursor_moves() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n", "tab"]);
    type_text(&mut m, "fix the login");
    press(&mut m, &["left", "left"]);
    let at = |m: &Model, x| field_cursor_is(m, "Description", x, 0);
    at(&m, 11);
    type_text(&mut m, "X");
    press(&mut m, &["right", "right", "right"]); // the third one stays at the end
    type_text(&mut m, "!");
    assert_eq!(description(&m), "fix the logXin!");
    press(&mut m, &["alt+left"]); // to the start of logXin
    at(&m, 8);
    press(&mut m, &["backspace"]);
    type_text(&mut m, "-");
    press(&mut m, &["alt+b", "alt+b", "alt+b"]); // Esc b, as some terminals send Option+←
    at(&m, 0);
    press(&mut m, &["left"]); // stays at the start
    press(&mut m, &["alt+right"]);
    at(&m, 3);
    press(&mut m, &["alt+f", "right"]); // Esc f; then the cursor sits after the hyphen
    type_text(&mut m, "user ");
    assert_eq!(description(&m), "fix the-user logXin!");
    assert_eq!(field_text(&m, "Description"), "fix the-user logXin!");
    at(&m, 13);
    press(&mut m, &["up"]); // the title keeps its own cursor
    type_text(&mut m, "T");
    press(&mut m, &["left"]);
    field_cursor_is(&m, "Title", 0, 0);
}

// go: internal/tui TestFormJumpsAndDeletesWords
#[test]
fn test_form_jumps_and_deletes_words() {
    let (_dir, s, mut cfg) = fixture();
    cfg.projects = many_projects();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n"]);
    type_text(&mut m, "fix the login");
    let steps: [(&[&str], &str, &str, usize); 6] = [
        (&["ctrl+a"], "a ", "a fix the login", 2),
        (&["ctrl+e"], "", "a fix the login", 15),
        (&["alt+backspace"], "", "a fix the ", 10),
        (&["ctrl+w"], "", "a fix ", 6), // ^W, as some terminals send Option+Delete
        (&["ctrl+a", "alt+delete"], "", " fix ", 0),
        (&["alt+d"], "", " ", 0), // Esc d, as some terminals send Option+Fn+Delete
    ];
    for (keys, typed, want, cursor) in steps {
        press(&mut m, keys);
        type_text(&mut m, typed);
        assert_eq!(title(&m), want, "after {keys:?}");
        field_cursor_is(&m, "Title", cursor, 0);
    }

    press(&mut m, &["shift+tab", "shift+tab"]);
    type_text(&mut m, "test");
    assert_eq!(chosen(&m), "maestro-test");
    press(&mut m, &["ctrl+a"]); // on the project field: the cursor moves, not the project
    field_cursor_is(&m, "Project", 0, 0);
    assert_eq!(m.form.project, Some(4));
    press(&mut m, &["alt+delete"]); // the filter empties, so the first choice comes back
    assert_eq!(m.form.inputs[TASK_PROJECT].value, "");
    assert_eq!(m.form.project, m.form.unfiltered);
}

// go: internal/tui TestFormWrapsLongFields
#[test]
fn test_form_wraps_long_fields() {
    let (_dir, s, cfg) = fixture();
    const CELLS: u16 = 40; // 31 columns of text
    let mut m = open(&s, &cfg, CELLS, 14); // 4 lines for the title and the description
    press(&mut m, &["n"]);
    type_text(&mut m, "alpha bravo charlie delta echo foxtrot golf");
    let row = |text: &str| format!("▌{text:<32}▐");
    let wrapped = [row("alpha bravo charlie delta echo"), row("foxtrot golf")];
    assert_eq!(field(&m, "Title"), wrapped);
    assert_eq!(field(&m, "Description"), [" optional", ""]);
    field_cursor_is(&m, "Title", 12, 1);
    press(&mut m, &["alt+left"; 2]); // to "foxtrot"
    field_cursor_is(&m, "Title", 0, 1);
    press(&mut m, &["alt+left"]); // to "echo", on the line above
    field_cursor_is(&m, "Title", 26, 0);
    press(&mut m, &["tab"]);
    type_text(&mut m, &"one two three four five six ".repeat(3));
    assert_eq!(
        field(&m, "Title"),
        [" alpha bravo charlie delta echo…"],
        "the title gives up a line"
    );
    let lines = field(&m, "Description");
    assert_eq!(lines.len(), 3, "{lines:?}");
    field_cursor_is(&m, "Description", 20, 2);
    check_widths(&m, CELLS.into(), 14);
}

// go: internal/tui TestFormWrapsAt80Columns
#[test]
fn test_form_wraps_at_80_columns() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 160, 24);
    press(&mut m, &["n", "tab"]);
    type_text(&mut m, &"word ".repeat(40)); // 200 columns
    let lines = field(&m, "Description");
    for (line, want) in lines.iter().zip([79, 79, 39]) {
        // 16, 16 and 8 words
        let text = line.trim_matches(['▌', '▐', ' ']);
        assert_eq!(width(text), want, "{line:?}");
    }
    field_cursor_is(&m, "Description", 40, 2);
    check_widths(&m, 160, 24);
}

// go: internal/tui TestFormLongFieldScrolls
#[test]
fn test_form_long_field_scrolls() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 40, 24); // 31 columns of text, 6 lines for the description
    press(&mut m, &["n", "tab"]);
    for i in 0..13 {
        type_text(&mut m, &format!("line {i:02} of this longer text ")); // 28 columns: one line each
    }
    let row = |text: &str| format!("▌{text:<32}▐");
    let lines = field(&m, "Description");
    assert_eq!(lines.len(), 6);
    assert_eq!(lines[0], row("…line 07 of this longer text"));
    assert_eq!(lines[5], row("line 12 of this longer text"));
    field_cursor_is(&m, "Description", 28, 5);
    press(&mut m, &["alt+left"; 60]); // to the start of line 03, six words a line
    let lines = field(&m, "Description");
    assert_eq!(lines[0], row("…line 03 of this longer text"));
    assert_eq!(lines[5], row("line 08 of this longer text…"));
    field_cursor_is(&m, "Description", 1, 0);
    check_widths(&m, 40, 24);
}

// go: internal/tui TestFormCursor
#[test]
fn test_form_cursor() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    assert_eq!(m.render().1, None, "cursor shown with the form closed");
    press(&mut m, &["n"]);
    type_text(&mut m, "abc");
    field_cursor_is(&m, "Title", 3, 0);
    press(&mut m, &["tab"]);
    field_cursor_is(&m, "Description", 0, 0);
    press(&mut m, &["tab"]);
    type_text(&mut m, "qu");
    field_cursor_is(&m, "Project", 2, 0);
    press(&mut m, &["esc", "N"]);
    type_text(&mut m, "abc");
    cursor_is(&m, 3, 18);
}

// go: internal/tui TestFormLongTitleShowsItsEnd
#[test]
fn test_form_long_title_shows_its_end() {
    let (_dir, s, cfg) = fixture();
    for cells in [80, 24] {
        let mut m = open(&s, &cfg, cells, 14);
        press(&mut m, &["n"]);
        type_text(&mut m, &("abcdefghij".repeat(10) + "END"));
        check_widths(&m, cells.into(), 14);
        let lines = field(&m, "Title");
        let last = lines.last().unwrap().trim_matches(['▌', '▐', ' ']);
        assert!(last.ends_with("END"), "width {cells}: {lines:?}");
        field_cursor_is(&m, "Title", width(last), lines.len() - 1);
        let hidden = lines.iter().any(|l| l.contains('…'));
        assert_eq!(hidden, cells == 24, "width {cells}: {lines:?}");
        super::theme::check_colors(&m, &MIDORI_DARK);
    }
}

// go: internal/tui TestNewWithoutConfiguredProjects
#[test]
fn test_new_without_configured_projects() {
    let (_dir, s, _) = fixture();
    let mut m = open(&s, &Config::default(), 80, 24);
    press(&mut m, &["n"]);
    assert!(!m.form.open(), "form opened with no configured project");
    assert_eq!(
        screen(&m)[2],
        "error: no projects in config.yml: N adds one"
    );
    check_widths(&m, 80, 24);
}

const HAND_WRITTEN: &str = "---
title: Hand written
# a comment kept as is
status:   todo
project: maestro
created: 2026-12-08T18:30:00-03:00
owner: someone
---

Some description.

## Comments

### 2026-12-08T18:30:00-03:00

status: todo in a comment stays.
";

// go: internal/tui TestMoveRewritesOnlyStatus
#[test]
fn test_move_rewrites_only_status() {
    let (_dir, s) = new_store();
    let path = s.task_path("maestro", "MAE-1");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, HAND_WRITTEN).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let cfg = Config {
        projects: vec![maestro()],
        ..Config::default()
    };
    let mut m = open(&s, &cfg, 80, 24);
    let read = |p: &Path| fs::read_to_string(p).unwrap();

    press_run(&mut m, "b");
    let want = HAND_WRITTEN.replacen("status:   todo\n", "status: backlog\n", 1);
    assert_eq!(read(&path), want);
    assert_eq!(screen(&m)[2], "No tasks");

    press(&mut m, &["2"]);
    press_run(&mut m, "t");
    let want = HAND_WRITTEN.replacen("status:   todo\n", "status: todo\n", 1);
    assert_eq!(read(&path), want);
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    press(&mut m, &["1"]);
    assert!(selected_line(&m).contains("MAE-1"));
}

// go: internal/tui TestMoveSelectsNextRow
#[test]
fn test_move_selects_next_row() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down"]); // MAE-1, todo
    press_run(&mut m, "b");
    assert!(selected_line(&m).contains("WOR-1"), "takes MAE-1's place");
    index_of(&screen(&m), "○ Todo 1");
    assert_eq!(s.get("MAE-1").unwrap().status, Status::Backlog);
}

// go: internal/tui TestMoveRefusesInProgress
#[test]
fn test_move_refuses_in_progress() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24); // MAE-2, in progress
    let path = s.task_path("maestro", "MAE-2");
    let before = fs::read_to_string(&path).unwrap();
    assert!(m.update(key("b")).is_empty(), "b ran a command");
    assert_eq!(
        screen(&m)[2],
        "error: MAE-2 is in progress: only todo tasks move to backlog"
    );
    check_widths(&m, 80, 24);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    press(&mut m, &["down"]);
    assert!(!screen(&m)[2].starts_with("error:"), "the error stayed");
}

// go: internal/tui TestMoveKeyBelongsToItsView
#[test]
fn test_move_key_belongs_to_its_view() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down"]); // MAE-1, todo
    assert!(m.update(key("t")).is_empty(), "t in the Tasks view");
    press(&mut m, &["2"]); // MAE-3, backlog
    assert!(m.update(key("b")).is_empty(), "b in the Backlog view");
    filter_to(&mut m, "quiet"); // no tasks
    for k in ["t", "e"] {
        assert!(m.update(key(k)).is_empty(), "{k} with no selected task");
    }
}

/// Runs the one store command of `cmds`.
pub(super) fn work(mut cmds: Vec<Cmd>) -> Msg {
    match cmds.pop() {
        Some(Cmd::Run(work)) if cmds.is_empty() => work(),
        _ => panic!("want one command to run"),
    }
}

fn schedules_tick(cmds: &[Cmd]) -> bool {
    cmds.iter().any(|c| matches!(c, Cmd::After(_, Msg::Tick)))
}

// go: internal/tui TestStaleLoadAfterWriteIsDropped
#[test]
fn test_stale_load_after_write_is_dropped() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down"]); // MAE-1, todo
    let stale = work(m.update(Msg::Tick)); // reads MAE-1 as todo

    let write = work(m.update(key("b")));
    let reload = work(m.update(write));
    let next = m.update(stale);
    assert!(
        schedules_tick(&next),
        "a dropped timer read did not schedule the next tick"
    );
    let next = m.update(reload);
    assert!(
        matches!(next[..], [Cmd::Frame]),
        "the read after a write must schedule the frame timer alone"
    );
    finish(&mut m); // MAE-1 flies to the Backlog tab
    not_on_screen(&m, "MAE-1");

    // A stale read that arrives first is replaced by the fresh one.
    press(&mut m, &["2"]); // MAE-1, MAE-3 in backlog
    let stale = work(m.update(Msg::Tick));
    let write = work(m.update(key("t")));
    let reload = work(m.update(write));
    m.update(reload);
    m.update(stale);
    finish(&mut m); // MAE-1 flies to the Tasks tab
    not_on_screen(&m, "MAE-1 ");
}

/// Writes a shell script that logs its arguments, one per line, then replaces the file named by
/// its last argument with `content` and exits with `code`.
fn fake_editor(dir: &Path, content: &str, code: i32) -> (PathBuf, PathBuf) {
    let argv = dir.join("argv");
    let source = dir.join("content.md");
    fs::write(&source, content).unwrap();
    let script = dir.join("fake-editor");
    let body = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nfor last in \"$@\"; do :; done\ncat '{}' > \"$last\"\nexit {code}\n",
        argv.display(),
        source.display(),
    );
    fs::write(&script, body).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    (script, argv)
}

const EDITED_TASK: &str =
    "---\ntitle: Edited title\nstatus: in-progress\nproject: maestro\n---\n\nNew description.\n";

/// The fixture opened with `editor`, MAE-2 selected.
fn open_with_editor(s: &Store, cfg: &Config, editor: &str) -> Model {
    let mut m = Model::new(s.clone(), cfg.clone(), editor, None);
    start(&mut m, 80, 24);
    m
}

// go: internal/tui TestEditorRoundTrip
#[test]
fn test_editor_round_trip() {
    let (_dir, s, cfg) = fixture();
    let tools = tempfile::tempdir().unwrap();
    let (script, argv) = fake_editor(tools.path(), EDITED_TASK, 0);
    let mut m = open_with_editor(&s, &cfg, &format!("{} --wait", script.display()));

    press_run(&mut m, "e");
    let want = format!("--wait\n{}\n", s.task_path("maestro", "MAE-2").display());
    assert_eq!(fs::read_to_string(argv).unwrap(), want);
    assert_eq!(detail(&m)[0], "Edited title");
    let selected = selected_line(&m);
    assert!(selected.contains("MAE-2") && selected.contains("Edited title"));
}

// go: internal/tui TestEditorFailureShowsError
#[test]
fn test_editor_failure_shows_error() {
    let (_dir, s, cfg) = fixture();
    let tools = tempfile::tempdir().unwrap();
    let (script, _) = fake_editor(tools.path(), EDITED_TASK, 3);
    let mut m = open_with_editor(&s, &cfg, script.to_str().unwrap());
    press_run(&mut m, "e");
    assert_eq!(screen(&m)[2], "error: editor: exit status 3");
    assert_eq!(detail(&m)[0], "Edited title", "did not re-read the store");
}

// go: internal/tui TestEditorDefaultsToVi
#[test]
fn test_editor_defaults_to_vi() {
    let (_dir, s, cfg) = fixture();
    let mut m = open_with_editor(&s, &cfg, "  ");
    let cmds = m.update(key("e"));
    let [Cmd::Exec(editor, _)] = &cmds[..] else {
        panic!("e ran no program");
    };
    assert_eq!(editor.get_program(), "sh");
    let args: Vec<_> = editor.get_args().collect();
    let path = s.task_path("maestro", "MAE-2");
    assert_eq!(
        args,
        [
            "-c".as_ref(),
            "vi \"$1\"".as_ref(),
            "sh".as_ref(),
            path.as_os_str()
        ]
    );
}

#[test]
fn e_edits_a_task_without_a_file_as_a_copy() {
    let (_dir, mut s, cfg) = fixture();
    s.set_task_backend("maestro", MemoryTasks::new(Arc::new(fixed_now)));
    create(&s, &maestro(), "In memory", Status::InProgress);
    let tools = tempfile::tempdir().unwrap();
    let edited = "---\ntitle: Edited title\nstatus: in-progress\n---\n\nNew description.\n";
    let (script, argv) = fake_editor(tools.path(), edited, 0);
    let mut m = open_with_editor(&s, &cfg, script.to_str().unwrap());
    press_run(&mut m, "e");
    assert_eq!(detail(&m)[0], "Edited title");
    assert_eq!(s.get("MAE-1").unwrap().description, "New description.");
    let copy = fs::read_to_string(argv).unwrap();
    assert!(!Path::new(copy.trim()).exists(), "{copy} stays");

    // A copy that cannot be saved stays, and its path shows.
    let (script, _) = fake_editor(tools.path(), "No front matter.\n", 0);
    let mut m = open_with_editor(&s, &cfg, script.to_str().unwrap());
    m.update(Msg::Size(300, 24));
    press_run(&mut m, "e");
    let line = &screen(&m)[2];
    assert!(line.starts_with("error: your edit is in "), "{line}");
    assert_eq!(detail(&m)[0], "Edited title");
    let kept = fs::read_dir(s.home.join(EDITS_DIR)).unwrap().count();
    assert_eq!(kept, 1);
}
