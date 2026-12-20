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
use crate::store::{Backend, CONFIG_FILE, PluginSetting, Task};

/// The folder of the user's plugins in the maestro home.
pub const PLUGINS_DIR: &str = "plugins";

const MANIFEST_FILE: &str = "plugin.yml";
const RULES_FILE: &str = "rules.md";

/// The keys of the list that maestro itself uses, which no plugin can take. Keep it in step with
/// `Model::press` and the views of the TUI, and with `press` in `web/src/App.tsx`.
pub(crate) const RESERVED_KEYS: &str = "q?/nNPeapmsdDcjkbt12345";

/// A plugin that comes with maestro.
struct Builtin {
    name: &'static str,
    manifest: &'static str,
    rules: &'static str,
}

/// The built-in plugins. The launch modes are in the order of their keys in the hints and the help.
const BUILTINS: [Builtin; 3] = [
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
        fill(rules, &Vars::launch("", "")).map_err(|e| format!("{}: {e}", file(RULES_FILE)))?;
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
        let rules = fill(&self.rules, &Vars::launch(&shell_word(maestro), id)).unwrap_or_default();
        format!("\n{rules}\n")
    }
}

/// The plugin of a back-end other than the files: the rules that the agent of one of its tasks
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

/// The placeholders of the rules of the GitHub issues back-end, besides those of every plugin.
const ISSUE_VALUES: [&str; 2] = ["url", "number"];
const ISSUE_FLAGS: [&str; 1] = ["in_repo"];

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
        let vars = Vars::backend(backend, "", "", None);
        fill(rules, &vars).map_err(|e| format!("{}: {e}", file(RULES_FILE)))?;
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
        let (Backend::Github, Some(_)) = (self.backend, &t.issue) else {
            return String::new();
        };
        if self.rules.is_empty() {
            return String::new();
        }
        let vars = Vars::backend(self.backend, &shell_word(maestro), &t.id, Some(t));
        // The placeholders were checked when the plugin was read.
        let rules = fill(&self.rules, &vars).unwrap_or_default();
        format!("{rules}\n")
    }
}

/// The rules of `rules.md`, without the blank lines before them and the blank space after them.
fn trim_rules(rules: &str) -> &str {
    rules.trim_start_matches(['\n', '\r']).trim_end()
}

/// What the placeholders of rules stand for. A value replaces `{{name}}`. A flag keeps the text
/// between `{{#name}}` and `{{/name}}` when it is true, and that between `{{^name}}` and
/// `{{/name}}` when it is false.
struct Vars {
    values: Vec<(&'static str, String)>,
    flags: Vec<(&'static str, bool)>,
}

impl Vars {
    /// The placeholders of every plugin: `maestro`, the maestro binary as a shell word, and `id`.
    fn launch(maestro: &str, id: &str) -> Vars {
        Vars {
            values: vec![("maestro", maestro.to_owned()), ("id", id.to_owned())],
            flags: Vec::new(),
        }
    }

    /// The placeholders of the rules of `backend`, for task `t`. Without a task, the values are
    /// empty and the flags false, to check rules.
    fn backend(backend: Backend, maestro: &str, id: &str, t: Option<&Task>) -> Vars {
        let mut vars = Vars::launch(maestro, id);
        match backend {
            Backend::Files => {}
            Backend::Github => {
                let issue = t.and_then(|t| t.issue.clone()).unwrap_or_default();
                let values = [issue.url, issue.number.to_string()];
                vars.values.extend(ISSUE_VALUES.into_iter().zip(values));
                let flags = [issue.in_repo];
                vars.flags.extend(ISSUE_FLAGS.into_iter().zip(flags));
            }
        }
        vars
    }

    fn value(&self, name: &str) -> Option<&str> {
        let found = self.values.iter().find(|(n, _)| *n == name);
        found.map(|(_, v)| v.as_str())
    }

    fn flag(&self, name: &str) -> Option<bool> {
        let found = self.flags.iter().find(|(n, _)| *n == name);
        found.map(|(_, on)| *on)
    }

    /// The placeholders, for an error: "{{maestro}} or {{id}}".
    fn names(&self) -> String {
        let values = self.values.iter().map(|(n, _)| format!("{{{{{n}}}}}"));
        let flags = self
            .flags
            .iter()
            .flat_map(|(n, _)| [format!("{{{{#{n}}}}}"), format!("{{{{^{n}}}}}")]);
        let names: Vec<String> = values.chain(flags).collect();
        match names.split_last() {
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
            None => String::new(),
        }
    }
}

/// Fills the placeholders of `rules` with `vars`. Any other placeholder is an error, and so are a
/// `{{` without its `}}` and a section without its end.
fn fill(rules: &str, vars: &Vars) -> Result<String, String> {
    let mut out = String::with_capacity(rules.len());
    // The sections that the text is in: each one's tag, and whether its text shows.
    let mut sections: Vec<(&str, bool)> = Vec::new();
    let shows = |sections: &[(&str, bool)]| sections.iter().all(|(_, on)| *on);
    let mut rest = rules;
    while let Some(open) = rest.find("{{") {
        if shows(&sections) {
            out.push_str(&rest[..open]);
        }
        let inside = &rest[open + 2..];
        let Some(close) = inside.find("}}") else {
            return Err("{{ without }}".into());
        };
        let tag = &inside[..close];
        rest = &inside[close + 2..];
        let unknown = || format!("unknown placeholder {{{{{tag}}}}}: use {}", vars.names());
        if let Some(name) = tag.strip_prefix('/') {
            match sections.pop() {
                Some((start, _)) if start[1..] == *name => {}
                _ => return Err(format!("{{{{{tag}}}}} ends no section")),
            }
        } else if let Some(name) = tag.strip_prefix(['#', '^']) {
            let on = vars.flag(name).ok_or_else(unknown)?;
            sections.push((tag, on == tag.starts_with('#')));
        } else {
            let value = vars.value(tag).ok_or_else(unknown)?;
            if shows(&sections) {
                out.push_str(value);
            }
        }
    }
    if let Some((start, _)) = sections.last() {
        return Err(format!("{{{{{start}}}}} without {{{{/{}}}}}", &start[1..]));
    }
    out.push_str(rest);
    Ok(out)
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
