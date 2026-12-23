//! maestro's plugins. Each plugin is a folder, named as the plugin, with two files: `plugin.yml`,
//! its manifest, and `rules.md`, rules for agents. A plugin is one of two kinds:
//!
//! - A launch mode: a key that launches a todo or backlog task with rules after the launch prompt,
//!   as `g` launches one whose agent grills the user first. Its manifest has the key, the words
//!   that show it, and the Claude skill that it needs, if any.
//! - A back-end: where the projects that name it in `backend` keep their tasks, as `github` keeps
//!   them in GitHub issues. Its code is compiled into maestro under the plugin's name (see
//!   [`Backend`]). Its manifest says `kind: backend`, and its rules are more work rules for the
//!   agent of one of its tasks.
//!
//! In rules, `{{maestro}}` stands for the maestro binary and `{{id}}` for the task ID. The rules
//! of a back-end have placeholders of their own (see [`BackendPlugin`]).
//!
//! The built-in plugins are compiled in from `plugins/` of the repository. The user's are in
//! `plugins/` of the maestro home, and one with the name of a built-in replaces it. A back-end
//! needs code, so the user's folder can only replace a built-in back-end's. `plugins:` in
//! `config.yml` turns plugins off.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::{Error, reason};
use crate::launch::shell_word;
use crate::store::{Backend, CONFIG_FILE, IssueRef, PluginSetting, Task};
use crate::template;

/// The folder of the user's plugins in the maestro home.
pub const PLUGINS_DIR: &str = "plugins";

/// The launch mode of an agent that works alone. `maestro start` launches with it.
pub const AUTO: &str = "auto";

const MANIFEST_FILE: &str = "plugin.yml";
const RULES_FILE: &str = "rules.md";

/// The keys of the list that maestro itself uses, which no plugin can take. Keep it in step with
/// `Model::press` and the views of the TUI, and with `press` in `web/src/App.tsx`.
pub(crate) const RESERVED_KEYS: &str = "q?/nNPeapomsdDcjkbt12345";

/// A plugin that comes with maestro.
struct Builtin {
    name: &'static str,
    manifest: &'static str,
    rules: &'static str,
}

/// The built-in plugins. The launch modes are in the order of their keys in the hints and the help.
const BUILTINS: [Builtin; 4] = [
    Builtin {
        name: "grilling",
        manifest: include_str!("../../plugins/grilling/plugin.yml"),
        rules: include_str!("../../plugins/grilling/rules.md"),
    },
    Builtin {
        name: "junji",
        manifest: include_str!("../../plugins/junji/plugin.yml"),
        rules: include_str!("../../plugins/junji/rules.md"),
    },
    Builtin {
        name: AUTO,
        manifest: include_str!("../../plugins/auto/plugin.yml"),
        rules: include_str!("../../plugins/auto/rules.md"),
    },
    Builtin {
        name: "github",
        manifest: include_str!("../../plugins/github/plugin.yml"),
        rules: include_str!("../../plugins/github/rules.md"),
    },
];

/// `kind` in `plugin.yml`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    /// A key that launches a task with rules.
    #[default]
    Launch,
    /// Where projects keep their tasks.
    Backend,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Kind::Launch => "launch mode",
            Kind::Backend => "back-end",
        })
    }
}

/// The kind of plugin that `plugin.yml` describes, read before the rest of it.
#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    kind: Kind,
}

/// `plugin.yml` of a launch mode.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[serde(default, rename = "kind")]
    _kind: Kind,
    key: String,
    label: String,
    verb: String,
    help: String,
    #[serde(default)]
    skill: Option<String>,
}

/// `plugin.yml` of a back-end: its kind, and nothing else.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BackendManifest {
    #[serde(rename = "kind")]
    _kind: Kind,
}

/// A launch mode: a key that launches a task with rules after the launch prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    /// The name of its folder.
    pub name: String,
    /// The key that launches with it: one character.
    pub key: String,
    /// The word of its key in the hints, and of a launch in errors: `g grill`, `grill MAE-3: …`.
    pub label: String,
    /// What its agent does, for the refusal of a launched task: `g grills only at launch`.
    pub verb: String,
    /// The line of its key in the key help: `launch to grill`.
    pub help: String,
    /// The Claude skill that the agents of a project need for the key to work there. Empty when
    /// the key works in every project.
    pub skill: String,
    /// The folder of a plugin of the user. `None` for a built-in one.
    pub dir: Option<PathBuf>,
    /// The rules, without the blank line before them and the line break after them. Their
    /// placeholders are known.
    rules: String,
}

impl Plugin {
    /// Reads a launch mode from the text of its two files. `file` names a file of the plugin in
    /// errors.
    fn parse(
        name: &str,
        manifest: &str,
        rules: &str,
        dir: Option<PathBuf>,
        file: impl Fn(&str) -> String,
    ) -> Result<Plugin, String> {
        let m: Manifest = serde_norway::from_str(manifest)
            .map_err(|e| format!("{}: {e}", file(MANIFEST_FILE)))?;
        let bad = |field: &str, why: &str| format!("{}: {field} {why}", file(MANIFEST_FILE));
        let mut chars = m.key.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if !c.is_whitespace() && !c.is_control() => {}
            _ => return Err(bad("key", "must be one character")),
        }
        for (field, value) in [("label", &m.label), ("verb", &m.verb), ("help", &m.help)] {
            if value.trim().is_empty() || value.contains(['\n', '\r']) {
                return Err(bad(field, "must be one line of text"));
            }
        }
        let skill = m.skill.unwrap_or_default();
        if skill.contains(['/', '\\', '\n']) || skill == "." || skill == ".." {
            return Err(bad("skill", "must be the name of a skill folder"));
        }
        let rules = trim_rules(rules);
        if rules.is_empty() {
            return Err(format!("{}: no rules", file(RULES_FILE)));
        }
        template::fill(rules, &[("maestro", ""), ("id", "")], &[])
            .map_err(|e| format!("{}: {e}", file(RULES_FILE)))?;
        Ok(Plugin {
            name: name.to_owned(),
            key: m.key,
            label: m.label.trim().to_owned(),
            verb: m.verb.trim().to_owned(),
            help: m.help.trim().to_owned(),
            skill,
            dir,
            rules: rules.to_owned(),
        })
    }

    /// The rules for the agent of task `id`, to go right after the launch prompt: a blank line,
    /// then the rules, which end with a line break. `maestro` is the absolute path of the maestro
    /// binary.
    pub fn rules(&self, id: &str, maestro: &str) -> String {
        // The placeholders were checked when the plugin was read.
        let cli = shell_word(maestro);
        let values = [("maestro", cli.as_str()), ("id", id)];
        let rules = template::fill(&self.rules, &values, &[]).unwrap_or_default();
        format!("\n{rules}\n")
    }
}

/// The plugin of a back-end: the rules that the agent of one of its tasks
/// gets after the work rules. Its code is compiled into maestro.
///
/// The rules of the GitHub issues back-end know these placeholders besides `{{maestro}}` and
/// `{{id}}`: `{{url}}`, the address of the task's issue, and `{{number}}`, its number. Between
/// `{{#in_repo}}` and `{{/in_repo}}` is the text for an issue in the repository of the project,
/// where a pull request can close it, and between `{{^in_repo}}` and `{{/in_repo}}` the text for
/// one in `issues_repo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendPlugin {
    /// The name of its folder, and the value of `backend` that names it.
    pub name: String,
    /// The back-end whose code runs it.
    pub backend: Backend,
    /// The folder of a plugin of the user. `None` for a built-in one.
    pub dir: Option<PathBuf>,
    /// The rules, without the blank space around them. They may be empty. Their placeholders are
    /// known.
    rules: String,
}

impl BackendPlugin {
    /// Reads the plugin of a back-end from the text of its two files. `file` names a file of the
    /// plugin in errors.
    fn parse(
        name: &str,
        manifest: &str,
        rules: &str,
        dir: Option<PathBuf>,
        file: impl Fn(&str) -> String,
    ) -> Result<BackendPlugin, String> {
        let _: BackendManifest = serde_norway::from_str(manifest)
            .map_err(|e| format!("{}: {e}", file(MANIFEST_FILE)))?;
        let Some(backend) = Backend::of_plugin(name) else {
            return Err(format!(
                "{}: maestro has no back-end named {name}",
                file(MANIFEST_FILE)
            ));
        };
        let rules = trim_rules(rules);
        fill_backend(rules, backend, "", "", &IssueRef::default())
            .map_err(|e| format!("{}: {e}", file(RULES_FILE)))?;
        Ok(BackendPlugin {
            name: name.to_owned(),
            backend,
            dir,
            rules: rules.to_owned(),
        })
    }

    /// The rules for the agent of task `t`, to go right after the work rules: the rules, which end
    /// with a line break. Empty when the rules are, and for a task that the back-end keeps in a
    /// file. `maestro` is the absolute path of the maestro binary.
    pub fn rules(&self, t: &Task, maestro: &str) -> String {
        let Some(issue) = &t.issue else {
            return String::new();
        };
        // The placeholders were checked when the plugin was read.
        let rules = fill_backend(
            &self.rules,
            self.backend,
            &shell_word(maestro),
            &t.id,
            issue,
        )
        .unwrap_or_default();
        // A section can leave nothing.
        match rules.trim_end() {
            "" => String::new(),
            rules => format!("{rules}\n"),
        }
    }
}

/// Fills the placeholders of `rules`, the rules of the plugin of `backend`: `maestro`, the maestro
/// binary as a shell word, the task ID `id`, and those of the back-end's own tasks.
fn fill_backend(
    rules: &str,
    backend: Backend,
    maestro: &str,
    id: &str,
    issue: &IssueRef,
) -> Result<String, String> {
    let number = issue.number.to_string();
    let mut values = vec![("maestro", maestro), ("id", id)];
    let mut flags = Vec::new();
    match backend {
        Backend::Files | Backend::Todoist => {}
        Backend::Github => {
            values.extend([("url", issue.url.as_str()), ("number", number.as_str())]);
            flags.push(("in_repo", issue.in_repo));
        }
    }
    template::fill(rules, &values, &flags)
}

/// The rules of `rules.md`, without the blank lines before them and the blank space after them.
fn trim_rules(rules: &str) -> &str {
    rules.trim_start_matches(['\n', '\r']).trim_end()
}

/// Reports whether `name` can name a plugin: as a project, `^[A-Za-z0-9][A-Za-z0-9._-]*$`.
fn valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// A plugin of either kind, as its files say.
enum Parsed {
    Launch(Plugin),
    Backend(BackendPlugin),
}

impl Parsed {
    /// Reads a plugin from the text of its two files. `dir` is its folder, for a plugin of the
    /// user.
    fn parse(
        name: &str,
        manifest: &str,
        rules: &str,
        dir: Option<PathBuf>,
    ) -> Result<Parsed, String> {
        let file = {
            let dir = dir.clone();
            move |file: &str| match &dir {
                Some(dir) => dir.join(file).display().to_string(),
                None => file.to_owned(),
            }
        };
        let head: Head = serde_norway::from_str(manifest)
            .map_err(|e| format!("{}: {e}", file(MANIFEST_FILE)))?;
        Ok(match head.kind {
            Kind::Launch => Parsed::Launch(Plugin::parse(name, manifest, rules, dir, file)?),
            Kind::Backend => {
                Parsed::Backend(BackendPlugin::parse(name, manifest, rules, dir, file)?)
            }
        })
    }

    /// Reads the plugin of the user in folder `dir`.
    fn read(name: &str, dir: &Path) -> Result<Parsed, String> {
        let read = |file: &str| {
            let path = dir.join(file);
            fs::read_to_string(&path).map_err(|e| format!("{}: {}", path.display(), reason(&e)))
        };
        let (manifest, rules) = (read(MANIFEST_FILE)?, read(RULES_FILE)?);
        Parsed::parse(name, &manifest, &rules, Some(dir.to_owned()))
    }

    fn name(&self) -> &str {
        match self {
            Parsed::Launch(p) => &p.name,
            Parsed::Backend(p) => &p.name,
        }
    }

    fn kind(&self) -> Kind {
        match self {
            Parsed::Launch(_) => Kind::Launch,
            Parsed::Backend(_) => Kind::Backend,
        }
    }
}

/// The plugins that are on, and why the others did not load.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plugins {
    /// The launch modes: the built-in ones first, then the user's by name. A user's plugin that
    /// replaces a built-in one takes its place.
    list: Vec<Plugin>,
    /// The plugins of the back-ends.
    backends: Vec<BackendPlugin>,
    errors: Vec<String>,
}

impl Plugins {
    /// The built-in plugins, all on.
    pub fn builtin() -> Plugins {
        Plugins::load(None, &BTreeMap::new())
    }

    /// Reads the plugins: the built-in ones, then those of the user in `plugins/` of the maestro
    /// home `home`, if one is given. `settings`, the `plugins:` of `config.yml`, turns some off. A
    /// plugin that cannot be read, or whose key maestro or an earlier plugin has, is left out,
    /// with an error. So is a plugin of the user that would replace a built-in one of another kind.
    pub fn load(home: Option<&Path>, settings: &BTreeMap<String, PluginSetting>) -> Plugins {
        let mut errors = Vec::new();
        let mut found: Vec<Parsed> = Vec::new();
        for b in &BUILTINS {
            match Parsed::parse(b.name, b.manifest, b.rules, None) {
                Ok(p) => found.push(p),
                Err(e) => errors.push(format!("plugin {}: {e}", b.name)),
            }
        }
        let mut names: BTreeSet<String> = BUILTINS.iter().map(|b| b.name.to_owned()).collect();
        if let Some(home) = home {
            for (name, dir) in user_dirs(&home.join(PLUGINS_DIR), &mut errors) {
                names.insert(name.clone());
                let p = match Parsed::read(&name, &dir) {
                    Ok(p) => p,
                    Err(e) => {
                        errors.push(format!("plugin {name}: {e}"));
                        continue;
                    }
                };
                match found.iter_mut().find(|b| b.name() == name) {
                    Some(builtin) if builtin.kind() != p.kind() => errors.push(format!(
                        "plugin {name}: {} is a {}, and the built-in plugin {name} a {}",
                        dir.display(),
                        p.kind(),
                        builtin.kind()
                    )),
                    Some(builtin) => *builtin = p,
                    None => found.push(p),
                }
            }
        }
        for name in settings.keys().filter(|name| !names.contains(*name)) {
            errors.push(format!("{CONFIG_FILE}: plugins: no plugin named {name}"));
        }
        found.retain(|p| settings.get(p.name()).is_none_or(|s| s.enabled));

        let mut on: Vec<Plugin> = Vec::new();
        let mut backends = Vec::new();
        for p in found {
            let p = match p {
                Parsed::Launch(p) => p,
                Parsed::Backend(b) => {
                    backends.push(b);
                    continue;
                }
            };
            if RESERVED_KEYS.contains(p.key.as_str()) {
                errors.push(format!(
                    "plugin {}: key {} is one of maestro's own",
                    p.name, p.key
                ));
            } else if let Some(other) = on.iter().find(|o| o.key == p.key) {
                errors.push(format!(
                    "plugin {}: key {} is taken by plugin {}",
                    p.name, p.key, other.name
                ));
            } else {
                on.push(p);
            }
        }
        Plugins {
            list: on,
            backends,
            errors,
        }
    }

    /// The launch modes that are on, in the order of their keys in the hints and the help.
    pub fn iter(&self) -> impl Iterator<Item = &Plugin> {
        self.list.iter()
    }

    /// The launch mode named `name`, when it is on.
    pub fn get(&self, name: &str) -> Option<&Plugin> {
        self.list.iter().find(|p| p.name == name)
    }

    /// The launch mode that key `key` launches with.
    pub fn by_key(&self, key: &str) -> Option<&Plugin> {
        self.list.iter().find(|p| p.key == key)
    }

    /// The plugin of `backend`, when it is on. The files have none.
    pub fn backend(&self, backend: Backend) -> Option<&BackendPlugin> {
        self.backends.iter().find(|p| p.backend == backend)
    }

    /// The Claude skills that the launch modes need, sorted and each once.
    pub fn skills(&self) -> Vec<String> {
        let skills: BTreeSet<&str> = self.list.iter().map(|p| p.skill.as_str()).collect();
        skills
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// Why some plugins did not load, one line each.
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    /// The errors as one, or `None` without any.
    pub fn err(&self) -> Option<Error> {
        Error::join(self.errors.iter().map(Error::other).collect())
    }
}

/// The folders of the user's plugins in `dir`, by name. Files and hidden folders are not plugins.
/// A folder whose name cannot name a plugin is an error.
fn user_dirs(dir: &Path, errors: &mut Vec<String>) -> Vec<(String, PathBuf)> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            errors.push(format!("read {}: {}", dir.display(), reason(&e)));
            return Vec::new();
        }
    };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !path.is_dir() {
            continue;
        }
        if !valid_name(&name) {
            errors.push(format!(
                "plugin {}: the name must match ^[A-Za-z0-9][A-Za-z0-9._-]*$",
                path.display()
            ));
            continue;
        }
        dirs.push((name, path));
    }
    dirs.sort();
    dirs
}
