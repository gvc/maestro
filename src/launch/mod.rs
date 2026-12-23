//! Gives a task its agent: a git worktree and branch, a launch record, and a Rex tab that runs the
//! agent's CLI in the worktree: Claude Code, Codex or opencode. A task of the built-in project gets
//! an empty folder in place of the worktree, and no branch.

mod auto;
mod cleanup;
mod git;
mod name;
mod prompt;
mod recover;
mod review;
mod skill;

use std::sync::Mutex;

use jiff::ZonedDateTime;

pub use name::{WORKTREES_DIR, branch_name, tab_label, worktree_path};
pub(crate) use prompt::shell_word;
pub use prompt::{PROMPTS_DIR, Prompts, write_missing_prompts};
pub use recover::Check;

use crate::agents::{BIN_ENV, TASK_ENV};
use crate::error::{Error, Result, quote};
use crate::exec::{self, Deadline};
use crate::plugin::{Plugin, Plugins};
use crate::rex;
use crate::store::{self, AgentCli, Clock, Launch, PrPane, Project, RexPane, Status, Store, Task};
use crate::{claude, codex, gh, opencode};

/// Launches tasks, focuses the tabs of launched tasks, shows and merges their pull requests, and
/// cleans up done tasks.
pub struct Launcher {
    pub store: Store,
    pub rex: rex::Client,
    /// Reads and merges pull requests. `None` refuses PR actions.
    pub gh: Option<gh::Client>,
    /// The scena binary. `None` shows review pages without scena.
    pub scena: Option<String>,
    /// The absolute path of terminal-browser. `None` shows pull requests with gh alone.
    pub terminal_browser: Option<String>,
    /// The absolute path of the maestro binary. The agent's hooks and the launch prompt run it.
    pub maestro: String,
    /// The claude binary. Empty means `claude`, looked up in `PATH` at launch. Rex gets an
    /// absolute path: a pane's `PATH` is the login profile's, which may lack claude.
    pub claude: String,
    /// The codex binary, as `claude` is the claude one.
    pub codex: String,
    /// The opencode binary, as `claude` is the claude one.
    pub opencode: String,
    /// The Claude config folder of the agents of projects that set no `claude_config_dir`. Empty
    /// means that it is not known.
    pub claude_dir: String,
    /// Starts branch names, as in `<user>/launch-a-task`.
    pub user: String,
    /// `NAME=VALUE` pairs added to the environment of git.
    pub git_env: Vec<String>,
    /// Dates launch records. `None` means the system clock.
    pub now: Option<Clock>,
    /// Runs cleanups one at a time, so two cleanups never write to one repository's refs at once.
    pub(crate) clean: Mutex<()>,
    /// Changes the review pane for one pull request at a time, so maestro's tab never gets two.
    pub(crate) review: Mutex<()>,
}

/// The Claude model of Claude Code agents whose project sets none. It is an alias, so agents get
/// the latest Opus model.
pub const DEFAULT_MODEL: &str = "opus";

/// How an agent starts.
enum Start<'a> {
    /// In a new conversation: the session ID to give it, empty for a CLI that names its sessions
    /// itself, and the first prompt.
    New { session: &'a str, prompt: String },
    /// In the conversation of a session.
    Resume { session: &'a str },
}

impl Launcher {
    /// Returns a launcher with no gh, the agent CLIs from `PATH`, no user and the system clock.
    pub fn new(store: Store, rex: rex::Client, maestro: impl Into<String>) -> Launcher {
        Launcher {
            store,
            rex,
            gh: None,
            scena: None,
            terminal_browser: None,
            maestro: maestro.into(),
            claude: String::new(),
            codex: String::new(),
            opencode: String::new(),
            claude_dir: String::new(),
            user: String::new(),
            git_env: Vec::new(),
            now: None,
            clean: Mutex::new(()),
            review: Mutex::new(()),
        }
    }

    fn now(&self) -> ZonedDateTime {
        match &self.now {
            Some(now) => now(),
            None => ZonedDateTime::now(),
        }
    }

    /// Gives the task `id` of project `p` its agent, in this order:
    ///
    /// 1. the git worktree and branch, from the project repository, with the branch recorded in
    ///    the repository's git config; for the built-in project, an empty folder and no branch;
    /// 2. the launch record (agent CLI, worktree, branch, session ID);
    /// 3. a Rex tab, in the session labelled with the project name, running the task's agent CLI
    ///    with maestro's hooks and the launch prompt;
    /// 4. the Rex pane, saved in the record;
    /// 5. the task status, in progress.
    ///
    /// Only todo and backlog tasks launch. A task with a launch record does not launch again: the
    /// error is [`ErrorKind::Launched`](crate::error::ErrorKind::Launched). When Rex fails to
    /// open the tab, the record is removed and the worktree kept, so a new launch reuses it.
    pub fn launch(&self, deadline: Deadline, p: &Project, id: &str) -> Result<Launch> {
        self.start(deadline, p, id, None, false)
    }

    /// Launches the task as [`Launcher::launch`] does, with the rules of `plugin` after the prompt.
    /// With the grilling plugin its agent grills the user about the task before it builds. With
    /// the junji plugin it plans the task with junji, and the user starts the build.
    pub fn launch_with(
        &self,
        deadline: Deadline,
        p: &Project,
        id: &str,
        plugin: &Plugin,
    ) -> Result<Launch> {
        self.start(deadline, p, id, Some(plugin), false)
    }

    /// The work rules of the plugin of `p`'s back-end for task `t`, read now, so that a change of
    /// the user's plugin needs no restart. A task in a file gets none.
    fn backend_rules(&self, p: &Project, t: &Task) -> String {
        if t.issue.is_none() {
            return String::new();
        }
        let settings = self.store.config().map(|c| c.plugins).unwrap_or_default();
        let plugins = Plugins::load(Some(&self.store.home), &settings);
        let plugin = plugins.backend(p.backend);
        plugin.map_or_else(String::new, |b| b.rules(t, &self.maestro))
    }

    fn start(
        &self,
        deadline: Deadline,
        p: &Project,
        id: &str,
        plugin: Option<&Plugin>,
        auto: bool,
    ) -> Result<Launch> {
        let t = self.store.get(id)?;
        if t.project != p.name {
            return Err(Error::other(format!(
                "{id} is in project {}, not {}",
                t.project, p.name
            )));
        }
        if t.status != Status::Todo && t.status != Status::Backlog {
            return Err(Error::other(format!(
                "{id} is {}: only todo and backlog tasks launch",
                t.status
            )));
        }
        if self.store.get_launch(&p.name, id).is_ok() {
            return Err(store::launched_error(id));
        }
        if !p.is_temp() {
            check_repo(p)?;
        }
        let cli = t.agent_cli(p);
        // A missing CLI stops the launch before it changes anything.
        let bin = self.bin(cli)?;
        // So does a prompt file with an error. Each launch reads the files, so an edit needs no
        // restart.
        let prompts = Prompts::load(&self.store.home)?;
        let session = match cli {
            AgentCli::Claude => uuid::Uuid::new_v4().to_string(),
            // Codex names the session itself, and its hooks report it.
            AgentCli::Codex => String::new(),
            AgentCli::Opencode => opencode::new_session_id(),
        };

        let (path, branch, mut text) = if p.is_temp() {
            let path = self.store.make_temp_folder(id)?;
            let text = prompts.temp(&t, &path, &self.maestro);
            (path, String::new(), text)
        } else {
            let path = worktree_path(&p.repo, id);
            let base = branch_name(&self.user, &t.title);
            let branch = self.ensure_worktree(deadline, &p.repo, &path, id, &base)?;
            let mut text = prompts.task(&t, &branch, &self.maestro);
            text.push_str(&self.backend_rules(p, &t));
            (path, branch, text)
        };
        if let Some(plugin) = plugin {
            text.push_str(&plugin.rules(id, &self.maestro));
        }
        let start = Start::New {
            session: &session,
            prompt: text,
        };
        let cmd = self.agent_command(p, cli, bin, id, &path, start)?;
        let mut rec = Launch {
            project: p.name.clone(),
            id: id.to_owned(),
            session_id: session.clone(),
            worktree: path.clone(),
            branch: branch.clone(),
            launched: Some(self.now()),
            agent: cli,
            auto,
            ..Launch::default()
        };
        self.store.create_launch(&rec)?;

        let label = tab_label(id, &t.title);
        let pane = match self.rex.open(deadline, &p.name, &label, &cmd) {
            Ok(pane) => pane,
            Err(err) => {
                return Err(match self.store.remove_launch(&p.name, id) {
                    Ok(()) => err,
                    Err(remove) => Error::other(format!("{err}\n{remove}")),
                });
            }
        };

        rec.rex = rex_pane(pane);
        self.store.save_launch(&rec)?;
        self.store.set_status(id, Status::InProgress)?;
        Ok(rec)
    }

    /// Returns the command of a Rex tab, in the folder `dir`, that runs the agent of task `id` of
    /// project `p` with `cli`, whose binary is `bin`, as `start` says: with the hooks that report
    /// its state, the model, and for Claude Code the permission mode of the project.
    fn agent_command(
        &self,
        p: &Project,
        cli: AgentCli,
        bin: String,
        id: &str,
        dir: &str,
        start: Start,
    ) -> Result<rex::Command> {
        let home = self.store.home.to_string_lossy().into_owned();
        let mut env = if cli == AgentCli::Claude {
            self.claude_env(p)
        } else {
            vec![format!("{}={home}", store::HOME_ENV)]
        };
        let model = agent_model(p, cli);
        let mut args = vec![bin];
        match cli {
            AgentCli::Claude => {
                match start {
                    Start::New { session, .. } => {
                        args.extend(["--session-id".into(), session.into()])
                    }
                    Start::Resume { session } => args.extend(["--resume".into(), session.into()]),
                }
                let settings = claude::settings(&self.maestro, &home, id)?;
                args.extend([
                    "--settings".into(),
                    settings,
                    "--model".into(),
                    model.into(),
                ]);
                if !p.permission_mode.is_empty() {
                    args.extend(["--permission-mode".into(), p.permission_mode.clone()]);
                }
                if let Start::New { prompt, .. } = start {
                    args.push(prompt);
                }
            }
            AgentCli::Codex => {
                if let Start::Resume { .. } = start {
                    args.push("resume".into());
                }
                args.extend(codex::config_args(&self.maestro, &home)?);
                if !model.is_empty() {
                    args.extend(["--model".into(), model.into()]);
                }
                match start {
                    // The prompt is never an option, nor the name of a command of codex.
                    Start::New { prompt, .. } => args.extend(["--".into(), prompt]),
                    Start::Resume { session } => args.push(session.into()),
                }
                env.push(format!("{TASK_ENV}={id}"));
            }
            AgentCli::Opencode => {
                let plugin = opencode::write_plugin(&self.store.home)?;
                let config = opencode::config(&plugin.to_string_lossy(), model)?;
                let session = match &start {
                    Start::New { session, .. } | Start::Resume { session } => *session,
                };
                args.extend(["--standalone".into(), "--session".into(), session.into()]);
                if let Start::New { prompt, .. } = start {
                    args.extend(["--prompt".into(), prompt]);
                }
                env.extend([
                    format!("{TASK_ENV}={id}"),
                    format!("{BIN_ENV}={}", self.maestro),
                    format!("{}={config}", opencode::CONFIG_ENV),
                ]);
            }
        }
        Ok(rex::Command {
            args,
            env,
            dir: dir.to_owned(),
            keep_open: false,
        })
    }

    /// Returns the environment of a claude of project `p`: the maestro home, and
    /// `CLAUDE_CONFIG_DIR` only when `p` sets it.
    fn claude_env(&self, p: &Project) -> Vec<String> {
        let mut env = vec![format!(
            "{}={}",
            store::HOME_ENV,
            self.store.home.to_string_lossy()
        )];
        if !p.claude_config_dir.is_empty() {
            env.push(format!("CLAUDE_CONFIG_DIR={}", p.claude_config_dir));
        }
        env
    }

    /// Returns the absolute path of the binary of `cli`: the launcher's, else the one in `PATH`.
    fn bin(&self, cli: AgentCli) -> Result<String> {
        let set = match cli {
            AgentCli::Claude => &self.claude,
            AgentCli::Codex => &self.codex,
            AgentCli::Opencode => &self.opencode,
        };
        if !set.is_empty() {
            let path = exec::absolute(set)?;
            let dir = std::path::Path::new(&path)
                .parent()
                .unwrap_or(std::path::Path::new("/"));
            let name = std::path::Path::new(&path).file_name().unwrap_or_default();
            return exec::look_in(&name.to_string_lossy(), dir.as_os_str())
                .map(|found| found.to_string_lossy().into_owned())
                .map_err(|_| {
                    Error::other(format!("find {cli}: {path} is not an executable file"))
                });
        }
        let found = exec::look_path(cli.name()).map_err(|e| e.wrap(format_args!("find {cli}")))?;
        exec::absolute(&found.to_string_lossy())
    }

    /// Shows the tab of a launched task in the Rex app that shows maestro (see
    /// [`rex::Client::focus`]).
    pub fn focus(&self, deadline: Deadline, rec: &Launch) -> Result<()> {
        if rec.rex.tab.is_empty() {
            return Err(self.missing(rec, "tab"));
        }
        self.rex.focus(deadline, &agent_pane(&rec.rex))
    }

    /// Returns the pull request of the launched task's branch, or `None` when the branch has
    /// none. gh runs in the task's worktree. A temp task has no branch, so no pull request.
    pub fn pr(&self, deadline: Deadline, rec: &Launch) -> Result<Option<gh::Pr>> {
        if rec.is_temp() {
            return Ok(None);
        }
        self.gh_client()?
            .pr_for_branch(deadline, &rec.worktree, &rec.branch)
    }

    /// Shows pull request `pr` beside the agent of the launched task. When the record's pane for
    /// `pr` is still in the agent's tab, it focuses the tab. Otherwise it splits the agent's pane
    /// and runs `gh pr view` in the new pane, on the right, without taking focus; the pane stays
    /// open after gh exits. The record keeps the PR number and the pane.
    pub fn open_pr(&self, deadline: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<()> {
        let cmd = self.gh_view(pr, &rec.worktree)?;
        if rec.rex.pane.is_empty() {
            return Err(self.missing(rec, "pane"));
        }
        if rec.pr.number == pr.number
            && !rec.pr.pane.is_empty()
            && self.pane_alive(deadline, &rec.rex, &rec.pr.pane)?
        {
            return self.focus(deadline, rec);
        }
        let label = format!("PR #{}", pr.number);
        let agent = agent_pane(&rec.rex);
        let pane = self.rex.split(deadline, &agent, &label, &cmd, false)?;
        self.store.update_launch(&rec.project, &rec.id, |r| {
            r.pr = PrPane {
                number: pr.number,
                pane: pane.id.clone(),
            };
            Ok(())
        })
    }

    /// Returns the command that prints `pr` with its comments in a pane in `dir`.
    fn gh_view(&self, pr: &gh::Pr, dir: &str) -> Result<rex::Command> {
        Ok(rex::Command {
            args: vec![
                self.gh_client()?.bin()?,
                "pr".into(),
                "view".into(),
                pr.url.clone(),
                "--comments".into(),
            ],
            env: Vec::new(),
            dir: dir.to_owned(),
            keep_open: true,
        })
    }

    /// Returns the error for a launch record that holds no Rex tab or pane: its launch stopped
    /// before Rex opened the tab, or before the record was saved.
    fn missing(&self, rec: &Launch, what: &str) -> Error {
        Error::other(format!(
            "{}: the launch record has no Rex {what}: {}",
            rec.id,
            self.store.launch_path(&rec.project, &rec.id).display()
        ))
    }

    /// Reports whether `pane` is in the tab of `agent`.
    fn pane_alive(&self, deadline: Deadline, agent: &RexPane, pane: &str) -> Result<bool> {
        let tabs = self.rex.tabs(deadline, &agent.session)?;
        Ok(tabs
            .iter()
            .find(|tab| tab.id == agent.tab)
            .is_some_and(|tab| tab.panes.iter().any(|p| p.id == pane)))
    }

    /// Merges pull request `pr` with [`gh::MERGE_METHOD`], only while its head is still the
    /// commit last read.
    pub fn merge(&self, deadline: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<()> {
        self.gh_client()?
            .merge(deadline, &rec.worktree, &pr.url, &pr.head_ref_oid)
    }

    /// Opens pull request `pr` on GitHub, in the default browser. The review page cannot link to
    /// it: scena refuses a page with an address in a link.
    pub fn browse_pr(&self, deadline: Deadline, pr: &gh::Pr) -> Result<()> {
        self.gh_client()?.browse(deadline, &pr.url)
    }

    fn gh_client(&self) -> Result<&gh::Client> {
        self.gh
            .as_ref()
            .ok_or_else(|| Error::other("gh is not set up"))
    }
}

/// Returns the model of an agent of project `p` that runs `cli`: the project's, for the project's
/// own CLI, else [`DEFAULT_MODEL`] for Claude Code. Empty leaves the model to the CLI: a model of
/// one CLI means nothing to another.
fn agent_model(p: &Project, cli: AgentCli) -> &str {
    if cli == p.agent && !p.model.is_empty() {
        &p.model
    } else if cli == AgentCli::Claude {
        DEFAULT_MODEL
    } else {
        ""
    }
}

/// Refuses a project whose repository is not an absolute path.
fn check_repo(p: &Project) -> Result<()> {
    if p.repo.starts_with('/') {
        return Ok(());
    }
    Err(Error::other(format!(
        "project {}: repo {} is not an absolute path",
        p.name,
        quote(&p.repo)
    )))
}

/// Returns the pane of the agent that a record holds.
fn agent_pane(rex: &RexPane) -> rex::Pane {
    rex::Pane {
        session: rex.session.clone(),
        tab: rex.tab.clone(),
        id: rex.pane.clone(),
    }
}

/// Returns a Rex pane as a record keeps it.
fn rex_pane(pane: rex::Pane) -> RexPane {
    RexPane {
        session: pane.session,
        tab: pane.tab,
        pane: pane.id,
    }
}

#[cfg(test)]
mod tests;
