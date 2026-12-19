//! Ports of `internal/claude/claude_test.go`.

mod differential;

use serde_json::Value;

use super::*;

fn payload(event: &str) -> Payload {
    Payload {
        event: event.into(),
        ..Payload::default()
    }
}

fn with_source(event: &str, source: &str) -> Payload {
    Payload {
        source: source.into(),
        ..payload(event)
    }
}

fn with_tool(event: &str, tool: &str) -> Payload {
    Payload {
        tool_name: tool.into(),
        ..payload(event)
    }
}

fn with_notification(event: &str, kind: &str) -> Payload {
    Payload {
        notification_type: kind.into(),
        ..payload(event)
    }
}

// go: internal/claude TestStateFor
#[test]
fn test_state_for() {
    let working = Some(AgentState::Working);
    let waiting = Some(AgentState::Waiting);
    let ready = Some(AgentState::Ready);
    let tests = [
        (with_source("SessionStart", "startup"), ready.clone()),
        (with_source("SessionStart", "resume"), ready.clone()),
        (with_source("SessionStart", "clear"), ready.clone()),
        (with_source("SessionStart", "compact"), None),
        (with_source("SessionStart", "fork"), None),
        (payload("UserPromptSubmit"), working.clone()),
        (with_tool("PreToolUse", "Bash"), working.clone()),
        (with_tool("PreToolUse", "AskUserQuestion"), waiting.clone()),
        (with_tool("PermissionRequest", "Bash"), waiting.clone()),
        (with_tool("PostToolUse", "Bash"), working.clone()),
        (with_tool("PostToolUse", "AskUserQuestion"), working.clone()),
        (with_tool("PostToolUseFailure", "Bash"), working.clone()),
        (payload("Elicitation"), waiting.clone()),
        (payload("ElicitationResult"), working),
        (
            with_notification("Notification", "idle_prompt"),
            ready.clone(),
        ),
        (with_notification("Notification", "permission_prompt"), None),
        (with_notification("Notification", "auth_success"), None),
        (payload("Stop"), ready),
        (payload("StopFailure"), waiting),
        (payload("SubagentStop"), None),
        (payload("SessionEnd"), None),
        (Payload::default(), None),
    ];
    for (p, want) in tests {
        assert_eq!(state_for(&p), want, "state_for({p:?})");
    }
}

// go: internal/claude TestStartsTurn
#[test]
fn test_starts_turn() {
    for (p, want) in [
        (payload("UserPromptSubmit"), true),
        (with_source("SessionStart", "startup"), true),
        (with_source("SessionStart", "resume"), true),
        (with_source("SessionStart", "clear"), true),
        (with_tool("PreToolUse", "Bash"), false),
        (with_tool("PostToolUse", "Bash"), false),
        (with_tool("PermissionRequest", "Bash"), false),
        (payload("Stop"), false),
        (with_notification("Notification", "idle_prompt"), false),
    ] {
        assert_eq!(starts_turn(&p), want, "starts_turn({p:?})");
    }
}

// go: internal/claude TestPayloadFromJSON
#[test]
fn test_payload_from_json() {
    // A Notification payload as the Claude Code hooks reference shows it.
    let raw = r#"{"session_id":"abc123","transcript_path":"/u/.claude/projects/x/abc123.jsonl",
		"cwd":"/r/maestro","permission_mode":"default","hook_event_name":"Notification",
		"message":"Claude is waiting for your input","notification_type":"idle_prompt"}"#;
    let p = Payload::from_json(raw.as_bytes()).unwrap();
    let want = Payload {
        session_id: "abc123".into(),
        event: "Notification".into(),
        notification_type: "idle_prompt".into(),
        cwd: "/r/maestro".into(),
        ..Payload::default()
    };
    assert_eq!(p, want);
    assert_eq!(state_for(&p), Some(AgentState::Ready));
}

/// Returns the generated settings JSON, read back. It must hold only `hooks`.
fn parse_settings(data: &str) -> serde_json::Map<String, Value> {
    let top: serde_json::Map<String, Value> = serde_json::from_str(data)
        .unwrap_or_else(|err| panic!("settings do not parse: {err}\n{data}"));
    assert!(
        top.len() == 1 && top.contains_key("hooks"),
        "settings keys = {:?}; want only hooks",
        top.keys().collect::<Vec<_>>()
    );
    match &top["hooks"] {
        Value::Object(hooks) => hooks.clone(),
        other => panic!("hooks = {other}"),
    }
}

// go: internal/claude TestSettings
#[test]
fn test_settings() {
    let data = settings("/opt/maestro/bin/maestro", "/u/.maestro", "MAE-12").unwrap();
    let hooks = parse_settings(&data);

    let want_matchers: BTreeMap<&str, &str> = [
        // "-" means no matcher
        ("SessionStart", "startup|resume|clear"),
        ("UserPromptSubmit", "-"),
        ("PreToolUse", "-"),
        ("PermissionRequest", "-"),
        ("PostToolUse", "-"),
        ("PostToolUseFailure", "-"),
        ("Elicitation", "-"),
        ("ElicitationResult", "-"),
        ("Notification", "idle_prompt"),
        ("Stop", "-"),
        ("StopFailure", "-"),
    ]
    .into_iter()
    .collect();
    let events: Vec<&str> = hooks.keys().map(String::as_str).collect();
    let want: Vec<&str> = want_matchers.keys().copied().collect();
    assert_eq!(events, want);

    let cmd = "MAESTRO_HOME='/u/.maestro' '/opt/maestro/bin/maestro' hook MAE-12";
    for (event, groups) in &hooks {
        let groups = groups.as_array().unwrap();
        assert_eq!(groups.len(), 1, "{event}: matcher groups");
        let g = &groups[0];
        match (want_matchers[event.as_str()], g.get("matcher")) {
            ("-", None) => {}
            (m, Some(Value::String(got))) if m != "-" && got == m => {}
            (m, got) => panic!("{event}: matcher {got:?}, want {m:?}"),
        }
        let handlers = g["hooks"].as_array().unwrap();
        assert_eq!(handlers.len(), 1, "{event}: handlers");
        let h = &handlers[0];
        assert!(
            h["type"] == "command" && h["command"] == cmd && h["timeout"] == HOOK_TIMEOUT,
            "{event}: handler = {h}"
        );
    }
}

/// Every registered event maps to a state for some payload, and every rule is reachable: no rule
/// hides behind an earlier one.
// go: internal/claude TestRulesAreReachable
#[test]
fn test_rules_are_reachable() {
    for (i, r) in RULES.iter().enumerate() {
        let mut p = payload(r.event);
        match r.event {
            "SessionStart" => p.source = r.matches.into(),
            "Notification" => p.notification_type = r.matches.into(),
            _ => p.tool_name = r.matches.into(),
        }
        if r.matches.is_empty() {
            p.tool_name = "SomeTool".into();
        }
        assert_eq!(
            state_for(&p).as_ref(),
            Some(&r.state),
            "rule {i} {} {:?}",
            r.event,
            r.matches
        );
    }
}

// go: internal/claude TestSettingsQuotesPaths
#[test]
fn test_settings_quotes_paths() {
    let data = settings(
        "/Users/o'neil/my tools/maestro",
        "/Users/o'neil/.maestro $HOME",
        "MAE-1",
    )
    .unwrap();
    let hooks = parse_settings(&data);
    let got = &hooks["Stop"][0]["hooks"][0]["command"];
    let want = r"MAESTRO_HOME='/Users/o'\''neil/.maestro $HOME' '/Users/o'\''neil/my tools/maestro' hook MAE-1";
    assert_eq!(got, want);
}

// go: internal/claude TestSettingsRefuses
#[test]
fn test_settings_refuses() {
    for (maestro, home, id) in [
        ("maestro", "/u/.maestro", "MAE-1"),
        ("./bin/maestro", "/u/.maestro", "MAE-1"),
        ("/bin/maestro", "~/.maestro", "MAE-1"),
        ("/bin/maestro", "", "MAE-1"),
        ("/bin/maestro", "/u/.maestro", ""),
        ("/bin/maestro", "/u/.maestro", "MAE-1; rm -rf ~"),
        ("/bin/maestro", "/u/.maestro", "mae-1"),
    ] {
        let got = settings(maestro, home, id);
        assert!(
            got.is_err(),
            "settings({maestro:?}, {home:?}, {id:?}) = {got:?}; want an error"
        );
    }
    let err = settings("/bin/maestro", "/u/.maestro", "x").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidId, "bad ID error = {err}");
}

// go: internal/claude TestShellQuote
#[test]
fn test_shell_quote() {
    for (input, want) in [
        ("", "''"),
        ("/a b/c", "'/a b/c'"),
        ("it's", r"'it'\''s'"),
        ("$HOME`x`", "'$HOME`x`'"),
    ] {
        assert_eq!(shell_quote(input), want, "shell_quote({input:?})");
    }
}
