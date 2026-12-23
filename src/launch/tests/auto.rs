//! `maestro start`: the projects that allow it, its limit and the rules that its agents get.

use super::*;
use crate::plugin::{AUTO, Plugins};
use crate::store::{self, CONFIG_FILE, Launch};

/// The launcher's environment, with a `config.yml` that ends with `plugins` and a project that
/// allows `auto_agents` started tasks.
fn env(auto_agents: i64, plugins: &str) -> Env {
    let mut e = Env::new();
    e.project.auto_agents = auto_agents;
    let config = format!("projects:\n  maestro:\n    repo: /r\n{plugins}");
    fs::write(e.store.home.join(CONFIG_FILE), config).unwrap();
    fs::create_dir(Path::new(&e.project.repo).join("scripts")).unwrap();
    for guide in ["AGENTS.md", "QA.md", "REVIEW.md", "scripts/agent-check"] {
        commit(&e.project.repo, guide, "Text.\n");
    }
    e
}

fn error(e: &Env, id: &str) -> String {
    let got = e.launcher.launch_auto(CTX, &e.project, id);
    got.unwrap_err().to_string()
}

#[test]
fn a_started_task_gets_the_auto_rules_and_the_mark() {
    let e = env(1, "");
    let task = e.task("Fix the redirect", "From a call.", Status::Backlog);
    let rec = e.launcher.launch_auto(CTX, &e.project, &task.id).unwrap();
    assert!(rec.auto);
    assert!(e.store.get_launch("maestro", &task.id).unwrap().auto);
    assert_eq!(e.status(&task.id), Status::InProgress);

    let calls = e.rex.calls();
    let args = calls.iter().find(|c| c[0] == "new").unwrap();
    let rules = Plugins::builtin()
        .get(AUTO)
        .unwrap()
        .rules(&task.id, MAESTRO_BIN);
    let want = prompt(&task, &rec.branch, MAESTRO_BIN) + &rules;
    assert!(args.iter().any(|a| a.contains(&want)), "{args:?}");
}

#[test]
fn a_launch_by_the_user_has_no_mark_and_takes_no_place() {
    let e = env(1, "");
    let (mine, other) = (
        e.task("Mine", "", Status::Todo),
        e.task("Other", "", Status::Todo),
    );
    let plugins = Plugins::builtin();
    let auto = plugins.get(AUTO).unwrap();
    let rec = e
        .launcher
        .launch_with(CTX, &e.project, &mine.id, auto)
        .unwrap();
    assert!(!rec.auto);
    e.launcher.launch_auto(CTX, &e.project, &other.id).unwrap();
}

#[test]
fn a_project_allows_no_start_by_default() {
    let mut e = env(0, "");
    let task = e.task("Task", "", Status::Todo);
    assert_eq!(
        error(&e, &task.id),
        "project maestro lets only you launch tasks: set its auto_agents in config.yml"
    );
    e.project.auto_agents = 1;
    e.project.archived = true;
    assert_eq!(error(&e, &task.id), "project maestro is archived");
    assert_eq!(e.status(&task.id), Status::Todo);
    assert!(e.rex.calls().is_empty());
}

#[test]
fn no_start_in_a_repository_that_does_not_guide_an_agent() {
    let mut e = env(1, "");
    let task = e.task("Task", "", Status::Todo);
    // The files count on the default branch, not in the checkout of the user.
    git(&e.project.repo, &["rm", "-q", "--cached", "QA.md"]);
    git(&e.project.repo, &["mv", "scripts/agent-check", "check"]);
    let name = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
    git(
        &e.project.repo,
        &[&name[..], &["commit", "-q", "-m", "less"]].concat(),
    );
    assert_eq!(
        error(&e, &task.id),
        "the repository of project maestro has no QA.md, scripts/agent-check on its default \
         branch, as of the last fetch: launch MAE-1 yourself"
    );
    assert_eq!(e.status(&task.id), Status::Todo);
    assert!(e.rex.calls().is_empty());
    // The user can.
    e.launcher.launch(CTX, &e.project, &task.id).unwrap();

    // A temp task has no repository.
    e.project = Project {
        name: store::TEMP_PROJECT.into(),
        repo: store::temp_dir(&e.store.home),
        prefix: store::TEMP_PREFIX.into(),
        auto_agents: 1,
        ..Project::default()
    };
    let temp = e.task("Quick", "", Status::Todo);
    e.launcher.launch_auto(CTX, &e.project, &temp.id).unwrap();
}

#[test]
fn no_start_without_the_plugin() {
    let e = env(1, "plugins:\n  auto:\n    enabled: false\n");
    let task = e.task("Task", "", Status::Todo);
    assert_eq!(error(&e, &task.id), "the plugin auto is not on");
    assert!(e.rex.calls().is_empty());
}

#[test]
fn the_limit_counts_the_started_tasks_that_are_not_done_or_asleep() {
    let e = env(1, "");
    let first = e.task("First", "", Status::Todo);
    let second = e.task("Second", "", Status::Todo);
    // Started tasks of another project take no place here.
    let elsewhere = Launch {
        project: "other".into(),
        id: "OTH-1".into(),
        auto: true,
        ..Launch::default()
    };
    e.store.create_launch(&elsewhere).unwrap();
    e.launcher.launch_auto(CTX, &e.project, &first.id).unwrap();

    assert_eq!(
        error(&e, &second.id),
        "MAE-2 stays in its list: 1 of 1 started tasks of project maestro are open: MAE-1"
    );
    assert_eq!(e.status(&second.id), Status::Todo);
    assert!(e.store.get_launch("maestro", &second.id).is_err());
    // The open task itself says why it cannot start again.
    assert!(error(&e, &first.id).contains("only todo and backlog tasks launch"));

    // A done task counts no more, also before its cleanup.
    e.store.set_status(&first.id, Status::Done).unwrap();
    e.launcher.launch_auto(CTX, &e.project, &second.id).unwrap();

    let third = e.task("Third", "", Status::Todo);
    assert!(error(&e, &third.id).starts_with("MAE-3 stays"));
    e.store
        .update_launch("maestro", &second.id, |r| {
            r.asleep = true;
            Ok(())
        })
        .unwrap();
    e.launcher.launch_auto(CTX, &e.project, &third.id).unwrap();
}

/// Two jobs that start tasks at the same moment do not both take the last place.
#[test]
fn starts_at_the_same_time_keep_the_limit() {
    let e = env(1, "");
    let ids: Vec<String> = (0..4)
        .map(|i| e.task(&format!("Task {i}"), "", Status::Todo).id)
        .collect();
    let started = std::thread::scope(|s| {
        let runs: Vec<_> = ids
            .iter()
            .map(|id| s.spawn(|| e.launcher.launch_auto(CTX, &e.project, id).is_ok()))
            .collect();
        runs.into_iter()
            .map(|r| r.join().unwrap())
            .filter(|ok| *ok)
            .count()
    });
    assert_eq!(started, 1);
}
