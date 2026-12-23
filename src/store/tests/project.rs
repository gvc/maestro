//! Ports of `internal/store/project_test.go`.

use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::store::{Backend, CONFIG_FILE, Launch, ProjectEdit, Status};

/// A store whose user home holds the directories `code/app` and `code/other`. The two
/// directories live as long as the returned guards.
struct ProjectStore {
    _home: TempDir,
    _user_home: TempDir,
    s: Store,
}

fn project_store() -> ProjectStore {
    let home = tempfile::tempdir().unwrap();
    let user_home = tempfile::tempdir().unwrap();
    let mut s = Store::new(home.path());
    s.user_home = user_home.path().to_str().unwrap().to_owned();
    for dir in ["code/app", "code/other"] {
        fs::create_dir_all(user_home.path().join(dir)).unwrap();
    }
    ProjectStore {
        _home: home,
        _user_home: user_home,
        s,
    }
}

fn write_config(s: &Store, content: &str, perm: u32) -> PathBuf {
    let path = s.home.join(CONFIG_FILE);
    fs::write(&path, content).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(perm)).unwrap();
    path
}

fn read_config(s: &Store) -> String {
    fs::read_to_string(s.home.join(CONFIG_FILE)).unwrap()
}

fn app(repo: &str) -> Project {
    Project {
        name: "app".into(),
        repo: repo.into(),
        ..Project::default()
    }
}

// go: internal/store TestAddProjectCreatesConfig
#[test]
fn test_add_project_creates_config() {
    let mut ps = project_store();
    ps.s.home = ps.s.home.join("not-yet");
    let s = &ps.s;
    let cfg = s.add_project(app("~/code/app")).unwrap();
    assert_eq!(
        read_config(s),
        "projects:\n  app:\n    repo: ~/code/app\n    prefix: APP\n"
    );
    let want = Project {
        name: "app".into(),
        repo: format!("{}/code/app", s.user_home),
        prefix: "APP".into(),
        ..Project::default()
    };
    assert_eq!(cfg.projects, [want, temp_project(s)]);
}

// go: internal/store TestAddProjectKeepsTheFile
#[test]
fn test_add_project_keeps_the_file() {
    let ps = project_store();
    let s = &ps.s;
    let before = "# my projects
projects:
    zeta:   # last by name, first in the file
        repo: /src/zeta
        prefix: ZET
    alpha:
        repo: ~/code/other

# trailing comment
";
    let path = write_config(s, before, 0o600);
    let cfg = s
        .add_project(Project {
            name: "app".into(),
            repo: "~/code/app".into(),
            prefix: "APX".into(),
            claude_config_dir: "~/.claude-work".into(),
            permission_mode: "acceptEdits".into(),
            ..Project::default()
        })
        .unwrap();
    let want = format!(
        "{before}    app:\n        repo: ~/code/app\n        prefix: APX\n        claude_config_dir: ~/.claude-work\n        permission_mode: acceptEdits\n"
    );
    assert_eq!(read_config(s), want);
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "permissions");
    let names: Vec<&str> = cfg.projects.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["alpha", "app", "temp", "zeta"]);
    let app = cfg.project("app").unwrap();
    assert_eq!(
        app.claude_config_dir,
        format!("{}/.claude-work", s.user_home)
    );
    assert_eq!(app.permission_mode, "acceptEdits");
}

// go: internal/store TestAddProjectNoFinalNewlineAndEmptyProjects
#[test]
fn test_add_project_no_final_newline_and_empty_projects() {
    for (name, before, want) in [
        (
            "no final newline",
            "projects:\n  a:\n    repo: /a",
            "projects:\n  a:\n    repo: /a\n  app:\n    repo: /APP\n    prefix: APP\n",
        ),
        (
            "empty projects",
            "projects:\n",
            "projects:\n  app:\n    repo: /APP\n    prefix: APP\n",
        ),
        (
            "comments only",
            "# nothing yet\n",
            "# nothing yet\nprojects:\n  app:\n    repo: /APP\n    prefix: APP\n",
        ),
    ] {
        let ps = project_store();
        let s = &ps.s;
        let repo = format!("{}/code/app", s.user_home);
        write_config(s, before, 0o644);
        s.add_project(app(&repo))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(read_config(s), want.replace("/APP", &repo), "{name}");
    }
}

// go: internal/store TestAddProjectQuotesValues
#[test]
fn test_add_project_quotes_values() {
    let ps = project_store();
    let s = &ps.s;
    let dir = format!("{}/code/a: b", s.user_home);
    fs::create_dir_all(&dir).unwrap();
    let cfg = s
        .add_project(Project {
            name: "123".into(),
            repo: dir.clone(),
            prefix: "NUM".into(),
            ..Project::default()
        })
        .unwrap();
    assert_eq!(cfg.project("123").map(|p| p.repo.as_str()), Some(&*dir));
    let got = read_config(s);
    assert!(got.contains("\"123\":"), "name not quoted:\n{got}");
}

// go: internal/store TestAddProjectErrors
#[test]
fn test_add_project_errors() {
    let existing = "projects:\n  app:\n    repo: ~/code/app\n";
    let project = |name: &str, repo: &str, prefix: &str, claude: &str| Project {
        name: name.into(),
        repo: repo.into(),
        prefix: prefix.into(),
        claude_config_dir: claude.into(),
        ..Project::default()
    };
    for (name, config, p, want) in [
        (
            "bad name",
            "",
            project("my app", "~/code/app", "", ""),
            "must match",
        ),
        (
            "bad prefix",
            "",
            project("x", "~/code/app", "a-b", ""),
            "prefix",
        ),
        (
            "no letters",
            "",
            project("123", "~/code/app", "", ""),
            "prefix",
        ),
        ("no repo", "", project("x", "", "", ""), "repo is required"),
        (
            "relative repo",
            "",
            project("x", "code/app", "", ""),
            "absolute path",
        ),
        (
            "relative claude",
            "",
            project("x", "~/code/app", "", ".claude"),
            "claude_config_dir",
        ),
        (
            "missing repo",
            "",
            project("x", "~/code/missing", "", ""),
            "not a directory",
        ),
        (
            "repo is a file",
            "",
            project("x", "~/file", "", ""),
            "not a directory",
        ),
        (
            "taken name",
            existing,
            project("app", "~/code/other", "OTH", ""),
            "already exists",
        ),
        (
            "taken prefix",
            existing,
            project("apple", "~/code/other", "", ""),
            "prefix APP is taken by project app",
        ),
        (
            "broken config",
            "projects:\n  app:\n    colour: red\n",
            project("x", "~/code/app", "", ""),
            "colour",
        ),
        (
            "flow style",
            "projects: {a: {repo: /a}}\n",
            project("x", "~/code/app", "", ""),
            "add it by hand",
        ),
        (
            "empty flow style",
            "projects: {}\n",
            project("x", "~/code/app", "", ""),
            "add it by hand",
        ),
        (
            "second document",
            "projects:\n  a:\n    repo: /a\n...\n",
            project("x", "~/code/app", "", ""),
            "add it by hand",
        ),
    ] {
        let ps = project_store();
        let s = &ps.s;
        fs::write(format!("{}/file", s.user_home), "").unwrap();
        if !config.is_empty() {
            write_config(s, config, 0o644);
        }
        match s.add_project(p) {
            Err(err) if err.to_string().contains(want) => {}
            got => panic!("{name}: {got:?}; want an error containing {want:?}"),
        }
        let got = fs::read_to_string(s.home.join(CONFIG_FILE));
        if config.is_empty() {
            assert!(got.is_err(), "{name}: config.yml written:\n{got:?}");
        } else {
            assert_eq!(got.unwrap(), config, "{name}: config.yml changed");
        }
    }
}

/// A task's ID names one task, so a prefix that the tasks of another project use is taken, even when
/// `config.yml` no longer has it.
#[test]
fn a_prefix_that_tasks_of_another_project_use_is_taken() {
    let ps = project_store();
    let s = &ps.s;
    s.create(&maestro_project(), "Old", "", Status::Todo)
        .unwrap(); // MAE-1
    let before = "projects:\n  app:\n    repo: ~/code/app\n";
    write_config(s, before, 0o644);
    let want = "prefix MAE is taken by tasks of project maestro";
    let mae = Project {
        name: "mae".into(),
        ..app("~/code/other")
    };
    assert_eq!(s.add_project(mae).unwrap_err().to_string(), want);
    let edit = ProjectEdit {
        prefix: Some("MAE".into()),
        ..ProjectEdit::default()
    };
    let err = s.edit_project("app", edit).unwrap_err();
    assert_eq!(err.to_string(), want);
    assert_eq!(read_config(s), before);

    // The project of those tasks gets its prefix back.
    let maestro = Project {
        name: "maestro".into(),
        ..app("~/code/other")
    };
    s.add_project(maestro).unwrap();
}

/// A change of every key: the values change, and comments, quotes, order and the other projects stay.
#[test]
fn edit_project_changes_only_the_values() {
    let ps = project_store();
    let s = &ps.s;
    let before = "# my projects
projects:
    zeta:   # last by name, first in the file
        repo: /src/zeta
        prefix: ZET
    app:    # the app
        # where it is
        repo: \"~/code/app\"     # required
        prefix: APP\t# tasks
        claude_config_dir:   # none yet
        permission_mode: 'plan'
        model: sonnet
        keep_done_days: 14   # two weeks

        # the end of app
    beta:
        repo: /src/beta

# trailing comment
";
    let path = write_config(s, before, 0o600);
    let cfg = s
        .edit_project(
            "app",
            ProjectEdit {
                repo: Some("~/code/other".into()),
                prefix: Some("APX".into()),
                agent: Some(AgentCli::Codex),
                claude_config_dir: Some("~/.claude: work".into()),
                permission_mode: Some("acceptEdits".into()),
                model: Some(String::new()),
                keep_done_days: Some(3),
                archived: Some(true),
            },
        )
        .unwrap();
    let want = before
        .replace("\"~/code/app\"     #", "~/code/other     #")
        .replace("APP\t#", "APX\t#")
        .replace(
            "claude_config_dir:   #",
            "claude_config_dir: '~/.claude: work'   #",
        )
        .replace("'plan'", "acceptEdits")
        .replace("        model: sonnet\n", "")
        .replace(
            "14   # two weeks\n",
            "3   # two weeks\n        agent: codex\n        archived: true\n",
        );
    assert_eq!(read_config(s), want);
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "permissions");
    let changed = Project {
        name: "app".into(),
        repo: format!("{}/code/other", s.user_home),
        prefix: "APX".into(),
        agent: AgentCli::Codex,
        claude_config_dir: format!("{}/.claude: work", s.user_home),
        permission_mode: "acceptEdits".into(),
        model: String::new(),
        keep_done_days: 3,
        auto_agents: 0,
        archived: true,
        backend: Backend::Files,
        issues_repo: String::new(),
        todoist_project: String::new(),
    };
    assert_eq!(cfg.project("app"), Some(&changed));
    let names: Vec<&str> = cfg.projects.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["app", "beta", "temp", "zeta"]);
}

/// The edits find the projects among the other keys, and leave `plugins:` as it is.
#[test]
fn the_edits_keep_the_plugins() {
    let ps = project_store();
    let s = &ps.s;
    let before = "plugins:   # off
  junji:
    enabled: false
projects:
  beta:
    repo: /src/beta

# the plugins of the user
";
    write_config(s, before, 0o644);
    let edit = ProjectEdit {
        model: Some("sonnet".into()),
        ..ProjectEdit::default()
    };
    let cfg = s.edit_project("beta", edit).unwrap();
    let edited = before.replace("/src/beta\n", "/src/beta\n    model: sonnet\n");
    assert_eq!(read_config(s), edited);
    assert!(!cfg.plugins["junji"].enabled);

    let cfg = s.add_project(app("~/code/app")).unwrap();
    assert_eq!(
        read_config(s),
        edited.clone() + "  app:\n    repo: ~/code/app\n    prefix: APP\n"
    );
    assert!(!cfg.plugins["junji"].enabled);

    // With plugins after the projects, a new project goes right after the projects.
    let before = "projects:
  beta:
    repo: /src/beta
    model: haiku

# turned off
plugins:
  junji:
    enabled: false
";
    write_config(s, before, 0o644);
    let cfg = s.add_project(app("~/code/app")).unwrap();
    let want = before.replace(
        "model: haiku\n",
        "model: haiku\n  app:\n    repo: ~/code/app\n    prefix: APP\n",
    );
    assert_eq!(read_config(s), want);
    assert_eq!(cfg.projects.len(), 3);
    assert!(!cfg.plugins["junji"].enabled);
    let edit = ProjectEdit {
        archived: Some(true),
        ..ProjectEdit::default()
    };
    s.edit_project("app", edit).unwrap();
    let archived = want.replace("prefix: APP\n", "prefix: APP\n    archived: true\n");
    assert_eq!(read_config(s), archived);
}

#[test]
fn edit_project_archives_and_restores() {
    let ps = project_store();
    let s = &ps.s;
    for before in [
        "projects:\n  a:\n    repo: /a\n  app:\n    repo: ~/code/app\n",
        "projects:\n  app:\n    repo: ~/code/app\n  b:\n    repo: /b\n",
        "---\nprojects:\n  \"app\":\n    'repo': ~/code/app\n",
        "\u{feff}projects:\n  app:\n    repo: ~/code/app\n",
        "projects:\r\n  app:\r\n    repo: ~/code/app\r\n",
    ] {
        write_config(s, before, 0o644);
        let archive = |archived| {
            let edit = ProjectEdit {
                archived: Some(archived),
                ..ProjectEdit::default()
            };
            let cfg = s.edit_project("app", edit).unwrap();
            assert_eq!(cfg.project("app").unwrap().archived, archived);
        };
        archive(true);
        let entry = read_config(s);
        assert!(
            entry.contains("~/code/app\n    archived: true\n")
                || entry.contains("~/code/app\r\n    archived: true\n"),
            "config.yml =\n{entry}"
        );
        archive(true);
        assert_eq!(read_config(s), entry, "archived twice");
        archive(false);
        assert_eq!(read_config(s), before);
    }
    // A file that does not end its last line gets an end.
    write_config(s, "projects:\n  app:\n    repo: ~/code/app", 0o644);
    let edit = ProjectEdit {
        archived: Some(true),
        ..ProjectEdit::default()
    };
    s.edit_project("app", edit).unwrap();
    assert_eq!(
        read_config(s),
        "projects:\n  app:\n    repo: ~/code/app\n    archived: true\n"
    );
}

/// An empty prefix is written as the default one, as it is for a new project.
#[test]
fn edit_project_writes_the_default_prefix() {
    let ps = project_store();
    let s = &ps.s;
    write_config(
        s,
        "projects:\n  app:\n    repo: ~/code/app\n    prefix: XYZ\n",
        0o644,
    );
    let edit = ProjectEdit {
        prefix: Some(String::new()),
        ..ProjectEdit::default()
    };
    s.edit_project("app", edit).unwrap();
    assert_eq!(
        read_config(s),
        "projects:\n  app:\n    repo: ~/code/app\n    prefix: APP\n"
    );
}

#[test]
fn edit_project_errors() {
    let block = "projects:\n  app:\n    repo: ~/code/app\n  b:\n    repo: /b\n    prefix: BBB\n";
    let none = ProjectEdit::default;
    let text = |s: &str| Some(s.to_string());
    for (name, config, project, edit, want) in [
        ("unknown project", block, "c", none(), "no project c in"),
        (
            "no repo",
            block,
            "app",
            ProjectEdit {
                repo: text(""),
                ..none()
            },
            "repo is required",
        ),
        (
            "relative repo",
            block,
            "app",
            ProjectEdit {
                repo: text("x"),
                ..none()
            },
            "absolute path",
        ),
        (
            "missing repo",
            block,
            "app",
            ProjectEdit {
                repo: text("~/x"),
                ..none()
            },
            "not a directory",
        ),
        (
            "bad prefix",
            block,
            "app",
            ProjectEdit {
                prefix: text("a-b"),
                ..none()
            },
            "must match",
        ),
        (
            "taken prefix",
            block,
            "app",
            ProjectEdit {
                prefix: text("BBB"),
                ..none()
            },
            "taken by project b",
        ),
        (
            "relative claude",
            block,
            "app",
            ProjectEdit {
                claude_config_dir: text(".claude"),
                ..none()
            },
            "claude_config_dir",
        ),
        (
            "negative days",
            block,
            "app",
            ProjectEdit {
                keep_done_days: Some(-1),
                ..none()
            },
            "must not be negative",
        ),
        (
            "flow style",
            "projects:\n  app: {repo: /a}\n",
            "app",
            ProjectEdit {
                archived: Some(true),
                ..none()
            },
            "edit it by hand",
        ),
        (
            "flow style on several lines",
            "projects:\n  app: {\n    repo: /a,\n    prefix: APP\n  }\n",
            "app",
            ProjectEdit {
                repo: text("~/code/other"),
                ..none()
            },
            "edit it by hand",
        ),
        (
            "flow style projects",
            "projects: {app: {repo: /a}}\n",
            "app",
            ProjectEdit {
                model: text("sonnet"),
                ..none()
            },
            "edit it by hand",
        ),
        (
            "value that another project uses",
            "projects:\n  app:\n    repo: &r /a\n  b:\n    repo: *r\n",
            "app",
            ProjectEdit {
                repo: text("~/code/other"),
                ..none()
            },
            "edit it by hand",
        ),
    ] {
        let ps = project_store();
        let s = &ps.s;
        write_config(s, config, 0o644);
        match s.edit_project(project, edit) {
            Err(err) if err.to_string().contains(want) => {}
            got => panic!("{name}: {got:?}; want an error containing {want:?}"),
        }
        assert_eq!(read_config(s), config, "{name}: config.yml changed");
    }
}

/// Worktrees are in the repo, conversations are in the Claude folder, and agents must stay in sight.
#[test]
fn a_project_with_launched_tasks_keeps_its_folders() {
    let ps = project_store();
    let s = &ps.s;
    let before = "projects:\n  app:\n    repo: ~/code/app\n";
    write_config(s, before, 0o644);
    for id in ["APP-10", "APP-2"] {
        s.create_launch(&Launch {
            project: "app".into(),
            id: id.into(),
            ..Launch::default()
        })
        .unwrap();
    }
    let none = ProjectEdit::default;
    for (edit, why) in [
        (
            ProjectEdit {
                archived: Some(true),
                ..none()
            },
            "it has launched tasks",
        ),
        (
            ProjectEdit {
                repo: Some("~/code/other".into()),
                ..none()
            },
            "the repo cannot change with launched tasks",
        ),
        (
            ProjectEdit {
                claude_config_dir: Some("~/.claude-work".into()),
                ..none()
            },
            "the Claude dir cannot change with launched tasks",
        ),
    ] {
        let err = s.edit_project("app", edit).unwrap_err().to_string();
        assert_eq!(err, format!("{why}: APP-2, APP-10"));
        assert_eq!(read_config(s), before);
    }
    // The other keys apply to the next launch or resume.
    let edit = ProjectEdit {
        model: Some("sonnet".into()),
        ..none()
    };
    s.edit_project("app", edit).unwrap();

    s.remove_launch("app", "APP-2").unwrap();
    s.remove_launch("app", "APP-10").unwrap();
    let edit = ProjectEdit {
        archived: Some(true),
        ..none()
    };
    s.edit_project("app", edit).unwrap();
}

#[test]
fn the_built_in_project_is_there_without_a_config() {
    let ps = project_store();
    let s = &ps.s;
    assert_eq!(s.config().unwrap().projects, [temp_project(s)]);
    assert!(!s.home.join(CONFIG_FILE).exists());
}

#[test]
fn the_first_change_of_the_built_in_project_writes_its_entry() {
    let ps = project_store();
    let s = &ps.s;
    // No config.yml yet: the change makes it.
    let edit = ProjectEdit {
        model: Some("sonnet".into()),
        ..ProjectEdit::default()
    };
    let cfg = s.edit_project("temp", edit).unwrap();
    assert_eq!(
        read_config(s),
        "projects:\n  temp:\n    prefix: TMP\n    model: sonnet\n"
    );
    let want = Project {
        model: "sonnet".into(),
        ..temp_project(s)
    };
    assert_eq!(s.config().unwrap().projects, std::slice::from_ref(&want));
    assert_eq!(cfg.projects, [want]);

    // The entry goes after the other projects, and the plugins stay as they are.
    let before = "projects:
  beta:
    repo: /src/beta   # mine

plugins:
  junji:
    enabled: false
";
    write_config(s, before, 0o644);
    let archive = |archived| ProjectEdit {
        archived: Some(archived),
        ..ProjectEdit::default()
    };
    let cfg = s.edit_project("temp", archive(true)).unwrap();
    let archived = before.replace(
        "# mine\n",
        "# mine\n  temp:\n    prefix: TMP\n    archived: true\n",
    );
    assert_eq!(read_config(s), archived);
    assert!(cfg.project("temp").unwrap().archived);
    assert!(!cfg.plugins["junji"].enabled);

    // A later change edits the entry, and an empty prefix is the built-in one.
    let edit = ProjectEdit {
        prefix: Some(String::new()),
        ..archive(false)
    };
    let cfg = s.edit_project("temp", edit).unwrap();
    assert_eq!(
        read_config(s),
        before.replace("# mine\n", "# mine\n  temp:\n    prefix: TMP\n")
    );
    assert_eq!(cfg.project("temp"), Some(&temp_project(s)));
}

#[test]
fn the_built_in_project_keeps_its_name_and_its_folder() {
    let ps = project_store();
    let s = &ps.s;
    write_config(s, "projects:\n  beta:\n    repo: /src/beta\n", 0o644);
    let err = s
        .add_project(Project {
            name: "temp".into(),
            ..app("~/code/app")
        })
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "project temp is built in: e in the Projects view changes it"
    );
    let err = s
        .add_project(Project {
            name: "scratch".into(),
            prefix: "TMP".into(),
            ..app("~/code/app")
        })
        .unwrap_err();
    assert_eq!(err.to_string(), "prefix TMP is taken by project temp");

    let edit = ProjectEdit {
        repo: Some("~/code/other".into()),
        ..ProjectEdit::default()
    };
    let err = s.edit_project("temp", edit).unwrap_err();
    assert_eq!(
        err.to_string(),
        "project temp is built in: its folder cannot change"
    );
    assert!(!read_config(s).contains("temp"), "{}", read_config(s));
}
