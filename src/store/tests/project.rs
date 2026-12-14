//! Ports of `internal/store/project_test.go`.

use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::store::CONFIG_FILE;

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
    assert_eq!(cfg.projects, [want]);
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
    assert_eq!(names, ["alpha", "app", "zeta"]);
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
