//! Tests of `maestro new`. The Go version had no such command, so they port no Go test and the
//! parity ledger does not list them.

use std::collections::BTreeSet;
use std::io;

use super::*;

/// A home whose `config.yml` holds the projects maestro (MAE) and faststore-build (FSBU).
fn new_configured_env() -> Env {
    let e = new_env();
    fs::write(
        Path::new(&e.home).join(store::CONFIG_FILE),
        "projects:\n  maestro:\n    repo: /r\n  faststore-build:\n    repo: /f\n    prefix: FSBU\n",
    )
    .unwrap();
    e
}

impl Env {
    /// Runs `maestro new` with `args` and returns the task whose ID it printed.
    fn new_task(&self, stdin: &str, args: &[&str]) -> Task {
        let (code, out, err_out) = self.run(stdin, &[&["new"], args].concat());
        assert!(
            code == 0 && err_out.is_empty(),
            "{args:?}: exit {code}, stderr {err_out:?}"
        );
        let id = out.strip_suffix('\n').expect("the ID ends its line");
        self.store.get(id).unwrap()
    }

    fn tasks(&self) -> Vec<Task> {
        let (tasks, err) = self.store.list();
        assert!(err.is_none(), "list: {err:?}");
        tasks
    }
}

#[test]
fn creates_a_todo_task_and_prints_its_id() {
    let e = new_configured_env();
    let task = e.new_task(
        "Keep the query.\n\n## Checklist\n\n- [ ] Add a test\n",
        &["maestro", "Fix: the login redirect", "-"],
    );
    assert_eq!(task.id, "MAE-1");
    assert_eq!(task.project, "maestro");
    assert_eq!(task.title, "Fix: the login redirect");
    assert_eq!(task.status, Status::Todo);
    assert_eq!(task.description, "Keep the query.");
    assert_eq!(task.checklist.len(), 1, "checklist = {:?}", task.checklist);
    assert_eq!(e.new_task("", &["maestro", "Next"]).id, "MAE-2");
}

#[test]
fn options_work_in_any_place() {
    let e = new_configured_env();
    for args in [
        ["--backlog", "-", "maestro", "Later"],
        ["maestro", "--backlog", "Later", "-"],
        ["maestro", "Later", "-", "--backlog"],
    ] {
        let task = e.new_task("Why.\n", &args);
        assert_eq!(task.status, Status::Backlog, "{args:?}");
        assert_eq!(task.title, "Later", "{args:?}");
        assert_eq!(task.description, "Why.", "{args:?}");
    }
}

#[test]
fn agent_picks_the_cli_of_the_task() {
    let e = new_configured_env();
    let task = e.new_task("", &["maestro", "--agent", "codex", "Port it"]);
    assert_eq!(
        (task.title.as_str(), task.agent),
        ("Port it", Some(AgentCli::Codex))
    );
    // The project's CLI makes no override.
    let task = e.new_task("", &["maestro", "Plain", "--agent", "claude"]);
    assert_eq!(task.agent, None);
    for (args, in_stderr) in [
        (
            &["new", "maestro", "Task", "--agent"][..],
            "--agent needs a CLI",
        ),
        (
            &["new", "maestro", "Task", "--agent", "gemini"],
            r#"unknown agent "gemini": want claude, codex or opencode"#,
        ),
    ] {
        let (code, out, err_out) = e.run("", args);
        assert!(
            code == 2 && out.is_empty() && err_out.contains(in_stderr),
            "{args:?}: exit {code}, stdout {out:?}, stderr {err_out:?}"
        );
    }
    assert_eq!(e.tasks().len(), 2);
}

#[test]
fn takes_the_name_or_the_prefix_of_the_project() {
    let e = new_configured_env();
    for project in ["faststore-build", "FSBU", "fsbu", "FastStore-Build"] {
        let task = e.new_task("", &[project, "Task"]);
        assert_eq!(task.project, "faststore-build", "{project}");
    }
}

/// An agent's shell can hold stdin open for ever, so a read that nobody asked for would hang.
#[test]
fn reads_stdin_only_on_request() {
    let e = new_configured_env();
    let (stdin, _open) = io::pipe().unwrap();
    let (mut out, mut err_out) = (Vec::new(), Vec::new());
    let args = ["new", "MAE", "Task"];
    let code = main(&args, stdin, &mut out, &mut err_out, |k| e.getenv(k));
    assert_eq!((code, out.as_slice()), (0, &b"MAE-1\n"[..]), "{err_out:?}");

    let task = e.new_task("Not asked for.", &["MAE", "Task"]);
    assert_eq!(task.description, "");
}

#[test]
fn parallel_runs_get_their_own_ids() {
    let e = new_configured_env();
    const N: usize = 10;
    let ids: BTreeSet<String> = thread::scope(|s| {
        let runs: Vec<_> = (0..N)
            .map(|i| {
                let e = &e;
                s.spawn(move || e.new_task("", &["MAE", &format!("Task {i}")]).id)
            })
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    assert_eq!(ids.len(), N, "ids = {ids:?}");
    assert_eq!(e.tasks().len(), N);
}

#[test]
fn errors_create_no_task() {
    let e = new_configured_env();
    let tests: &[(&[&str], i32, &str)] = &[
        (&["new"], 2, "needs a project and a title"),
        (&["new", "maestro"], 2, "needs a project and a title"),
        (&["new", "maestro", "Fix", "it"], 2, "title as one argument"),
        (&["new", "maestro", " "], 2, "title is empty"),
        (
            &["new", "maestro", "--help"],
            2,
            r#"unknown option "--help""#,
        ),
        (&["new", "maestro", "Two\nlines"], 1, "single line"),
        (
            &["new", "faststore", "Task"],
            1,
            r#"no project in config.yml has the name or prefix "faststore""#,
        ),
    ];
    for (args, want_code, in_stderr) in tests {
        let (code, out, err_out) = e.run("", args);
        assert!(
            code == *want_code && out.is_empty() && err_out.contains(in_stderr),
            "{args:?}: exit {code}, stdout {out:?}, stderr {err_out:?}"
        );
    }
    assert!(e.tasks().is_empty(), "tasks = {:?}", e.tasks());

    let (code, _, err_out) = new_env().run("", &["new", "maestro", "Task"]);
    assert!(
        code == 1
            && err_out.contains(r#"no project in config.yml has the name or prefix "maestro""#),
        "no config.yml: exit {code}, stderr {err_out:?}"
    );
}

#[test]
fn the_built_in_project_takes_tasks_without_a_config() {
    let e = new_env();
    let task = e.new_task("", &["temp", "How do I list open ports?"]);
    assert_eq!((task.id.as_str(), task.project.as_str()), ("TMP-1", "temp"));
    assert_eq!(e.new_task("", &["tmp", "Next"]).id, "TMP-2");
    assert!(!Path::new(&e.home).join(store::CONFIG_FILE).exists());
}

#[test]
fn names_the_task_when_its_id_cannot_be_printed() {
    struct Closed;
    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let e = new_configured_env();
    let mut err_out = Vec::new();
    let args = ["new", "MAE", "Task"];
    let code = main(&args, Cursor::new(""), Closed, &mut err_out, |k| {
        e.getenv(k)
    });
    let err_out = String::from_utf8(err_out).unwrap();
    assert!(
        code == 1 && err_out.starts_with("maestro: created MAE-1: write /dev/stdout: "),
        "exit {code}, stderr {err_out:?}"
    );
}

#[test]
fn an_archived_project_takes_no_task() {
    let e = new_env();
    let config = "projects:\n  maestro:\n    repo: /r\n    archived: true\n";
    fs::write(Path::new(&e.home).join(store::CONFIG_FILE), config).unwrap();
    let (code, out, err_out) = e.run("", &["new", "MAE", "Task"]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert_eq!(
        err_out,
        "maestro: project maestro is archived: restore it in the TUI first\n"
    );
    assert!(e.tasks().is_empty());
}
