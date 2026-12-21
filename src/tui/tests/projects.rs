//! Tests of the Projects view. The Go version had no such view, so they port no Go test.

use std::fs;

use super::launch::{Fake, open_with_launcher};
use super::recover::record;
use super::*;
use crate::store::{AgentCli, CONFIG_FILE, Cleanup, load_config};
use crate::tui::projects::{ProjectColumns, project_columns};
use crate::tui::theme::MIDORI_DARK;

/// The projects of [`fixture`] in a `config.yml`, with old-app, which is archived and has one todo
/// task. The second directory is the user home: it holds the repos.
fn projects_fixture() -> (TempDir, TempDir, Store, Config) {
    let (dir, mut s, _) = fixture();
    let home = tempfile::tempdir().unwrap();
    s.user_home = home.path().to_str().unwrap().into();
    for repo in ["maestro", "old-app", "quiet", "workbench", "new-app"] {
        fs::create_dir_all(home.path().join("code").join(repo)).unwrap();
    }
    create(&s, &project("old-app", "OLD"), "Old work", Status::Todo); // OLD-1
    let config = "projects:
  maestro:
    repo: ~/code/maestro  # this one
    prefix: MAE
    model: sonnet
  old-app:
    repo: ~/code/old-app
    archived: true
  quiet:
    repo: ~/code/quiet
  workbench:
    repo: ~/code/workbench
";
    fs::write(s.home.join(CONFIG_FILE), config).unwrap();
    let cfg = load_config(&s.home, &s.user_home).unwrap();
    (dir, home, s, cfg)
}

fn read_config(s: &Store) -> String {
    fs::read_to_string(s.home.join(CONFIG_FILE)).unwrap()
}

fn select(m: &mut Model, name: &str) {
    press(m, &["up"; 10]);
    for _ in 0..m.config.len() {
        if selected_line(m).contains(&format!(" {name} ")) {
            return;
        }
        press(m, &["down"]);
    }
    panic!("{name} is not in the list");
}

#[test]
fn projects_view_lists_the_active_and_the_archived_projects() {
    let (_dir, _home, s, cfg) = projects_fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["5"]);
    let lines = screen(&m);
    assert_eq!(
        lines[1],
        "/ project  ↑↓ select  n new  e edit  a archive  q quit"
    );
    let order = [
        "● Active 4",
        "MAE      maestro ",
        "QUI      quiet ",
        "TMP      temp ",
        "WOR      workbench ",
        "◌ Archived 1",
        "OLD      old-app ",
    ]
    .map(|want| index_of(&lines, want));
    assert!(order.is_sorted(), "order: {order:?}");
    let row = selected_line(&m);
    assert!(
        row.contains("~/code/maestro ") && row.ends_with("  3 open"),
        "{row:?}"
    );
    assert_eq!(
        detail(&m),
        [
            "maestro",
            "MAE · ● active · ~/code/maestro",
            "model sonnet · done tasks stay 7 days",
            "◐ 1 in progress · ○ 1 todo · ◌ 1 backlog · ✓ 1 done",
        ]
    );
    super::theme::check_colors(&m, &MIDORI_DARK);

    select(&mut m, "quiet");
    assert_eq!(detail(&m)[3], "No tasks");
    // The built-in project shows its folder.
    select(&mut m, "temp");
    let place = &detail(&m)[1];
    assert!(
        place.starts_with("TMP · ● active · built-in · /"),
        "{place:?}"
    );
    select(&mut m, "old-app");
    assert_eq!(detail(&m)[1], "OLD · ◌ archived · ~/code/old-app");
    assert!(screen(&m)[1].contains("a restore"), "{:?}", screen(&m)[1]);

    // The project filter applies here too.
    filter_to(&mut m, "workbench");
    not_on_screen(&m, "maestro");
    assert!(selected_line(&m).contains("workbench"));
}

/// The keys of a task do nothing on a project, and a archives only in the Projects view.
#[test]
fn keys_of_the_other_rows_do_nothing() {
    let (_dir, _home, s, cfg) = projects_fixture();
    let before = read_config(&s);
    let mut m = open(&s, &cfg, 80, 24);
    for view in ["1", "2", "3", "4"] {
        press(&mut m, &[view]);
        assert!(m.update(key("a")).is_empty(), "a in view {view}");
    }
    press(&mut m, &["5"]);
    for k in ["enter", "g", "p", "m", "s", "d", "D", "b", "t", "P"] {
        assert!(m.update(key(k)).is_empty(), "{k} ran a command");
        assert!(!m.form.open() && m.confirm.is_none(), "{k} asked something");
        assert_eq!(m.err_text(), "", "{k}");
    }
    assert_eq!(read_config(&s), before);
}

#[test]
fn a_archives_and_restores_the_selected_project() {
    let (_dir, _home, s, cfg) = projects_fixture();
    let before = read_config(&s);
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["5"]);
    select(&mut m, "workbench");
    press_run(&mut m, "a");
    assert!(
        read_config(&s).ends_with("  workbench:\n    repo: ~/code/workbench\n    archived: true\n"),
        "config.yml =\n{}",
        read_config(&s)
    );
    let lines = screen(&m);
    assert!(index_of(&lines, "◌ Archived 2") < index_of(&lines, "WOR "));
    assert!(selected_line(&m).contains("workbench"), "it stays selected");

    // The selection does not jump back when the user moved on before the write returned.
    let cmds = m.update(key("a"));
    press(&mut m, &["up"]);
    let moved = selected_line(&m);
    run(&mut m, cmds, false);
    assert_eq!(selected_line(&m), moved);
    select(&mut m, "workbench");
    press_run(&mut m, "a");

    // Its tasks leave the task views, and the forms do not offer it.
    press(&mut m, &["1"]);
    not_on_screen(&m, "WOR-1");
    not_on_screen(&m, "OLD-1");
    index_of(&screen(&m), "MAE-1 ");
    assert_eq!(m.projects(), ["maestro", "quiet", "temp"]);
    for k in ["n", "P"] {
        press(&mut m, &[k]);
        if k == "n" {
            press(&mut m, &["shift+tab", "shift+tab"]); // from the title to the project
        }
        type_text(&mut m, "work");
        assert_eq!(m.form.project, None, "{k} offers an archived project");
        press(&mut m, &["esc"]);
        press(&mut m, &["down"]); // MAE-1, which can move
    }
    assert!(s.get("WOR-1").is_ok(), "the task file is gone");

    press(&mut m, &["5"]);
    select(&mut m, "workbench");
    press_run(&mut m, "a");
    assert_eq!(read_config(&s), before);
    press(&mut m, &["1"]);
    index_of(&screen(&m), "WOR-1 ");
}

/// Archiving the project of the filter shows every project again.
#[test]
fn archiving_the_filtered_project_clears_the_filter() {
    let (_dir, _home, s, cfg) = projects_fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["5"]);
    filter_to(&mut m, "quiet");
    press_run(&mut m, "a");
    assert_eq!(m.filter, "");
    assert!(selected_line(&m).contains("quiet"));
    index_of(&screen(&m), "◌ Archived 2");
}

#[test]
fn a_project_with_a_launched_task_is_not_archived() {
    let (_dir, _home, s, cfg) = projects_fixture();
    let before = read_config(&s);
    record(&s, "MAE-2", 2, Cleanup::default());
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["5"]);
    press_run(&mut m, "a");
    assert_eq!(
        m.err_text(),
        "archive maestro: it has launched tasks: MAE-2"
    );
    assert_eq!(read_config(&s), before);
    assert!(!m.archived("maestro"));
}

/// The launch record of a task that launches may not be on disk yet.
#[test]
fn a_project_with_a_task_that_launches_is_not_archived() {
    let (_dir, _home, s, cfg) = projects_fixture();
    let mut m = open_with_launcher(&s, &cfg, Arc::new(Fake::new(&s)));
    press(&mut m, &["down", "enter", "5"]); // MAE-1, whose launch does not return
    assert!(m.update(key("a")).is_empty());
    assert_eq!(m.err_text(), "MAE-1 is launching");
}

/// A hand edit can archive a project whose agents run. They stay in sight.
#[test]
fn a_launched_task_of_an_archived_project_shows() {
    let (_dir, _home, s, mut cfg) = projects_fixture();
    record(&s, "MAE-2", 2, Cleanup::default());
    cfg.projects[0].archived = true;
    let m = open(&s, &cfg, 80, 24);
    index_of(&screen(&m), "MAE-2 ");
    not_on_screen(&m, "MAE-1 ");
}

#[test]
fn e_edits_the_selected_project() {
    let (_dir, home, s, cfg) = projects_fixture();
    let before = read_config(&s);
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["5", "e"]);
    assert_eq!(
        screen(&m)[1],
        "edit maestro · tab field  ←/→ cursor  enter save  esc cancel"
    );
    let form = |m: &Model| {
        let lines = screen(m);
        lines[lines.len() - 7..].to_vec()
    };
    assert_eq!(
        form(&m),
        [
            "› Repo         ~/code/maestro",
            "  Prefix       MAE",
            "  Agent        Claude Code",
            "  Claude dir   optional, e.g. ~/.claude-work",
            "  Permissions  optional, e.g. acceptEdits",
            "  Model        sonnet",
            "  Keep done    optional, days in the Done view, default 7",
        ]
    );
    check_widths(&m, 80, 24);

    // Nothing changed, so nothing is written.
    press_run(&mut m, "enter");
    assert!(!m.form.open());
    assert_eq!(read_config(&s), before);

    press(&mut m, &["e", "ctrl+w"]); // the word before the cursor: the folder name
    press(&mut m, &["backspace"; 20]);
    type_text(&mut m, "~/code/new-app");
    press(&mut m, &["tab", "ctrl+w"]);
    assert_eq!(form(&m)[1], "› Prefix       default MAE");
    type_text(&mut m, "mst");
    press(&mut m, &["tab", "tab", "tab"]); // past the agent and the Claude dir
    type_text(&mut m, "acceptEdits");
    press(&mut m, &["tab", "ctrl+w", "tab"]);
    type_text(&mut m, "30");
    press_run(&mut m, "enter");
    assert_eq!(m.err_text(), "");
    assert!(!m.form.open());
    let want = before.replace(
        "    repo: ~/code/maestro  # this one\n    prefix: MAE\n    model: sonnet\n",
        "    repo: ~/code/new-app  # this one\n    prefix: MST\n    permission_mode: acceptEdits\n    keep_done_days: 30\n",
    );
    assert_eq!(read_config(&s), want);
    let repo = home.path().join("code/new-app");
    assert_eq!(m.project("maestro").unwrap().repo, repo.to_str().unwrap());
    assert!(selected_line(&m).contains("MST      maestro "));
    assert_eq!(
        detail(&m)[2],
        "model opus · permissions acceptEdits · done tasks stay 30 days"
    );

    // Old tasks keep their IDs. A new one gets the new prefix.
    press(&mut m, &["1", "n"]);
    type_text(&mut m, "First");
    press_run(&mut m, "enter");
    assert_eq!(s.get("MST-1").unwrap().project, "maestro");
    s.get("MAE-1").unwrap();
}

#[test]
fn the_agent_of_a_project_is_picked_in_its_form_and_new_tasks_follow_it() {
    let field_keys_line = |m: &Model| screen(m)[1].clone();
    let (_dir, _home, s, cfg) = projects_fixture();
    let before = read_config(&s);
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["5", "e", "tab", "tab"]); // to the agent
    assert_eq!(
        field_keys_line(&m),
        "edit maestro · tab field  ←/→ agent  enter save  esc cancel"
    );
    type_text(&mut m, "opencode"); // typing changes nothing
    press(&mut m, &["backspace"]);
    assert_eq!(m.form.agent(), Some(AgentCli::Claude));
    press(&mut m, &["right"]);
    let lines = screen(&m);
    let agent = lines.iter().find(|l| l.starts_with("› Agent")).unwrap();
    assert_eq!(
        agent.trim_end(),
        "› Agent        Claude Code  Codex  opencode"
    );
    // The fields that only Claude Code reads say so.
    assert!(
        lines
            .iter()
            .any(|l| l == "  Claude dir   unused: Claude Code reads it"),
        "{lines:?}"
    );
    press_run(&mut m, "enter");
    assert_eq!(m.err_text(), "");
    let want = before.replace(
        "    model: sonnet\n",
        "    model: sonnet\n    agent: codex\n",
    );
    assert_eq!(read_config(&s), want);
    assert_eq!(m.project("maestro").unwrap().agent, AgentCli::Codex);
    assert_eq!(
        detail(&m)[2],
        "Codex · model sonnet · done tasks stay 7 days"
    );

    // A new task of maestro runs Codex, unless the user picks another CLI.
    press(&mut m, &["1", "n"]);
    type_text(&mut m, "First");
    assert_eq!(m.form.agent(), Some(AgentCli::Codex));
    press(&mut m, &["shift+tab", "shift+tab", "right"]); // the project: quiet, which runs Claude Code
    assert_eq!(m.form.agent(), Some(AgentCli::Claude));
    press(&mut m, &["left", "tab", "right"]); // back to maestro, then opencode
    assert_eq!(m.form.agent(), Some(AgentCli::Opencode));
    press(&mut m, &["shift+tab", "right"]); // quiet: the choice stays
    assert_eq!(m.form.agent(), Some(AgentCli::Opencode));
    press_run(&mut m, "enter");
    assert_eq!(m.err_text(), "");
    let t = s.list().0.into_iter().find(|t| t.title == "First").unwrap();
    assert_eq!(
        (t.project.as_str(), t.agent),
        ("quiet", Some(AgentCli::Opencode))
    );
    // The details name a CLI other than Claude Code.
    assert!(selected_line(&m).contains("First"), "{}", selected_line(&m));
    assert!(
        detail(&m)[1].contains(" · quiet · opencode"),
        "{:?}",
        detail(&m)[1]
    );
}

#[test]
fn edit_form_errors_keep_the_form_open() {
    let (_dir, _home, s, cfg) = projects_fixture();
    let before = read_config(&s);
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["5", "e"]);
    press(&mut m, &["shift+tab"]);
    type_text(&mut m, "soon");
    assert!(m.update(key("enter")).is_empty());
    assert_eq!(m.err_text(), "keep done must be a number of days");
    press(&mut m, &["ctrl+w", "tab"]);
    press(&mut m, &["backspace"; 20]);
    assert!(m.update(key("enter")).is_empty());
    assert_eq!(m.err_text(), "repo is required");
    type_text(&mut m, "~/nowhere");
    press_run(&mut m, "enter");
    assert_eq!(
        m.err_text(),
        "edit maestro: repo ~/nowhere is not a directory"
    );
    assert!(m.form.open() && !m.form.busy);
    press(&mut m, &["esc"]);
    assert!(!m.form.open());
    assert_eq!(read_config(&s), before);
}

/// In the Projects view the new project is selected in the list of all of them. The other views
/// filter by it.
#[test]
fn n_adds_a_project() {
    let (_dir, _home, s, cfg) = projects_fixture();
    for (view, filter) in [("5", ""), ("1", "new-app")] {
        let before = read_config(&s);
        let mut m = open(&s, &cfg, 80, 24);
        press(&mut m, &[view, if view == "5" { "n" } else { "N" }]);
        assert!(screen(&m)[1].starts_with("new project"), "{view}");
        type_text(&mut m, "new-app");
        press(&mut m, &["tab"]);
        type_text(&mut m, "~/code/new-app");
        press_run(&mut m, "enter");
        assert_eq!(m.err_text(), "", "{view}");
        assert_eq!(m.filter, filter, "{view}");
        press(&mut m, &["5"]);
        assert!(selected_line(&m).contains("new-app"), "{view}");
        fs::write(s.home.join(CONFIG_FILE), before).unwrap();
    }
}

#[test]
fn new_task_needs_an_active_project() {
    let (_dir, _home, s, mut cfg) = projects_fixture();
    for p in &mut cfg.projects {
        p.archived = true;
    }
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n"]);
    assert!(!m.form.open());
    assert_eq!(
        m.err_text(),
        "every project is archived: 5, then a restores one"
    );
}

#[test]
fn projects_view_without_rows_says_why() {
    let (_dir, s, _) = fixture();
    let mut m = open(&s, &Config::default(), 80, 24);
    press(&mut m, &["5"]);
    assert_eq!(screen(&m)[2], "No projects");
    assert_eq!(screen(&m)[1], "/ project  ↑↓ select  n new  q quit");
    assert!(m.update(key("e")).is_empty() && !m.form.open());
    filter_to(&mut m, "maestro"); // tasks on disk, no config
    assert_eq!(screen(&m)[2], "maestro is not in config.yml");
}

#[test]
fn projects_view_fits_every_size() {
    let (_dir, _home, s, cfg) = projects_fixture();
    for (w, h) in [(120, 40), (64, 14), (50, 12), (40, 10), (24, 10)] {
        let mut m = open(&s, &cfg, w, h);
        for look in ["plain", "cyber"] {
            press(&mut m, &["5"]);
            for _ in 0..cfg.projects.len() {
                let shown = screen(&m).join("\n");
                let name = &m.selected.project[..4];
                assert!(shown.contains(name), "{look} {w}x{h}: no {name}\n{shown}");
                check_widths(&m, w.into(), h.into());
                press(&mut m, &["down"]);
            }
            press(&mut m, &["c"]);
            finish(&mut m);
        }
    }
    let cols = |name, repo, open| ProjectColumns { name, repo, open };
    assert_eq!(project_columns(80, 12), cols(12, 45, 8));
    assert_eq!(project_columns(80, 60), cols(24, 33, 8));
    assert_eq!(project_columns(40, 12), cols(19, 0, 8));
    assert_eq!(project_columns(24, 12), cols(13, 0, 0));
}

/// Changes `config.yml` as an editor, or another maestro, does.
fn change_config(s: &Store, from: &str, to: &str) {
    let config = read_config(s);
    assert!(config.contains(from), "no {from:?} in:\n{config}");
    fs::write(s.home.join(CONFIG_FILE), config.replace(from, to)).unwrap();
}

#[test]
fn a_change_of_config_yml_shows_without_a_restart() {
    let (_dir, _home, s, cfg) = projects_fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["5"]);
    change_config(
        &s,
        "  workbench:\n",
        "  new-app:\n    repo: ~/code/new-app\n  workbench:\n",
    );
    refresh(&mut m);
    let lines = screen(&m);
    index_of(&lines, "● Active 5");
    index_of(&lines, "NEW      new-app ");
}

#[test]
fn a_change_of_config_yml_waits_for_the_open_form() {
    let (_dir, _home, s, cfg) = projects_fixture();
    let mut m = open(&s, &cfg, 80, 24);
    filter_to(&mut m, "workbench");
    press(&mut m, &["n"]);
    type_text(&mut m, "Sort the inbox");
    // It comes before workbench, so the place of workbench in the config changes.
    change_config(
        &s,
        "  old-app:\n",
        "  new-app:\n    repo: ~/code/new-app\n  old-app:\n",
    );
    refresh(&mut m);
    press_run(&mut m, "enter");
    assert!(selected_line(&m).contains("WOR-2"), "{}", selected_line(&m));
    refresh(&mut m);
    assert!(m.config.iter().any(|p| p.name == "new-app"));
}

#[test]
fn a_config_yml_with_an_error_keeps_the_projects() {
    let (_dir, _home, s, cfg) = projects_fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["5"]);
    change_config(&s, "    prefix: MAE\n", "    prefix: mae\n");
    refresh(&mut m);
    let lines = screen(&m);
    index_of(&lines, "error: ");
    index_of(&lines, "MAE      maestro ");
}

#[test]
fn the_folder_of_the_built_in_project_cannot_change() {
    let (_dir, _home, s, cfg) = projects_fixture();
    let before = read_config(&s);
    let mut m = open(&s, &cfg, 120, 40);
    press(&mut m, &["5"]);
    select(&mut m, "temp");
    press(&mut m, &["e"]);
    let folder = s.tilde(&crate::store::temp_dir(&s.home));
    let repo = format!("› Repo         {folder}");
    assert!(screen(&m).contains(&repo), "{:?}", screen(&m));
    type_text(&mut m, "x");
    press(&mut m, &["backspace", "ctrl+w", "alt+backspace"]);
    m.update(Msg::Paste("/elsewhere".into()));
    assert!(
        screen(&m).contains(&repo),
        "the folder changed: {:?}",
        screen(&m)
    );

    // The other fields change, and the first change writes the entry.
    press(&mut m, &["tab", "tab", "tab", "tab", "tab"]); // to the model
    type_text(&mut m, "haiku");
    press_run(&mut m, "enter");
    assert_eq!(m.err_text(), "");
    assert_eq!(
        read_config(&s),
        format!("{before}  temp:\n    prefix: TMP\n    model: haiku\n")
    );
    assert_eq!(m.project("temp").unwrap().model, "haiku");
}
