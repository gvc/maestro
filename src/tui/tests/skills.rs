//! g and J show and work only in the projects whose agents have the grilling or the junji skill.

use std::sync::Arc;
use std::time::Duration;

use super::launch::*;
use super::moves::err_line;
use super::*;
use crate::watch::SKILL_INTERVAL;

fn hints(m: &Model) -> String {
    screen(m)[1].clone()
}

/// The fixture opened with the fake launcher after `set` changed its answers, and every check run.
fn open_checked(set: impl Fn(&mut Calls)) -> (TempDir, Arc<Fake>, PrModel) {
    let (dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    set(&mut f.calls());
    let p = start_pr(Model::new(s, cfg, "", Some(f.clone())));
    (dir, f, p)
}

#[test]
fn g_shows_only_in_projects_with_the_grilling_skill() {
    let (_dir, f, mut p) = open_checked(|calls| calls.no_grilling = vec!["maestro".into()]);
    assert_eq!(f.calls().skill_checks, ["maestro", "quiet", "workbench"]);

    press(&mut p.m, &["down"]); // MAE-1, todo
    assert_eq!(
        hints(&p.m),
        "/ project  n new  enter launch  b backlog  P move  D delete  e edit  q quit"
    );
    // There g does nothing and says nothing.
    let before = screen(&p.m);
    press_run(&mut p.m, "g");
    assert_eq!(screen(&p.m), before);
    assert!(f.calls().grilled.is_empty());
    assert!(p.m.launching.is_empty());

    // The key help lists every key, g too.
    press(&mut p.m, &["?"]);
    let help = screen(&p.m);
    assert!(index_of(&help, "launch to grill") < index_of(&help, "launch to plan"));
    press(&mut p.m, &["?"]);

    press(&mut p.m, &["down"]); // WOR-1, todo
    assert!(
        hints(&p.m).contains("enter launch  g grill"),
        "{}",
        hints(&p.m)
    );
    press_run(&mut p.m, "g");
    assert_eq!(f.calls().grilled, ["workbench/WOR-1"]);
}

#[test]
fn j_shows_only_in_projects_with_the_junji_skill() {
    let (_dir, f, mut p) = open_checked(|calls| calls.junji = vec!["maestro".into()]);
    press(&mut p.m, &["down", "down"]); // WOR-1, todo
    assert!(!hints(&p.m).contains("J junji"), "{}", hints(&p.m));
    // There J does nothing and says nothing.
    let before = screen(&p.m);
    press_run(&mut p.m, "J");
    assert_eq!(screen(&p.m), before);
    assert!(f.calls().planned.is_empty() && p.m.launching.is_empty());

    press(&mut p.m, &["up"]); // MAE-1, todo
    assert_eq!(
        hints(&p.m),
        "/ project  n new  enter launch  g grill  J junji  b backlog  P move  e edit"
    );
    let cmds = p.m.update(key("J"));
    assert!(selected_line(&p.m).contains("⠋ launching"));
    run(&mut p.m, cmds, false);
    assert_eq!(f.calls().planned, ["maestro/MAE-1"]);
    assert!(f.calls().launched.is_empty() && f.calls().grilled.is_empty());
    assert!(hints(&p.m).contains("enter focus") && !hints(&p.m).contains("J junji"));

    // A launched task: J refuses.
    press(&mut p.m, &["J"]);
    assert_eq!(
        err_line(&p.m),
        "error: MAE-1 is launched: J plans only at launch; ask its agent in its tab"
    );
    assert_eq!(f.calls().planned.len(), 1);
}

#[test]
fn a_launch_error_names_junji() {
    let (_dir, f, mut p) = open_checked(|calls| calls.junji = vec!["maestro".into()]);
    f.calls().err = Some("rex new: server not running".into());
    press(&mut p.m, &["down"]);
    press_run(&mut p.m, "J");
    assert_eq!(
        err_line(&p.m),
        "error: junji MAE-1: rex new: server not running"
    );
}

#[test]
fn enter_launches_without_the_grilling_skill() {
    let (_dir, f, mut p) = open_checked(|calls| calls.no_grilling = vec!["maestro".into()]);
    press(&mut p.m, &["down"]);
    press_run(&mut p.m, "enter");
    assert_eq!(f.calls().launched, ["maestro/MAE-1"]);
}

#[test]
fn the_keys_wait_for_the_first_check() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    m.skills.clear();
    press(&mut m, &["down"]);
    assert!(!hints(&m).contains("g grill"));
    press(&mut m, &["g"]);
    assert_eq!(
        err_line(&m),
        "error: MAE-1: still looking for the grilling skill: try g again"
    );
    press(&mut m, &["J"]);
    assert_eq!(
        err_line(&m),
        "error: MAE-1: still looking for the junji skill: try J again"
    );
    assert!(f.calls().grilled.is_empty() && f.calls().planned.is_empty());
}

#[test]
fn g_tells_why_the_check_failed() {
    let failed = "claude plugin list: exit status 1";
    let (_dir, f, mut p) = open_checked(|calls| {
        calls.skill_err = Some(failed.into());
        calls.no_grilling = vec!["maestro".into()];
        calls.junji = vec!["maestro".into()];
    });
    press(&mut p.m, &["down"]);
    assert!(!hints(&p.m).contains("g grill"));
    press(&mut p.m, &["g"]);
    assert_eq!(
        err_line(&p.m),
        "error: MAE-1: look for the grilling skill: claude plugin list: exit status 1"
    );

    // The failed check found the junji skill before it failed, so J works.
    assert!(hints(&p.m).contains("J junji"), "{}", hints(&p.m));
    press_run(&mut p.m, "J");
    assert_eq!(f.calls().planned, ["maestro/MAE-1"]);
}

#[test]
fn the_check_runs_again_after_a_while() {
    let (_dir, f, mut p) = open_checked(|calls| calls.no_grilling = vec!["maestro".into()]);
    press(&mut p.m, &["down"]);
    f.calls().no_grilling.clear();
    let tick = |p: &mut PrModel| {
        let cmds = p.m.update(Msg::Tick);
        run(&mut p.m, cmds, true);
    };

    p.advance(SKILL_INTERVAL - Duration::from_secs(1));
    tick(&mut p);
    assert_eq!(f.calls().skill_checks.len(), 3);
    assert!(!hints(&p.m).contains("g grill"));

    p.advance(Duration::from_secs(1));
    tick(&mut p);
    assert_eq!(f.calls().skill_checks.len(), 6);
    assert!(hints(&p.m).contains("g grill"));
}

#[test]
fn a_new_config_folder_is_checked_at_once() {
    let (_dir, f, mut p) = open_checked(|_| ());
    press(&mut p.m, &["down"]);
    assert!(hints(&p.m).contains("g grill"));
    f.calls().skill_checks.clear();
    f.calls().no_grilling = vec!["maestro".into()];

    p.m.config[0].claude_config_dir = "/h/.claude-work".into();
    assert!(
        !hints(&p.m).contains("g grill"),
        "the old answer still counts"
    );
    let cmds = p.m.update(Msg::Tick);
    run(&mut p.m, cmds, true);
    assert_eq!(f.calls().skill_checks, ["maestro"]);
    assert!(!hints(&p.m).contains("g grill"));
}

#[test]
fn archived_projects_are_not_checked() {
    let (_dir, s, mut cfg) = fixture();
    cfg.projects[1].archived = true;
    let f = Arc::new(Fake::new(&s));
    start_pr(Model::new(s, cfg, "", Some(f.clone())));
    assert_eq!(f.calls().skill_checks, ["maestro", "workbench"]);
}
