//! The look for skills in the Claude config folder, the repository and the plugins.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use serde_json::json;

use super::*;

/// A claude that lists the plugins in `plugins.json` of its config folder, notes its working
/// directory there, and fails when the file is missing.
const PLUGIN_CLAUDE: &str = r#"#!/bin/sh
[ "$*" = "plugin list --json" ] || exit 3
pwd -P >>"$CLAUDE_CONFIG_DIR/runs"
[ -f "$CLAUDE_CONFIG_DIR/plugins.json" ] || { echo "no list" >&2; exit 1; }
cat "$CLAUDE_CONFIG_DIR/plugins.json"
"#;

/// The skills that maestro looks for, as the built-in plugins need them.
const SKILLS: [&str; 2] = ["grilling", "junji"];

/// An [`Env`] whose claude is [`PLUGIN_CLAUDE`] and whose project has a Claude config folder.
struct Skills {
    e: Env,
    config: TempDir,
    _bin: TempDir,
}

impl Skills {
    fn new() -> Skills {
        let mut e = Env::new();
        let (bin, config) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let claude = bin.path().join("claude");
        fs::write(&claude, PLUGIN_CLAUDE).unwrap();
        fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
        e.launcher.claude = claude.to_str().unwrap().into();
        e.project.claude_config_dir = config.path().to_str().unwrap().into();
        let s = Skills {
            e,
            config,
            _bin: bin,
        };
        s.list(&[]);
        s
    }

    /// Sets the plugins that claude lists: the folder of each, and whether it is enabled.
    fn list(&self, plugins: &[(&Path, bool)]) {
        let mut entries = vec![json!({"id": "verbs@builtin", "enabled": true})];
        entries.extend(plugins.iter().map(|(root, enabled)| {
            json!({"id": "p@market", "scope": "user", "enabled": enabled, "installPath": root})
        }));
        let list = serde_json::to_vec(&entries).unwrap();
        fs::write(self.config.path().join("plugins.json"), list).unwrap();
    }

    /// Makes a plugin with the skill folder `skill`, and `skills` in its manifest.
    fn plugin(&self, name: &str, skill: &str, skills: serde_json::Value) -> PathBuf {
        let root = self.config.path().join("plugins").join(name);
        add_skill(&root.join(skill));
        fs::create_dir_all(root.join(".claude-plugin")).unwrap();
        let manifest = json!({"name": name, "skills": skills}).to_string();
        fs::write(root.join(".claude-plugin/plugin.json"), manifest).unwrap();
        root
    }

    /// The skills of the project's agents, from a look that did not fail.
    fn found(&self) -> Vec<String> {
        let (found, err) = self.e.launcher.skills(CTX, &self.e.project, &sought());
        assert!(err.is_none(), "{err:?}");
        found
    }

    fn can_grill(&self) -> bool {
        self.found().iter().any(|s| s == "grilling")
    }

    /// The working directory of each run of claude.
    fn runs(&self) -> Vec<String> {
        let runs = fs::read_to_string(self.config.path().join("runs")).unwrap_or_default();
        runs.lines().map(str::to_owned).collect()
    }
}

fn sought() -> Vec<String> {
    SKILLS.map(String::from).to_vec()
}

fn add_skill(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("SKILL.md"), "---\nname: x\n---\n").unwrap();
}

#[test]
fn finds_the_skill_in_the_config_folder_of_the_project() {
    let s = Skills::new();
    assert!(!s.can_grill());
    add_skill(&s.config.path().join("skills/grill-me"));
    assert!(!s.can_grill(), "another skill counts");
    fs::create_dir_all(s.config.path().join("skills/grilling")).unwrap();
    assert!(!s.can_grill(), "a folder without SKILL.md counts");
    add_skill(&s.config.path().join("skills/grilling"));
    assert!(s.can_grill());
}

#[test]
fn finds_the_skill_in_the_repository() {
    let s = Skills::new();
    add_skill(&Path::new(&s.e.project.repo).join(".claude/skills/grilling"));
    assert_eq!(s.found(), ["grilling"]);
    assert_eq!(s.runs().len(), 1, "claude did not run for the other skill");

    add_skill(&s.config.path().join("skills/junji"));
    assert_eq!(s.found(), SKILLS);
    assert_eq!(s.runs().len(), 1, "claude ran with every skill on disk");
}

#[test]
fn one_plugin_list_finds_every_skill() {
    let s = Skills::new();
    let grilling = s.plugin("grilling", "skills/grilling", json!(null));
    let junji = s.plugin("junji", "skills/junji", json!(null));
    s.list(&[(&junji, true), (&grilling, true)]);
    assert_eq!(s.found(), SKILLS);
    assert_eq!(s.runs().len(), 1);
    s.list(&[(&junji, true), (&grilling, false)]);
    assert_eq!(s.found(), ["junji"]);
}

#[test]
fn a_project_without_a_config_folder_uses_the_default_one() {
    let mut s = Skills::new();
    // With every skill on disk, the fake claude does not run: it needs `CLAUDE_CONFIG_DIR`, which
    // only the folder of a project sets.
    for skill in SKILLS {
        add_skill(&s.config.path().join("skills").join(skill));
    }
    s.e.project.claude_config_dir.clear();
    assert!(s.found().is_empty(), "no config folder is known");
    s.e.launcher.claude_dir = s.config.path().to_str().unwrap().into();
    assert_eq!(s.found(), SKILLS);

    // The folder of the project wins over the default one.
    let other = tempfile::tempdir().unwrap();
    fs::write(other.path().join("plugins.json"), "[]").unwrap();
    s.e.project.claude_config_dir = other.path().to_str().unwrap().into();
    assert!(!s.can_grill());
}

#[test]
fn finds_the_skill_of_an_enabled_plugin() {
    let s = Skills::new();
    let plain = s.plugin("plain", "skills/grilling", json!(null));
    s.list(&[(&plain, false)]);
    assert!(!s.can_grill(), "a disabled plugin counts");
    s.list(&[(&plain, true)]);
    assert!(s.can_grill());
    let repo = fs::canonicalize(&s.e.project.repo).unwrap();
    assert_eq!(s.runs(), [repo.to_str().unwrap(), repo.to_str().unwrap()]);
}

#[test]
fn follows_the_skill_paths_of_a_plugin_manifest() {
    let s = Skills::new();
    let tests = [
        (
            "skill",
            json!(["./skills/talk/other", "./skills/talk/grilling"]),
            true,
        ),
        ("folder", json!("./skills/talk"), true),
        ("unlisted", json!(["./skills/talk/other"]), false),
    ];
    for (name, skills, want) in tests {
        let root = s.plugin(name, "skills/talk/grilling", skills);
        s.list(&[(&root, true)]);
        assert_eq!(s.can_grill(), want, "{name}");
    }
}

#[test]
fn a_failed_plugin_list_is_an_error() {
    let s = Skills::new();
    add_skill(&s.config.path().join("skills/junji"));
    let err = || {
        let (found, err) = s.e.launcher.skills(CTX, &s.e.project, &sought());
        assert_eq!(found, ["junji"], "the skill on disk is lost");
        err.unwrap().to_string()
    };
    fs::write(s.config.path().join("plugins.json"), "no JSON").unwrap();
    assert!(
        err().starts_with("claude plugin list: parse output: "),
        "{}",
        err()
    );
    fs::remove_file(s.config.path().join("plugins.json")).unwrap();
    assert_eq!(err(), "claude plugin list: no list");
}

#[test]
fn a_missing_config_folder_is_not_created() {
    let mut s = Skills::new();
    let missing = s.config.path().join("missing");
    s.e.project.claude_config_dir = missing.to_str().unwrap().into();
    assert!(!s.can_grill());
    assert!(!missing.exists() && s.runs().is_empty());
}

#[test]
fn looks_only_for_the_skills_asked_for() {
    let s = Skills::new();
    add_skill(&s.config.path().join("skills/grilling"));
    add_skill(&s.config.path().join("skills/code-review"));
    let (found, err) =
        s.e.launcher
            .skills(CTX, &s.e.project, &["code-review".into()]);
    assert_eq!(
        (found, err.map(|e| e.to_string())),
        (vec!["code-review".to_owned()], None)
    );
    let (found, err) = s.e.launcher.skills(CTX, &s.e.project, &[]);
    assert!(found.is_empty() && err.is_none());
    assert!(s.runs().is_empty(), "claude ran with every skill on disk");
}

#[test]
fn the_built_in_project_has_no_repository_to_look_in() {
    let mut s = Skills::new();
    let home = s.e.store.home.clone();
    s.e.project.name = crate::store::TEMP_PROJECT.into();
    s.e.project.repo = crate::store::temp_dir(&home);
    // Before its first launch, its folder is not there: claude runs in the maestro home.
    assert_eq!(s.found(), Vec::<String>::new());
    let physical = |path: &Path| {
        fs::canonicalize(path)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(s.runs(), [physical(&home)]);

    // It has no repository, so maestro does not look in its folder.
    add_skill(&Path::new(&s.e.project.repo).join(".claude/skills/grilling"));
    assert_eq!(s.found(), Vec::<String>::new());
    assert_eq!(s.runs()[1], physical(Path::new(&s.e.project.repo)));
}
