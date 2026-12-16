//! Gives a task its agent: a git worktree and branch, a launch record, and a Rex tab that runs
//! Claude Code in the worktree.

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
pub use prompt::{grill_rules, junji_rules, prompt};
pub use recover::Check;
pub use skill::Skill;

use crate::claude;
use crate::error::{Error, Result, quote};
use crate::exec::{self, Deadline};
use crate::gh;
use crate::rex;
use crate::store::{self, Clock, Launch, PrPane, Project, RexPane, Status, Store};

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

/// The Claude model of agents whose project sets none. It is an alias, so agents get the latest
/// Opus model.
pub const DEFAULT_MODEL: &str = "opus";

impl Launcher {
    /// Returns a launcher with no gh, claude from `PATH`, no user and the system clock.
    pub fn new(store: Store, rex: rex::Client, maestro: impl Into<String>) -> Launcher {
        Launcher {
            store,
            rex,
            gh: None,
            scena: None,
            terminal_browser: None,
            maestro: maestro.into(),
            claude: String::new(),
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
    ///    the repository's git config;
    /// 2. the launch record (worktree, branch, Claude session ID);
    /// 3. a Rex tab, in the session labelled with the project name, running claude with the hook
    ///    settings and the launch prompt;
    /// 4. the Rex pane, saved in the record;
    /// 5. the task status, in progress.
    ///
    /// Only todo and backlog tasks launch. A task with a launch record does not launch again: the
    /// error is [`ErrorKind::Launched`](crate::error::ErrorKind::Launched). When Rex fails to
    /// open the tab, the record is removed and the worktree kept, so a new launch reuses it.
    pub fn launch(&self, deadline: Deadline, p: &Project, id: &str) -> Result<Launch> {
        self.start(deadline, p, id, None)
    }

    /// Launches the task as [`Launcher::launch`] does, with the rules of `skill` after the prompt.
    /// With [`grill_rules`] its agent grills the user about the task before it builds. With
    /// [`junji_rules`] it plans the task with junji, and the user starts the build.
    pub fn launch_with(
        &self,
        deadline: Deadline,
        p: &Project,
        id: &str,
        skill: Skill,
    ) -> Result<Launch> {
        self.start(deadline, p, id, Some(skill))
    }

    fn start(
        &self,
        deadline: Deadline,
        p: &Project,
        id: &str,
        skill: Option<Skill>,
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
        check_repo(p)?;
        let (claude, agent_args) = self.agent_args(p, id)?;
        let session = uuid::Uuid::new_v4().to_string();

        let path = worktree_path(&p.repo, id);
        let base = branch_name(&self.user, &t.title);
        let branch = self.ensure_worktree(deadline, &p.repo, &path, id, &base)?;
        let mut rec = Launch {
            project: p.name.clone(),
            id: id.to_owned(),
            session_id: session.clone(),
            worktree: path.clone(),
            branch: branch.clone(),
            launched: Some(self.now()),
            ..Launch::default()
        };
        self.store.create_launch(&rec)?;

        let mut text = prompt(&t, &branch, &self.maestro);
        match skill {
            Some(Skill::Grilling) => text.push_str(&grill_rules(id, &self.maestro)),
            Some(Skill::Junji) => text.push_str(&junji_rules(id, &self.maestro)),
            None => {}
        }
        let mut args = vec![claude, "--session-id".into(), session];
        args.extend(agent_args);
        args.push(text);
        let cmd = rex::Command {
            args,
            env: self.agent_env(p),
            dir: path,
            keep_open: false,
        };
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

    /// Returns the absolute path of claude and the arguments every agent of task `id` gets after
    /// its session arguments: the hook settings, the model (`p`'s, else [`DEFAULT_MODEL`]), and
    /// the permission mode when `p` sets one.
    fn agent_args(&self, p: &Project, id: &str) -> Result<(String, Vec<String>)> {
        let claude = self.claude_path()?;
        let home = self.store.home.to_string_lossy();
        let settings = claude::settings(&self.maestro, &home, id)?;
        let model = if p.model.is_empty() {
            DEFAULT_MODEL
        } else {
            &p.model
        };
        let mut args = vec![
            "--settings".into(),
            settings,
            "--model".into(),
            model.to_owned(),
        ];
        if !p.permission_mode.is_empty() {
            args.extend(["--permission-mode".into(), p.permission_mode.clone()]);
        }
        Ok((claude, args))
    }

    /// Returns the environment of an agent of project `p`: the maestro home, and
    /// `CLAUDE_CONFIG_DIR` only when `p` sets it.
    fn agent_env(&self, p: &Project) -> Vec<String> {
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

    fn claude_path(&self) -> Result<String> {
        if !self.claude.is_empty() {
            return exec::absolute(&self.claude);
        }
        let found = exec::look_path("claude").map_err(|e| e.wrap("find claude"))?;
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
    /// none. gh runs in the task's worktree.
    pub fn pr(&self, deadline: Deadline, rec: &Launch) -> Result<Option<gh::Pr>> {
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

    fn gh_client(&self) -> Result<&gh::Client> {
        self.gh
            .as_ref()
            .ok_or_else(|| Error::other("gh is not set up"))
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
