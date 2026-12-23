//! Tests of the prompt files in the maestro home. The Go version had none, so they port no Go test.

use super::*;
use crate::launch::{PROMPTS_DIR, write_missing_prompts};
use crate::store::IssueRef;

fn write(home: &Path, name: &str, text: &str) {
    let dir = home.join(PROMPTS_DIR);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(name), text).unwrap();
}

#[test]
fn a_launch_uses_the_prompt_of_the_user() {
    let e = Env::new();
    write(
        &e.store.home,
        "task.md",
        "Be brief.\n\n{{task}}\n\nRun {{maestro}} waiting {{id}} on {{branch}}.\n\n\n",
    );
    // The braces of a task are text, not placeholders.
    let task = e.task("Fix the {{title}}", "Keep {{branch}}.", Status::Todo);
    let rec = e.launcher.launch(CTX, &e.project, &task.id).unwrap();
    assert_eq!(
        *e.claude.runs()[0].args.last().unwrap(),
        format!(
            "Be brief.\n\nWork on task MAE-1 of the project maestro: Fix the {{{{title}}}}\n\n\
             Keep {{{{branch}}}}.\n\nRun '{MAESTRO_BIN}' waiting MAE-1 on {}.\n",
            rec.branch
        )
    );
}

#[test]
fn a_bad_prompt_stops_the_launch_before_it_changes_anything() {
    let e = Env::new();
    let task = e.task("Fix the login redirect", "", Status::Todo);
    for (text, want) in [
        ("{{task}} {{brnch}}", "unknown placeholder {{brnch}}"),
        ("{{task}} {{id", "{{ without }}"),
        ("Do the work.", "no {{task}}"),
    ] {
        write(&e.store.home, "task.md", text);
        let err = e.launcher.launch(CTX, &e.project, &task.id).unwrap_err();
        let err = err.to_string();
        assert!(
            err.contains("prompts/task.md: ") && err.contains(want),
            "{err}"
        );
    }
    assert!(!Path::new(&e.worktree()).exists());
    assert_eq!(e.status(&task.id), Status::Todo);
    assert!(e.rex.calls().is_empty());
}

#[test]
fn an_issue_gets_the_rules_of_the_user_for_its_repository() {
    let e = Env::new();
    write(&e.store.home, "task.md", "{{task}}");
    write(&e.store.home, "issue.md", "Close #{{number}} at {{url}}.");
    write(&e.store.home, "issue-other-repo.md", "\n");
    let mut task = e.task("Sort", "", Status::Todo);
    let prompts = Prompts::load(&e.store.home).unwrap();
    let mut text = |in_repo| {
        task.issue = Some(IssueRef {
            number: 57,
            url: "https://github.com/o/r/issues/57".into(),
            mine: true,
            in_repo,
        });
        prompts.task(&task, "b", MAESTRO_BIN)
    };
    let plain = "Work on task MAE-1 of the project maestro: Sort\n";
    let rules = "Close #57 at https://github.com/o/r/issues/57.\n";
    assert_eq!(text(true), format!("{plain}{rules}"));
    assert_eq!(text(false), plain);
}

#[test]
fn missing_prompts_are_written_and_edited_ones_stay() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), "task.md", "Mine: {{task}}\n");
    write_missing_prompts(home.path()).unwrap();
    let dir = home.path().join(PROMPTS_DIR);
    let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
    assert_eq!(read("task.md"), "Mine: {{task}}\n");
    assert_eq!(read("temp.md"), include_str!("../../../prompts/temp.md"));
    let mut names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["issue-other-repo.md", "issue.md", "task.md", "temp.md"]
    );
    // The files that maestro writes load.
    Prompts::load(home.path()).unwrap();
}
