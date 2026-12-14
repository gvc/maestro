//! Ports of `internal/store/agent_test.go`.

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::error::ErrorKind;
use crate::store::{AGENTS_DIR, Agent, AgentState, Status, Task};

fn new_agent_store() -> (TempDir, Store, Task) {
    let (home, s) = new_test_store();
    let p = Project {
        name: "maestro".into(),
        repo: "/r".into(),
        prefix: "MAE".into(),
        ..Project::default()
    };
    let task = s.create(&p, "Task", "", Status::InProgress).unwrap();
    (home, s, task)
}

/// Returns the one agent of the store.
fn only_agent(s: &Store) -> Agent {
    let (mut agents, err) = s.agents();
    assert!(
        err.is_none() && agents.len() == 1,
        "agents = {agents:?}, {err:?}"
    );
    agents.remove(0)
}

// go: internal/store TestSetAgentWritesFile
#[test]
fn test_set_agent_writes_file() {
    let (_home, s, task) = new_agent_store();
    s.set_agent(
        &task.id,
        AgentState::Working,
        "UserPromptSubmit",
        "sess-1",
        false,
    )
    .unwrap();
    let path = s
        .home
        .join("agents")
        .join("maestro")
        .join(format!("{}.json", task.id));
    assert_eq!(s.agent_path("maestro", &task.id), path);
    let got: HashMap<String, serde_json::Value> =
        serde_json::from_slice(&read_file(&path)).unwrap();
    let want: HashMap<String, serde_json::Value> = [
        ("state", "working"),
        ("event", "UserPromptSubmit"),
        ("session_id", "sess-1"),
        ("since", "2026-12-08T18:30:00-03:00"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.into()))
    .collect();
    assert_eq!(got, want);
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o644);
}

// go: internal/store TestSetAgentKeepsSinceWhileStateHolds
#[test]
fn test_set_agent_keeps_since_while_state_holds() {
    let (_home, mut s, task) = new_agent_store();
    let mut set = |state, event: &str, session: &str, at| {
        s.now = Some(clock_at(at));
        s.set_agent(&task.id, state, event, session, false).unwrap();
        only_agent(&s)
    };
    set(
        AgentState::Working,
        "UserPromptSubmit",
        "sess-1",
        fixed_now(),
    );
    let a = set(
        AgentState::Working,
        "PreToolUse",
        "sess-1",
        fixed_now_plus(60),
    );
    assert!(
        a.since == Some(fixed_now()) && a.event == "UserPromptSubmit",
        "same state rewrote the file: {a:?}"
    );
    let a = set(AgentState::Ready, "Stop", "sess-1", fixed_now_plus(120));
    assert!(
        a.state == AgentState::Ready && a.since == Some(fixed_now_plus(120)) && a.event == "Stop",
        "state change = {a:?}"
    );
    let a = set(
        AgentState::Ready,
        "SessionStart",
        "sess-2",
        fixed_now_plus(180),
    );
    assert!(
        a.session_id == "sess-2" && a.since == Some(fixed_now_plus(180)),
        "new session = {a:?}"
    );
}

// go: internal/store TestAskedTurnEndsWaitingUntilTheNextTurn
#[test]
fn test_asked_turn_ends_waiting_until_the_next_turn() {
    let (_home, mut s, task) = new_agent_store();
    let set = |s: &mut Store, state, event: &str, new_turn, at| {
        s.now = Some(clock_at(at));
        s.set_agent(&task.id, state, event, "sess-1", new_turn)
            .unwrap();
        only_agent(s)
    };
    set(
        &mut s,
        AgentState::Working,
        "PreToolUse",
        false,
        fixed_now(),
    );
    s.now = Some(clock_at(fixed_now_plus(1)));
    s.ask(&task.id).unwrap();
    let a = only_agent(&s);
    assert!(
        a.state == AgentState::Working
            && a.asked
            && a.since == Some(fixed_now())
            && a.event == "PreToolUse",
        "after ask = {a:?}, want working since the tool call, asked"
    );
    s.ask(&task.id).expect("second ask");
    // The agent's own command ends, and the turn goes on.
    let a = set(
        &mut s,
        AgentState::Working,
        "PostToolUse",
        false,
        fixed_now_plus(2),
    );
    assert!(
        a.state == AgentState::Working && a.asked,
        "after PostToolUse = {a:?}, want working, asked"
    );
    let a = set(&mut s, AgentState::Ready, "Stop", false, fixed_now_plus(60));
    assert!(
        a.state == AgentState::Waiting
            && a.asked
            && a.event == "Stop"
            && a.since == Some(fixed_now_plus(60)),
        "after Stop = {a:?}, want waiting since the stop, asked"
    );
    let a = set(
        &mut s,
        AgentState::Ready,
        "Notification",
        false,
        fixed_now_plus(120),
    );
    assert!(
        a.state == AgentState::Waiting && a.since == Some(fixed_now_plus(60)),
        "after idle_prompt = {a:?}, want waiting since the stop"
    );
    // The user answers.
    let a = set(
        &mut s,
        AgentState::Working,
        "UserPromptSubmit",
        true,
        fixed_now_plus(180),
    );
    assert!(
        a.state == AgentState::Working && !a.asked,
        "after the answer = {a:?}, want working, not asked"
    );
    let a = set(
        &mut s,
        AgentState::Ready,
        "Stop",
        false,
        fixed_now_plus(240),
    );
    assert_eq!(a.state, AgentState::Ready, "next Stop = {a:?}, want ready");
}

// go: internal/store TestNewTurnEndsTheQuestionInTheSameState
#[test]
fn test_new_turn_ends_the_question_in_the_same_state() {
    let (_home, s, task) = new_agent_store();
    s.ask(&task.id).unwrap();
    // The prompt starts a turn in the state the agent is in: only asked changes, and since
    // stays.
    s.set_agent(&task.id, AgentState::Working, "UserPromptSubmit", "", true)
        .unwrap();
    let a = only_agent(&s);
    assert!(!a.asked && a.state == AgentState::Working, "agent = {a:?}");
}

// go: internal/store TestAskWithoutAgentFile
#[test]
fn test_ask_without_agent_file() {
    let (_home, s, task) = new_agent_store();
    s.ask(&task.id).unwrap();
    let a = only_agent(&s);
    assert!(
        a.state == AgentState::Working && a.asked && a.since == Some(fixed_now()),
        "agent = {a:?}, want working since now, asked"
    );
    let err = s.ask("MAE-99").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound, "unknown task: {err}");
    let err = s.ask("../x").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidId, "bad ID: {err}");
}

// go: internal/store TestSetAgentRefuses
#[test]
fn test_set_agent_refuses() {
    let (_home, s, task) = new_agent_store();
    assert!(
        s.set_agent(&task.id, AgentState::parse("idle"), "Stop", "", false)
            .is_err(),
        "invalid state accepted"
    );
    let err = s
        .set_agent("MAE-99", AgentState::Ready, "Stop", "", false)
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound, "unknown task: {err}");
    let err = s
        .set_agent("../x", AgentState::Ready, "Stop", "", false)
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidId, "bad ID: {err}");
    assert!(
        !s.home.join(AGENTS_DIR).exists(),
        "refused writes created the agents dir"
    );
}

// go: internal/store TestSetAgentReplacesBrokenFile
#[test]
fn test_set_agent_replaces_broken_file() {
    let (_home, s, task) = new_agent_store();
    let path = s.agent_path("maestro", &task.id);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{").unwrap();
    s.set_agent(
        &task.id,
        AgentState::Waiting,
        "PermissionRequest",
        "sess-1",
        false,
    )
    .unwrap();
    assert_eq!(only_agent(&s).state, AgentState::Waiting);
}

// go: internal/store TestAgentsListsEveryProject
#[test]
fn test_agents_lists_every_project() {
    let (_home, s) = new_test_store();
    let (agents, err) = s.agents();
    assert!(
        agents.is_empty() && err.is_none(),
        "no agents dir: {agents:?}, {err:?}"
    );
    let project = |name: &str, prefix: &str| Project {
        name: name.into(),
        repo: "/r".into(),
        prefix: prefix.into(),
        ..Project::default()
    };
    let a = s
        .create(&project("maestro", "MAE"), "A", "", Status::InProgress)
        .unwrap();
    let b = s
        .create(&project("other", "OTH"), "B", "", Status::InProgress)
        .unwrap();
    s.set_agent(&a.id, AgentState::Working, "PreToolUse", "s-a", false)
        .unwrap();
    s.set_agent(&b.id, AgentState::Ready, "Stop", "s-b", false)
        .unwrap();
    let dir = s.home.join(AGENTS_DIR).join("maestro");
    for (name, data) in [
        ("notes.json", r#"{"state":"working"}"#),     // not an ID
        ("lower-1.json", r#"{"state":"working"}"#),   // not an ID
        ("MAE-4.txt", r#"{"state":"working"}"#),      // not .json
        (".MAE-1.json.tmp-12", "{"),                  // temp file
        ("MAE-2.json", r#"{"state":"sleeping"}"#),    // unknown state is kept
        ("MAE-3.json", "not json"),                   // error, left out
        ("MAE-7.json", r#"{"state":"waiting"}"#),     // minimal file
        ("OTH-9.json", r#"{"state":"ready","x":1}"#), // the dir is the project; unknown keys are fine
    ] {
        fs::write(dir.join(name), data).unwrap();
    }
    fs::create_dir(dir.join("MAE-6.json")).unwrap(); // a directory
    let (agents, err) = s.agents();
    assert!(err.is_some(), "broken MAE-3.json gave no error");
    let got: HashMap<String, AgentState> = agents
        .into_iter()
        .map(|a| (format!("{}/{}", a.project, a.id), a.state))
        .collect();
    let want: HashMap<String, AgentState> = [
        ("maestro/MAE-1", "working"),
        ("maestro/MAE-2", "sleeping"),
        ("maestro/MAE-7", "waiting"),
        ("maestro/OTH-9", "ready"),
        ("other/OTH-1", "ready"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), AgentState::parse(v)))
    .collect();
    assert_eq!(got, want);
}

// go: internal/store TestRemoveAgent
#[test]
fn test_remove_agent() {
    let (_home, s, task) = new_agent_store();
    s.remove_agent("maestro", &task.id)
        .expect("remove missing file");
    s.set_agent(&task.id, AgentState::Ready, "Stop", "sess-1", false)
        .unwrap();
    s.remove_agent("maestro", &task.id).unwrap();
    assert!(
        !s.agent_path("maestro", &task.id).exists(),
        "agent file after remove"
    );
    assert!(
        s.remove_agent("../x", &task.id).is_err(),
        "remove_agent with a bad project = Ok, want an error"
    );
}
