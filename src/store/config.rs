//! `config.yml`: the projects maestro knows.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs;
use std::path::Path;

use jiff::SignedDuration;
use serde::{Deserialize, Deserializer, Serialize};

use super::Backend;
use crate::error::{Error, ErrorKind, Result, quote};
use crate::filepath;
use crate::template;

/// The name of the configuration file inside the maestro home.
pub const CONFIG_FILE: &str = "config.yml";

/// How many days a done task stays in the Done view when its project sets no `keep_done_days`,
/// or is not in `config.yml`.
pub const DEFAULT_KEEP_DONE_DAYS: i64 = 7;

/// The pattern a project name must match, as error messages print it.
pub(crate) const PROJECT_NAME_PATTERN: &str = "^[A-Za-z0-9][A-Za-z0-9._-]*$";

/// The pattern a task ID prefix must match, as error messages print it.
pub(crate) const PREFIX_PATTERN: &str = "^[A-Z][A-Z0-9]*$";

/// The command line program that runs the agents of a project, or of one task: the `agent` key of
/// an entry of `config.yml` and of a task. Its name is the name of its command.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize,
)]
#[serde(rename_all = "lowercase")]
pub enum AgentCli {
    /// Claude Code.
    #[default]
    Claude,
    /// OpenAI's Codex CLI.
    Codex,
    /// opencode.
    Opencode,
}

impl AgentCli {
    /// Every agent CLI, the default first.
    pub const ALL: [AgentCli; 3] = [AgentCli::Claude, AgentCli::Codex, AgentCli::Opencode];

    /// The name of the CLI, as `config.yml` and a task write it. It is the name of its command too.
    pub fn name(self) -> &'static str {
        match self {
            AgentCli::Claude => "claude",
            AgentCli::Codex => "codex",
            AgentCli::Opencode => "opencode",
        }
    }

    /// The name of the program, for messages.
    pub fn title(self) -> &'static str {
        match self {
            AgentCli::Claude => "Claude Code",
            AgentCli::Codex => "Codex",
            AgentCli::Opencode => "opencode",
        }
    }

    /// Returns the CLI named `name`.
    pub fn parse(name: &str) -> Result<AgentCli> {
        AgentCli::ALL
            .into_iter()
            .find(|cli| cli.name() == name)
            .ok_or_else(|| {
                Error::other(format!(
                    "unknown agent {}: want {}",
                    quote(name),
                    AgentCli::choices()
                ))
            })
    }

    /// The names of the CLIs, as "claude, codex or opencode".
    pub fn choices() -> String {
        let names = AgentCli::ALL.map(AgentCli::name);
        let (last, rest) = names.split_last().unwrap_or((&"", &[]));
        format!("{} or {last}", rest.join(", "))
    }

    /// Reports whether this is the CLI of a project that names none.
    pub fn is_default(&self) -> bool {
        *self == AgentCli::default()
    }
}

impl fmt::Display for AgentCli {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// One entry of `config.yml`. A key set to null reads as unset, as in Go.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    /// The key of the project in `config.yml` and the name of its directory under `projects/`.
    #[serde(skip)]
    pub name: String,
    /// The absolute path of the project's git repository.
    #[serde(deserialize_with = "or_zero")]
    pub repo: String,
    /// Starts every task ID of the project, as in MAE-12.
    #[serde(deserialize_with = "or_zero")]
    pub prefix: String,
    /// The CLI that runs the agents of the project's tasks, unless a task names another.
    #[serde(deserialize_with = "or_zero")]
    pub agent: AgentCli,
    /// The `CLAUDE_CONFIG_DIR` given to the project's agents. Empty means the agent inherits the
    /// environment unchanged.
    #[serde(deserialize_with = "or_zero")]
    pub claude_config_dir: String,
    /// Passed to Claude Code as `--permission-mode` when set. Only Claude Code agents get it.
    #[serde(deserialize_with = "or_zero")]
    pub permission_mode: String,
    /// The model of the agents that run the project's own CLI, [`Project::agent`]. Empty means the
    /// CLI's default: for Claude Code, the launcher's, opus.
    #[serde(deserialize_with = "or_zero")]
    pub model: String,
    /// How many days a done task stays in the Done view. Zero means [`DEFAULT_KEEP_DONE_DAYS`].
    #[serde(deserialize_with = "or_zero")]
    pub keep_done_days: i64,
    /// The project takes no new tasks, and the TUI hides the ones it has.
    #[serde(deserialize_with = "or_zero")]
    pub archived: bool,
    /// Where the project's tasks live.
    #[serde(deserialize_with = "or_zero")]
    pub backend: Backend,
    /// The GitHub repository, as `OWNER/REPO`, whose issues are the project's tasks. Empty means
    /// the project's own. Only the GitHub back-end reads it.
    #[serde(deserialize_with = "or_zero")]
    pub issues_repo: String,
    /// The work rules of the project's agents, which replace [`Config::work_rules`] for them. Its
    /// `{{default}}` stands for those. `None` when unset or null.
    pub work_rules: Option<String>,
}

/// Reads a value that may be null; null gives the type's zero value, as go-yaml does.
fn or_zero<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

impl Project {
    /// How long a done task of the project stays in the Done view.
    pub fn keep_done(&self) -> SignedDuration {
        let days = if self.keep_done_days <= 0 {
            DEFAULT_KEEP_DONE_DAYS
        } else {
            self.keep_done_days
        };
        SignedDuration::from_secs(days.saturating_mul(24 * 60 * 60))
    }
}

/// The parsed `config.yml`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub projects: Vec<Project>,
    /// The settings of the plugins, by name. A plugin without an entry is on.
    pub plugins: BTreeMap<String, PluginSetting>,
    /// The work rules of the agents of every project: a template that replaces the built-in rules
    /// that are a matter of taste, and in which `{{default}}` stands for them. A project's own
    /// [`Project::work_rules`] replaces it. `None` when unset or null: the built-in rules.
    pub work_rules: Option<String>,
}

/// Fills the placeholders of work rules, as [`Config::work_rules`] and [`Project::work_rules`] hold
/// them: `{{maestro}}` with `maestro`, `{{id}}` with `id`, and `{{default}}` with `default`, the
/// rules that they replace. Any other placeholder is an error, and so is a `{{` without its `}}`.
pub fn fill_work_rules(
    rules: &str,
    maestro: &str,
    id: &str,
    default: &str,
) -> std::result::Result<String, String> {
    template::fill(
        rules,
        &[("maestro", maestro), ("id", id), ("default", default)],
    )
}

/// One entry of `plugins:` in `config.yml`. A key set to null reads as unset.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PluginSetting {
    /// False turns the plugin off: its key does nothing, and the hints and the help leave it out.
    #[serde(deserialize_with = "or_true")]
    pub enabled: bool,
}

impl Default for PluginSetting {
    fn default() -> PluginSetting {
        PluginSetting { enabled: true }
    }
}

/// Reads a flag that may be null; null reads as true.
fn or_true<'de, D>(deserializer: D) -> std::result::Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<bool>::deserialize(deserializer)?.unwrap_or(true))
}

impl Config {
    /// Returns the project with the given name.
    pub fn project(&self, name: &str) -> Option<&Project> {
        self.projects.iter().find(|p| p.name == name)
    }

    /// Returns the project whose whole name or prefix is `query`. Case counts only when several
    /// projects match without it.
    ///
    /// The TUI's project field also takes a part of a name, because it shows its choice before the
    /// user accepts it. A command cannot, so here a part of a name is an error.
    pub fn find(&self, query: &str) -> Result<&Project> {
        let matches = |same: fn(&str, &str) -> bool| -> Vec<&Project> {
            let named = |p: &&Project| same(&p.name, query) || same(&p.prefix, query);
            self.projects.iter().filter(named).collect()
        };
        let mut found = matches(|a, b| a == b);
        if found.is_empty() {
            found = matches(str::eq_ignore_ascii_case);
        }
        match found.as_slice() {
            [p] => Ok(p),
            [] => Err(Error::other(format!(
                "no project in {CONFIG_FILE} has the name or prefix {}",
                quote(query)
            ))),
            [a, b, ..] => Err(Error::other(format!(
                "{} matches both project {} and project {}",
                quote(query),
                a.name,
                b.name
            ))),
        }
    }
}

/// Reports whether `name` can name a project (Go `projectNameRE`).
pub(crate) fn valid_project_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Reports whether `repo` names a GitHub repository, as `OWNER/REPO`.
fn valid_github_repo(repo: &str) -> bool {
    let valid = |part: &str| {
        !part.is_empty()
            && !part.starts_with('-')
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    repo.split_once('/')
        .is_some_and(|(owner, name)| valid(owner) && valid(name))
}

/// Reports whether `prefix` can start task IDs (Go `prefixRE`).
pub(crate) fn valid_prefix(prefix: &str) -> bool {
    let mut bytes = prefix.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_uppercase())
        && bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ConfigFile {
    projects: Option<BTreeMap<String, Option<Project>>>,
    plugins: Option<BTreeMap<String, Option<PluginSetting>>>,
    work_rules: Option<String>,
}

/// Reads `config.yml` from the maestro home. `user_home` replaces a leading `~` in paths. A
/// missing file is an error of kind [`ErrorKind::NotExist`].
pub fn load_config(home: &Path, user_home: &str) -> Result<Config> {
    let path = home.join(CONFIG_FILE);
    let data = match fs::read(&path) {
        Ok(data) => data,
        Err(err) => {
            let err = Error::path("open", &path, &err);
            return Err(if err.kind() == ErrorKind::NotExist {
                err.wrap(format_args!("no config at {}", path.display()))
            } else {
                err
            });
        }
    };
    parse_config(&data, user_home).map_err(|e| e.wrap(path.display()))
}

/// Parses `config.yml` content. `user_home` replaces a leading `~` in paths. Projects are returned
/// sorted by name.
pub fn parse_config(data: &[u8], user_home: &str) -> Result<Config> {
    let text = std::str::from_utf8(data).map_err(|e| Error::other(e.to_string()))?;
    // Go's yaml.Decoder reads the first document and ignores the rest. A null document is an
    // empty config.
    let raw = match serde_norway::Deserializer::from_str(text).next() {
        Some(doc) => Option::<ConfigFile>::deserialize(doc)
            .map_err(|e| Error::other(e.to_string()))?
            .unwrap_or_default(),
        None => ConfigFile::default(),
    };
    let mut cfg = Config::default();
    let mut prefixes: HashMap<String, String> = HashMap::new();
    for (name, p) in raw.projects.unwrap_or_default() {
        let mut p = p.unwrap_or_default();
        if !valid_project_name(&name) {
            return Err(Error::other(format!(
                "project {}: name must match {PROJECT_NAME_PATTERN}",
                quote(&name)
            )));
        }
        if p.repo.is_empty() {
            return Err(Error::other(format!(
                "project {}: repo is required",
                quote(&name)
            )));
        }
        if p.keep_done_days < 0 {
            return Err(Error::other(format!(
                "project {}: keep_done_days must not be negative",
                quote(&name)
            )));
        }
        if let Err(e) = check_work_rules(p.work_rules.as_deref()) {
            return Err(Error::other(format!("project {}: {e}", quote(&name))));
        }
        if !p.issues_repo.is_empty() {
            if p.backend != Backend::Github {
                return Err(Error::other(format!(
                    "project {}: issues_repo needs backend: github",
                    quote(&name)
                )));
            }
            if !valid_github_repo(&p.issues_repo) {
                return Err(Error::other(format!(
                    "project {}: issues_repo {} must have the form OWNER/REPO",
                    quote(&name),
                    quote(&p.issues_repo)
                )));
            }
        }
        p.repo = expand_home(&p.repo, user_home);
        p.claude_config_dir = expand_home(&p.claude_config_dir, user_home);
        if p.prefix.is_empty() {
            p.prefix = default_prefix(&name);
        }
        if !valid_prefix(&p.prefix) {
            return Err(Error::other(format!(
                "project {}: prefix {} must match {PREFIX_PATTERN}",
                quote(&name),
                quote(&p.prefix)
            )));
        }
        if let Some(other) = prefixes.get(&p.prefix) {
            return Err(Error::other(format!(
                "projects {} and {} share the prefix {}",
                quote(other),
                quote(&name),
                quote(&p.prefix)
            )));
        }
        prefixes.insert(p.prefix.clone(), name.clone());
        p.name = name;
        cfg.projects.push(p);
    }
    for (name, setting) in raw.plugins.unwrap_or_default() {
        cfg.plugins.insert(name, setting.unwrap_or_default());
    }
    check_work_rules(raw.work_rules.as_deref()).map_err(Error::other)?;
    cfg.work_rules = raw.work_rules;
    Ok(cfg)
}

/// Checks the placeholders of a `work_rules` value, so that a mistake shows when `config.yml` is
/// read and not in an agent's prompt.
fn check_work_rules(rules: Option<&str>) -> std::result::Result<(), String> {
    match rules {
        Some(rules) => fill_work_rules(rules, "", "", "")
            .map(drop)
            .map_err(|e| format!("work_rules: {e}")),
        None => Ok(()),
    }
}

/// The prefix of a project that sets none: the first three letters or digits of the name,
/// upper-cased, skipping leading digits so the prefix starts with a letter. It is empty when the
/// name has no letter.
pub fn default_prefix(name: &str) -> String {
    let mut prefix = String::new();
    for c in name.chars() {
        // Go's unicode.ToUpper maps one character to one; a character whose upper case is
        // longer stays as it is.
        let mut upper = c.to_uppercase();
        let r = match (upper.next(), upper.next()) {
            (Some(u), None) => u,
            _ => c,
        };
        if r.is_ascii_uppercase() || (r.is_ascii_digit() && !prefix.is_empty()) {
            prefix.push(r);
        }
        if prefix.len() == 3 {
            break;
        }
    }
    prefix
}

/// Replaces a leading `~` of `path` with `user_home`.
pub(crate) fn expand_home(path: &str, user_home: &str) -> String {
    if path == "~" {
        return user_home.to_owned();
    }
    match path.strip_prefix("~/") {
        Some(rest) => filepath::join(&[user_home, rest]),
        None => path.to_owned(),
    }
}
