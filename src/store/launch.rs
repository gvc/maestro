//! Launch records: what maestro created for a task's agent.

use std::fs;
use std::io;
use std::path::PathBuf;

use jiff::ZonedDateTime;
use serde::Serialize;
use serde::de::MapAccess;

use super::record::{Fill, GoStruct, read_record, read_time, read_value, write_record, write_time};
use super::{AgentCli, Store, config, create_dir_all, read_dir, valid_id};
use crate::error::{Error, ErrorKind, Result, quote};
use crate::filepath;

/// The directory, inside the maestro home, that holds one directory of launch records per
/// project.
pub const LAUNCHES_DIR: &str = "launches";

/// The record of a task's launch: what maestro created for the task's agent. It is written before
/// the agent starts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Launch {
    #[serde(skip)]
    pub project: String,
    #[serde(skip)]
    pub id: String,

    /// The session of the agent's CLI to resume: the ID given to a Claude Code or opencode agent,
    /// or the one a Codex agent reported. Empty until a Codex agent reports one.
    pub session_id: String,
    /// The absolute path of the task's git worktree.
    pub worktree: String,
    /// The branch checked out in the worktree.
    pub branch: String,
    /// The pane that runs the agent. It is zero until the pane opens.
    #[serde(skip_serializing_if = "RexPane::is_zero")]
    pub rex: RexPane,
    /// The pull request whose pane was opened beside the agent. It is zero until one opens.
    #[serde(skip_serializing_if = "PrPane::is_zero")]
    pub pr: PrPane,
    /// When the launch started. `None` is Go's zero time.
    #[serde(serialize_with = "write_time")]
    pub launched: Option<ZonedDateTime>,
    /// The progress of the cleanup of a done task. It is zero until the cleanup finishes its
    /// first step.
    #[serde(skip_serializing_if = "Cleanup::is_zero")]
    pub cleanup: Cleanup,
    /// The user put the agent to sleep: its tab is closed until a resume wakes it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub asleep: bool,
    /// The CLI that runs the agent, which a resume runs again. A record without it is of Claude
    /// Code, the only CLI before maestro had others.
    #[serde(skip_serializing_if = "AgentCli::is_default")]
    pub agent: AgentCli,
    /// `maestro start` launched the task, and not a key or a button of the user.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
}

impl GoStruct for Launch {
    const FIELDS: &'static [&'static str] = &[
        "session_id",
        "worktree",
        "branch",
        "rex",
        "pr",
        "launched",
        "cleanup",
        "asleep",
        "agent",
        "auto",
    ];

    fn read_field<'de, A: MapAccess<'de>>(
        &mut self,
        i: usize,
        map: &mut A,
    ) -> Result<(), A::Error> {
        match i {
            0 => read_value(map, &mut self.session_id),
            1 => read_value(map, &mut self.worktree),
            2 => read_value(map, &mut self.branch),
            3 => map.next_value_seed(Fill(&mut self.rex)),
            4 => map.next_value_seed(Fill(&mut self.pr)),
            5 => read_time(map, &mut self.launched),
            6 => map.next_value_seed(Fill(&mut self.cleanup)),
            7 => read_value(map, &mut self.asleep),
            8 => read_value(map, &mut self.agent),
            _ => read_value(map, &mut self.auto),
        }
    }
}

impl Launch {
    /// Whether the task is of the built-in project: its agent works in a folder of its own, with
    /// no git, branch or pull request.
    pub fn is_temp(&self) -> bool {
        self.project == config::TEMP_PROJECT
    }

    /// The word for the folder of the agent, in messages: worktree, or folder for a temp task.
    pub fn place(&self) -> &'static str {
        if self.is_temp() { "folder" } else { "worktree" }
    }
}

impl Store {
    /// The folder of task `id` of the built-in project: `tmp/<id>` in the maestro home, as an
    /// absolute path. Its launch makes it, and its cleanup deletes it.
    pub fn temp_folder(&self, id: &str) -> String {
        filepath::join(&[&config::temp_dir(&self.home), id])
    }

    /// Makes the folder of task `id` of the built-in project, and returns its path. A folder that
    /// is there already stays as it is.
    pub fn make_temp_folder(&self, id: &str) -> Result<String> {
        if !valid_id(id) {
            return Err(Error::new(
                ErrorKind::InvalidId,
                format!("invalid task ID {}", quote(id)),
            ));
        }
        let dir = self.temp_folder(id);
        create_dir_all(dir.as_ref())?;
        Ok(dir)
    }
}

/// How far the cleanup of a done task got, so an interrupted cleanup resumes where it stopped.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Cleanup {
    /// The agent's Rex tab is closed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tab_closed: bool,
    /// The task's worktree is removed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub worktree_removed: bool,
    /// Why the worktree stays, as in "uncommitted changes in 2 files". Empty when it does not.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kept: String,
}

impl Cleanup {
    fn is_zero(&self) -> bool {
        *self == Cleanup::default()
    }
}

impl GoStruct for Cleanup {
    const FIELDS: &'static [&'static str] = &["tab_closed", "worktree_removed", "kept"];

    fn read_field<'de, A: MapAccess<'de>>(
        &mut self,
        i: usize,
        map: &mut A,
    ) -> Result<(), A::Error> {
        match i {
            0 => read_value(map, &mut self.tab_closed),
            1 => read_value(map, &mut self.worktree_removed),
            _ => read_value(map, &mut self.kept),
        }
    }
}

/// A Rex pane and the tab and session that hold it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RexPane {
    pub session: String,
    pub tab: String,
    pub pane: String,
}

impl RexPane {
    fn is_zero(&self) -> bool {
        *self == RexPane::default()
    }
}

impl GoStruct for RexPane {
    const FIELDS: &'static [&'static str] = &["session", "tab", "pane"];

    fn read_field<'de, A: MapAccess<'de>>(
        &mut self,
        i: usize,
        map: &mut A,
    ) -> Result<(), A::Error> {
        match i {
            0 => read_value(map, &mut self.session),
            1 => read_value(map, &mut self.tab),
            _ => read_value(map, &mut self.pane),
        }
    }
}

/// A pull request and the Rex pane that shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PrPane {
    pub number: i64,
    pub pane: String,
}

impl PrPane {
    fn is_zero(&self) -> bool {
        *self == PrPane::default()
    }
}

impl GoStruct for PrPane {
    const FIELDS: &'static [&'static str] = &["number", "pane"];

    fn read_field<'de, A: MapAccess<'de>>(
        &mut self,
        i: usize,
        map: &mut A,
    ) -> Result<(), A::Error> {
        match i {
            0 => read_value(map, &mut self.number),
            _ => read_value(map, &mut self.pane),
        }
    }
}

/// Checks that `project` and `id` can name a record file.
pub(super) fn check_record_key(project: &str, id: &str) -> Result<()> {
    if !config::valid_project_name(project) {
        return Err(Error::other(format!(
            "invalid project name {}",
            quote(project)
        )));
    }
    if !valid_id(id) {
        return Err(Error::new(
            ErrorKind::InvalidId,
            format!("invalid task ID {}", quote(id)),
        ));
    }
    Ok(())
}

/// Returns Go's `ErrLaunched` for task `id`.
pub(crate) fn launched_error(id: &str) -> Error {
    Error::new(ErrorKind::Launched, format!("task already launched: {id}"))
}

impl Store {
    /// Returns the path of the launch record of task `id` in `project`. The file may not exist.
    pub fn launch_path(&self, project: &str, id: &str) -> PathBuf {
        self.home
            .join(LAUNCHES_DIR)
            .join(project)
            .join(format!("{id}.json"))
    }

    /// Reports whether task `id` in `project` has a launch record.
    pub(super) fn has_launch(&self, project: &str, id: &str) -> Result<bool> {
        let path = self.launch_path(project, id);
        match fs::symlink_metadata(&path) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(Error::path("lstat", &path, &e)),
        }
    }

    /// Returns the project of task `id`, for the commands that run during the turn of an agent, which
    /// waits for them. The launch record of a launched task names its project, so no back-end is
    /// asked.
    pub(super) fn project_of(&self, id: &str) -> Result<String> {
        if valid_id(id) {
            let dirs = read_dir(&self.home.join(LAUNCHES_DIR)).unwrap_or_default();
            let mut launched = dirs.into_iter().filter(|(project, is_dir)| {
                *is_dir
                    && config::valid_project_name(project)
                    && self.has_launch(project, id).unwrap_or_default()
            });
            if let (Some((project, _)), None) = (launched.next(), launched.next()) {
                return Ok(project);
            }
        }
        self.find(id)
    }

    /// Writes the launch record `l`. It fails with [`ErrorKind::Launched`] when the task already
    /// has one.
    pub fn create_launch(&self, l: &Launch) -> Result<()> {
        check_record_key(&l.project, &l.id)?;
        let _lock = self.lock_records(LAUNCHES_DIR, &l.project)?;
        if self.has_launch(&l.project, &l.id)? {
            return Err(launched_error(&l.id));
        }
        write_record(&self.launch_path(&l.project, &l.id), l)
    }

    /// Replaces the launch record of `l`'s task with `l`.
    pub fn save_launch(&self, l: &Launch) -> Result<()> {
        check_record_key(&l.project, &l.id)?;
        let _lock = self.lock_records(LAUNCHES_DIR, &l.project)?;
        write_record(&self.launch_path(&l.project, &l.id), l)
    }

    /// Applies `edit` to the launch record of task `id` in `project` while holding the lock, then
    /// writes the record. A missing record is an error of kind [`ErrorKind::NotExist`]. An error
    /// of `edit` is returned as it is, and the record stays unchanged.
    pub fn update_launch(
        &self,
        project: &str,
        id: &str,
        edit: impl FnOnce(&mut Launch) -> Result<()>,
    ) -> Result<()> {
        check_record_key(project, id)?;
        let _lock = self.lock_records(LAUNCHES_DIR, project)?;
        let path = self.launch_path(project, id);
        let mut l: Launch =
            read_record(&path).map_err(|e| e.wrap(format_args!("launch record {id}")))?;
        project.clone_into(&mut l.project);
        id.clone_into(&mut l.id);
        edit(&mut l)?;
        write_record(&path, &l)
    }

    /// Reads the launch record of task `id` in `project`. A missing record is an error of kind
    /// [`ErrorKind::NotExist`].
    pub fn get_launch(&self, project: &str, id: &str) -> Result<Launch> {
        check_record_key(project, id)?;
        let mut l: Launch = read_record(&self.launch_path(project, id))
            .map_err(|e| e.wrap(format_args!("launch record {id}")))?;
        project.clone_into(&mut l.project);
        id.clone_into(&mut l.id);
        Ok(l)
    }

    /// Deletes the launch record of task `id` in `project`. A missing record is not an error.
    pub fn remove_launch(&self, project: &str, id: &str) -> Result<()> {
        check_record_key(project, id)?;
        let _lock = self.lock_records(LAUNCHES_DIR, project)?;
        let path = self.launch_path(project, id);
        match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(Error::path("remove", &path, &e)),
            _ => Ok(()),
        }
    }

    /// Reads every launch record of every project. A file that fails to parse is left out, and
    /// its error is joined into the returned error.
    pub fn launches(&self) -> (Vec<Launch>, Option<Error>) {
        self.records(
            LAUNCHES_DIR,
            "launch record",
            |l: &mut Launch, project, id| {
                project.clone_into(&mut l.project);
                id.clone_into(&mut l.id);
            },
        )
    }
}
