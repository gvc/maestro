//! Ports of `internal/tui/project_test.go`.

use std::fs;

use super::input::many_projects;
use super::write::{chosen, cursor_is, task_files};
use super::*;
use crate::store::{AgentCli, CONFIG_FILE};
use crate::tui::form::TASK_PROJECT;

/// The lines below the rule.
fn bottom(m: &Model) -> Vec<String> {
    let lines = screen(m);
    lines[lines.len() - m.bottom_rows()..].to_vec()
}

fn filter_text(m: &Model) -> &str {
    &m.form.inputs[TASK_PROJECT].value
}

// go: internal/tui TestFormFiltersProjectsByCodeOrName
#[test]
fn test_form_filters_projects_by_code_or_name() {
    let (_dir, s, mut cfg) = fixture();
    cfg.projects = many_projects();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n"]); // MAE-2 selected: maestro
    type_text(&mut m, "Filtered");
    press(&mut m, &["shift+tab", "shift+tab"]);
    // Every project matches; the window drops dotfiles to show maestro.
    assert_eq!(
        field_text(&m, "Project"),
        "…  EXT extensions-platform  FAS faststore-cloud  MAE maestro  MTR…"
    );

    let steps = [
        ("wor", "workbench", "wor  WOR workbench"), // code
        ("cloud", "faststore-cloud", "cloud  FAS faststore-cloud"), // name
        (
            "fs",
            "faststore-cloud",
            "fs  FAS faststore-cloud  DOT dotfiles",
        ),
    ];
    for (typed, want, line) in steps {
        for _ in 0..filter_text(&m).len() {
            press(&mut m, &["backspace"]);
        }
        type_text(&mut m, typed);
        assert_eq!(chosen(&m), want, "{typed:?}");
        assert_eq!(field_text(&m, "Project"), line, "{typed:?}");
        check_widths(&m, 80, 24);
    }

    press(&mut m, &["right"]); // dotfiles, the second match
    let screen = m.screen();
    let line = screen.iter().find(|l| plain(l).contains("DOT dotfiles"));
    let spans = &line.unwrap().spans;
    let accent: String = spans
        .iter()
        .filter(|sp| sp.style.fg == m.theme.accent.fg && sp.content.trim() != "")
        .map(|sp| sp.content.as_ref())
        .collect();
    assert_eq!(accent, "▌DOTdotfiles▐", "the accent color: {line:?}");
    press(&mut m, &["right"]); // wraps to faststore-cloud
    assert_eq!(chosen(&m), "faststore-cloud");
    press(&mut m, &["tab"]);
    assert_eq!(field(&m, "Project"), [" FAS faststore-cloud"]);

    press_run(&mut m, "enter");
    let task = s.get("FAS-1").unwrap();
    assert_eq!(
        (task.project.as_str(), task.title.as_str()),
        ("faststore-cloud", "Filtered")
    );
}

// go: internal/tui TestFormFilterWithoutMatch
#[test]
fn test_form_filter_without_match() {
    let (_dir, s, cfg) = fixture();
    let before = task_files(&s);
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n"]);
    type_text(&mut m, "Lost");
    press(&mut m, &["shift+tab", "shift+tab"]);
    type_text(&mut m, "zzz");
    assert_eq!(field_text(&m, "Project"), "zzz  no match");
    press(&mut m, &["left", "right"]); // nothing to choose
    assert_eq!(m.form.project, None);
    press(&mut m, &["tab"]);
    assert_eq!(field(&m, "Project"), [" zzz · no match"]);
    assert!(m.update(key("enter")).is_empty(), "enter ran a command");
    index_of(&screen(&m), "│  no project matches \"zzz\" ");
    assert_eq!(task_files(&s), before);

    // Clearing the filter brings back the preselected project. Tab went on to the agent.
    press(
        &mut m,
        &["shift+tab", "backspace", "backspace", "backspace"],
    );
    assert_eq!(chosen(&m), "maestro");
}

// go: internal/tui TestFormFilterTakesPaste
#[test]
fn test_form_filter_takes_paste() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n", "shift+tab", "shift+tab"]);
    m.update(Msg::Paste("qui\n".into()));
    assert_eq!((chosen(&m), filter_text(&m)), ("quiet", "qui "));
}

// go: internal/tui TestFormKeepsTheChosenProjectOnScreen
#[test]
fn test_form_keeps_the_chosen_project_on_screen() {
    let (_dir, s, mut cfg) = fixture();
    cfg.projects = many_projects();
    for cells in [80, 40, 24] {
        let mut m = open(&s, &cfg, cells, 24);
        press(
            &mut m,
            &["n", "shift+tab", "shift+tab", "right", "right", "right"],
        ); // maestro to workbench
        assert_eq!(chosen(&m), "workbench");
        let line = field_text(&m, "Project");
        assert!(line.contains('…'), "{cells}: {line:?}");
        assert!(
            cells < 40 || line.ends_with("WOR workbench"),
            "{cells}: {line:?}"
        );
        check_widths(&m, cells.into(), 24);
    }
}

/// The tabs row gives up the N key, then the ? key, then the names of the other views, to keep a
/// long project name on screen.
// go: internal/tui TestTabsRowMakesRoomForTheFilter
#[test]
fn test_tabs_row_makes_room_for_the_filter() {
    let (_dir, s, mut cfg) = fixture();
    cfg.projects = many_projects();
    cfg.projects.push(project("extensions-platform-v2", "EXV"));
    let short = " 1 Tasks   2   3   4   5   ";
    let both = "N new project  ? keys";
    let tests = [
        (80, format!("{VIEW_TABS}/ extensions-platform-v2")),
        (79, format!("{VIEW_TABS}/ extensions-platform-v2")),
        (
            78,
            format!("{short}/ extensions-platform-v2{}{both}", " ".repeat(6)),
        ),
        (
            66,
            format!("{short}/ extensions-platform-v2{}? keys", " ".repeat(9)),
        ),
        (50, format!("{short}/ extensions-platform-…")),
    ];
    for (cells, want) in tests {
        let mut m = open(&s, &cfg, cells, 24);
        m.set_filter("extensions-platform-v2");
        assert_eq!(screen(&m)[0], want, "width {cells}");
        check_widths(&m, cells.into(), 24);
    }
}

/// The fixture with a user home that holds `code/new-app`, and a `config.yml` with the fixture's
/// projects. The second directory is that user home.
fn project_fixture() -> (TempDir, TempDir, Store, Config) {
    let (dir, mut s, cfg) = fixture();
    let home = tempfile::tempdir().unwrap();
    s.user_home = home.path().to_str().unwrap().into();
    fs::create_dir_all(home.path().join("code/new-app")).unwrap();
    let config = "projects:\n  maestro:\n    repo: /r/maestro\n    prefix: MAE\n  quiet:\n    repo: /r/quiet\n    prefix: QUI\n  workbench:\n    repo: /r/workbench\n    prefix: WOR\n";
    fs::write(s.home.join(CONFIG_FILE), config).unwrap();
    (dir, home, s, cfg)
}

// go: internal/tui TestCreateProjectFromForm
#[test]
fn test_create_project_from_form() {
    let (_dir, home, s, cfg) = project_fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["N"]);
    assert_eq!(
        bottom(&m),
        [
            "› Name         required",
            "  Repo         required, e.g. ~/code/app",
            "  Prefix       optional",
            "  Agent        Claude Code",
            "  Claude dir   optional, e.g. ~/.claude-work",
            "  Permissions  optional, e.g. acceptEdits",
        ]
    );
    check_widths(&m, 80, 24);
    check_widths(&open(&s, &cfg, 24, 12), 24, 12);

    type_text(&mut m, "new-app");
    assert_eq!(bottom(&m)[2], "  Prefix       default NEW");
    // The agent stays Claude Code: typing does not change it.
    for (keys, value) in [
        (&["tab"][..], "~/code/new-app"),
        (&["tab"], "nap"),
        (&["tab"], "codex"),
        (&["tab"], "~/.claude-work"),
        (&["tab"], "acceptEdits"),
    ] {
        press(&mut m, keys);
        type_text(&mut m, value);
    }
    assert_eq!(m.form.agent(), Some(AgentCli::Claude));
    cursor_is(&m, "acceptEdits".len(), 23);
    press_run(&mut m, "enter");

    assert!(!m.form.open(), "form still open: {:?}", screen(&m)[2]);
    let config = fs::read_to_string(s.home.join(CONFIG_FILE)).unwrap();
    assert!(
        config.ends_with("  new-app:\n    repo: ~/code/new-app\n    prefix: NAP\n    claude_config_dir: ~/.claude-work\n    permission_mode: acceptEdits\n"),
        "config.yml =\n{config}"
    );
    let added = m.project("new-app").expect("new-app in the config");
    assert_eq!(
        added.repo,
        home.path().join("code/new-app").to_str().unwrap()
    );
    assert_eq!(added.prefix, "NAP");
    assert_eq!(m.filter, "new-app");
    assert_eq!(screen(&m)[2], "No tasks");

    // n preselects the new project, and its first task gets its prefix.
    press(&mut m, &["n"]);
    assert_eq!(field(&m, "Project"), [" NAP new-app"]);
    type_text(&mut m, "First");
    press_run(&mut m, "enter");
    s.get("NAP-1").unwrap();
    assert!(selected_line(&m).contains("NAP-1"));
}

// go: internal/tui TestProjectFormErrors
#[test]
fn test_project_form_errors() {
    let (_dir, _home, s, cfg) = project_fixture();
    let path = s.home.join(CONFIG_FILE);
    let before = fs::read_to_string(&path).unwrap();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["N"]);

    assert!(m.update(key("enter")).is_empty(), "no name ran a command");
    assert_eq!(screen(&m)[2], "error: name is required");
    type_text(&mut m, "maestro");
    assert!(m.update(key("enter")).is_empty(), "no repo ran a command");
    assert_eq!(screen(&m)[2], "error: repo is required");
    check_widths(&m, 80, 24);

    press(&mut m, &["tab"]);
    type_text(&mut m, "~/code/new-app");
    press_run(&mut m, "enter");
    assert_eq!(
        screen(&m)[2],
        "error: add project maestro: project maestro already exists"
    );
    assert!(m.form.open() && !m.form.busy);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);

    press(&mut m, &["esc"]);
    assert!(!m.form.open());
    assert_eq!(m.config.len(), 3);
}

// go: internal/tui TestFormFilterEditsAtTheCursor
#[test]
fn test_form_filter_edits_at_the_cursor() {
    let (_dir, s, mut cfg) = fixture();
    cfg.projects = many_projects();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n", "shift+tab", "shift+tab"]);
    type_text(&mut m, "test");
    assert_eq!(chosen(&m), "maestro-test");
    press(&mut m, &["alt+left"]);
    type_text(&mut m, "x"); // xtest: only e-x-t-e-n-s-…-t holds it
    assert_eq!(field_text(&m, "Project"), "xtest  EXT extensions-platform");
    field_cursor_is(&m, "Project", 1, 0);
    press(&mut m, &["backspace"]);
    assert_eq!((chosen(&m), filter_text(&m)), ("maestro-test", "test"));
}
