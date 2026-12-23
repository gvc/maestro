//! The keys of the plugins: the built-in ones, those of the user, and those that `config.yml`
//! turns off.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use super::launch::*;
use super::moves::err_line;
use super::*;
use crate::plugin::RESERVED_KEYS;
use crate::tui::model::VIEWS;

fn hints(m: &Model) -> String {
    screen(m)[1].clone()
}

/// Writes the plugin `name` of the user under the maestro home `home`.
fn add_plugin(home: &Path, name: &str, key: &str, skill: &str) {
    let dir = home.join("plugins").join(name);
    fs::create_dir_all(&dir).unwrap();
    let mut manifest =
        format!("key: {key}\nlabel: {name}\nverb: reviews\nhelp: launch to {name}\n");
    if !skill.is_empty() {
        manifest += &format!("skill: {skill}\n");
    }
    fs::write(dir.join("plugin.yml"), manifest).unwrap();
    fs::write(dir.join("rules.md"), "Review rules: {{id}}.\n").unwrap();
}

/// Writes a `config.yml` with the projects of the fixture and `plugins`.
fn write_config(home: &Path, plugins: &str) {
    let config = format!(
        "projects:\n  maestro:\n    repo: /r/maestro\n    prefix: MAE\n  quiet:\n    repo: /r/quiet\n    \
         prefix: QUI\n  workbench:\n    repo: /r/workbench\n    prefix: WOR\n{plugins}"
    );
    fs::write(home.join("config.yml"), config).unwrap();
}

/// The fixture with the fake launcher, opened after `set_up` changed its home, with every check
/// run and MAE-1 selected.
fn open_home(set_up: impl Fn(&Path)) -> (TempDir, Arc<Fake>, PrModel) {
    let (dir, s, cfg) = fixture();
    set_up(dir.path());
    let f = Arc::new(Fake::new(&s));
    let mut p = start_pr(Model::new(s, cfg, "", Some(f.clone())));
    press(&mut p.m, &["down"]); // MAE-1, todo
    (dir, f, p)
}

#[test]
fn a_plugin_of_the_user_has_its_key() {
    let (_dir, f, mut p) = open_home(|home| add_plugin(home, "review", "r", ""));
    assert_eq!(
        hints(&p.m),
        "n new  enter launch  g grill  A auto  r review  b backlog  P move  e edit"
    );
    press(&mut p.m, &["?"]);
    let help = screen(&p.m);
    assert!(index_of(&help, "launch to plan") < index_of(&help, "launch to review"));
    press(&mut p.m, &["?"]);

    press_run(&mut p.m, "r");
    assert_eq!(f.calls().with, ["review:maestro/MAE-1"]);
    press(&mut p.m, &["r"]);
    assert_eq!(
        err_line(&p.m),
        "error: MAE-1 is launched: r reviews only at launch; ask its agent in its tab"
    );
}

#[test]
fn a_plugin_needs_its_skill_only_when_it_names_one() {
    let (_dir, f, mut p) = open_home(|home| add_plugin(home, "review", "r", "code-review"));
    assert!(!hints(&p.m).contains("r review"), "{}", hints(&p.m));
    assert_eq!(
        f.calls().sought[0],
        ["code-review", "grilling", "junji"],
        "one check looks for every skill"
    );
    press_run(&mut p.m, "r");
    assert!(f.calls().with.is_empty() && p.m.launching.is_empty());
}

#[test]
fn config_turns_a_plugin_off() {
    let (_dir, f, mut p) = open_home(|home| {
        write_config(home, "plugins:\n  junji:\n    enabled: false\n");
        add_plugin(home, "jot", "J", "");
    });
    f.calls().junji = vec!["maestro".into()];
    // The key of junji is free for another plugin.
    assert!(
        hints(&p.m).contains("g grill  A auto  J jot"),
        "{}",
        hints(&p.m)
    );
    press(&mut p.m, &["?"]);
    let help = screen(&p.m).join("\n");
    assert!(!help.contains("launch to plan") && help.contains("launch to jot"));
    press(&mut p.m, &["?"]);
    press_run(&mut p.m, "J");
    assert!(f.calls().planned.is_empty());
    assert_eq!(f.calls().with, ["jot:maestro/MAE-1"]);
}

#[test]
fn no_skill_check_runs_when_no_plugin_needs_a_skill() {
    let (_dir, f, p) = open_home(|home| {
        write_config(
            home,
            "plugins:\n  junji:\n    enabled: false\n  grilling:\n    enabled: false\n",
        );
    });
    assert!(f.calls().skill_checks.is_empty());
    assert_eq!(
        hints(&p.m),
        "/ project  n new  enter launch  A auto  b backlog  P move  D delete  e edit"
    );
}

#[test]
fn a_bad_plugin_shows_its_error() {
    let (dir, _f, mut p) = open_home(|home| {
        write_config(home, "plugins:\n  junij:\n    enabled: false\n");
    });
    assert_eq!(
        err_line(&p.m),
        "error: config.yml: plugins: no plugin named junij"
    );
    assert!(hints(&p.m).contains("g grill"));

    write_config(dir.path(), "");
    add_plugin(dir.path(), "merge", "m", "");
    refresh(&mut p.m);
    assert_eq!(
        err_line(&p.m),
        "error: plugin merge: key m is one of maestro's own"
    );
}

#[test]
fn the_plugins_stay_while_config_cannot_be_read() {
    let (dir, _f, mut p) = open_home(|home| add_plugin(home, "review", "r", ""));
    assert!(hints(&p.m).contains("r review"));
    fs::write(dir.path().join("config.yml"), "projects: [").unwrap();
    refresh(&mut p.m);
    assert!(err_line(&p.m).starts_with("error: "), "{}", err_line(&p.m));
    assert!(hints(&p.m).contains("r review"), "{}", hints(&p.m));
}

#[test]
fn the_reserved_keys_hold_the_keys_of_the_views() {
    for view in &VIEWS {
        assert!(RESERVED_KEYS.contains(view.key), "view key {}", view.key);
        if let Some((key, ..)) = &view.move_key {
            assert!(RESERVED_KEYS.contains(key), "move key {key}");
        }
    }
}

#[test]
fn a_launches_an_agent_that_works_alone_in_every_project() {
    let (_dir, f, mut p) = open_home(|_| {});
    assert!(hints(&p.m).contains("A auto"), "{}", hints(&p.m));
    press_run(&mut p.m, "A");
    assert_eq!(f.calls().with, ["auto:maestro/MAE-1"]);
    press(&mut p.m, &["A"]);
    assert_eq!(
        err_line(&p.m),
        "error: MAE-1 is launched: A works alone only at launch; ask its agent in its tab"
    );
}
