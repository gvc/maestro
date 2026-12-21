//! Tests of the tasks of the built-in project in the TUI. The Go version had no such project, so
//! they port no Go test.

use super::launch::*;
use super::*;
use crate::store::{Launch, RexPane, TEMP_PREFIX, TEMP_PROJECT, temp_dir};

/// The built-in project of store `s`.
fn temp_of(s: &Store) -> Project {
    Project {
        name: TEMP_PROJECT.into(),
        repo: temp_dir(&s.home),
        prefix: TEMP_PREFIX.into(),
        ..Project::default()
    }
}

#[test]
fn a_launched_temp_task_has_its_folder_and_no_pr() {
    let (_dir, f) = new_pr_fixture();
    let s = &f.store;
    let temp = temp_of(s);
    let task = create(s, &temp, "How do I list open ports?", Status::InProgress);
    let folder = s.temp_folder(&task.id);
    s.create_launch(&Launch {
        project: TEMP_PROJECT.into(),
        id: task.id.clone(),
        worktree: folder.clone(),
        rex: RexPane {
            session: "session:t".into(),
            tab: "window:t".into(),
            pane: "block:t".into(),
        },
        ..Launch::default()
    })
    .unwrap();
    let cfg = Config {
        projects: vec![maestro(), temp, workbench()],
        ..Config::default()
    };
    let mut pm = start_pr(Model::new(s.clone(), cfg, "", Some(f.clone())));
    pm.select("TMP-1");
    assert_eq!(work_line(&pm.m), folder);

    // Its PR is never checked, also when its agent turns ready.
    pm.advance(std::time::Duration::from_secs(120));
    s.set_agent("TMP-1", crate::store::AgentState::Ready, "Stop", "s", false)
        .unwrap();
    pm.poll();
    let checks = f.calls().pr_checks.clone();
    assert!(!checks.iter().any(|k| k.ends_with("TMP-1")), "{checks:?}");

    pm.press("p");
    assert_eq!(pm.m.err_text(), "TMP-1 is a temp task: it has no PR");
    pm.press("m");
    assert_eq!(pm.m.err_text(), "TMP-1 is a temp task: it has no PR");
}
