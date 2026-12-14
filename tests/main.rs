//! Ports of `cmd/maestro/main_test.go`: the built maestro binary, run as Claude Code runs it.

use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use maestro::claude;
use maestro::store::{AgentState, Project, Status, Store};

/// Returns the maestro binary that Cargo built for these tests. Go's `TestMain` made the test
/// binary run `main` when `MAESTRO_TEST_AS_MAESTRO=1`, so tests could use it as maestro; Cargo
/// builds the real binary instead.
// go: cmd/maestro TestMain
fn maestro_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_maestro"))
}

/// Runs the hook commands of the generated settings the way Claude Code does (`bash -c`, payload
/// on stdin, Claude's environment) and checks the agent state after each event.
// go: cmd/maestro TestGeneratedHooksRecordState
#[test]
fn test_generated_hooks_record_state() {
    let tmp = tempfile::tempdir().unwrap();
    let bin_dir = tmp.path().join("it's my tools");
    fs::create_dir(&bin_dir).unwrap();
    let maestro = bin_dir.join("maestro");
    symlink(maestro_binary(), &maestro).unwrap();
    let home = tmp.path().join("maestro home");
    let user_home = tempfile::tempdir().unwrap();

    let s = Store::new(&home);
    let p = Project {
        name: "maestro".into(),
        repo: "/r".into(),
        prefix: "MAE".into(),
        ..Project::default()
    };
    let task = s.create(&p, "Task", "", Status::InProgress).unwrap();
    let data =
        claude::settings(maestro.to_str().unwrap(), home.to_str().unwrap(), &task.id).unwrap();
    let settings: serde_json::Value = serde_json::from_str(&data).unwrap();

    let steps = [
        (
            r#"{"session_id":"s1","hook_event_name":"SessionStart","source":"startup"}"#,
            AgentState::Ready,
        ),
        (
            r#"{"session_id":"s1","hook_event_name":"UserPromptSubmit","prompt":"Fix MAE-1"}"#,
            AgentState::Working,
        ),
        (
            r#"{"session_id":"s1","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"go test ./..."}}"#,
            AgentState::Working,
        ),
        (
            r#"{"session_id":"s1","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"go test ./..."}}"#,
            AgentState::Waiting,
        ),
        (
            r#"{"session_id":"s1","hook_event_name":"PostToolUse","tool_name":"Bash","tool_response":{"stdout":"ok"}}"#,
            AgentState::Working,
        ),
        (
            r#"{"session_id":"s1","hook_event_name":"Stop","stop_hook_active":false}"#,
            AgentState::Ready,
        ),
    ];
    for (payload, want) in steps {
        let p = claude::Payload::from_json(payload.as_bytes()).unwrap();
        let groups = settings["hooks"][&p.event].as_array().unwrap();
        let hooks = groups[0]["hooks"].as_array().unwrap();
        assert!(
            groups.len() == 1 && hooks.len() == 1,
            "{}: settings have {groups:?}",
            p.event
        );
        let mut child = Command::new("bash")
            .arg("-c")
            .arg(hooks[0]["command"].as_str().unwrap())
            .env_clear()
            .env("HOME", user_home.path())
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success() && out.stdout.is_empty() && out.stderr.is_empty(),
            "{}: {}, stdout {:?}, stderr {:?}",
            p.event,
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let (agents, err) = s.agents();
        assert!(
            err.is_none() && agents.len() == 1,
            "{}: agents = {agents:?}, {err:?}",
            p.event
        );
        let a = &agents[0];
        assert!(
            a.id == task.id && a.state == want && a.session_id == "s1",
            "{}: agent = {a:?}, want {want}",
            p.event
        );
    }

    // Neither the hooks nor the generator touched the user's home: no Claude Code settings file,
    // no ~/.maestro.
    let entries: Vec<_> = fs::read_dir(user_home.path()).unwrap().collect();
    assert!(entries.is_empty(), "HOME holds {entries:?}; want nothing");
}

/// The binary passes its arguments, stdin, stdout, stderr and exit code through to the command
/// line, and reads `MAESTRO_HOME` from its environment.
#[test]
fn binary_runs_the_command_line() {
    let run = |args: &[&str], home: &str| {
        Command::new(maestro_binary())
            .args(args)
            .env_clear()
            .env("MAESTRO_HOME", home)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let home = tempfile::tempdir().unwrap();
    let home = home.path().to_str().unwrap();

    let out = run(&["help"], home);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        maestro::cli::USAGE_TEXT
    );
    assert!(out.stderr.is_empty());

    let out = run(&["frobnicate"], home);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!(
            "maestro: unknown command \"frobnicate\"\n{}",
            maestro::cli::USAGE_TEXT
        )
    );

    let out = run(&["done", "MAE-1"], home);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "maestro: unknown task MAE-1\n"
    );

    let out = run(&["hook", "MAE-1"], home);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "maestro: hook payload: EOF\n"
    );

    // With no arguments the TUI reads keys from the pipe: q quits.
    let mut child = Command::new(maestro_binary())
        .env_clear()
        .env("MAESTRO_HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"q").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
}
