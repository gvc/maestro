//! What the user can do with a task, and why not. The TUI and the web server ask the same rules, so
//! that a key and a button refuse the same things with the same words.

use jiff::Timestamp;

use crate::gh;
use crate::launch::{Check, Skill};
use crate::store::{Agent, AgentState, Backend, Launch, Project, Status, Task};
use crate::watch::SkillCheck;

/// What maestro knows about a task when the user acts on it.
pub(crate) struct Facts<'a> {
    pub task: &'a Task,
    /// The task's project. `None` when it is not in `config.yml`.
    pub project: Option<&'a Project>,
    /// The launch record. `None` for a task that is not launched.
    pub launch: Option<&'a Launch>,
    pub busy: Option<Busy>,
    pub agent: Option<&'a Agent>,
    /// The last check of the agent, when it says that the agent of `launch` does not run.
    pub stopped: Option<Check>,
    /// The PR that the last check found. `None` before the first check, and `Some(None)` when the
    /// branch has no PR.
    pub pr: Option<Option<&'a gh::Pr>>,
    /// The cleanup of the done task runs.
    pub cleaning: bool,
}

/// What maestro is doing with a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Busy {
    Launching,
    Resuming,
    Merging,
}

impl Busy {
    pub fn word(self) -> &'static str {
        match self {
            Busy::Launching => "launching",
            Busy::Resuming => "resuming",
            Busy::Merging => "merging",
        }
    }
}

/// What enter does with a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Start {
    /// Show the tab of its agent.
    Focus,
    /// Give it a new agent in the same conversation.
    Resume,
    Launch,
}

/// What d does with a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Done {
    Mark,
    /// Run the cleanup of a done task again.
    CleanUp,
}

/// What D does with a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delete {
    Task,
    /// Delete the worktree that the cleanup of a done task kept, with its changes.
    Worktree,
}

type Rule<T> = Result<T, String>;

impl<'a> Facts<'a> {
    /// Whether the agent of the in-progress task sleeps: the user closed its tab, and nothing
    /// resumed it since.
    pub fn asleep(&self) -> bool {
        self.task.status == Status::InProgress && self.launch.is_some_and(|rec| rec.asleep)
    }

    /// Whether the cleanup of the done task stopped at a worktree with uncommitted changes.
    pub fn keeps_worktree(&self) -> bool {
        self.task.status == Status::Done
            && self.launch.is_some_and(|rec| !rec.cleanup.kept.is_empty())
    }

    /// Fails while the task launches or resumes.
    fn settled(&self) -> Rule<()> {
        match self.busy {
            Some(busy @ (Busy::Launching | Busy::Resuming)) => {
                Err(format!("{} is {}", self.task.id, busy.word()))
            }
            _ => Ok(()),
        }
    }

    /// What enter does. With `skill`, the task can only launch, with an agent that uses the skill
    /// before it builds. Whether the agents of the project have the skill is for [`has_skill`].
    pub fn start(&self, skill: Option<Skill>) -> Rule<Start> {
        let id = &self.task.id;
        self.settled()?;
        if self.task.status == Status::Done {
            return Err(format!("{id} is done"));
        }
        let Some(rec) = self.launch else {
            if !launchable(&self.task.status) {
                return Err(format!(
                    "{id} is {}: only todo and backlog tasks launch",
                    status_word(&self.task.status)
                ));
            }
            return self.configured("launch").map(|()| Start::Launch);
        };
        if let Some(skill) = skill {
            let does = match skill {
                Skill::Grilling => "grills",
                Skill::Junji => "plans",
            };
            return Err(format!(
                "{id} is launched: {} {does} only at launch; ask its agent in its tab",
                skill_key(skill)
            ));
        }
        match self.stopped {
            Some(check) if check.worktree_missing => {
                Err(format!("{id}: its worktree is missing: {}", rec.worktree))
            }
            None if !self.asleep() => Ok(Start::Focus),
            // A sleeping agent may not have been checked since it fell asleep.
            _ => self.configured("resume").map(|()| Start::Resume),
        }
    }

    /// Fails when the project of the task is not in `config.yml`, which `verb` needs.
    fn configured(&self, verb: &str) -> Rule<()> {
        match self.project {
            Some(_) => Ok(()),
            None => Err(format!(
                "project {} is not in config.yml: add it to {verb} its tasks",
                self.task.project
            )),
        }
    }

    /// Whether to ask before the agent goes to sleep: it may be in the middle of a turn, unless it
    /// is ready or stopped.
    pub fn sleep(&self) -> Rule<bool> {
        let id = &self.task.id;
        if self.task.status != Status::InProgress {
            let word = status_word(&self.task.status);
            return Err(format!("{id} is {word}: only in progress tasks sleep"));
        }
        self.settled()?;
        if self.asleep() {
            return Err(format!("{id} sleeps already"));
        }
        let Some(rec) = self.launch else {
            return Err(format!("{id} is not launched"));
        };
        if self.stopped.is_some_and(|c| c.worktree_missing) {
            return Err(format!("{id}: its worktree is missing: {}", rec.worktree));
        }
        let ready = self.agent.is_some_and(|a| a.state == AgentState::Ready);
        Ok(!ready && self.stopped.is_none())
    }

    /// The launch record of the task and its PR.
    pub fn pr(&self) -> Rule<(&'a Launch, &'a gh::Pr)> {
        let id = &self.task.id;
        if self.task.status == Status::Done {
            return Err(format!("{id} is done"));
        }
        let Some(rec) = self.launch else {
            return Err(format!("{id} is not launched"));
        };
        match self.pr {
            None => Err(format!("{id}: its PR is not checked yet")),
            Some(None) => Err(format!("{id} has no PR")),
            Some(Some(pr)) => Ok((rec, pr)),
        }
    }

    /// The launch record of the task and its PR, when the PR can be merged.
    pub fn merge(&self) -> Rule<(&'a Launch, &'a gh::Pr)> {
        let (rec, pr) = self.pr()?;
        let refuse = |why: &str| Err(format!("{}: PR #{} is {why}", rec.id, pr.number));
        if self.busy == Some(Busy::Merging) {
            return refuse("merging");
        }
        if pr.state != gh::STATE_OPEN {
            return refuse(&pr_word(pr));
        }
        if pr.is_draft {
            return refuse("a draft");
        }
        Ok((rec, pr))
    }

    /// What d does.
    pub fn done(&self) -> Rule<Done> {
        let id = &self.task.id;
        if self.task.status == Status::Done && self.launch.is_some() {
            if self.cleaning {
                return Err(format!("{id} is cleaning up"));
            }
            return Ok(Done::CleanUp);
        }
        if self.task.status != Status::InProgress {
            return Err(format!(
                "{id} is {}: only in progress tasks are marked done",
                status_word(&self.task.status)
            ));
        }
        self.settled().map(|()| Done::Mark)
    }

    /// What D does.
    pub fn delete(&self) -> Rule<Delete> {
        if self.task.status != Status::Done {
            return self.not_started("are deleted").map(|()| Delete::Task);
        }
        let id = &self.task.id;
        if self.cleaning {
            return Err(format!("{id} is cleaning up"));
        }
        if !self.keeps_worktree() {
            return Err(format!("{id} has no kept worktree to delete"));
        }
        Ok(Delete::Worktree)
    }

    /// Fails when the task cannot move to another project of `config`: it must be todo or backlog,
    /// and not launched, because the worktree, the branch and the agent of a launched task belong to
    /// its ID, which the move changes.
    pub fn change_project(&self, config: &[Project]) -> Rule<()> {
        self.not_started("change project")?;
        if config.iter().any(|p| takes(p, self.task)) {
            return Ok(());
        }
        let others = |p: &Project| p.name != self.task.project && !p.archived;
        Err(match &self.task.issue {
            _ if !config.iter().any(others) => "no other project in config.yml: N adds one".into(),
            Some(_) => "no other project keeps its tasks in GitHub issues".into(),
            None => "no other project keeps its tasks in files".into(),
        })
    }

    /// Fails when somebody works on the task already. `what` happens only to the other tasks.
    fn not_started(&self, what: &str) -> Rule<()> {
        let id = &self.task.id;
        if !launchable(&self.task.status) {
            let word = status_word(&self.task.status);
            return Err(format!(
                "{id} is {word}: only todo and backlog tasks {what}"
            ));
        }
        if self.busy == Some(Busy::Launching) {
            return Err(format!("{id} is launching"));
        }
        if self.launch.is_some() {
            return Err(format!("{id} is launched: only tasks not launched {what}"));
        }
        Ok(())
    }
}

/// Fails when `t` does not have the status `from`, which the move to `to` needs.
pub(crate) fn change_status(t: &Task, from: &Status, to: &Status) -> Rule<()> {
    if t.status == *from {
        return Ok(());
    }
    Err(format!(
        "{} is {}: only {} tasks move to {}",
        t.id,
        status_word(&t.status),
        status_word(from),
        status_word(to)
    ))
}

/// Whether task `t` can move to project `p`: an issue stays an issue, and a file stays a file.
pub(crate) fn takes(p: &Project, t: &Task) -> bool {
    let issues = p.backend == Backend::Github;
    p.name != t.project && !p.archived && issues == t.issue.is_some()
}

/// Whether done task `t` of `project` is inside the project's keep period. A project missing from
/// `config.yml` keeps its tasks for the default period.
pub(crate) fn kept(t: &Task, project: Option<&Project>, now: Timestamp) -> bool {
    let keep = match project {
        Some(p) => p.keep_done(),
        None => Project::default().keep_done(),
    };
    let done = t.done.as_ref();
    done.is_some_and(|done| now.duration_since(done.timestamp()) < keep)
}

pub(crate) fn launchable(s: &Status) -> bool {
    matches!(s, Status::Todo | Status::Backlog)
}

/// The key that launches a task with `skill`.
pub(crate) fn skill_key(skill: Skill) -> &'static str {
    match skill {
        Skill::Grilling => "g",
        Skill::Junji => "J",
    }
}

/// Whether the last check of project `p` found `skill`. The key that launches with it then works.
pub(crate) fn has_skill(check: Option<&SkillCheck>, p: &Project, skill: Skill) -> bool {
    let check = check.filter(|c| c.covers(p));
    check.is_some_and(|c| c.found.contains(&skill))
}

/// Why maestro does not know whether the agents of `p` have `skill`, which the last check did not
/// find. It is `None` when they do not have it.
pub(crate) fn skill_problem(
    check: Option<&SkillCheck>,
    p: &Project,
    skill: Skill,
) -> Option<String> {
    let name = skill.name();
    // Only a check that covers the project as it is now counts.
    let Some(check) = check.filter(|c| c.covers(p)) else {
        return Some(format!(
            "still looking for the {name} skill: try {} again",
            skill_key(skill)
        ));
    };
    let err = check.err.as_ref()?;
    Some(format!("look for the {name} skill: {err}"))
}

/// A status as text for the user.
pub(crate) fn status_word(s: &Status) -> &str {
    match s {
        Status::InProgress => "in progress",
        other => other.as_str(),
    }
}

/// The state of a pull request as text for the user.
pub(crate) fn pr_word(pr: &gh::Pr) -> String {
    match pr.state.as_str() {
        gh::STATE_OPEN if pr.is_draft => "draft".into(),
        other => other.to_lowercase(),
    }
}
