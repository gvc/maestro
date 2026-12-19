//! Connects maestro to Claude Code, its first agent CLI: the hook settings passed with
//! `claude --settings`, and the hook payloads those hooks send to `maestro hook`. Codex sends
//! payloads of the same form, and maestro's opencode plugin too (see [`crate::agents`]).

use std::collections::BTreeMap;
use std::fmt;

use serde::Serialize;
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::error::{Error, ErrorKind, Result, quote};
use crate::store::record::{field_index, go_json_text, marshal};
use crate::store::{AgentState, HOME_ENV, valid_id};

/// The part of a Claude Code hook payload that maestro reads. Claude Code writes the payload as
/// JSON on the hook's stdin.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Payload {
    pub session_id: String,
    pub event: String,
    /// Why a session started: startup, resume, clear, compact or fork (SessionStart).
    pub source: String,
    /// The tool of a tool event (PreToolUse, PostToolUse, …).
    pub tool_name: String,
    /// The kind of a Notification, such as idle_prompt.
    pub notification_type: String,
    /// The folder the agent works in.
    pub cwd: String,
}

impl Payload {
    /// The JSON names of the fields, in declaration order.
    const FIELDS: [&'static str; 6] = [
        "session_id",
        "hook_event_name",
        "source",
        "tool_name",
        "notification_type",
        "cwd",
    ];

    fn field_mut(&mut self, i: usize) -> &mut String {
        match i {
            0 => &mut self.session_id,
            1 => &mut self.event,
            2 => &mut self.source,
            3 => &mut self.tool_name,
            4 => &mut self.notification_type,
            _ => &mut self.cwd,
        }
    }

    /// Reads a payload from the first JSON value of `data`, as Go's
    /// `json.NewDecoder(r).Decode(&p)` does: what follows that value is not read. Keys match a
    /// field exactly or by Go's `strings.EqualFold`, `null` leaves a field empty, unknown keys
    /// are skipped and a later key wins.
    ///
    /// The error texts are Go's for an input with no value (`EOF`), a value cut short
    /// (`unexpected EOF`) and a value of the wrong type (`json: cannot unmarshal …`). A syntax
    /// error carries `serde_json`'s text.
    pub fn from_json(data: &[u8]) -> Result<Payload> {
        let text = go_json_text(data);
        // Go reads the whole value before it fills the struct: a syntax error wins over a type
        // error.
        let mut de = serde_json::Deserializer::from_str(&text);
        if let Err(err) = <IgnoredAny as de::Deserialize>::deserialize(&mut de) {
            return Err(match err.classify() {
                serde_json::error::Category::Eof
                    if text.trim_start_matches(is_json_space).is_empty() =>
                {
                    Error::other("EOF")
                }
                serde_json::error::Category::Eof => Error::other("unexpected EOF"),
                _ => Error::other(err.to_string()),
            });
        }
        let mut p = Payload::default();
        let mut de = serde_json::Deserializer::from_str(&text);
        PayloadSeed(&mut p).deserialize(&mut de).map_err(|err| {
            // The syntax is checked above: the error is one of the type errors below, with the
            // position serde_json appends.
            let msg = err.to_string();
            let at = format!(" at line {} column {}", err.line(), err.column());
            Error::other(msg.strip_suffix(&at).unwrap_or(&msg))
        })?;
        Ok(p)
    }

    /// Returns the payload field that a Claude Code matcher of the payload's event filters on.
    fn match_value(&self) -> &str {
        match self.event.as_str() {
            "SessionStart" => &self.source,
            "Notification" => &self.notification_type,
            _ => &self.tool_name,
        }
    }
}

fn is_json_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

/// Fills a [`Payload`] from a JSON object; `null` leaves it as it is.
struct PayloadSeed<'a>(&'a mut Payload);

impl<'de> DeserializeSeed<'de> for PayloadSeed<'_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for PayloadSeed<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<String>()? {
            match field_index(&Payload::FIELDS, &key) {
                Some(i) => {
                    let field = Payload::FIELDS[i];
                    if let Some(s) = map.next_value_seed(GoString(field))? {
                        *self.0.field_mut(i) = s;
                    }
                }
                None => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<(), E> {
        Err(not_payload("bool"))
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
        Err(not_payload("number"))
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<(), E> {
        Err(not_payload("number"))
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<(), E> {
        Err(not_payload("number"))
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<(), E> {
        Err(not_payload("string"))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, _: A) -> Result<(), A::Error> {
        Err(not_payload("array"))
    }
}

/// Returns Go's error for a payload that is a JSON `kind` (Go's word for it) instead of an
/// object.
fn not_payload<E: de::Error>(kind: &str) -> E {
    E::custom(format!(
        "json: cannot unmarshal {kind} into Go value of type claude.Payload"
    ))
}

/// Reads a string field of [`Payload`] named `.0`: `None` for `null`.
struct GoString(&'static str);

impl GoString {
    fn wrong<E: de::Error>(&self, kind: &str) -> E {
        E::custom(format!(
            "json: cannot unmarshal {kind} into Go struct field Payload.{} of type string",
            self.0
        ))
    }
}

impl<'de> DeserializeSeed<'de> for GoString {
    type Value = Option<String>;

    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for GoString {
    type Value = Option<String>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON string")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_str<E: de::Error>(self, s: &str) -> Result<Self::Value, E> {
        Ok(Some(s.to_owned()))
    }

    fn visit_string<E: de::Error>(self, s: String) -> Result<Self::Value, E> {
        Ok(Some(s))
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Err(self.wrong("bool"))
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Err(self.wrong("number"))
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Err(self.wrong("number"))
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Err(self.wrong("number"))
    }

    fn visit_map<A: MapAccess<'de>>(self, _: A) -> Result<Self::Value, A::Error> {
        Err(self.wrong("object"))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, _: A) -> Result<Self::Value, A::Error> {
        Err(self.wrong("array"))
    }
}

/// Maps a hook event, and optionally one value of its matcher field, to an agent state.
pub(crate) struct Rule {
    pub event: &'static str,
    /// `""` matches any value.
    pub matches: &'static str,
    pub state: AgentState,
}

pub(crate) const fn rule(event: &'static str, matches: &'static str, state: AgentState) -> Rule {
    Rule {
        event,
        matches,
        state,
    }
}

/// The event map. The first rule that matches a payload wins. [`settings`] registers exactly
/// these events.
const RULES: &[Rule] = &[
    // compact and fork are left out: a compaction runs inside a turn.
    rule("SessionStart", "startup", AgentState::Ready),
    rule("SessionStart", "resume", AgentState::Ready),
    rule("SessionStart", "clear", AgentState::Ready),
    rule("UserPromptSubmit", "", AgentState::Working),
    rule("PreToolUse", "AskUserQuestion", AgentState::Waiting),
    rule("PreToolUse", "", AgentState::Working),
    rule("PermissionRequest", "", AgentState::Waiting),
    // After a granted permission or an answered question.
    rule("PostToolUse", "", AgentState::Working),
    rule("PostToolUseFailure", "", AgentState::Working),
    rule("Elicitation", "", AgentState::Waiting),
    rule("ElicitationResult", "", AgentState::Working),
    // Stop does not fire when the user interrupts a turn; the idle notification then marks the
    // agent ready.
    rule("Notification", "idle_prompt", AgentState::Ready),
    rule("Stop", "", AgentState::Ready),
    // The turn ended on an API error: the user must act.
    rule("StopFailure", "", AgentState::Waiting),
];

/// Returns the agent state that a hook payload reports, or `None` when it reports none.
pub fn state_for(p: &Payload) -> Option<AgentState> {
    state_in(RULES, p)
}

/// Returns the state of the first rule of `rules` that matches a payload, or `None`.
pub(crate) fn state_in(rules: &[Rule], p: &Payload) -> Option<AgentState> {
    let v = p.match_value();
    rules
        .iter()
        .find(|r| r.event == p.event && (r.matches.is_empty() || r.matches == v))
        .map(|r| r.state.clone())
}

/// Reports whether a hook payload starts a turn of the agent: the user sent a prompt, or a
/// session started. A new turn answers the question the agent asked with maestro waiting.
pub fn starts_turn(p: &Payload) -> bool {
    p.event == "UserPromptSubmit" || p.event == "SessionStart"
}

/// The time, in seconds, that Claude Code gives each maestro hook before it cancels it.
pub const HOOK_TIMEOUT: u32 = 10;

/// Settings JSON, as documented in the Claude Code hooks reference.
#[derive(Serialize)]
struct Settings<'a> {
    hooks: BTreeMap<&'static str, [MatcherGroup<'a>; 1]>,
}

#[derive(Serialize)]
struct MatcherGroup<'a> {
    #[serde(skip_serializing_if = "String::is_empty")]
    matcher: String,
    hooks: [&'a Handler; 1],
}

#[derive(Serialize)]
struct Handler {
    #[serde(rename = "type")]
    kind: &'static str,
    command: String,
    timeout: u32,
}

/// Returns the Claude Code settings JSON, for `claude --settings`, that makes Claude Code report
/// the agent state of task `id`. Each hook runs the maestro binary at the absolute path
/// `maestro`, with `MAESTRO_HOME` set to `home`. `settings` writes no file.
pub fn settings(maestro: &str, home: &str, id: &str) -> Result<String> {
    if !maestro.starts_with('/') {
        return Err(Error::other(format!(
            "maestro binary path {} is not absolute",
            quote(maestro)
        )));
    }
    if !home.starts_with('/') {
        return Err(Error::other(format!(
            "maestro home {} is not absolute",
            quote(home)
        )));
    }
    if !valid_id(id) {
        return Err(Error::new(
            ErrorKind::InvalidId,
            format!("invalid task ID {}", quote(id)),
        ));
    }
    let cmd = Handler {
        kind: "command",
        command: format!(
            "{HOME_ENV}={} {} hook {id}",
            shell_quote(home),
            shell_quote(maestro)
        ),
        timeout: HOOK_TIMEOUT,
    };
    let hooks = events(RULES)
        .into_iter()
        .map(|event| {
            let group = MatcherGroup {
                matcher: matcher(RULES, event),
                hooks: [&cmd],
            };
            (event, [group])
        })
        .collect();
    marshal(&Settings { hooks })
}

/// Returns the events of `rules`, once each, in rule order.
pub(crate) fn events(rules: &[Rule]) -> Vec<&'static str> {
    let mut es: Vec<&'static str> = Vec::new();
    for r in rules {
        if !es.contains(&r.event) {
            es.push(r.event);
        }
    }
    es
}

/// Returns the matcher of `event` in `rules`: the values of its rules joined with `|`, or `""`
/// (match all) when one of them matches any value. The hook still decides the state from the
/// payload.
pub(crate) fn matcher(rules: &[Rule], event: &str) -> String {
    let mut values = Vec::new();
    for r in rules.iter().filter(|r| r.event == event) {
        if r.matches.is_empty() {
            return String::new();
        }
        values.push(r.matches);
    }
    values.join("|")
}

/// Quotes `s` as one word for a POSIX shell.
pub(crate) fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests;
