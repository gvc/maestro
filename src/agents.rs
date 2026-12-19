//! What differs between the agent CLIs once an agent runs: the state that their hook events report
//! to `maestro hook`, and the form of the sessions that a resume continues.

use crate::claude::{self, Payload};
use crate::store::{AgentCli, AgentState};
use crate::{codex, opencode};

/// The environment variable that names the task of an agent, for the hooks of the CLIs whose hook
/// command names no task.
pub const TASK_ENV: &str = "MAESTRO_TASK";

/// The environment variable with the absolute path of the maestro binary, for the opencode plugin.
pub const BIN_ENV: &str = "MAESTRO_BIN";

/// Returns the agent state that a hook payload of `cli` reports, or `None` when it reports none.
pub fn state_for(cli: AgentCli, p: &Payload) -> Option<AgentState> {
    match cli {
        AgentCli::Claude => claude::state_for(p),
        AgentCli::Codex => codex::state_for(p),
        AgentCli::Opencode => opencode::state_for(p),
    }
}

/// Reports whether a hook payload of `cli` starts a turn of the agent. A new turn answers the
/// question the agent asked with maestro waiting.
pub fn starts_turn(cli: AgentCli, p: &Payload) -> bool {
    match cli {
        AgentCli::Claude => claude::starts_turn(p),
        AgentCli::Codex => codex::starts_turn(p),
        AgentCli::Opencode => opencode::starts_turn(p),
    }
}

/// Reports whether hook event `event` of `cli` comes from a session that just started, which has
/// no conversation to resume yet.
pub fn starts_session(cli: AgentCli, event: &str) -> bool {
    match cli {
        AgentCli::Claude | AgentCli::Codex => event == "SessionStart",
        AgentCli::Opencode => event == opencode::SESSION_START,
    }
}

/// Reports whether `s` has the form of a session ID of `cli`, which a resume can continue.
pub fn is_session_id(cli: AgentCli, s: &str) -> bool {
    match cli {
        AgentCli::Claude => is_uuid(s),
        // Codex names its sessions with UUIDs, and resumes a session by a name of the user too.
        AgentCli::Codex => {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        }
        AgentCli::Opencode => opencode::is_session_id(s),
    }
}

/// Reports whether `s` is a UUID, the form of a Claude session ID.
fn is_uuid(s: &str) -> bool {
    s.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        && s.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
}

/// Returns the task whose worktree is `cwd`, or a folder in it: the name of the folder after
/// `.claude/worktrees/`, where every worktree of a task is.
pub fn task_of_worktree(cwd: &str) -> Option<&str> {
    let marker = format!("/{}/", crate::launch::WORKTREES_DIR);
    let (_, rest) = cwd.rsplit_once(&marker)?;
    let id = rest.split('/').next()?;
    crate::store::valid_id(id).then_some(id)
}

#[cfg(test)]
mod tests;
