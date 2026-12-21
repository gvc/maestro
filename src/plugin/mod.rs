//! maestro's plugins. A plugin is a launch mode: a key that launches a todo or backlog task with
//! rules after the launch prompt, as `g` launches one whose agent grills the user first. Each
//! plugin is a folder, named as the plugin, with two files:
//!
//! - `plugin.yml`: the key, the words that show it, and the Claude skill that it needs, if any;
//! - `rules.md`: the rules, where `{{maestro}}` stands for the maestro binary and `{{id}}` for the
//!   task ID.
//!
//! The built-in plugins are compiled in from `plugins/` of the repository. The user's are in
//! `plugins/` of the maestro home, and one with the name of a built-in replaces it. `plugins:` in
//! `config.yml` turns plugins off.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::{Error, reason};
use crate::launch::shell_word;
use crate::store::{CONFIG_FILE, PluginSetting};

/// The folder of the user's plugins in the maestro home.
pub const PLUGINS_DIR: &str = "plugins";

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

/// The built-in plugins, in the order of their keys in the hints and the help.
const BUILTINS: [Builtin; 2] = [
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
];

/// `plugin.yml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    key: String,
    label: String,
    verb: String,
    help: String,
    #[serde(default)]
    skill: Option<String>,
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
    /// Reads a plugin from the text of its two files. `dir` is its folder, for a plugin of the user.
    fn parse(
        name: &str,
        manifest: &str,
        rules: &str,
        dir: Option<PathBuf>,
    ) -> Result<Plugin, String> {
        let file = |file: &str| match &dir {
            Some(dir) => dir.join(file).display().to_string(),
            None => file.to_owned(),
        };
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
        let rules = rules.trim_start_matches(['\n', '\r']).trim_end();
        if rules.is_empty() {
            return Err(format!("{}: no rules", file(RULES_FILE)));
        }
        fill(rules, "", "").map_err(|e| format!("{}: {e}", file(RULES_FILE)))?;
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

    /// Reads the plugin of the user in folder `dir`.
    fn read(name: &str, dir: &Path) -> Result<Plugin, String> {
        let read = |file: &str| {
            let path = dir.join(file);
            fs::read_to_string(&path).map_err(|e| format!("{}: {}", path.display(), reason(&e)))
        };
        let (manifest, rules) = (read(MANIFEST_FILE)?, read(RULES_FILE)?);
        Plugin::parse(name, &manifest, &rules, Some(dir.to_owned()))
    }

    /// The rules for the agent of task `id`, to go right after the launch prompt: a blank line,
    /// then the rules, which end with a line break. `maestro` is the absolute path of the maestro
    /// binary.
    pub fn rules(&self, id: &str, maestro: &str) -> String {
        // The placeholders were checked when the plugin was read.
        let rules = fill(&self.rules, &shell_word(maestro), id).unwrap_or_default();
        format!("\n{rules}\n")
    }
}

/// Fills the placeholders of `rules`: `{{maestro}}` with `maestro` and `{{id}}` with `id`. Any
/// other placeholder is an error, and so is a `{{` without its `}}`.
fn fill(rules: &str, maestro: &str, id: &str) -> Result<String, String> {
    let mut out = String::with_capacity(rules.len());
    let mut rest = rules;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let inside = &rest[open + 2..];
        let Some(close) = inside.find("}}") else {
            return Err("{{ without }}".into());
        };
        match &inside[..close] {
            "maestro" => out.push_str(maestro),
            "id" => out.push_str(id),
            other => {
                return Err(format!(
                    "unknown placeholder {{{{{other}}}}}: use {{{{maestro}}}} or {{{{id}}}}"
                ));
            }
        }
        rest = &inside[close + 2..];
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

/// The plugins that are on, and why the others did not load.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plugins {
    /// The built-in plugins first, then the user's by name. A user's plugin that replaces a
    /// built-in one takes its place.
    list: Vec<Plugin>,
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
    /// with an error.
    pub fn load(home: Option<&Path>, settings: &BTreeMap<String, PluginSetting>) -> Plugins {
        let mut errors = Vec::new();
        let mut list: Vec<Plugin> = Vec::new();
        for b in &BUILTINS {
            match Plugin::parse(b.name, b.manifest, b.rules, None) {
                Ok(p) => list.push(p),
                Err(e) => errors.push(format!("plugin {}: {e}", b.name)),
            }
        }
        let mut names: BTreeSet<String> = BUILTINS.iter().map(|b| b.name.to_owned()).collect();
        if let Some(home) = home {
            for (name, dir) in user_dirs(&home.join(PLUGINS_DIR), &mut errors) {
                names.insert(name.clone());
                let p = match Plugin::read(&name, &dir) {
                    Ok(p) => p,
                    Err(e) => {
                        errors.push(format!("plugin {name}: {e}"));
                        continue;
                    }
                };
                match list.iter_mut().find(|b| b.name == name) {
                    Some(builtin) => *builtin = p,
                    None => list.push(p),
                }
            }
        }
        for name in settings.keys().filter(|name| !names.contains(*name)) {
            errors.push(format!("{CONFIG_FILE}: plugins: no plugin named {name}"));
        }
        list.retain(|p| settings.get(&p.name).is_none_or(|s| s.enabled));

        let mut on: Vec<Plugin> = Vec::new();
        for p in list {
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
        Plugins { list: on, errors }
    }

    /// The plugins that are on, in the order of their keys in the hints and the help.
    pub fn iter(&self) -> impl Iterator<Item = &Plugin> {
        self.list.iter()
    }

    /// The plugin named `name`, when it is on.
    pub fn get(&self, name: &str) -> Option<&Plugin> {
        self.list.iter().find(|p| p.name == name)
    }

    /// The plugin that key `key` launches with.
    pub fn by_key(&self, key: &str) -> Option<&Plugin> {
        self.list.iter().find(|p| p.key == key)
    }

    /// The Claude skills that the plugins need, sorted and each once.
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
