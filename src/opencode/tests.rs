use super::*;

#[test]
fn events_report_states() {
    for (event, want) in [
        ("session.created", Some(AgentState::Ready)),
        ("session.execution.started", Some(AgentState::Working)),
        ("session.execution.succeeded", Some(AgentState::Ready)),
        ("session.execution.interrupted", Some(AgentState::Ready)),
        ("session.execution.failed", Some(AgentState::Waiting)),
        ("permission.asked", Some(AgentState::Waiting)),
        ("permission.replied", Some(AgentState::Working)),
        ("form.created", Some(AgentState::Waiting)),
        ("form.replied", Some(AgentState::Working)),
        ("form.cancelled", Some(AgentState::Working)),
        ("session.idle", None),
        ("Stop", None),
    ] {
        let p = Payload {
            event: event.into(),
            ..Payload::default()
        };
        assert_eq!(state_for(&p), want, "{event}");
        assert_eq!(
            starts_turn(&p),
            matches!(event, "session.created" | "session.execution.started"),
            "{event}"
        );
    }
}

/// The plugin sends the events of the rules, and only those.
#[test]
fn the_plugin_sends_the_events_of_the_rules() {
    for event in claude::events(RULES) {
        assert!(PLUGIN.contains(&format!("\"{event}\"")), "{event}");
    }
    let mut named: Vec<&str> = PLUGIN
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|s| {
            ["session.", "permission.", "form."]
                .iter()
                .any(|p| s.starts_with(p))
        })
        .collect();
    named.sort_unstable();
    named.dedup();
    assert_eq!(
        named,
        claude::events(RULES)
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
    );
}

#[test]
fn session_ids_have_the_form_of_opencode() {
    // As opencode makes the ID of a session that starts at that millisecond, the first one in it.
    let random: Vec<u8> = (0..14).collect();
    assert_eq!(
        session_id(1_766_160_000_000, &random),
        "ses_4c8a91bffffe0123456789ABCD"
    );
    let a = new_session_id();
    assert!(is_session_id(&a), "{a}");
    assert_eq!(a.len(), "ses_".len() + 26);
    std::thread::sleep(std::time::Duration::from_millis(2));
    let b = new_session_id();
    assert!(b < a, "a later session sorts first: {a} {b}");
    for not in [
        "",
        "ses_",
        "ses_abc",
        "ses_0123456789ABCDEFGHIJ-KLMNO",
        "abc_0123456789ABCDEFGHIJKLMNO",
    ] {
        assert!(!is_session_id(not), "{not}");
    }
}

#[test]
fn config_loads_the_plugin_and_sets_the_model() {
    assert_eq!(
        config("/h/opencode-plugin", "").unwrap(),
        r#"{"plugins":["/h/opencode-plugin"]}"#
    );
    assert_eq!(
        config("/h/a \"b\"", "anthropic/claude-sonnet-5-5").unwrap(),
        r#"{"plugins":["/h/a \"b\""],"model":"anthropic/claude-sonnet-5-5"}"#
    );
}

#[test]
fn write_plugin_writes_it_once() {
    let home = tempfile::tempdir().unwrap();
    let dir = write_plugin(home.path()).unwrap();
    assert_eq!(dir, home.path().join(PLUGIN_DIR));
    assert_eq!(fs::read_to_string(dir.join("index.js")).unwrap(), PLUGIN);
    let package: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("package.json")).unwrap()).unwrap();
    assert_eq!(package["main"], "index.js");

    // An old version is replaced; the same one is left as it is.
    fs::write(dir.join("index.js"), "old").unwrap();
    write_plugin(home.path()).unwrap();
    assert_eq!(fs::read_to_string(dir.join("index.js")).unwrap(), PLUGIN);
    let before = fs::metadata(dir.join("index.js"))
        .unwrap()
        .modified()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_plugin(home.path()).unwrap();
    let after = fs::metadata(dir.join("index.js"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(before, after);
    let names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
}
