use super::*;

#[test]
fn session_ids_of_each_cli() {
    let uuid = "0f8fad5b-d9cb-469f-a165-70867728950e";
    let opencode_id = "ses_4c8a91bffffe0123456789ABCD";
    for (cli, id, want) in [
        (AgentCli::Claude, uuid, true),
        (AgentCli::Claude, opencode_id, false),
        (AgentCli::Claude, "", false),
        (AgentCli::Codex, uuid, true),
        (AgentCli::Codex, "my-session_2", true),
        (AgentCli::Codex, "--continue", true),
        (AgentCli::Codex, "a b", false),
        (AgentCli::Codex, "", false),
        (AgentCli::Opencode, opencode_id, true),
        (AgentCli::Opencode, uuid, false),
    ] {
        assert_eq!(is_session_id(cli, id), want, "{cli} {id:?}");
    }
}

#[test]
fn sessions_that_just_started() {
    assert!(starts_session(AgentCli::Claude, "SessionStart"));
    assert!(starts_session(AgentCli::Codex, "SessionStart"));
    assert!(!starts_session(AgentCli::Codex, "Stop"));
    assert!(starts_session(AgentCli::Opencode, "session.created"));
    assert!(!starts_session(AgentCli::Opencode, "SessionStart"));
}

#[test]
fn the_task_of_a_worktree() {
    for (cwd, want) in [
        ("/r/app/.claude/worktrees/MAE-12", Some("MAE-12")),
        ("/r/app/.claude/worktrees/MAE-12/src/lib", Some("MAE-12")),
        ("/r/app/.claude/worktrees/MAE-3G", Some("MAE-3G")),
        ("/r/app/.claude/worktrees/notes", None),
        ("/r/app", None),
        ("", None),
    ] {
        assert_eq!(task_of_worktree(cwd), want, "{cwd}");
    }
}
