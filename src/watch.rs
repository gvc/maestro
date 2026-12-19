//! What maestro last saw of the launched tasks and of the projects, and when it looks again. The TUI
//! and the web server each keep their own checks.

use std::time::Duration;

use jiff::Timestamp;

use crate::gh;
use crate::launch::Check;
use crate::store::{Agent, AgentState, Launch, Project, RexPane};

/// How often maestro checks the pull request of each launched task. A task whose agent turns ready
/// is checked at once.
pub(crate) const PR_INTERVAL: Duration = Duration::from_secs(30);

/// How often maestro checks that the agent of each launched task still runs. A task is also checked
/// on sight and when its launch record names a new pane.
pub(crate) const AGENT_INTERVAL: Duration = Duration::from_secs(5);

/// How often maestro checks which skills the agents of each project have. A check can run claude,
/// and a skill is seldom installed. A project is also checked on sight and when its repo or its
/// Claude config folder changes.
pub(crate) const SKILL_INTERVAL: Duration = Duration::from_secs(5 * 60);

// The time limits of the launcher's actions.
pub(crate) const LAUNCH_TIMEOUT: Duration = Duration::from_secs(120);
pub(crate) const FOCUS_TIMEOUT: Duration = Duration::from_secs(15);
pub(crate) const SLEEP_TIMEOUT: Duration = Duration::from_secs(15);
pub(crate) const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
pub(crate) const SKILL_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const PR_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const SHOW_TIMEOUT: Duration = Duration::from_secs(60);
pub(crate) const MERGE_TIMEOUT: Duration = Duration::from_secs(60);
pub(crate) const CLEANUP_TIMEOUT: Duration = Duration::from_secs(120);

/// Whether `since` is `interval` ago or more.
fn elapsed(now: Timestamp, since: Timestamp, interval: Duration) -> bool {
    now.duration_since(since).as_nanos() >= interval.as_nanos() as i128
}

/// The last PR check of a launched task.
#[derive(Clone, Debug)]
pub struct PrState {
    pub(crate) pr: Option<gh::Pr>,
    pub(crate) err: Option<String>,
    /// When the check started.
    pub(crate) at: Timestamp,
    /// The task's agent state when the check started.
    pub(crate) agent: Agent,
}

impl PrState {
    /// A check that starts now, without its result.
    pub(crate) fn start(agent: Option<&Agent>, now: Timestamp) -> PrState {
        PrState {
            pr: None,
            err: None,
            at: now,
            agent: agent.cloned().unwrap_or_default(),
        }
    }

    /// Whether a task with this `last` check needs a new one: it was never checked, or checked
    /// [`PR_INTERVAL`] ago or more, or its agent turned ready since.
    pub(crate) fn due(last: Option<&PrState>, agent: Option<&Agent>, now: Timestamp) -> bool {
        let Some(last) = last else {
            return true;
        };
        let turned_ready = agent.is_some_and(|a| a.state == AgentState::Ready && *a != last.agent);
        turned_ready || elapsed(now, last.at, PR_INTERVAL)
    }

    /// Whether the check found the PR merged.
    pub(crate) fn merged(&self) -> bool {
        let merged = |pr: &gh::Pr| pr.state == gh::STATE_MERGED;
        self.pr.as_ref().is_some_and(merged)
    }
}

/// The last check of the agent of a launched task.
#[derive(Clone, Debug)]
pub struct AgentCheck {
    pub(crate) check: Check,
    pub(crate) err: Option<String>,
    /// When the check started.
    pub(crate) at: Timestamp,
    /// The record's pane when the check started.
    pub(crate) pane: RexPane,
}

impl AgentCheck {
    /// A check of the agent of `rec` that starts now, without its result.
    pub(crate) fn start(rec: &Launch, now: Timestamp) -> AgentCheck {
        AgentCheck {
            check: Check::default(),
            err: None,
            at: now,
            pane: rec.rex.clone(),
        }
    }

    /// Whether a task with this `last` check needs a new one: it was never checked, or checked for
    /// another pane than the one of `rec`, or checked [`AGENT_INTERVAL`] ago or more.
    pub(crate) fn due(last: Option<&AgentCheck>, rec: &Launch, now: Timestamp) -> bool {
        last.is_none_or(|l| l.pane != rec.rex || elapsed(now, l.at, AGENT_INTERVAL))
    }

    /// The check, when it says that the agent of `rec` does not run.
    pub(crate) fn stopped(&self, rec: &Launch) -> Option<Check> {
        (self.err.is_none() && self.pane == rec.rex && !self.check.running).then_some(self.check)
    }
}

/// The last check of the skills of a project: those that the plugins need.
#[derive(Clone, Debug)]
pub struct SkillCheck {
    /// The skills, of those in `sought`, that the project's agents have. With `err`, they may have
    /// more.
    pub(crate) found: Vec<String>,
    /// The skills that the check looked for.
    pub(crate) sought: Vec<String>,
    /// Why the check failed.
    pub(crate) err: Option<String>,
    /// When the check started.
    pub(crate) at: Timestamp,
    /// The project's repo and Claude config folder when the check started.
    pub(crate) repo: String,
    pub(crate) claude_config_dir: String,
}

impl SkillCheck {
    /// Whether the check looked for `skill` where the agents of `p` look now.
    pub(crate) fn covers(&self, p: &Project, skill: &str) -> bool {
        self.looked_where(p) && self.sought.iter().any(|s| s == skill)
    }

    fn looked_where(&self, p: &Project) -> bool {
        self.repo == p.repo && self.claude_config_dir == p.claude_config_dir
    }

    /// Whether project `p` with this `last` check needs a new one for `skills`, those that the
    /// plugins need: it was never checked, or checked for another repo or Claude config folder or
    /// without one of `skills`, or checked [`SKILL_INTERVAL`] ago or more. The tasks of an archived
    /// project do not launch, so it is never due, and neither is any project when no plugin needs a
    /// skill.
    pub(crate) fn due(
        last: Option<&SkillCheck>,
        p: &Project,
        skills: &[String],
        now: Timestamp,
    ) -> bool {
        let fresh = |c: &SkillCheck| {
            c.looked_where(p)
                && skills.iter().all(|s| c.sought.contains(s))
                && !elapsed(now, c.at, SKILL_INTERVAL)
        };
        !p.archived && !skills.is_empty() && !last.is_some_and(fresh)
    }
}

/// How far the merge of a task's PR is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Merge {
    /// `gh` has not returned.
    Running,
    /// `gh` returned without an error at this time. Only a PR check that starts later tells whether
    /// the PR is merged: with a merge queue, it is still open.
    Returned(Timestamp),
}

impl Merge {
    /// Whether PR check `state` shows how the merge ended. A check that started before the merge
    /// returned may still say open.
    pub(crate) fn seen_by(self, state: &PrState) -> bool {
        matches!(self, Merge::Returned(at) if state.at >= at)
    }
}
