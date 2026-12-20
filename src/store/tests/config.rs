//! Ports of `internal/store/config_test.go`.

use jiff::SignedDuration;

use super::*;
use crate::store::{Backend, parse_config};

// go: internal/store TestParseConfig
#[test]
fn test_parse_config() {
    let data = "projects:
  maestro:
    repo: ~/code/maestro
    claude_config_dir: ~/.claude-personal
    permission_mode: acceptEdits
    model: sonnet
  work-app:
    repo: /src/app
    prefix: APP
    keep_done_days: 30
  9lives:
    repo: /src/9lives
";
    let cfg = parse_config(data.as_bytes(), "/Users/u").unwrap();
    let want = [
        Project {
            name: "9lives".into(),
            repo: "/src/9lives".into(),
            prefix: "LIV".into(),
            ..Project::default()
        },
        Project {
            name: "maestro".into(),
            repo: "/Users/u/code/maestro".into(),
            prefix: "MAE".into(),
            claude_config_dir: "/Users/u/.claude-personal".into(),
            permission_mode: "acceptEdits".into(),
            model: "sonnet".into(),
            ..Project::default()
        },
        Project {
            name: "work-app".into(),
            repo: "/src/app".into(),
            prefix: "APP".into(),
            keep_done_days: 30,
            ..Project::default()
        },
    ];
    assert_eq!(cfg.projects, want);
    assert!(cfg.project("missing").is_none(), "project(missing) found");
}

#[test]
fn find_takes_a_whole_name_or_prefix() {
    let data = "projects:
  ext: {repo: /a, prefix: CLI}
  extensions: {repo: /b, prefix: EXT}
  Docs: {repo: /c, prefix: ONE}
  docs: {repo: /d, prefix: TWO}
";
    let cfg = parse_config(data.as_bytes(), "/Users/u").unwrap();
    let found = |query| cfg.find(query).map(|p| p.name.as_str());
    for (query, want) in [
        ("extensions", "extensions"),
        ("Extensions", "extensions"),
        ("cli", "ext"),
        // The exact case decides between a name and another project's prefix.
        ("ext", "ext"),
        ("EXT", "extensions"),
        ("docs", "docs"),
    ] {
        assert_eq!(found(query).unwrap(), want, "{query}");
    }
    for (query, want) in [
        (
            "Ext",
            r#""Ext" matches both project ext and project extensions"#,
        ),
        (
            "DOCS",
            r#""DOCS" matches both project Docs and project docs"#,
        ),
        (
            "exten",
            r#"no project in config.yml has the name or prefix "exten""#,
        ),
        ("", r#"no project in config.yml has the name or prefix """#),
    ] {
        assert_eq!(found(query).unwrap_err().to_string(), want, "{query}");
    }
}

// go: internal/store TestParseConfigEmpty
#[test]
fn test_parse_config_empty() {
    let cfg = parse_config(b"", "/Users/u").unwrap();
    assert!(cfg.projects.is_empty(), "parse_config(empty) = {cfg:?}");
}

// go: internal/store TestParseConfigErrors
#[test]
fn test_parse_config_errors() {
    for (name, data, want) in [
        (
            "missing repo",
            "projects:\n  a:\n    prefix: A\n",
            "repo is required",
        ),
        (
            "bad prefix",
            "projects:\n  a:\n    repo: /a\n    prefix: a-b\n",
            "prefix",
        ),
        (
            "shared prefix",
            "projects:\n  alpha:\n    repo: /a\n  alps:\n    repo: /b\n",
            "share the prefix",
        ),
        (
            "unknown field",
            "projects:\n  a:\n    repo: /a\n    colour: red\n",
            "colour",
        ),
        (
            "bad project name",
            "projects:\n  ../x:\n    repo: /a\n",
            "name must match",
        ),
        (
            "no letters",
            "projects:\n  \"123\":\n    repo: /a\n",
            "prefix",
        ),
        (
            "negative keep",
            "projects:\n  a:\n    repo: /a\n    keep_done_days: -1\n",
            "keep_done_days",
        ),
    ] {
        match parse_config(data.as_bytes(), "/Users/u") {
            Err(err) if err.to_string().contains(want) => {}
            got => panic!("{name}: {got:?}; want an error containing {want:?}"),
        }
    }
}

// go: internal/store TestKeepDone
#[test]
fn test_keep_done() {
    assert_eq!(
        Project::default().keep_done(),
        SignedDuration::from_hours(7 * 24),
        "default keep_done, want a week"
    );
    let p = Project {
        keep_done_days: 30,
        ..Project::default()
    };
    assert_eq!(p.keep_done(), SignedDuration::from_hours(30 * 24));
}

#[test]
fn the_backend_key_takes_only_known_back_ends() {
    for value in ["", "    backend: files\n", "    backend: null\n"] {
        let data = format!("projects:\n  a:\n    repo: /a\n{value}");
        let cfg = parse_config(data.as_bytes(), "").unwrap();
        assert_eq!(cfg.projects[0].backend, Backend::Files, "{value:?}");
    }
    let data = b"projects:\n  a:\n    repo: /a\n    backend: paper\n";
    let err = parse_config(data, "").unwrap_err().to_string();
    assert!(
        err.contains("projects.a.backend") && err.contains("`paper`") && err.contains("`files`"),
        "{err}"
    );
}

#[test]
fn the_issues_repo_belongs_to_the_github_back_end() {
    let config = |keys: &str| {
        let data = format!("projects:\n  a:\n    repo: /a\n{keys}");
        parse_config(data.as_bytes(), "").map_err(|e| e.to_string())
    };
    let cfg = config("    backend: github\n").unwrap();
    assert_eq!(cfg.projects[0].backend, Backend::Github);
    assert_eq!(cfg.projects[0].issues_repo, "");
    let cfg = config("    backend: github\n    issues_repo: gvc/my.tasks\n").unwrap();
    assert_eq!(cfg.projects[0].issues_repo, "gvc/my.tasks");

    let err = config("    issues_repo: gvc/tasks\n").unwrap_err();
    assert_eq!(err, r#"project "a": issues_repo needs backend: github"#);
    for repo in ["tasks", "gvc/", "/tasks", "gvc/a/b", "-x/a", "gvc/a b"] {
        let err = config(&format!("    backend: github\n    issues_repo: {repo}\n")).unwrap_err();
        assert!(
            err.contains("must have the form OWNER/REPO"),
            "{repo}: {err}"
        );
    }
}

#[test]
fn the_agent_of_a_project_is_claude_by_default() {
    let data = "projects:
  a: {repo: /a}
  b: {repo: /b, agent: codex}
  c: {repo: /c, agent: opencode}
  d: {repo: /d, agent: claude}
  e: {repo: /e, agent: }
";
    let cfg = parse_config(data.as_bytes(), "/Users/u").unwrap();
    let agents: Vec<_> = cfg
        .projects
        .iter()
        .map(|p| (p.name.as_str(), p.agent))
        .collect();
    assert_eq!(
        agents,
        [
            ("a", AgentCli::Claude),
            ("b", AgentCli::Codex),
            ("c", AgentCli::Opencode),
            ("d", AgentCli::Claude),
            ("e", AgentCli::Claude),
        ]
    );

    let err = parse_config(b"projects:\n  a: {repo: /a, agent: gemini}\n", "/Users/u").unwrap_err();
    assert!(err.to_string().contains("gemini"), "{err}");
}

#[test]
fn agent_cli_names() {
    for cli in AgentCli::ALL {
        assert_eq!(AgentCli::parse(cli.name()).unwrap(), cli);
        assert_eq!(cli.to_string(), cli.name());
    }
    assert_eq!(AgentCli::default(), AgentCli::Claude);
    assert_eq!(
        AgentCli::parse("Codex").unwrap_err().to_string(),
        r#"unknown agent "Codex": want claude, codex or opencode"#
    );
}

#[test]
fn a_new_project_writes_its_agent_unless_claude() {
    let (_home, s) = new_test_store();
    let repo = tempfile::tempdir().unwrap();
    let repo = repo.path().to_str().unwrap();
    for (name, agent) in [("one", AgentCli::Claude), ("two", AgentCli::Opencode)] {
        s.add_project(Project {
            name: name.into(),
            repo: repo.into(),
            agent,
            ..Project::default()
        })
        .unwrap();
    }
    let data = fs::read_to_string(s.home.join(crate::store::CONFIG_FILE)).unwrap();
    assert_eq!(
        data,
        format!(
            "projects:\n  one:\n    repo: {repo}\n    prefix: ONE\n  two:\n    repo: {repo}\n    prefix: TWO\n    agent: opencode\n"
        )
    );
    let cfg = s.config().unwrap();
    assert_eq!(cfg.project("two").unwrap().agent, AgentCli::Opencode);
}

#[test]
fn plugins_are_on_unless_config_turns_them_off() {
    let config = |plugins: &str| {
        let data = format!("projects:\n  a:\n    repo: /a\n{plugins}");
        parse_config(data.as_bytes(), "").map_err(|e| e.to_string())
    };
    assert!(config("").unwrap().plugins.is_empty());
    let cfg = config(
        "plugins:\n  junji:\n    enabled: false\n  grilling:\n    enabled: true\n  \
         review:\n  audit: {}\n  notes:\n    enabled:\n",
    )
    .unwrap();
    let on = |name: &str| cfg.plugins[name].enabled;
    assert!(!on("junji"));
    assert!(on("grilling") && on("review") && on("audit") && on("notes"));
    assert_eq!(cfg.plugins.len(), 5);
    assert_eq!(cfg.projects.len(), 1);
    assert!(config("plugins:\n").unwrap().plugins.is_empty());

    let err = config("plugins:\n  junji:\n    key: x\n").unwrap_err();
    assert!(err.contains("unknown field `key`"), "{err}");
    let err = config("plugins:\n  junji:\n    enabled: maybe\n").unwrap_err();
    assert!(err.contains("plugins.junji.enabled"), "{err}");
}

#[test]
fn work_rules_are_set_for_every_project_and_for_one() {
    let config = |data: &str| parse_config(data.as_bytes(), "").map_err(|e| e.to_string());
    let cfg = config("projects:\n  a:\n    repo: /a\n").unwrap();
    assert_eq!(cfg.work_rules, None);
    assert_eq!(cfg.projects[0].work_rules, None);

    let cfg = config(
        "work_rules: |
  {{default}}
  - Answer in Portuguese.
projects:
  a:
    repo: /a
    work_rules: \"- Run {{maestro}} check {{id}} <n> after each step.\"
  b:
    repo: /b
    work_rules:
  c:
    repo: /c
    work_rules: ''
",
    )
    .unwrap();
    assert_eq!(
        cfg.work_rules.as_deref(),
        Some("{{default}}\n- Answer in Portuguese.\n")
    );
    let rules = |name: &str| cfg.project(name).unwrap().work_rules.clone();
    assert_eq!(
        rules("a").as_deref(),
        Some("- Run {{maestro}} check {{id}} <n> after each step.")
    );
    // Null reads as unset, and empty as rules with no rule.
    assert_eq!(rules("b"), None);
    assert_eq!(rules("c").as_deref(), Some(""));
    assert_eq!(config("work_rules:\n").unwrap().work_rules, None);
}

#[test]
fn a_bad_placeholder_in_work_rules_is_an_error_of_the_config() {
    let config = |data: &str| parse_config(data.as_bytes(), "").unwrap_err().to_string();
    assert_eq!(
        config("work_rules: \"Run {{cli}}.\"\n"),
        "work_rules: unknown placeholder {{cli}}: use {{maestro}}, {{id}} or {{default}}"
    );
    assert_eq!(
        config("projects:\n  a:\n    repo: /a\n    work_rules: |\n      - {{branch\n"),
        "project \"a\": work_rules: {{ without }}"
    );
    // Unquoted, YAML reads {{default}} as a mapping.
    let err = config("work_rules: {{default}}\n");
    assert!(err.contains("work_rules"), "{err}");
}
