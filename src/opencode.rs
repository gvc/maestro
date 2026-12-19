//! Connects maestro to opencode: the plugin that reports the agent state to
//! `maestro hook --agent opencode`, the configuration that loads it, and the IDs of sessions.
//!
//! opencode runs plugins in a server. Without `--standalone`, its TUI uses the server of the user's
//! account, which started without the task in its environment, so maestro starts each agent with a
//! server of its own. The configuration that loads the plugin goes in `OPENCODE_CONFIG_CONTENT`,
//! which opencode adds to the user's.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::Serialize;

use crate::claude::{self, Payload, Rule, rule};
use crate::error::{Error, Result};
use crate::store::AgentState;

/// The folder of the plugin, inside the maestro home. maestro writes it before it starts an agent.
pub const PLUGIN_DIR: &str = "opencode-plugin";

/// The environment variable of the configuration that opencode adds to the user's.
pub const CONFIG_ENV: &str = "OPENCODE_CONFIG_CONTENT";

/// The plugin's code.
const PLUGIN: &str = include_str!("opencode/plugin.js");

/// The plugin's package: opencode loads a local plugin from a folder.
const PACKAGE: &str = r#"{
  "name": "maestro-opencode",
  "private": true,
  "type": "module",
  "main": "index.js"
}
"#;

/// The event map, with the names of opencode's events. The first rule that matches a payload wins.
/// The plugin sends the events of these rules and no others.
const RULES: &[Rule] = &[
    rule("session.created", "", AgentState::Ready),
    rule("session.execution.started", "", AgentState::Working),
    rule("session.execution.succeeded", "", AgentState::Ready),
    rule("session.execution.interrupted", "", AgentState::Ready),
    // The turn ended on an error: the user must act.
    rule("session.execution.failed", "", AgentState::Waiting),
    rule("permission.asked", "", AgentState::Waiting),
    rule("permission.replied", "", AgentState::Working),
    // A question for the user.
    rule("form.created", "", AgentState::Waiting),
    rule("form.replied", "", AgentState::Working),
    rule("form.cancelled", "", AgentState::Working),
];

/// The event of a session that just started, with no conversation to resume.
pub const SESSION_START: &str = "session.created";

/// Returns the agent state that a payload of the plugin reports, or `None` when it reports none.
pub fn state_for(p: &Payload) -> Option<AgentState> {
    claude::state_in(RULES, p)
}

/// Reports whether a payload of the plugin starts a turn of the agent: a prompt runs, or a session
/// started.
pub fn starts_turn(p: &Payload) -> bool {
    p.event == "session.execution.started" || p.event == SESSION_START
}

/// Writes the plugin into the maestro home `home`, unless it is there as it is, and returns its
/// folder.
pub fn write_plugin(home: &Path) -> Result<PathBuf> {
    let dir = home.join(PLUGIN_DIR);
    fs::create_dir_all(&dir).map_err(|e| Error::path("mkdir", &dir, &e))?;
    for (name, text) in [("package.json", PACKAGE), ("index.js", PLUGIN)] {
        let path = dir.join(name);
        match fs::read(&path) {
            Ok(old) if old == text.as_bytes() => continue,
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(Error::path("open", &path, &e)),
        }
        // Another launch may write it at the same time: each writes the same text in one rename.
        let tmp = dir.join(format!(".{name}.{}", std::process::id()));
        fs::write(&tmp, text).map_err(|e| Error::path("write", &tmp, &e))?;
        fs::rename(&tmp, &path).map_err(|e| Error::rename(&tmp, &path, &e))?;
    }
    Ok(dir)
}

#[derive(Serialize)]
struct Config<'a> {
    plugins: [&'a str; 1],
    #[serde(skip_serializing_if = "str::is_empty")]
    model: &'a str,
}

/// Returns the configuration, for [`CONFIG_ENV`], that loads the plugin in `plugin_dir` and, when
/// `model` is not empty, makes it the model, as `provider/model`.
pub fn config(plugin_dir: &str, model: &str) -> Result<String> {
    serde_json::to_string(&Config {
        plugins: [plugin_dir],
        model,
    })
    .map_err(|e| Error::other(e.to_string()))
}

/// The digits of the random part of a session ID.
const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// Returns a new session ID in the form that opencode gives its sessions, which sort the newest
/// first: `ses_`, 12 hex digits that fall as time goes on, and 14 random letters and digits.
/// `opencode --session` makes a session with an ID that does not exist yet.
pub fn new_session_id() -> String {
    let random: Vec<u8> = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4()]
        .iter()
        // A version 4 UUID has fixed bits in its bytes 6 and 8.
        .flat_map(|u| u.as_bytes()[9..].to_vec())
        .collect();
    session_id(Timestamp::now().as_millisecond(), &random)
}

/// Returns the session ID of millisecond `ms`, with random letters and digits from `random`.
fn session_id(ms: i64, random: &[u8]) -> String {
    let time = !(ms.wrapping_mul(0x1000).wrapping_add(1));
    let mut id = String::from("ses_");
    for shift in (0..6).rev() {
        id.push_str(&format!("{:02x}", (time >> (8 * shift)) & 0xff));
    }
    id.extend(
        random
            .iter()
            .take(14)
            .map(|b| char::from(DIGITS[usize::from(*b) % DIGITS.len()])),
    );
    id
}

/// Reports whether `s` has the form of an opencode session ID.
pub fn is_session_id(s: &str) -> bool {
    s.len() > "ses_".len() + 16
        && s.starts_with("ses_")
        && s.bytes().skip(4).all(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests;
