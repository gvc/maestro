//! Ports of `internal/cli/cli_test.go`.

mod differential;
mod new;
mod tui;

use std::fs;
use std::io::Cursor;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::thread;

use tempfile::TempDir;

use super::*;
use crate::store::{AgentState, Project, Task};
use crate::testkit;

/// A maestro home in a temporary directory, and a store on it.
struct Env {
    _dir: TempDir,
    home: String,
    store: Store,
}

fn new_env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_str().unwrap().to_owned();
    let store = Store::new(&home);
    Env {
        _dir: dir,
        home,
        store,
    }
}

impl Env {
    fn getenv(&self, k: &str) -> String {
        match k {
            store::HOME_ENV => self.home.clone(),
            "HOME" => "/nonexistent-user-home".into(),
            _ => String::new(),
        }
    }

    /// Runs the command line with `args` and `stdin`; returns the exit code, stdout and stderr.
    fn run(&self, stdin: &str, args: &[&str]) -> (i32, String, String) {
        let (mut out, mut err_out) = (Vec::new(), Vec::new());
        let code = main(
            args,
            Cursor::new(stdin.to_owned()),
            &mut out,
            &mut err_out,
            |k| self.getenv(k),
        );
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err_out).unwrap(),
        )
    }

    fn create(&self, project: &str, prefix: &str, title: &str) -> Task {
        let p = Project {
            name: project.into(),
            repo: "/r".into(),
            prefix: prefix.into(),
            ..Project::default()
        };
        self.store
            .create(&p, title, "", Status::InProgress)
            .unwrap()
    }

    /// Returns the agents of the store.
    fn agents(&self) -> Vec<store::Agent> {
        let (agents, err) = self.store.agents();
        assert!(err.is_none(), "agents: {err:?}");
        agents
    }
}

// go: internal/cli TestCommentFromArgs
#[test]
fn test_comment_from_args() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    let (code, out, err_out) = e.run(
        "",
        &[
            "comment",
            &task.id,
            "PR",
            "opened:",
            "https://example.test/pr/3",
        ],
    );
    assert!(
        code == 0 && out.is_empty() && err_out.is_empty(),
        "exit {code}, stdout {out:?}, stderr {err_out:?}"
    );
    let got = e.store.get(&task.id).unwrap();
    assert!(
        got.comments.len() == 1 && got.comments[0].text == "PR opened: https://example.test/pr/3",
        "comments = {:?}",
        got.comments
    );
}

#[test]
fn setup_writes_the_missing_prompts_and_keeps_the_others() {
    let e = new_env();
    let prompts = Path::new(&e.home).join("prompts");
    let names = ["task.md", "temp.md"];
    let lines = |what: [&str; 2]| -> String {
        let lines = what.iter().zip(names);
        lines
            .map(|(what, name)| format!("{what} {}\n", prompts.join(name).display()))
            .collect()
    };
    assert_eq!(
        e.run("", &["setup"]),
        (0, lines(["wrote"; 2]), String::new())
    );

    // A second run restores a deleted file and leaves an edited one alone.
    fs::write(prompts.join("task.md"), "Mine: {{task}}\n").unwrap();
    fs::remove_file(prompts.join("temp.md")).unwrap();
    let want = lines(["kept", "wrote"]);
    assert_eq!(e.run("", &["setup"]), (0, want, String::new()));
    let task = fs::read_to_string(prompts.join("task.md")).unwrap();
    assert_eq!(task, "Mine: {{task}}\n");

    // An error in an edited file shows now, not at the next launch.
    fs::write(prompts.join("task.md"), "Do it.\n").unwrap();
    let (code, _, err) = e.run("", &["setup"]);
    assert!(code == 1 && err.contains("task.md: no {{task}}"), "{err}");

    let (code, _, err) = e.run("", &["setup", "now"]);
    assert!(
        code == 2 && err.contains("setup takes no arguments"),
        "{err}"
    );
}

// go: internal/cli TestCommentFromStdin
#[test]
fn test_comment_from_stdin() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    let summary = "## Summary\n\n- fixed the bug\n- added a test\n";
    let (code, _, err_out) = e.run(summary, &["comment", &task.id]);
    assert_eq!(code, 0, "stderr {err_out:?}");
    let got = e.store.get(&task.id).unwrap();
    assert!(
        got.comments.len() == 1 && got.comments[0].text == summary.trim(),
        "comments = {:?}",
        got.comments
    );
}

// go: internal/cli TestDone
#[test]
fn test_done() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    for _ in 0..2 {
        // done twice is still success
        let (code, _, err_out) = e.run("", &["done", &task.id]);
        assert_eq!(code, 0, "stderr {err_out:?}");
    }
    let got = e.store.get(&task.id).unwrap();
    assert_eq!(got.status, Status::Done);
}

/// A review that reaches gh is tested with a fake gh, in the tests of the launcher.
#[test]
fn review_needs_a_launched_task() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    for (args, want_code, want) in [
        (
            &["review"][..],
            2,
            "maestro: review needs exactly one task ID\n",
        ),
        (
            &["review", &task.id, "MAE-2"],
            2,
            "maestro: review needs exactly one task ID\n",
        ),
        (&["review", "MAE-99"], 1, "maestro: unknown task MAE-99\n"),
        (&["review", &task.id], 1, "maestro: MAE-1 is not launched\n"),
    ] {
        let (code, out, err_out) = e.run("", args);
        assert!(
            code == want_code && out.is_empty() && err_out.starts_with(want),
            "{args:?}: exit {code}, stdout {out:?}, stderr {err_out:?}"
        );
    }
}

#[test]
fn open_needs_a_link_to_a_launched_task() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    let link = format!("maestro://task/{}", task.id);
    for (args, want_code, want) in [
        (&["open"][..], 2, "maestro: open needs exactly one URL\n"),
        (
            &["open", &link, &link],
            2,
            "maestro: open needs exactly one URL\n",
        ),
        (
            &["open", "MAE-1"],
            2,
            "maestro: \"MAE-1\" is not a maestro://task/<ID> URL\n",
        ),
        (
            &["open", "https://task/MAE-1"],
            2,
            "maestro: \"https://task/MAE-1\" is not a maestro://task/<ID> URL\n",
        ),
        (
            &["open", "maestro://session/MAE-1"],
            2,
            "maestro: \"maestro://session/MAE-1\" is not a maestro://task/<ID> URL\n",
        ),
        (
            &["open", "maestro://task/mae-1"],
            2,
            "maestro: \"maestro://task/mae-1\" is not a maestro://task/<ID> URL\n",
        ),
        (
            &["open", "maestro://task/MAE-1?x=1"],
            2,
            "maestro: \"maestro://task/MAE-1?x=1\" is not a maestro://task/<ID> URL\n",
        ),
        (
            &["open", "maestro://task/MAE-99"],
            1,
            "maestro: unknown task MAE-99\n",
        ),
        (&["open", &link], 1, "maestro: MAE-1 is not launched\n"),
        // The scheme is not case sensitive, and a trailing slash is allowed.
        (
            &["open", "MAESTRO://task/MAE-1/"],
            1,
            "maestro: MAE-1 is not launched\n",
        ),
    ] {
        let (code, out, err_out) = e.run("", args);
        assert!(
            code == want_code && out.is_empty() && err_out.starts_with(want),
            "{args:?}: exit {code}, stdout {out:?}, stderr {err_out:?}"
        );
    }
}

#[test]
fn start_needs_a_project_that_allows_it() {
    let e = new_env();
    let p = Project {
        name: "maestro".into(),
        repo: "/r".into(),
        prefix: "MAE".into(),
        ..Project::default()
    };
    e.store.create(&p, "Task", "", Status::Todo).unwrap();
    let config = |projects: &str| {
        fs::write(Path::new(&e.home).join(store::CONFIG_FILE), projects).unwrap();
    };
    let check = |args: &[&str], want_code: i32, want: &str| {
        let (code, out, err_out) = e.run("", args);
        assert!(
            code == want_code && out.is_empty() && err_out.starts_with(want),
            "{args:?}: exit {code}, stdout {out:?}, stderr {err_out:?}"
        );
    };
    check(
        &["start"],
        2,
        "maestro: start needs exactly one task ID\nusage:",
    );
    config("projects:\n  other:\n    repo: /o\n");
    check(
        &["start", "MAE-1"],
        1,
        "maestro: project maestro is not in config.yml\n",
    );
    config("projects:\n  maestro:\n    repo: /r\n");
    check(&["start", "MAE-9"], 1, "maestro: unknown task MAE-9\n");
    check(
        &["start", "MAE-1"],
        1,
        "maestro: project maestro lets only you launch tasks: set its auto_agents in config.yml\n",
    );
    assert_eq!(e.store.get("MAE-1").unwrap().status, Status::Todo);
}

/// A browser or Terminal opens a link outside Rex, where `PATH` has no rex.
#[test]
fn open_shows_the_tab_without_rex_in_path() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    e.store
        .create_launch(&store::Launch {
            project: "maestro".into(),
            id: task.id.clone(),
            rex: store::RexPane {
                session: "session:1".into(),
                tab: "window:2".into(),
                pane: "block:3".into(),
            },
            ..store::Launch::default()
        })
        .unwrap();
    let user_home = tempfile::tempdir().unwrap();
    let rex = user_home.path().join(rex::INSTALLED);
    let dir = rex.parent().unwrap();
    fs::create_dir_all(dir).unwrap();
    fs::write(&rex, testkit::FAKE_TOOL).unwrap();
    fs::set_permissions(&rex, fs::Permissions::from_mode(0o755)).unwrap();

    let mut err_out = Vec::new();
    let code = main(
        &["open", "maestro://task/MAE-1"],
        Cursor::new(String::new()),
        Vec::new(),
        &mut err_out,
        |k| match k {
            "HOME" => user_home.path().to_str().unwrap().into(),
            "PATH" => "/usr/bin:/bin".into(),
            _ => e.getenv(k),
        },
    );
    assert_eq!(code, 0, "stderr {:?}", String::from_utf8_lossy(&err_out));
    assert_eq!(
        testkit::read_calls(dir),
        [
            &["window", "focus", "-s", "session:1", "window:2"][..],
            &[
                "do",
                "session.select",
                "--timeout=5s",
                "session_id=session:1",
                "window_id=window:2"
            ],
        ]
    );
}

// go: internal/cli TestParallelCommentsOnTwoTasks
#[test]
fn test_parallel_comments_on_two_tasks() {
    let e = new_env();
    let a = e.create("maestro", "MAE", "A");
    let b = e.create("other", "OTH", "B");
    const N: usize = 10;
    let codes: Vec<i32> = thread::scope(|s| {
        let mut handles = Vec::new();
        for i in 0..N {
            for id in [&a.id, &b.id] {
                let e = &e;
                handles.push(
                    s.spawn(move || e.run("", &["comment", id, &format!("{id} note {i}")]).0),
                );
            }
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for code in codes {
        assert_eq!(code, 0, "a comment exited {code}");
    }
    for id in [&a.id, &b.id] {
        let got = e.store.get(id).unwrap();
        assert_eq!(got.comments.len(), N, "{id} comments");
        for c in &got.comments {
            assert!(
                c.text.starts_with(&format!("{id} note ")),
                "{id} holds a foreign comment {:?}",
                c.text
            );
        }
    }
}

// go: internal/cli TestCheck
#[test]
fn test_check() {
    let e = new_env();
    let p = Project {
        name: "maestro".into(),
        repo: "/r".into(),
        prefix: "MAE".into(),
        ..Project::default()
    };
    let task = e
        .store
        .create(&p, "Task", "Do it.", Status::InProgress)
        .unwrap();
    let path = e.store.task_path("maestro", &task.id);
    let before = fs::read_to_string(&path).unwrap();
    let with_list = before + "\n## Checklist\n\n- [ ] First\n- [ ] Second\n";
    fs::write(&path, &with_list).unwrap();
    for _ in 0..2 {
        // ticking twice is still success
        let (code, out, err_out) = e.run("", &["check", &task.id, "2"]);
        assert!(
            code == 0 && out.is_empty() && err_out.is_empty(),
            "exit {code}, stdout {out:?}, stderr {err_out:?}"
        );
    }
    let after = fs::read_to_string(&path).unwrap();
    assert_eq!(after, with_list.replacen("- [ ] Second", "- [x] Second", 1));
    let (code, _, err_out) = e.run("", &["check", &task.id, "3"]);
    assert!(
        code == 1 && err_out.contains("no checklist item 3: the checklist has 2"),
        "item 3: exit {code}, stderr {err_out:?}"
    );
}

// go: internal/cli TestErrors
#[test]
fn test_errors() {
    let e = new_env();
    e.create("maestro", "MAE", "Task");
    let tests: &[(&str, &str, &[&str], i32, &str)] = &[
        (
            "unknown ID",
            "",
            &["comment", "MAE-99", "hi"],
            1,
            "unknown task MAE-99",
        ),
        (
            "unknown ID on done",
            "",
            &["done", "MAE-99"],
            1,
            "unknown task MAE-99",
        ),
        ("malformed ID", "", &["done", "mae-1"], 1, "invalid task ID"),
        (
            "empty comment",
            "  \n",
            &["comment", "MAE-1"],
            2,
            "comment text is empty",
        ),
        ("comment without ID", "", &["comment"], 2, "needs a task ID"),
        ("done without ID", "", &["done"], 2, "exactly one task ID"),
        (
            "check without number",
            "",
            &["check", "MAE-1"],
            2,
            "needs a task ID and an item number",
        ),
        (
            "check with a bad number",
            "",
            &["check", "MAE-1", "0"],
            2,
            r#"item number "0""#,
        ),
        (
            "check unknown ID",
            "",
            &["check", "MAE-99", "1"],
            1,
            "unknown task MAE-99",
        ),
        (
            "unknown command",
            "",
            &["frobnicate"],
            2,
            r#"unknown command "frobnicate""#,
        ),
    ];
    for (name, stdin, args, want_code, in_stderr) in tests {
        let (code, _, err_out) = e.run(stdin, args);
        assert!(
            code == *want_code && err_out.contains(in_stderr),
            "{name}: exit {code}, stderr {err_out:?}; want exit {want_code} with {in_stderr:?}"
        );
    }
}

// go: internal/cli TestHelp
#[test]
fn test_help() {
    let e = new_env();
    let (code, out, _) = e.run("", &["--help"]);
    assert!(
        code == 0 && out.contains("maestro comment <ID>") && out.contains("maestro waiting <ID>"),
        "exit {code}, stdout {out:?}"
    );
}

/// A Stop payload with the fields the Claude Code hooks reference lists.
const STOP_PAYLOAD: &str = r#"{"session_id":"abc123","transcript_path":"/u/.claude/projects/x/abc123.jsonl",
"cwd":"/r/maestro","permission_mode":"default","hook_event_name":"Stop","stop_hook_active":false,
"last_assistant_message":"Done."}"#;

// go: internal/cli TestHookWritesAgentState
#[test]
fn test_hook_writes_agent_state() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    let (code, out, err_out) = e.run(STOP_PAYLOAD, &["hook", &task.id]);
    assert!(
        code == 0 && out.is_empty() && err_out.is_empty(),
        "exit {code}, stdout {out:?}, stderr {err_out:?}"
    );
    let path = Path::new(&e.home)
        .join("agents")
        .join("maestro")
        .join(format!("{}.json", task.id));
    let data = fs::read_to_string(&path).unwrap_or_else(|err| panic!("no state file: {err}"));
    let agents = e.agents();
    assert_eq!(agents.len(), 1, "agents = {agents:?} (file {data})");
    let a = &agents[0];
    assert!(
        a.id == task.id
            && a.state == AgentState::Ready
            && a.event == "Stop"
            && a.session_id == "abc123",
        "agent = {a:?}"
    );

    let prompt = r#"{"session_id":"abc123","hook_event_name":"UserPromptSubmit","prompt":"go on"}"#;
    let (code, out, err_out) = e.run(prompt, &["hook", &task.id]);
    assert!(
        code == 0 && out.is_empty(),
        "exit {code}, stdout {out:?}, stderr {err_out:?}"
    );
    let agents = e.agents();
    assert!(
        agents.len() == 1 && agents[0].state == AgentState::Working,
        "after prompt: {agents:?}"
    );
}

// go: internal/cli TestWaitingMakesTheTurnEndWaiting
#[test]
fn test_waiting_makes_the_turn_end_waiting() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    let state = |step: &str| {
        let agents = e.agents();
        assert_eq!(agents.len(), 1, "{step}: agents = {agents:?}");
        agents[0].state.clone()
    };
    let hook = |payload: &str| {
        let (code, out, err_out) = e.run(payload, &["hook", &task.id]);
        assert!(
            code == 0 && out.is_empty() && err_out.is_empty(),
            "{payload}: exit {code}, stdout {out:?}, stderr {err_out:?}"
        );
    };
    hook(r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash"}"#);
    let (code, out, err_out) = e.run("", &["waiting", &task.id]);
    assert!(
        code == 0 && out.is_empty() && err_out.is_empty(),
        "waiting: exit {code}, stdout {out:?}, stderr {err_out:?}"
    );
    hook(r#"{"session_id":"s","hook_event_name":"PostToolUse","tool_name":"Bash"}"#);
    hook(STOP_PAYLOAD);
    assert_eq!(state("Stop"), AgentState::Waiting, "after waiting and Stop");
    hook(r#"{"session_id":"s","hook_event_name":"UserPromptSubmit","prompt":"yes"}"#);
    assert_eq!(
        state("UserPromptSubmit"),
        AgentState::Working,
        "after the answer"
    );
    hook(STOP_PAYLOAD);
    assert_eq!(
        state("second Stop"),
        AgentState::Ready,
        "after the next turn"
    );

    for args in [&["waiting"][..], &["waiting", &task.id, "MAE-2"]] {
        let (code, _, err_out) = e.run("", args);
        assert!(
            code == 2 && err_out.contains("usage:"),
            "{args:?}: exit {code}, stderr {err_out:?}; want a usage error"
        );
    }
    let (code, _, err_out) = e.run("", &["waiting", "MAE-99"]);
    assert!(
        code == 1 && err_out.starts_with("maestro: "),
        "unknown task: exit {code}, stderr {err_out:?}"
    );
}

// go: internal/cli TestHookIgnoresUnmappedEvents
#[test]
fn test_hook_ignores_unmapped_events() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    for payload in [
        r#"{"session_id":"s","hook_event_name":"SessionEnd","reason":"other"}"#,
        r#"{"session_id":"s","hook_event_name":"Notification","notification_type":"auth_success"}"#,
        r#"{"session_id":"s","hook_event_name":"SessionStart","source":"compact"}"#,
    ] {
        let (code, out, err_out) = e.run(payload, &["hook", &task.id]);
        assert!(
            code == 0 && out.is_empty() && err_out.is_empty(),
            "{payload}: exit {code}, stdout {out:?}, stderr {err_out:?}"
        );
    }
    let agents_dir = Path::new(&e.home).join("agents");
    assert!(
        fs::metadata(&agents_dir).is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound),
        "unmapped events wrote state"
    );
}

/// Exit 2 from a hook blocks Claude Code (a prompt, a tool call, or the agent's stop), so every
/// hook failure exits 1 and writes no stdout.
// go: internal/cli TestHookFailuresExitOne
#[test]
fn test_hook_failures_exit_one() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    let tests: &[(&str, &str, &[&str])] = &[
        ("no ID", STOP_PAYLOAD, &["hook"]),
        ("two IDs", STOP_PAYLOAD, &["hook", &task.id, "MAE-2"]),
        ("bad ID", STOP_PAYLOAD, &["hook", "../x"]),
        ("unknown task", STOP_PAYLOAD, &["hook", "MAE-99"]),
        ("empty payload", "", &["hook", &task.id]),
        ("not JSON", "Stop", &["hook", &task.id]),
    ];
    for (name, stdin, args) in tests {
        let (code, out, err_out) = e.run(stdin, args);
        assert!(
            code == 1
                && out.is_empty()
                && err_out.starts_with("maestro: ")
                && !err_out.contains("usage:"),
            "{name}: exit {code}, stdout {out:?}, stderr {err_out:?}"
        );
    }
}

impl Env {
    /// Runs the command line as [`Env::run`] does, with `MAESTRO_TASK` set to `task`.
    fn run_in_task(&self, task: &str, stdin: &str, args: &[&str]) -> (i32, String, String) {
        let (mut out, mut err_out) = (Vec::new(), Vec::new());
        let code = main(
            args,
            Cursor::new(stdin.to_owned()),
            &mut out,
            &mut err_out,
            |k| match k {
                crate::agents::TASK_ENV => task.to_owned(),
                _ => self.getenv(k),
            },
        );
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err_out).unwrap(),
        )
    }
}

/// Codex and opencode hooks name the CLI, and the task through `MAESTRO_TASK` or the worktree.
#[test]
fn hooks_of_codex_and_opencode() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    let state = || {
        let agents = e.agents();
        assert_eq!(agents.len(), 1, "{agents:?}");
        (agents[0].state.clone(), agents[0].session_id.clone())
    };
    let ok = |(code, out, err_out): (i32, String, String)| {
        assert!(
            code == 0 && out.is_empty() && err_out.is_empty(),
            "exit {code}, stdout {out:?}, stderr {err_out:?}"
        );
    };

    let prompt =
        r#"{"session_id":"019b-codex","hook_event_name":"UserPromptSubmit","turn_id":"t1"}"#;
    ok(e.run_in_task(&task.id, prompt, &["hook", "--agent", "codex"]));
    assert_eq!(state(), (AgentState::Working, "019b-codex".into()));

    // No MAESTRO_TASK: the folder of the payload is the task's worktree.
    let ask = format!(
        r#"{{"session_id":"019b-codex","hook_event_name":"PermissionRequest","cwd":"/r/.claude/worktrees/{}/src","tool_name":"Bash"}}"#,
        task.id
    );
    ok(e.run(&ask, &["hook", "--agent", "codex"]));
    assert_eq!(state().0, AgentState::Waiting);

    let done = r#"{"session_id":"ses_4c8a91bffffe0123456789ABCD","hook_event_name":"session.execution.succeeded"}"#;
    ok(e.run_in_task(&task.id, done, &["hook", "--agent", "opencode"]));
    assert_eq!(
        state(),
        (AgentState::Ready, "ses_4c8a91bffffe0123456789ABCD".into())
    );
    // An ID on the command line wins over MAESTRO_TASK.
    let started = r#"{"session_id":"s","hook_event_name":"session.execution.started"}"#;
    ok(e.run_in_task(
        "MAE-99",
        started,
        &["hook", "--agent", "opencode", &task.id],
    ));
    assert_eq!(state().0, AgentState::Working);
    // An event of another CLI changes nothing.
    ok(e.run_in_task(&task.id, STOP_PAYLOAD, &["hook", "--agent", "opencode"]));
    assert_eq!(state().0, AgentState::Working);

    for (name, task_env, stdin, args, want) in [
        (
            "unknown CLI",
            "",
            prompt,
            &["hook", "--agent", "gemini", "MAE-1"][..],
            "unknown agent \"gemini\": want claude, codex or opencode",
        ),
        (
            "no CLI",
            "",
            prompt,
            &["hook", "--agent"][..],
            "hook --agent needs a CLI",
        ),
        (
            "no task",
            "",
            prompt,
            &["hook", "--agent", "codex"][..],
            "hook needs exactly one task ID",
        ),
        (
            "bad env",
            "../x",
            prompt,
            &["hook", "--agent", "codex"][..],
            "invalid task ID \"../x\" in MAESTRO_TASK",
        ),
    ] {
        let (code, out, err_out) = e.run_in_task(task_env, stdin, args);
        assert!(
            code == 1 && out.is_empty() && err_out == format!("maestro: {want}\n"),
            "{name}: exit {code}, stdout {out:?}, stderr {err_out:?}"
        );
    }
}

/// Parallel tool calls run hooks at the same time for one task.
// go: internal/cli TestParallelHooksOnOneTask
#[test]
fn test_parallel_hooks_on_one_task() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    let payloads = [
        r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Read"}"#,
        r#"{"session_id":"s","hook_event_name":"PermissionRequest","tool_name":"Bash"}"#,
    ];
    let failures: Vec<String> = thread::scope(|s| {
        let handles: Vec<_> = (0..20)
            .map(|i| {
                let (e, task) = (&e, &task);
                s.spawn(move || e.run(payloads[i % 2], &["hook", &task.id]))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|(code, _, _)| *code != 0)
            .map(|(_, _, err_out)| err_out)
            .collect()
    });
    assert!(failures.is_empty(), "hooks failed: {failures:?}");
    let agents = e.agents();
    assert!(
        agents.len() == 1 && agents[0].state.valid(),
        "agents = {agents:?}"
    );
}

/// An agent must reach its task while the user has a mistake in `config.yml`.
#[test]
fn agents_write_to_their_tasks_without_a_readable_config() {
    let e = new_env();
    let task = e.create("maestro", "MAE", "Task");
    let config = Path::new(&e.home).join(store::CONFIG_FILE);
    for text in [
        None,
        Some("projects: ["),
        Some("projects:\n  maestro:\n    repo: /r\n    backend: paper\n"),
    ] {
        if let Some(text) = text {
            fs::write(&config, text).unwrap();
        }
        let stop = r#"{"hook_event_name":"Stop","session_id":"s"}"#;
        for (stdin, args) in [
            ("", ["comment", &task.id, "Hi."].as_slice()),
            (stop, &["hook", &task.id]),
            ("", &["waiting", &task.id]),
            ("", &["done", &task.id]),
        ] {
            let got = e.run(stdin, args);
            assert_eq!(got, (0, String::new(), String::new()), "{text:?} {args:?}");
        }
    }
    assert_eq!(e.store.get(&task.id).unwrap().comments.len(), 3);
}

#[test]
fn web_takes_only_a_port() {
    let e = new_env();
    for (args, why) in [
        (
            vec!["web", "--port", "x"],
            "port \"x\" is not a number to 65535",
        ),
        (
            vec!["web", "--port", "70000"],
            "port \"70000\" is not a number to 65535",
        ),
        (vec!["web", "8080"], "web takes only --port <N>"),
    ] {
        let (code, out, err_out) = e.run("", &args);
        assert!(
            code == EXIT_USAGE && out.is_empty(),
            "{args:?}: exit {code}"
        );
        assert!(
            err_out.starts_with(&format!("maestro: {why}\n")),
            "{err_out}"
        );
    }
}

#[test]
fn a_login_needs_a_known_service_and_a_token() {
    let e = new_env();
    for args in [
        &["login"][..],
        &["login", "paper"],
        &["login", "todoist", "x"],
    ] {
        let (code, _, err_out) = e.run("", args);
        assert_eq!(code, 2, "{args:?}");
        assert!(
            err_out.contains("login needs a service: todoist"),
            "{err_out}"
        );
    }
    // Neither reaches Todoist.
    for token in ["", "two words"] {
        let (code, out, err_out) = e.run(token, &["login", "todoist"]);
        assert_eq!((code, out.as_str()), (1, ""));
        assert_eq!(err_out, "maestro: this is not a Todoist API token\n");
    }
    assert!(!Path::new(&e.home).join("todoist-token").exists());
}

#[test]
fn a_login_prints_the_projects() {
    let hub = testkit::todoist::Todoist::new(&["P1"]);
    let e = new_env();
    let mut store = e.store.clone();
    store.todoist.path = hub.client().path;
    let mut out = Vec::new();
    let token = format!("{}\n", testkit::todoist::TOKEN);
    login_todoist(&store, Cursor::new(token), &mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "Logged in to Todoist as Guila.\n\nThe todoist_project of each of your projects:\n  P1  Project P1\n"
    );
    let kept = fs::read_to_string(Path::new(&e.home).join("todoist-token")).unwrap();
    assert_eq!(kept, testkit::todoist::TOKEN);
}
