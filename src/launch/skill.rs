//! Finds out whether the agents of a project have a skill.

use std::fs;
use std::path::Path;
use std::process::Command;

use serde::Deserialize;
use serde_json::Value;

use super::Launcher;
use crate::error::{Error, Result};
use crate::exec::{self, Deadline};
use crate::gojson::or_default;
use crate::store::Project;

/// The skill that a launch with [`Launcher::grill`] is offered for.
const GRILL_SKILL: &str = "grilling";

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
    /// Reports whether the agents of project `p` have the grilling skill, from any source: the
    /// project's Claude config folder, its repository or a plugin that is enabled there.
    pub fn can_grill(&self, deadline: Deadline, p: &Project) -> Result<bool> {
        self.has_skill(deadline, p, GRILL_SKILL)
    }

    fn has_skill(&self, deadline: Deadline, p: &Project, name: &str) -> Result<bool> {
        let config = Path::new(if p.claude_config_dir.is_empty() {
            &self.claude_dir
        } else {
            &p.claude_config_dir
        });
        if is_skill(
            &Path::new(&p.repo)
                .join(".claude")
                .join(SKILLS_DIR)
                .join(name),
        ) {
            return Ok(true);
        }
        // claude makes a config folder that is missing, and a look must not leave one behind.
        if !config.is_dir() {
            return Ok(false);
        }
        if is_skill(&config.join(SKILLS_DIR).join(name)) {
            return Ok(true);
        }
        let plugins = self.plugins(deadline, p)?;
        Ok(plugins.iter().any(|plugin| {
            plugin.enabled
                && !plugin.install_path.is_empty()
                && plugin_has_skill(Path::new(&plugin.install_path), name)
        }))
    }

    /// Returns the plugins of the agents of `p`. claude itself lists them, because settings of the
    /// user, the repository and the organization together decide which ones are enabled.
    fn plugins(&self, deadline: Deadline, p: &Project) -> Result<Vec<Plugin>> {
        let failed = |msg: String| Error::other(format!("claude plugin list: {msg}"));
        let mut cmd = Command::new(self.claude_path()?);
        cmd.args(["plugin", "list", "--json"]).current_dir(&p.repo);
        exec::add_env(&mut cmd, &self.agent_env(p));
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
