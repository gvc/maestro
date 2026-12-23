//! Tasks that are GitHub issues, beside tasks in files.

use std::fs;

use super::moves::err_line;
use super::*;
use crate::store::{Backend, DELETED_DIR, Launch};
use crate::testkit::github::Github;
use crate::tui::theme::GITHUB_ICON;

const REPO: &str = "gvc/maestro";

/// The project `maestro` keeps its new tasks in issues: MAE-1 and MAE-2 are old files, MAE-1G is an
/// issue of the user, and MAE-2G one of ana, in backlog. The other projects keep theirs in files.
fn issue_fixture() -> (TempDir, Github, Store, Config) {
    let (dir, mut s) = new_store();
    create(&s, &maestro(), "Write the README", Status::Todo);
    create(&s, &maestro(), "Fix the login redirect", Status::InProgress);
    create(&s, &workbench(), "Clean the inbox", Status::Todo);
    let hub = Github::new(&[REPO, "gvc/quiet"]);
    s.gh = hub.client();
    let github = Project {
        backend: Backend::Github,
        issues_repo: REPO.into(),
        ..maestro()
    };
    let cfg = Config {
        projects: vec![github.clone(), project("quiet", "QUI"), workbench()],
        ..Config::default()
    };
    s.open_backends(&cfg);
    create(&s, &github, "Show the issues", Status::Todo);
    hub.open(REPO, "ana", "Sort the issues", "", true);
    s.read_issues("maestro").unwrap();
    s.set_status("MAE-2G", Status::Backlog).unwrap();
    (dir, hub, s, cfg)
}

/// The list lines that show a task.
fn rows(m: &Model) -> Vec<String> {
    let mut lines = screen(m);
    lines.truncate(lines.len() - 4);
    lines.retain(|l| l.contains(" MAE-") || l.contains(" WOR-"));
    lines
}

#[test]
fn an_issue_has_an_icon_and_the_titles_stay_in_line() {
    let (_dir, _hub, s, cfg) = issue_fixture();
    let mut m = open(&s, &cfg, 80, 24);
    let titles = [
        "Fix the login redirect",
        "Write the README",
        "Show the issues",
        "Clean the inbox",
    ];
    for icon in ["⊙", GITHUB_ICON] {
        if icon == GITHUB_ICON {
            m = m.in_rex();
        }
        let shown = rows(&m);
        assert_eq!(shown.len(), 4);
        for (row, title) in shown.iter().zip(titles) {
            let at = row.find(title).unwrap();
            assert_eq!(width(&row[..at]), 13, "{row:?}");
            assert_eq!(row.contains(icon), title == "Show the issues", "{row:?}");
        }
        assert!(
            shown[2].starts_with(&format!("  MAE-1G   {icon} Show the issues ")),
            "{:?}",
            shown[2]
        );
        check_widths(&m, 80, 24);
    }
    // A list without an issue keeps its layout.
    filter_to(&mut m, "workbench");
    assert!(selected_line(&m).contains(" WOR-1    Clean the inbox "));
}

#[test]
fn the_details_show_the_address_of_the_issue() {
    let (_dir, hub, s, cfg) = issue_fixture();
    hub.comment(REPO, 1, "ana", "MEMBER", "Use the old list.");
    s.read_issues("maestro").unwrap();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down", "down"]);
    let url = "https://github.com/gvc/maestro/issues/1";
    assert_eq!(detail(&m)[1], format!("MAE-1G · ○ todo · maestro · {url}"));
    // The time is in the zone of the computer.
    let comment = &detail(&m)[3];
    assert!(comment.ends_with("  @ana: Use the old list."), "{comment}");
    let cells = width(&detail(&m)[1]);
    let size = |cells: usize| Msg::Size(cells.try_into().unwrap(), 24);
    m.update(size(cells - 1));
    assert_eq!(detail(&m)[1], "MAE-1G · ○ todo · maestro · #1");

    // The address is whole or not there, also in the frame of the cyber look.
    for look in ["plain", "cyber"] {
        for cells in 40..100 {
            m.update(size(cells));
            let shown = screen(&m).join("\n");
            let (some, whole) = (shown.contains("https"), shown.contains(url));
            assert_eq!(some, whole, "{look}, {cells} cells:\n{shown}");
            assert!(
                whole || shown.contains("· #1"),
                "{look}, {cells} cells:\n{shown}"
            );
        }
        press(&mut m, &["c"]);
        m.update(Msg::Blur);
        finish(&mut m);
    }
}

#[test]
fn shift_d_asks_and_then_deletes_the_task() {
    let (_dir, hub, s, cfg) = issue_fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down", "D"]); // MAE-1, in a file
    assert_eq!(screen(&m)[1], "delete MAE-1? · y delete  n cancel");
    press(&mut m, &["n"]);
    assert!(m.confirm.is_none() && s.get("MAE-1").is_ok());
    press(&mut m, &["D"]);
    press_run(&mut m, "y");
    assert_eq!(err_line(&m), "");
    not_on_screen(&m, "MAE-1 ");
    assert!(s.home.join(DELETED_DIR).join("maestro/MAE-1.md").exists());

    assert!(selected_line(&m).contains("MAE-1G"));
    press(&mut m, &["D"]);
    assert!(screen(&m)[1].starts_with("delete MAE-1G and close issue #1? · y delete"));
    press_run(&mut m, "y");
    not_on_screen(&m, "MAE-1G");
    assert_eq!(hub.issue(REPO, 1)["state"], "CLOSED");

    press(&mut m, &["2"]);
    press(&mut m, &["D"]);
    assert!(screen(&m)[1].starts_with("take MAE-2G off your list? issue #2 stays open · y"));
    press_run(&mut m, "y");
    not_on_screen(&m, "MAE-2G");
    assert_eq!(hub.issue(REPO, 2)["state"], "OPEN");
}

#[test]
fn a_delete_leaves_the_cursor_in_place() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down", "D"]); // MAE-1
    press_run(&mut m, "y");
    assert!(selected_line(&m).contains("WOR-1 "), "the task below");
    press(&mut m, &["D"]);
    press_run(&mut m, "y");
    assert!(
        selected_line(&m).contains("MAE-2 "),
        "none below: the one above"
    );
}

#[test]
fn shift_d_refuses_a_task_that_somebody_works_on() {
    let (_dir, _hub, s, cfg) = issue_fixture();
    s.create_launch(&Launch {
        project: "maestro".into(),
        id: "MAE-1G".into(),
        branch: "dev/issues".into(),
        ..Launch::default()
    })
    .unwrap();
    let mut m = open(&s, &cfg, 80, 24);
    for (keys, want) in [
        (
            &[][..],
            "error: MAE-2 is in progress: only todo and backlog tasks are deleted",
        ),
        (
            &["down", "down"],
            "error: MAE-1G is launched: only tasks not launched are deleted",
        ),
    ] {
        press(&mut m, keys);
        assert!(!screen(&m)[1].contains("D delete"));
        press(&mut m, &["D"]);
        assert_eq!(err_line(&m), want);
        assert!(m.confirm.is_none());
    }
}

#[test]
fn a_failed_delete_keeps_the_task() {
    let (_dir, hub, s, cfg) = issue_fixture();
    let mut m = open(&s, &cfg, 120, 24);
    press(&mut m, &["down", "down", "D"]);
    hub.fail(Some("error connecting to api.github.com"));
    press_run(&mut m, "y");
    let want = "error: delete MAE-1G: gh api graphql: gh: error connecting";
    assert!(err_line(&m).starts_with(want), "{}", err_line(&m));
    assert!(selected_line(&m).contains("MAE-1G"));
}

#[test]
fn a_task_moves_only_to_a_project_of_its_kind() {
    let (_dir, _hub, mut s, mut cfg) = issue_fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down", "P"]);
    assert_eq!(detail(&m)[0], "› Move to        QUI quiet  WOR workbench");
    press(&mut m, &["esc", "down", "P"]);
    assert_eq!(
        err_line(&m),
        "error: no other project keeps its tasks in GitHub issues"
    );
    assert!(!m.form.open() && !screen(&m)[1].contains("P move"));

    cfg.projects[1].backend = Backend::Github;
    cfg.projects[1].issues_repo = "gvc/quiet".into();
    s.open_backends(&cfg);
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down", "down", "P"]);
    assert_eq!(detail(&m)[0], "› Move to        QUI quiet");
    press_run(&mut m, "enter");
    assert_eq!(err_line(&m), "");
    assert!(selected_line(&m).contains("QUI-1"), "{}", selected_line(&m));
}

/// `plugins:` in `config.yml` turns the GitHub plugin off and on again, with no restart.
#[test]
fn the_issues_go_while_the_github_plugin_is_off() {
    let (dir, _hub, s, cfg) = issue_fixture();
    let mut m = open(&s, &cfg, 80, 24);
    let write_config = |plugins: &str| {
        let config = format!(
            "projects:\n  maestro:\n    repo: /r/maestro\n    prefix: MAE\n    backend: github\n    \
             issues_repo: {REPO}\n  quiet:\n    repo: /r/quiet\n    prefix: QUI\n  workbench:\n    \
             repo: /r/workbench\n    prefix: WOR\n{plugins}"
        );
        fs::write(dir.path().join("config.yml"), config).unwrap();
    };
    let shown = |m: &Model| rows(m).iter().any(|r| r.contains("MAE-1G"));
    assert!(shown(&m));

    write_config("plugins:\n  github:\n    enabled: false\n");
    // The first read takes the config, and the next one lists with it.
    refresh(&mut m);
    refresh(&mut m);
    assert!(!shown(&m));
    assert!(
        rows(&m).iter().any(|r| r.contains("MAE-1 ")),
        "the files stay"
    );
    let err = err_line(&m);
    let why = "error: project maestro keeps its tasks in GitHub issues, and plugin github is";
    assert!(err.starts_with(why), "{err}");

    write_config("");
    refresh(&mut m);
    refresh(&mut m);
    assert!(shown(&m));
    assert_eq!(err_line(&m), "");
}
