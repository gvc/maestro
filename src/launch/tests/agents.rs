//! Launches and resumes with each agent CLI: the CLI of the task, else of its project, its
//! arguments, its environment and its session.

use std::fs;

use super::*;
use crate::agents::{self, BIN_ENV, TASK_ENV};
use crate::launch::prompt;
use crate::store::{AgentCli, AgentState, Launch};
use crate::{codex, opencode};

/// An environment whose codex and opencode are the fake too: its runs show what each got.
fn env_with_clis() -> Env {
    let mut e = Env::new();
    e.launcher.codex = e.claude.path.clone();
    e.launcher.opencode = e.claude.path.clone();
    e
}

/// Makes MAE-1, whose agent runs `agent`, and launches it.
fn launch(e: &Env, agent: Option<AgentCli>) -> Launch {
    let task = e
        .store
        .create_with(
            &e.project,
            "Fix the login redirect",
            "",
            Status::Todo,
            agent,
        )
        .unwrap();
    e.launcher.launch(CTX, &e.project, &task.id).unwrap()
}

fn launch_prompt(e: &Env, rec: &Launch) -> String {
    prompt(&e.store.get("MAE-1").unwrap(), &rec.branch, MAESTRO_BIN)
}

#[test]
fn a_codex_task_gets_the_hooks_and_names_its_session_itself() {
    let mut e = env_with_clis();
    // Claude settings: Codex gets none of them.
    e.project.claude_config_dir = "/Users/dev/.claude-work".into();
    e.project.permission_mode = "acceptEdits".into();
    e.project.model = "sonnet".into();
    let rec = launch(&e, Some(AgentCli::Codex));

    assert_eq!(rec.agent, AgentCli::Codex);
    assert_eq!(rec.session_id, "");
    assert_eq!(e.store.get_launch("maestro", "MAE-1").unwrap(), rec);

    let mut want = codex::config_args(MAESTRO_BIN, &e.home()).unwrap();
    want.extend(["--".into(), launch_prompt(&e, &rec)]);
    let runs = e.claude.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].args, want);
    assert_eq!(runs[0].dir, e.worktree());
    assert_eq!(runs[0].env[TASK_ENV], "MAE-1");
    assert_eq!(runs[0].env["MAESTRO_HOME"], e.home());
    assert_eq!(runs[0].env.get("CLAUDE_CONFIG_DIR"), None);
    assert_eq!(e.status("MAE-1"), Status::InProgress);
}

#[test]
fn a_codex_project_gives_its_model_to_codex_only() {
    let mut e = env_with_clis();
    e.project.agent = AgentCli::Codex;
    e.project.model = "gpt-5.5".into();
    let rec = launch(&e, None);
    assert_eq!(rec.agent, AgentCli::Codex);
    let args = &e.claude.runs()[0].args;
    let at = args.iter().position(|a| a == "--model").expect("--model");
    assert_eq!(args[at + 1], "gpt-5.5");

    // A Claude task of that project runs the default model of Claude.
    let e2 = env_with_clis();
    let mut p = e2.project.clone();
    p.agent = AgentCli::Codex;
    p.model = "gpt-5.5".into();
    let task = e2
        .store
        .create_with(&p, "Task", "", Status::Todo, Some(AgentCli::Claude))
        .unwrap();
    let rec = e2.launcher.launch(CTX, &p, &task.id).unwrap();
    assert_eq!(rec.agent, AgentCli::Claude);
    let args = &e2.claude.runs()[0].args;
    assert_eq!(args[4..6], strings(&["--model", "opus"]));
}

#[test]
fn an_opencode_task_loads_the_plugin_in_a_server_of_its_own() {
    let mut e = env_with_clis();
    e.project.agent = AgentCli::Opencode;
    e.project.model = "opencode/big-pickle".into();
    let rec = launch(&e, None);

    assert_eq!(rec.agent, AgentCli::Opencode);
    assert!(
        opencode::is_session_id(&rec.session_id),
        "{:?}",
        rec.session_id
    );
    let runs = e.claude.runs();
    let want = strings(&[
        "--standalone",
        "--session",
        &rec.session_id,
        "--prompt",
        &launch_prompt(&e, &rec),
    ]);
    assert_eq!(runs[0].args, want);
    let plugin = e.store.home.join(opencode::PLUGIN_DIR);
    let config = opencode::config(plugin.to_str().unwrap(), "opencode/big-pickle").unwrap();
    assert_eq!(runs[0].env[opencode::CONFIG_ENV], config);
    assert_eq!(runs[0].env[TASK_ENV], "MAE-1");
    assert_eq!(runs[0].env[BIN_ENV], MAESTRO_BIN);
    let code = fs::read_to_string(plugin.join("index.js")).unwrap();
    assert!(code.contains("hook"), "{code}");
    assert!(plugin.join("package.json").exists());
}

#[test]
fn a_task_of_the_project_cli_follows_the_project() {
    let e = env_with_clis();
    let task = e
        .store
        .create_with(&e.project, "Task", "", Status::Todo, Some(AgentCli::Claude))
        .unwrap();
    assert_eq!(task.agent, None);
    assert!(
        !String::from_utf8_lossy(&task.raw).contains("agent:"),
        "{:?}",
        String::from_utf8_lossy(&task.raw)
    );
}

#[test]
fn a_missing_cli_stops_the_launch_before_the_worktree() {
    let mut e = Env::new();
    e.launcher.codex = "/nonexistent/codex".into();
    let task = e
        .store
        .create_with(&e.project, "Task", "", Status::Todo, Some(AgentCli::Codex))
        .unwrap();
    // No codex in the PATH of the test either.
    e.launcher
        .launch(CTX, &e.project, &task.id)
        .expect_err("launched without codex");
    assert!(!fs::exists(e.worktree()).unwrap(), "the worktree was made");
    assert!(e.store.get_launch("maestro", "MAE-1").is_err());
}

#[test]
fn a_codex_agent_resumes_the_session_it_reported() {
    let e = env_with_clis();
    let rec = launch(&e, Some(AgentCli::Codex));
    let session = "019b3a4e-6f2c-7d10-9a8b-0123456789ab";
    e.store
        .set_agent("MAE-1", AgentState::Ready, "Stop", session, false)
        .unwrap();
    e.rex.close_pane("block:2");

    let resumed = e.launcher.resume(CTX, &e.project, "MAE-1").unwrap();

    assert_eq!(resumed.session_id, session);
    assert_eq!(resumed.agent, AgentCli::Codex);
    let mut want = vec!["resume".to_owned()];
    want.extend(codex::config_args(MAESTRO_BIN, &e.home()).unwrap());
    want.push(session.into());
    let runs = e.claude.runs();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1].args, want);
    assert_eq!(runs[1].dir, rec.worktree);
    assert_eq!(runs[1].env[TASK_ENV], "MAE-1");
}

#[test]
fn a_codex_agent_that_reported_no_session_does_not_resume() {
    let e = env_with_clis();
    launch(&e, Some(AgentCli::Codex));
    e.rex.close_pane("block:2");
    let err = e.launcher.resume(CTX, &e.project, "MAE-1").unwrap_err();
    assert_eq!(
        err.to_string(),
        "MAE-1: Codex has reported no session to resume yet: trust maestro's hooks with /hooks \
         in the agent's tab, and send it a prompt"
    );
    // Nor does it sleep: its conversation could not come back.
    let rec = e.store.get_launch("maestro", "MAE-1").unwrap();
    let err = e.launcher.sleep(CTX, &rec).unwrap_err();
    assert!(err.to_string().contains("trust maestro's hooks"), "{err}");
    assert_eq!(e.claude.runs().len(), 1);
}

#[test]
fn an_opencode_agent_resumes_its_session_after_sleep() {
    let mut e = env_with_clis();
    e.project.agent = AgentCli::Opencode;
    let rec = launch(&e, None);
    // The session that the plugin reported is the one maestro gave the agent.
    e.store
        .set_agent(
            "MAE-1",
            AgentState::Ready,
            "session.execution.succeeded",
            &rec.session_id,
            false,
        )
        .unwrap();
    e.launcher.sleep(CTX, &rec).unwrap();
    e.rex.close_pane("block:2");
    // The CLI of the project changed since: the agent keeps its own.
    e.project.agent = AgentCli::Claude;

    let resumed = e.launcher.resume(CTX, &e.project, "MAE-1").unwrap();
    assert_eq!(resumed.agent, AgentCli::Opencode);
    let runs = e.claude.runs();
    assert_eq!(
        runs.last().unwrap().args,
        strings(&["--standalone", "--session", &rec.session_id])
    );
}

#[test]
fn hooks_of_each_cli_report_states() {
    use crate::claude::Payload;
    let payload = |event: &str| Payload {
        event: event.into(),
        ..Payload::default()
    };
    for (cli, event, want) in [
        (
            AgentCli::Codex,
            "UserPromptSubmit",
            Some(AgentState::Working),
        ),
        (
            AgentCli::Codex,
            "PermissionRequest",
            Some(AgentState::Waiting),
        ),
        (AgentCli::Codex, "Stop", Some(AgentState::Ready)),
        (AgentCli::Codex, "Interrupt", Some(AgentState::Ready)),
        (AgentCli::Codex, "SessionEnd", None),
        (
            AgentCli::Opencode,
            "session.execution.started",
            Some(AgentState::Working),
        ),
        (
            AgentCli::Opencode,
            "permission.asked",
            Some(AgentState::Waiting),
        ),
        (
            AgentCli::Opencode,
            "session.execution.succeeded",
            Some(AgentState::Ready),
        ),
        (AgentCli::Opencode, "Stop", None),
        (AgentCli::Claude, "session.execution.started", None),
    ] {
        assert_eq!(
            agents::state_for(cli, &payload(event)),
            want,
            "{cli} {event}"
        );
    }
}
