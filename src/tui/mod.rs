//! maestro's terminal interface: the Tasks and Backlog views over the task store, where the user
//! creates, moves, edits, launches and resumes tasks, puts their agents to sleep, merges their pull
//! requests, and marks them done, the Done view of the tasks done lately, the Stats view of the
//! tokens and cost of each project's Claude Code sessions, and the Projects view, where the user
//! adds, edits and archives projects.
//!
//! The [`Model`] takes a [`Msg`] in `update` and returns [`Cmd`]s: work to run outside it, whose
//! result comes back as another message. [`run`] is the loop that does that on a terminal.

mod actions;
mod anim;
mod cyber;
mod dialog;
mod form;
mod fuzzy;
mod help;
mod input;
mod key;
mod model;
mod projects;
mod run;
mod stats;
mod text;
mod theme;
mod view;

#[cfg(test)]
mod tests;

use std::io::{self, Read};
use std::process::Command;
use std::time::Duration;

pub use key::Key;
pub use model::Model;
pub use run::run;

pub use crate::watch::{AgentCheck, PrState, SkillCheck};

use crate::error::{Error, Result};
use crate::exec::Deadline;
use crate::launch::{self, Check};
use crate::plugin::{Plugin, Plugins};
use crate::store::{Agent, Config, Draft, Launch, Project, Task};
use crate::{gh, usage};

/// The input the TUI reads keys from. A terminal is read through its events; anything else, such
/// as a pipe, byte by byte.
pub trait Input: Read + Send + 'static {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl Input for io::Stdin {
    fn is_terminal(&self) -> bool {
        io::IsTerminal::is_terminal(self)
    }
}

impl Input for io::PipeReader {}

impl<T: AsRef<[u8]> + Send + 'static> Input for io::Cursor<T> {}

/// Launches the agent of a task and shows the tab of a launched one. [`launch::Launcher`] is the
/// real one; see its methods for what each does.
pub trait Launcher: Send + Sync {
    fn launch(&self, deadline: Deadline, p: &Project, id: &str) -> Result<Launch>;
    fn skills(
        &self,
        deadline: Deadline,
        p: &Project,
        skills: &[String],
    ) -> (Vec<String>, Option<Error>);
    fn launch_with(
        &self,
        deadline: Deadline,
        p: &Project,
        id: &str,
        plugin: &Plugin,
    ) -> Result<Launch>;
    fn focus(&self, deadline: Deadline, rec: &Launch) -> Result<()>;
    fn check(&self, deadline: Deadline, rec: &Launch) -> Result<Check>;
    fn resume(&self, deadline: Deadline, p: &Project, id: &str) -> Result<Launch>;
    fn sleep(&self, deadline: Deadline, rec: &Launch) -> Result<()>;
    fn pr(&self, deadline: Deadline, rec: &Launch) -> Result<Option<gh::Pr>>;
    fn show_pr(&self, deadline: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<()>;
    fn browse_pr(&self, deadline: Deadline, pr: &gh::Pr) -> Result<()>;
    fn merge(&self, deadline: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<()>;
    fn cleanup(&self, deadline: Deadline, p: &Project, id: &str) -> Result<()>;
    fn discard(&self, deadline: Deadline, p: &Project, id: &str) -> Result<()>;
}

impl Launcher for launch::Launcher {
    fn launch(&self, deadline: Deadline, p: &Project, id: &str) -> Result<Launch> {
        self.launch(deadline, p, id)
    }
    fn skills(
        &self,
        deadline: Deadline,
        p: &Project,
        skills: &[String],
    ) -> (Vec<String>, Option<Error>) {
        self.skills(deadline, p, skills)
    }
    fn launch_with(
        &self,
        deadline: Deadline,
        p: &Project,
        id: &str,
        plugin: &Plugin,
    ) -> Result<Launch> {
        self.launch_with(deadline, p, id, plugin)
    }
    fn focus(&self, deadline: Deadline, rec: &Launch) -> Result<()> {
        self.focus(deadline, rec)
    }
    fn check(&self, deadline: Deadline, rec: &Launch) -> Result<Check> {
        self.check(deadline, rec)
    }
    fn resume(&self, deadline: Deadline, p: &Project, id: &str) -> Result<Launch> {
        self.resume(deadline, p, id)
    }
    fn sleep(&self, deadline: Deadline, rec: &Launch) -> Result<()> {
        self.sleep(deadline, rec)
    }
    fn pr(&self, deadline: Deadline, rec: &Launch) -> Result<Option<gh::Pr>> {
        self.pr(deadline, rec)
    }
    fn show_pr(&self, deadline: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<()> {
        self.show_pr(deadline, rec, pr)
    }
    fn browse_pr(&self, deadline: Deadline, pr: &gh::Pr) -> Result<()> {
        self.browse_pr(deadline, pr)
    }
    fn merge(&self, deadline: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<()> {
        self.merge(deadline, rec, pr)
    }
    fn cleanup(&self, deadline: Deadline, p: &Project, id: &str) -> Result<()> {
        self.cleanup(deadline, p, id)
    }
    fn discard(&self, deadline: Deadline, p: &Project, id: &str) -> Result<()> {
        self.discard(deadline, p, id)
    }
}

/// What happened, for [`Model::update`].
#[derive(Debug)]
pub enum Msg {
    /// The terminal's size.
    Size(u16, u16),
    /// The terminal reported its background color.
    Background {
        dark: bool,
    },
    /// The terminal got focus back.
    Focus,
    /// The terminal lost focus.
    Blur,
    Key(Key),
    Paste(String),
    /// The refresh timer fired.
    Tick,
    Loaded(Box<Loaded>),
    Wrote(Box<Wrote>),
    /// The editor of a task's copy exited, with its error.
    Edited(Box<Draft>, Option<String>),
    /// The results of one round of agent checks.
    Checks(Vec<(model::TaskKey, AgentCheck)>),
    /// The results of one round of PR checks.
    Prs(Vec<(model::TaskKey, PrState)>),
    /// The result of the skill check of the project with this name.
    Skills(String, Box<SkillCheck>),
    /// The spinner timer fired.
    Spin,
    /// The animation timer fired: the animations move one frame on.
    Frame,
    /// The timer of the cyber look's idle motion fired.
    Idle,
    /// The result of one read of the stats: the reports by Claude config folder, and the error.
    Stats(
        std::collections::BTreeMap<String, usage::Report>,
        Option<String>,
    ),
}

/// The result of one store read: tasks, agent states and launch records.
#[derive(Debug)]
pub struct Loaded {
    pub(crate) tasks: Vec<Task>,
    pub(crate) agents: Vec<Agent>,
    pub(crate) launches: Vec<Launch>,
    /// The projects, as `config.yml` has them now. `None` without a file that can be read.
    pub(crate) config: Option<Config>,
    /// The plugins, as the plugin folders and `config.yml` have them now. `None` when
    /// `config.yml` cannot be read.
    pub(crate) plugins: Option<Plugins>,
    pub(crate) err: Option<String>,
    /// The write generation when the read was requested.
    pub(crate) generation: u64,
    /// Set for the reads of the refresh timer.
    pub(crate) tick: bool,
}

/// A finished action that may have changed the store.
#[derive(Debug, Default)]
pub struct Wrote {
    pub(crate) err: Option<String>,
    /// The write was the form's create, move or add.
    pub(crate) submit: bool,
    /// The created or moved task, for the task and move forms.
    pub(crate) task: Option<model::TaskKey>,
    /// The created task, when it launches at once.
    pub(crate) start: Option<model::TaskKey>,
    /// The added, edited, archived or restored project, and the projects read back from
    /// `config.yml`.
    pub(crate) project: Option<String>,
    pub(crate) config: Vec<Project>,
    /// The launched task.
    pub(crate) launch: Option<model::TaskKey>,
    /// The task whose resume ran.
    pub(crate) resume: Option<model::TaskKey>,
    /// The task whose agent was put to sleep.
    pub(crate) slept: Option<model::TaskKey>,
    /// The task whose PR was asked to show beside the list.
    pub(crate) shown: Option<model::TaskKey>,
    /// The task whose PR merge ran.
    pub(crate) merged: Option<model::TaskKey>,
    /// The task whose cleanup ran, and its error: it shows in the work line, not the error line.
    pub(crate) cleaned: Option<model::TaskKey>,
    pub(crate) clean_err: Option<String>,
}

/// Work that `update` asks the runtime to do.
pub enum Cmd {
    Quit,
    /// Run on a thread; the result is the next message.
    Run(Box<dyn FnOnce() -> Msg + Send>),
    /// Send the message after the time.
    After(Duration, Msg),
    /// Send [`Msg::Frame`] at the next frame boundary of the clock.
    Frame,
    /// Ask the terminal for its background color.
    QueryBackground,
    /// Give the terminal to the program until it exits, then send the message the function makes
    /// from its error.
    Exec(Command, ExecDone),
}

/// Makes the message of a finished [`Cmd::Exec`] from the program's error.
pub type ExecDone = Box<dyn FnOnce(Option<String>) -> Msg + Send>;

impl Cmd {
    pub(crate) fn run(f: impl FnOnce() -> Msg + Send + 'static) -> Cmd {
        Cmd::Run(Box::new(f))
    }
}

/// Reads the transcripts of the Stats view.
pub trait UsageReader: Send + Sync {
    fn read(
        &self,
        config_dir: &str,
        dirs: &[String],
    ) -> (usage::Report, Option<crate::error::Error>);
}

impl UsageReader for usage::Reader {
    fn read(
        &self,
        config_dir: &str,
        dirs: &[String],
    ) -> (usage::Report, Option<crate::error::Error>) {
        self.read(config_dir, dirs)
    }
}
