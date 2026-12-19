use super::*;

fn payload(event: &str, source: &str, tool: &str) -> Payload {
    Payload {
        event: event.into(),
        source: source.into(),
        tool_name: tool.into(),
        ..Payload::default()
    }
}

#[test]
fn events_report_states() {
    for (event, source, tool, want) in [
        ("SessionStart", "startup", "", Some(AgentState::Ready)),
        ("SessionStart", "resume", "", Some(AgentState::Ready)),
        ("SessionStart", "compact", "", None),
        ("UserPromptSubmit", "", "", Some(AgentState::Working)),
        ("PreToolUse", "", "Bash", Some(AgentState::Working)),
        (
            "PreToolUse",
            "",
            "request_user_input",
            Some(AgentState::Waiting),
        ),
        ("PermissionRequest", "", "Bash", Some(AgentState::Waiting)),
        ("PostToolUse", "", "Bash", Some(AgentState::Working)),
        ("Stop", "", "", Some(AgentState::Ready)),
        ("Interrupt", "", "", Some(AgentState::Ready)),
        ("SessionEnd", "", "", None),
        ("PreCompact", "", "", None),
    ] {
        let p = payload(event, source, tool);
        assert_eq!(state_for(&p), want, "{event} {source} {tool}");
    }
    assert!(starts_turn(&payload("UserPromptSubmit", "", "")));
    assert!(starts_turn(&payload("SessionStart", "startup", "")));
    assert!(!starts_turn(&payload("Stop", "", "")));
}

#[test]
fn config_args_register_each_event_once_with_one_command() {
    let args = config_args("/opt/maestro tools/maestro", "/Users/me/.maestro").unwrap();
    let command = r#"command = "MAESTRO_HOME='/Users/me/.maestro' '/opt/maestro tools/maestro' hook --agent codex""#;
    let want = [
        format!(
            r#"hooks.SessionStart=[{{matcher = "startup|resume|clear", hooks = [{{type = "command", {command}, timeout = 10}}]}}]"#
        ),
        format!(
            r#"hooks.UserPromptSubmit=[{{hooks = [{{type = "command", {command}, timeout = 10}}]}}]"#
        ),
        format!(
            r#"hooks.PreToolUse=[{{hooks = [{{type = "command", {command}, timeout = 10}}]}}]"#
        ),
        format!(
            r#"hooks.PermissionRequest=[{{hooks = [{{type = "command", {command}, timeout = 10}}]}}]"#
        ),
        format!(
            r#"hooks.PostToolUse=[{{hooks = [{{type = "command", {command}, timeout = 10}}]}}]"#
        ),
        format!(r#"hooks.Stop=[{{hooks = [{{type = "command", {command}, timeout = 10}}]}}]"#),
        format!(r#"hooks.Interrupt=[{{hooks = [{{type = "command", {command}, timeout = 3}}]}}]"#),
    ];
    let pairs: Vec<&[String]> = args.chunks(2).collect();
    assert_eq!(pairs.len(), want.len(), "{args:?}");
    for (pair, want) in pairs.iter().zip(&want) {
        assert_eq!(pair[0], "-c");
        assert_eq!(&pair[1], want);
    }
}

#[test]
fn config_args_quote_for_toml_and_the_shell() {
    let args = config_args("/opt/it's \"here\"\\bin/maestro", "/h").unwrap();
    assert!(
        args[1].contains(r#"command = "MAESTRO_HOME='/h' '/opt/it'\\''s \"here\"\\bin/maestro' hook --agent codex""#),
        "{}",
        args[1]
    );
}

#[test]
fn config_args_refuse_relative_paths() {
    for (maestro, home) in [("maestro", "/h"), ("/bin/maestro", "home")] {
        let err = config_args(maestro, home).unwrap_err();
        assert!(err.to_string().contains("is not absolute"), "{err}");
    }
}
