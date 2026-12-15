//! Agent files: the last agent state reported for a task.

use std::fmt;
use std::fs;
use std::io;
use std::path::PathBuf;

use jiff::ZonedDateTime;
use serde::de::MapAccess;
use serde::{Serialize, Serializer};

use super::Store;
use super::launch::check_record_key;
use super::record::{GoStruct, read_record, read_time, read_value, write_record, write_time};
use crate::error::{Error, Result, quote};

/// What a task's Claude Code process is doing right now. It is distinct from the task status.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum AgentState {
    /// The agent is running a turn.
    Working,
    /// The agent needs the user before it can go on, for example to grant a permission or answer
    /// a question.
    Waiting,
    /// The agent finished its turn and waits for a new prompt.
    Ready,
    /// A state outside the three above, kept as the file wrote it. Go's zero state is the empty
    /// one.
    Other(String),
}

impl AgentState {
    /// Every valid agent state.
    pub const ALL: [AgentState; 3] = [AgentState::Working, AgentState::Waiting, AgentState::Ready];

    /// Returns the state an agent file writes as `s`.
    pub fn parse(s: &str) -> AgentState {
        match s {
            "working" => AgentState::Working,
            "waiting" => AgentState::Waiting,
            "ready" => AgentState::Ready,
            _ => AgentState::Other(s.to_owned()),
        }
    }

    /// Returns the state as an agent file writes it.
    pub fn as_str(&self) -> &str {
        match self {
            AgentState::Working => "working",
            AgentState::Waiting => "waiting",
            AgentState::Ready => "ready",
            AgentState::Other(s) => s,
        }
    }

    /// Reports whether the state is one of [`AgentState::ALL`].
    pub fn valid(&self) -> bool {
        !matches!(self, AgentState::Other(_))
    }
}

impl Default for AgentState {
    fn default() -> AgentState {
        AgentState::Other(String::new())
    }
}

impl fmt::Display for AgentState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for AgentState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The directory, inside the maestro home, that holds one directory of agent files per project.
pub const AGENTS_DIR: &str = "agents";

/// The last agent state reported for a task.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Agent {
    #[serde(skip)]
    pub project: String,
    #[serde(skip)]
    pub id: String,

    pub state: AgentState,
    /// The Claude Code hook event that set the state.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub event: String,
    /// The Claude Code session that reported the state.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub session_id: String,
    /// When the agent entered the state. `None` is Go's zero time.
    #[serde(serialize_with = "write_time")]
    pub since: Option<ZonedDateTime>,
    /// Set by [`Store::ask`]: the agent's turn ends with a question for the user. It holds until
    /// the next turn starts (see [`Store::set_agent`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub asked: bool,
}

impl GoStruct for Agent {
    const FIELDS: &'static [&'static str] = &["state", "event", "session_id", "since", "asked"];

    fn read_field<'de, A: MapAccess<'de>>(
        &mut self,
        i: usize,
        map: &mut A,
    ) -> Result<(), A::Error> {
        match i {
            0 => {
                if let Some(s) = map.next_value::<Option<String>>()? {
                    self.state = AgentState::parse(&s);
                }
                Ok(())
            }
            1 => read_value(map, &mut self.event),
            2 => read_value(map, &mut self.session_id),
            3 => read_time(map, &mut self.since),
            _ => read_value(map, &mut self.asked),
        }
    }
}

impl Store {
    /// Returns the path of the agent file of task `id` in `project`. The file may not exist.
    pub fn agent_path(&self, project: &str, id: &str) -> PathBuf {
        self.home
            .join(AGENTS_DIR)
            .join(project)
            .join(format!("{id}.json"))
    }

    /// Records the agent state of the task. `new_turn` tells that the report starts a turn of the
    /// agent, such as a prompt of the user, which answers the question the agent asked with
    /// [`Store::ask`]. Until then, a ready agent is recorded as waiting: its turn ended on a
    /// question for the user.
    ///
    /// The file is rewritten only when the state, the session or the question changes, so `since`
    /// keeps the time the agent entered the state.
    pub fn set_agent(
        &self,
        id: &str,
        state: AgentState,
        event: &str,
        session_id: &str,
        new_turn: bool,
    ) -> Result<()> {
        if !state.valid() {
            return Err(Error::other(format!(
                "invalid agent state {}",
                quote(state.as_str())
            )));
        }
        let project = self.project_of(id)?;
        let _lock = self.lock_records(AGENTS_DIR, &project)?;

        // A missing or broken file is (re)written: the new state is the truth.
        let path = self.agent_path(&project, id);
        let old = read_record::<Agent>(&path).ok();
        let asked = old.as_ref().is_some_and(|o| o.asked) && !new_turn;
        let state = if asked && state == AgentState::Ready {
            AgentState::Waiting
        } else {
            state
        };
        if let Some(mut old) = old
            && old.state == state
            && old.session_id == session_id
        {
            if old.asked == asked {
                return Ok(());
            }
            old.asked = asked;
            return write_record(&path, &old);
        }
        write_record(
            &path,
            &Agent {
                state,
                event: event.to_owned(),
                session_id: session_id.to_owned(),
                since: Some(self.now()),
                asked,
                ..Agent::default()
            },
        )
    }

    /// Records that the agent of task `id` ends its turn with a question for the user: when the
    /// turn ends, [`Store::set_agent`] records the agent as waiting instead of ready. The agent
    /// runs a command to ask, so a task without an agent file gets one in the working state.
    pub fn ask(&self, id: &str) -> Result<()> {
        let project = self.project_of(id)?;
        let _lock = self.lock_records(AGENTS_DIR, &project)?;

        let path = self.agent_path(&project, id);
        let mut a = match read_record::<Agent>(&path) {
            Ok(a) if a.asked => return Ok(()),
            Ok(a) => a,
            Err(_) => Agent {
                state: AgentState::Working,
                since: Some(self.now()),
                ..Agent::default()
            },
        };
        a.asked = true;
        write_record(&path, &a)
    }

    /// Deletes the agent file of task `id` in `project`. A missing file is not an error.
    pub fn remove_agent(&self, project: &str, id: &str) -> Result<()> {
        check_record_key(project, id)?;
        let _lock = self.lock_records(AGENTS_DIR, project)?;
        let path = self.agent_path(project, id);
        match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(Error::path("remove", &path, &e)),
            _ => Ok(()),
        }
    }

    /// Reads every agent file of every project. A file that fails to parse is left out, and its
    /// error is joined into the returned error. An unknown state is kept as written.
    pub fn agents(&self) -> (Vec<Agent>, Option<Error>) {
        self.records(AGENTS_DIR, "agent state", |a: &mut Agent, project, id| {
            project.clone_into(&mut a.project);
            id.clone_into(&mut a.id);
        })
    }
}
