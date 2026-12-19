//! Finds out which skills the agents of a project have.

use std::fs;
use std::path::Path;
use std::process::Command;

use serde::Deserialize;
use serde_json::Value;

use super::Launcher;
use crate::error::{Error, Result};
use crate::exec::{self, Deadline};
use crate::gojson::or_default;
use crate::store::{AgentCli, Project};

/// A skill that maestro offers a launch of its own for (see [`Launcher::launch_with`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skill {
    /// The agent grills the user before it builds.
    Grilling,
    /// The agent plans the task with junji before it builds.
    Junji,
}

impl Skill {
    pub const ALL: [Skill; 2] = [Skill::Grilling, Skill::Junji];

    /// The name of the skill, which is also the name of its folder.
    pub fn name(self) -> &'static str {
        match self {
            Skill::Grilling => "grilling",
            Skill::Junji => "junji",
        }
    }
}

/// A folder with this file is a skill, named as the folder.
const SKILL_FILE: &str = "SKILL.md";

/// The folder of skills in a Claude config folder, in a repository's `.claude` and in a plugin.
const SKILLS_DIR: &str = "skills";

/// The part of an entry of `claude plugin list --json` that maestro reads.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Plugin {
    #[serde(deserialize_with = "or_default")]
    enabled: bool,
    /// Empty for a plugin that is part of Claude Code.
    #[serde(deserialize_with = "or_default")]
    install_path: String,
}

impl Launcher {
    /// Returns which skills of [`Skill`] the agents of project `p` have, from any source: the
    /// project's Claude config folder, its repository or a plugin that is enabled there. With an
    /// error, the plugins are not known, and the agents may have more skills than the returned ones.
    pub fn skills(&self, deadline: Deadline, p: &Project) -> (Vec<Skill>, Option<Error>) {
        let config = Path::new(if p.claude_config_dir.is_empty() {
            &self.claude_dir
        } else {
            &p.claude_config_dir
        });
        let mut dirs = vec![Path::new(&p.repo).join(".claude").join(SKILLS_DIR)];
        // claude makes a config folder that is missing, and a look must not leave one behind.
        let has_config = config.is_dir();
        if has_config {
            dirs.push(config.join(SKILLS_DIR));
        }
        let (mut found, missing): (Vec<Skill>, Vec<Skill>) = Skill::ALL
            .into_iter()
            .partition(|skill| dirs.iter().any(|dir| is_skill(&dir.join(skill.name()))));
        if missing.is_empty() || !has_config {
            return (found, None);
        }
        let plugins = match self.plugins(deadline, p) {
            Ok(plugins) => plugins,
            Err(e) => return (found, Some(e)),
        };
        found.extend(missing.into_iter().filter(|skill| {
            plugins.iter().any(|plugin| {
                plugin.enabled
                    && !plugin.install_path.is_empty()
                    && plugin_has_skill(Path::new(&plugin.install_path), skill.name())
            })
        }));
        (found, None)
    }

    /// Returns the plugins of the agents of `p`. claude itself lists them, because settings of the
    /// user, the repository and the organization together decide which ones are enabled.
    fn plugins(&self, deadline: Deadline, p: &Project) -> Result<Vec<Plugin>> {
        let failed = |msg: String| Error::other(format!("claude plugin list: {msg}"));
        let mut cmd = Command::new(self.bin(AgentCli::Claude)?);
        cmd.args(["plugin", "list", "--json"]).current_dir(&p.repo);
        exec::add_env(&mut cmd, &self.claude_env(p));
        let out = exec::output(&mut cmd, deadline).map_err(|e| failed(e.to_string()))?;
        if !out.status.success() {
            let line = exec::first_line(&out.stderr);
            return Err(failed(if line.is_empty() {
                exec::exit_text(out.status)
            } else {
                line
            }));
        }
        serde_json::from_slice(&out.stdout).map_err(|e| failed(format!("parse output: {e}")))
    }
}

/// Whether the plugin in folder `root` has the skill `name`: in its folder of skills, or at a path
/// that its manifest adds. Such a path is a skill or a folder of skills.
fn plugin_has_skill(root: &Path, name: &str) -> bool {
    let manifest: Value = fs::read(root.join(".claude-plugin").join("plugin.json"))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    let added = match &manifest["skills"] {
        Value::Array(paths) => paths.iter().filter_map(Value::as_str).collect(),
        Value::String(path) => vec![path.as_str()],
        _ => Vec::new(),
    };
    added.into_iter().chain([SKILLS_DIR]).any(|path| {
        let dir = root.join(path);
        is_skill(&dir.join(name)) || (dir.file_name() == Some(name.as_ref()) && is_skill(&dir))
    })
}

fn is_skill(dir: &Path) -> bool {
    dir.join(SKILL_FILE).is_file()
}
