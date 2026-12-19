//! Connects maestro to OpenAI's Codex CLI: the hooks passed to `codex` with `-c`, and the state
//! that the payloads of those hooks report to `maestro hook --agent codex`.
//!
//! The payloads have the field names of Claude Code's, so [`Payload`] reads them. Codex runs a hook
//! only once the user trusts it, and it trusts a hook by its command. So the command names no task:
//! the same one serves every task, and the user trusts it once. `maestro hook` finds the task in
//! the agent's environment (see [`crate::agents::TASK_ENV`]).

use crate::claude::{self, Payload, Rule, rule, shell_quote};
use crate::error::{Error, Result, quote};
use crate::store::{AgentCli, AgentState, HOME_ENV};

/// The event map. The first rule that matches a payload wins. [`config_args`] registers exactly
/// these events.
const RULES: &[Rule] = &[
    // compact and fork are left out: a compaction runs inside a turn.
    rule("SessionStart", "startup", AgentState::Ready),
    rule("SessionStart", "resume", AgentState::Ready),
    rule("SessionStart", "clear", AgentState::Ready),
    rule("UserPromptSubmit", "", AgentState::Working),
    // The tool that asks the user a question.
    rule("PreToolUse", "request_user_input", AgentState::Waiting),
    rule("PreToolUse", "", AgentState::Working),
    rule("PermissionRequest", "", AgentState::Waiting),
    // After a granted permission or an answered question.
    rule("PostToolUse", "", AgentState::Working),
    rule("Stop", "", AgentState::Ready),
    // Stop may not fire when the user interrupts a turn.
    rule("Interrupt", "", AgentState::Ready),
];

/// The time, in seconds, that Codex gives an Interrupt hook at most.
const INTERRUPT_TIMEOUT: u32 = 3;

/// Returns the agent state that a hook payload of Codex reports, or `None` when it reports none.
pub fn state_for(p: &Payload) -> Option<AgentState> {
    claude::state_in(RULES, p)
}

/// Reports whether a hook payload of Codex starts a turn of the agent: the user sent a prompt, or a
/// session started.
pub fn starts_turn(p: &Payload) -> bool {
    p.event == "UserPromptSubmit" || p.event == "SessionStart"
}

/// Returns the arguments of `codex` that make it report the agent state through `maestro hook`:
/// a `-c hooks.<event>=[…]` override for each event of [`RULES`]. Each hook runs the maestro binary
/// at the absolute path `maestro`, with `MAESTRO_HOME` set to `home`. They write no file.
pub fn config_args(maestro: &str, home: &str) -> Result<Vec<String>> {
    for (what, path) in [("maestro binary path", maestro), ("maestro home", home)] {
        if !path.starts_with('/') {
            return Err(Error::other(format!(
                "{what} {} is not absolute",
                quote(path)
            )));
        }
    }
    let command = format!(
        "{HOME_ENV}={} {} hook --agent {}",
        shell_quote(home),
        shell_quote(maestro),
        AgentCli::Codex
    );
    let mut args = Vec::new();
    for event in claude::events(RULES) {
        let timeout = if event == "Interrupt" {
            INTERRUPT_TIMEOUT
        } else {
            claude::HOOK_TIMEOUT
        };
        let handler = format!(
            "{{type = \"command\", command = {}, timeout = {timeout}}}",
            toml_string(&command)
        );
        let matcher = match claude::matcher(RULES, event) {
            m if m.is_empty() => String::new(),
            m => format!("matcher = {}, ", toml_string(&m)),
        };
        args.push("-c".into());
        args.push(format!("hooks.{event}=[{{{matcher}hooks = [{handler}]}}]"));
    }
    Ok(args)
}

/// Returns `s` as a TOML basic string.
fn toml_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests;
