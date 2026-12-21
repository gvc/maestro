//! Recovery: what runs of a launched task, sleep for its agent, and a new agent for a stopped one.

use std::fs;
use std::io;
use std::path::Path;

use super::git::same_path;
use super::{Launcher, Start, agent_pane, rex_pane, tab_label};
use crate::agents;
use crate::error::{Error, ErrorKind, Result, quote};
use crate::exec::Deadline;
use crate::store::{AgentCli, Cleanup, Launch, PrPane, Project, Status};

/// What Rex and git show of the agent and the worktree of a launched task.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Check {
    /// The agent's pane is still in its Rex tab.
    pub running: bool,
    /// The worktree folder, or the folder of a temp task, is gone. It is checked only when the
    /// agent does not run.
    pub worktree_missing: bool,
    /// The number of files git status shows in the worktree: changed, staged or untracked. It is
    /// counted only when the agent does not run and the worktree is there. A temp task has no git,
    /// and none.
    pub changes: usize,
}

impl Launcher {
    /// Reports whether the agent of the launched task still runs: its pane is in its tab, in its
    /// session. When it does not, this also reports whether the worktree is there and how many
    /// files in it have changes that are not committed.
    pub fn check(&self, deadline: Deadline, rec: &Launch) -> Result<Check> {
        if rec.rex.pane.is_empty() {
            return Err(self.missing(rec, "pane"));
        }
        if self.pane_alive(deadline, &rec.rex, &rec.rex.pane)? {
            return Ok(Check {
                running: true,
                ..Check::default()
            });
        }
        if rec.is_temp() {
            return Ok(Check {
                worktree_missing: !exists(&rec.worktree)?,
                ..Check::default()
            });
        }
        self.worktree_changes(deadline, &rec.worktree)
    }

    /// Counts the files git status shows in the worktree at `path`, or reports that the folder is
    /// gone.
    fn worktree_changes(&self, deadline: Deadline, path: &str) -> Result<Check> {
        if !path.starts_with('/') {
            return Err(Error::other(format!(
                "worktree {} is not an absolute path",
                quote(path)
            )));
        }
        if !exists(path)? {
            return Ok(Check {
                worktree_missing: true,
                ..Check::default()
            });
        }
        // A folder inside the main checkout that is no longer a worktree would make git report
        // the main checkout.
        let top = self.git(deadline, path, &["rev-parse", "--show-toplevel"])?;
        if !same_path(String::from_utf8_lossy(&top).trim(), path) {
            return Err(Error::other(format!("{path} is not a git worktree")));
        }
        Ok(Check {
            changes: self.changed_files(deadline, path)?,
            ..Check::default()
        })
    }

    /// Returns the number of files git status shows in the worktree at `path`.
    pub(super) fn changed_files(&self, deadline: Deadline, path: &str) -> Result<usize> {
        let out = self.git(deadline, path, &["status", "--porcelain"])?;
        Ok(out.iter().filter(|&&b| b == b'\n').count())
    }

    /// Puts the agent of the launched task to sleep: closes its Rex tab, which ends the agent, and
    /// marks the record asleep. The worktree, the branch and the session of its CLI stay, so
    /// [`Launcher::resume`] wakes the agent in the same conversation. An agent that stopped already
    /// only gets the mark.
    ///
    /// Sleep closes the tab and writes the record while it holds the lock of the project's launch
    /// records, as resume does, so the mark never lands on an agent that runs.
    pub fn sleep(&self, deadline: Deadline, rec: &Launch) -> Result<()> {
        self.store.update_launch(&rec.project, &rec.id, |r| {
            if r.rex.tab.is_empty() {
                return Err(self.missing(r, "tab"));
            }
            if let Some(session) = self.last_session(r) {
                r.session_id = session;
            }
            if !agents::is_session_id(r.agent, &r.session_id) {
                return Err(self.no_session(r));
            }
            self.rex.close_tab(deadline, &agent_pane(&r.rex))?;
            r.asleep = true;
            Ok(())
        })
    }

    /// The session that the task's agent reported last. Claude Code's `/clear` starts a new one,
    /// which the record does not know, and a Codex agent names its session itself. A session that
    /// only started has no conversation to resume, so it does not count.
    fn last_session(&self, rec: &Launch) -> Option<String> {
        let (states, _) = self.store.agents();
        states
            .into_iter()
            .find(|a| a.project == rec.project && a.id == rec.id)
            .filter(|a| {
                !agents::starts_session(rec.agent, &a.event)
                    && agents::is_session_id(rec.agent, &a.session_id)
            })
            .map(|a| a.session_id)
    }

    /// Returns the error for a launch record whose session ID cannot be resumed. A Codex agent has
    /// none until its hooks report one, and they run only once the user trusts them.
    fn no_session(&self, rec: &Launch) -> Error {
        if rec.agent == AgentCli::Codex && rec.session_id.is_empty() {
            return Error::other(format!(
                "{}: Codex has reported no session to resume yet: trust maestro's hooks with \
                 /hooks in the agent's tab, and send it a prompt",
                rec.id
            ));
        }
        Error::other(format!(
            "{}: the launch record has no {} session ID: {}",
            rec.id,
            rec.agent.title(),
            self.store.launch_path(&rec.project, &rec.id).display()
        ))
    }

    /// Gives the task `id` of project `p` a new agent after its agent stopped: a Rex tab, in the
    /// session labelled with the project name, that resumes the recorded session with the CLI of
    /// the record, in the task's worktree, with the hooks and the environment of a launch. Without a
    /// recorded session, it resumes the one that the agent reported last. The record then holds the
    /// new pane, and no PR pane, cleanup progress or sleep.
    ///
    /// Resume refuses while the agent's pane is still in its tab, with
    /// [`ErrorKind::AgentRunning`]. It checks that, opens the tab and writes the record while it
    /// holds the lock of the project's launch records, so two resumes never both open a tab. A
    /// todo or backlog task becomes in progress, as after a launch. Done tasks do not resume.
    pub fn resume(&self, deadline: Deadline, p: &Project, id: &str) -> Result<Launch> {
        let t = self.store.get(id)?;
        if t.project != p.name {
            return Err(Error::other(format!(
                "{id} is in project {}, not {}",
                t.project, p.name
            )));
        }
        if t.status == Status::Done {
            return Err(Error::other(format!(
                "{id} is done: done tasks do not resume"
            )));
        }
        let mut rec = Launch::default();
        self.store.update_launch(&p.name, id, |r| {
            if r.rex.pane.is_empty() {
                return Err(self.missing(r, "pane"));
            }
            if !agents::is_session_id(r.agent, &r.session_id) {
                match self.last_session(r) {
                    Some(session) => r.session_id = session,
                    None => return Err(self.no_session(r)),
                }
            }
            let bin = self.bin(r.agent)?;
            if self.pane_alive(deadline, &r.rex, &r.rex.pane)? {
                return Err(Error::new(
                    ErrorKind::AgentRunning,
                    format!("{id}: its agent is still running"),
                ));
            }
            let place = r.place();
            match fs::metadata(&r.worktree) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    return Err(Error::other(format!(
                        "{id}: its {place} is missing: {}",
                        r.worktree
                    )));
                }
                Err(e) => return Err(Error::path("stat", Path::new(&r.worktree), &e)),
                Ok(info) if !info.is_dir() => {
                    return Err(Error::other(format!(
                        "{id}: its {place} is not a folder: {}",
                        r.worktree
                    )));
                }
                Ok(_) => {}
            }

            let start = Start::Resume {
                session: &r.session_id,
            };
            let cmd = self.agent_command(p, r.agent, bin, id, &r.worktree, start)?;
            let label = tab_label(id, &t.title);
            let pane = self.rex.open(deadline, &p.name, &label, &cmd)?;
            r.rex = rex_pane(pane);
            r.pr = PrPane::default();
            r.cleanup = Cleanup::default();
            r.asleep = false;
            rec = r.clone();
            Ok(())
        })?;
        if t.status == Status::Todo || t.status == Status::Backlog {
            self.store.set_status(id, Status::InProgress)?;
        }
        Ok(rec)
    }
}

/// Reports whether there is a file or a folder at `path`. A link counts, even when it leads nowhere.
fn exists(path: &str) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(Error::path("lstat", Path::new(path), &e)),
    }
}
