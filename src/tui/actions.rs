//! What the TUI does with a launched task: launch, focus and resume its agent, put it to sleep,
//! check that it runs, check, show and merge its pull request, mark it done and clean it up. Also
//! the spinner of a task that starts.

use std::time::Duration;

use jiff::Timestamp;

use super::model::{Model, TaskKey, key_of, launchable};
use super::theme::{AGENT_STOPPED, Look, Role, agent_look, asleep_look, pr_look, status_look};
use super::{Cmd, Msg, Wrote};
use crate::exec::Deadline;
use crate::gh;
use crate::launch::{Check, Skill};
use crate::store::{Agent, AgentState, IssueRef, Launch, Project, RexPane, Status, Task};

/// How often the TUI checks the pull request of each launched task. A task whose agent turns ready
/// is checked at once.
pub(crate) const PR_INTERVAL: Duration = Duration::from_secs(30);

/// How often the TUI checks that the agent of each launched task still runs. A task is also checked
/// on sight and when its launch record names a new pane.
pub(crate) const AGENT_INTERVAL: Duration = Duration::from_secs(5);

/// How often the TUI checks which skills the agents of each project have. A check can run claude,
/// and a skill is seldom installed. A project is also checked on sight and when its repo or its
/// Claude config folder changes.
pub(crate) const SKILL_INTERVAL: Duration = Duration::from_secs(5 * 60);

// The time limits of the launcher's actions.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(120);
const FOCUS_TIMEOUT: Duration = Duration::from_secs(15);
const SLEEP_TIMEOUT: Duration = Duration::from_secs(15);
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
const SKILL_TIMEOUT: Duration = Duration::from_secs(30);
const PR_TIMEOUT: Duration = Duration::from_secs(30);
const SHOW_TIMEOUT: Duration = Duration::from_secs(60);
const MERGE_TIMEOUT: Duration = Duration::from_secs(60);
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(120);

// The spinner. From the press of enter, g or J until the launcher returns, a task that launches or
// resumes shows a spinning glyph and "launching" or "resuming" in its row and its details, where
// its agent state shows later. A task whose PR merges shows "merging" there, from the answer y until
// a PR check sees the outcome. Tasks that spin at the same time spin in step.
const SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// The time between two spinner frames: 12 frames a second.
const SPIN_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 12);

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

/// How far the merge of a task's PR is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Merge {
    /// `gh` has not returned.
    Running,
    /// `gh` returned without an error at this time. Only a PR check that starts later tells whether
    /// the PR is merged: with a merge queue, it is still open.
    Returned(Timestamp),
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

/// The last check of the skills of a project.
#[derive(Clone, Debug)]
pub struct SkillCheck {
    /// The skills that the project's agents have. With `err`, they may have more.
    pub(crate) found: Vec<Skill>,
    /// Why the check failed.
    pub(crate) err: Option<String>,
    /// When the check started.
    pub(crate) at: Timestamp,
    /// The project's repo and Claude config folder when the check started.
    pub(crate) repo: String,
    pub(crate) claude_config_dir: String,
}

impl SkillCheck {
    /// Whether the check looked where the agents of `p` look now.
    fn covers(&self, p: &Project) -> bool {
        self.repo == p.repo && self.claude_config_dir == p.claude_config_dir
    }
}

/// An open yes/no question about one task. y answers yes; any other key cancels.
#[derive(Clone, Debug)]
pub(crate) enum Question {
    /// Delete the task? `issue` is set when it is one.
    Delete {
        key: TaskKey,
        issue: Option<IssueRef>,
    },
    /// Merge the task's PR?
    Merge {
        key: TaskKey,
        rec: Box<Launch>,
        pr: gh::Pr,
    },
    /// Mark the task done? A launched task's tab then closes.
    Done { key: TaskKey, launched: bool },
    /// Delete the done task's kept worktree with the uncommitted changes in it?
    Discard { key: TaskKey },
    /// Put the agent to sleep although it may be in the middle of a turn?
    Sleep { key: TaskKey },
}

/// Whether `since` is `interval` ago or more.
fn due(now: Timestamp, since: Timestamp, interval: Duration) -> bool {
    now.duration_since(since).as_nanos() >= interval.as_nanos() as i128
}

/// The key that launches a task with `skill`.
fn skill_key(skill: Skill) -> &'static str {
    match skill {
        Skill::Grilling => "g",
        Skill::Junji => "J",
    }
}

fn wrote(wrote: Wrote) -> Msg {
    Msg::Wrote(Box::new(wrote))
}

impl Model {
    /// Focuses the agent tab of the selected task when it has a launch record, resumes its agent
    /// when the agent stopped or sleeps, and launches a task that has no record. With `skill`, it
    /// only launches, with an agent that uses the skill before it builds.
    pub(crate) fn start_selected(&mut self, skill: Option<Skill>) -> Vec<Cmd> {
        let Some(t) = self.selected_task().cloned() else {
            return Vec::new();
        };
        let k = key_of(&t);
        let refusal = if self.launching.contains(&k) {
            Some(format!("{} is launching", t.id))
        } else if self.resuming.contains(&k) {
            Some(format!("{} is resuming", t.id))
        } else if t.status == Status::Done {
            Some(format!("{} is done", t.id))
        } else {
            None
        };
        if refusal.is_some() {
            self.action_err = refusal;
            return Vec::new();
        }
        let Some(launcher) = self.launcher.clone() else {
            self.action_err = Some("launching is not set up".into());
            return Vec::new();
        };
        if let Some(rec) = self.launches.get(&k).cloned() {
            if let Some(skill) = skill {
                let does = match skill {
                    Skill::Grilling => "grills",
                    Skill::Junji => "plans",
                };
                self.action_err = Some(format!(
                    "{} is launched: {} {does} only at launch; ask its agent in its tab",
                    t.id,
                    skill_key(skill)
                ));
                return Vec::new();
            }
            if let Some(check) = self.stopped(&k) {
                if check.worktree_missing {
                    self.action_err = Some(format!(
                        "{}: its worktree is missing: {}",
                        t.id, rec.worktree
                    ));
                    return Vec::new();
                }
                return self.resume(&t);
            }
            if self.asleep(&k) {
                return self.resume(&t); // not checked since it fell asleep
            }
            return vec![Cmd::run(move || {
                let focused = launcher.focus(Deadline::after(FOCUS_TIMEOUT), &rec);
                wrote(Wrote {
                    err: focused.err().map(|e| format!("focus {}: {e}", rec.id)),
                    ..Wrote::default()
                })
            })];
        }
        if !launchable(&t.status) {
            self.action_err = Some(format!(
                "{} is {}: only todo and backlog tasks launch",
                t.id,
                status_look(&t.status).word
            ));
            return Vec::new();
        }
        let Some(project) = self.project(&t.project).cloned() else {
            self.action_err = Some(format!(
                "project {} is not in config.yml: add it to launch its tasks",
                t.project
            ));
            return Vec::new();
        };
        if let Some(skill) = skill.filter(|s| !self.has_skill(&project, *s)) {
            self.action_err = self
                .skill_problem(&project, skill)
                .map(|problem| format!("{}: {problem}", t.id));
            return Vec::new();
        }
        self.launching.push(k.clone());
        self.show_launch(&k);
        vec![Cmd::run(move || {
            let deadline = Deadline::after(LAUNCH_TIMEOUT);
            let verb = match skill {
                Some(Skill::Grilling) => "grill",
                Some(Skill::Junji) => "junji",
                None => "launch",
            };
            let launched = match skill {
                Some(skill) => launcher.launch_with(deadline, &project, &k.id, skill),
                None => launcher.launch(deadline, &project, &k.id),
            };
            wrote(Wrote {
                err: launched.err().map(|e| format!("{verb} {}: {e}", k.id)),
                launch: Some(k),
                ..Wrote::default()
            })
        })]
    }

    /// Puts the agent of the selected task to sleep: at once when it is ready or stopped, else
    /// after a question, because it may be in the middle of a turn.
    pub(crate) fn sleep_selected(&mut self) -> Vec<Cmd> {
        let Some(t) = self.selected_task().cloned() else {
            return Vec::new();
        };
        let k = key_of(&t);
        let stopped = self.stopped(&k);
        let refusal = if t.status != Status::InProgress {
            let word = status_look(&t.status).word;
            Some(format!("{} is {word}: only in progress tasks sleep", t.id))
        } else if self.launching.contains(&k) {
            Some(format!("{} is launching", t.id))
        } else if self.resuming.contains(&k) {
            Some(format!("{} is resuming", t.id))
        } else if self.asleep(&k) {
            Some(format!("{} sleeps already", t.id))
        } else if let Some(rec) = self.launches.get(&k) {
            stopped
                .filter(|c| c.worktree_missing)
                .map(|_| format!("{}: its worktree is missing: {}", t.id, rec.worktree))
        } else {
            Some(format!("{} is not launched", t.id))
        };
        if refusal.is_some() {
            self.action_err = refusal;
            return Vec::new();
        }
        let ready = |a: &Agent| a.state == AgentState::Ready;
        if stopped.is_some() || self.agents.get(&k).is_some_and(ready) {
            return self.sleep(&k);
        }
        self.confirm = Some(Question::Sleep { key: k });
        Vec::new()
    }

    /// Puts the agent of task `k` to sleep in a command.
    fn sleep(&self, k: &TaskKey) -> Vec<Cmd> {
        let (Some(launcher), Some(rec)) = (self.launcher.clone(), self.launches.get(k).cloned())
        else {
            return Vec::new();
        };
        let k = k.clone();
        vec![Cmd::run(move || {
            let slept = launcher.sleep(Deadline::after(SLEEP_TIMEOUT), &rec);
            wrote(Wrote {
                err: slept.err().map(|e| format!("sleep {}: {e}", k.id)),
                slept: Some(k),
                ..Wrote::default()
            })
        })]
    }

    /// Whether the agent of in-progress task `k` sleeps: the user closed its tab with s, and
    /// nothing resumed it since.
    pub(crate) fn asleep(&self, k: &TaskKey) -> bool {
        self.launches.get(k).is_some_and(|rec| rec.asleep)
            && self.task(k).is_some_and(|t| t.status == Status::InProgress)
    }

    /// Gives the stopped task `t` a new agent in a command.
    fn resume(&mut self, t: &Task) -> Vec<Cmd> {
        let Some(project) = self.project(&t.project).cloned() else {
            self.action_err = Some(format!(
                "project {} is not in config.yml: add it to resume its tasks",
                t.project
            ));
            return Vec::new();
        };
        let Some(launcher) = self.launcher.clone() else {
            return Vec::new();
        };
        let k = key_of(t);
        self.resuming.push(k.clone());
        self.show_launch(&k);
        vec![Cmd::run(move || {
            let resumed = launcher.resume(Deadline::after(LAUNCH_TIMEOUT), &project, &k.id);
            wrote(Wrote {
                err: resumed.err().map(|e| format!("resume {}: {e}", k.id)),
                resume: Some(k),
                ..Wrote::default()
            })
        })]
    }

    /// Starts a PR check for each launched task that is due: never checked, checked
    /// [`PR_INTERVAL`] ago or more, whose agent turned ready since its last check, or whose merge
    /// returned. A task whose check or merge is running is skipped, and so is a done task.
    pub(crate) fn check_prs(&mut self) -> Vec<Cmd> {
        let Some(launcher) = self.launcher.clone() else {
            return Vec::new();
        };
        let now = (self.now)().timestamp();
        let mut checks = Vec::new();
        for (k, rec) in &self.launches {
            let done = self.task(k).is_some_and(|t| t.status == Status::Done);
            let merge = self.merging.get(k);
            if done || self.pr_checking.contains(k) || merge == Some(&Merge::Running) {
                continue;
            }
            let last = self.prs.get(k);
            let agent = self.agents.get(k);
            let turned_ready = agent.is_some_and(|a| {
                a.state == AgentState::Ready && last.is_none_or(|l| *a != l.agent)
            });
            let merged = merge.is_some();
            if last.is_none_or(|l| due(now, l.at, PR_INTERVAL)) || turned_ready || merged {
                let state = PrState {
                    pr: None,
                    err: None,
                    at: now,
                    agent: agent.cloned().unwrap_or_default(),
                };
                checks.push((k.clone(), rec.clone(), state));
            }
        }
        if checks.is_empty() {
            return Vec::new();
        }
        self.pr_checking
            .extend(checks.iter().map(|(k, ..)| k.clone()));
        vec![Cmd::run(move || {
            let results = checks
                .into_iter()
                .map(|(k, rec, mut state)| {
                    match launcher.pr(Deadline::after(PR_TIMEOUT), &rec) {
                        Ok(pr) => state.pr = pr,
                        Err(e) => state.err = Some(e.to_string()),
                    }
                    (k, state)
                })
                .collect();
            Msg::Prs(results)
        })]
    }

    /// Starts a check of the agent of each launched task that is due: never checked, checked for
    /// another pane than its record's, or checked [`AGENT_INTERVAL`] ago or more. Done tasks, and
    /// tasks whose launch, resume or check is running, are skipped.
    pub(crate) fn check_agents(&mut self) -> Vec<Cmd> {
        let Some(launcher) = self.launcher.clone() else {
            return Vec::new();
        };
        let now = (self.now)().timestamp();
        let mut checks = Vec::new();
        for (k, rec) in &self.launches {
            let Some(t) = self.task(k) else { continue };
            if t.status == Status::Done
                || self.launching.contains(k)
                || self.resuming.contains(k)
                || self.agent_checking.contains(k)
            {
                continue;
            }
            let last = self.checks.get(k);
            if last.is_none_or(|l| l.pane != rec.rex || due(now, l.at, AGENT_INTERVAL)) {
                let state = AgentCheck {
                    check: Check::default(),
                    err: None,
                    at: now,
                    pane: rec.rex.clone(),
                };
                checks.push((k.clone(), rec.clone(), state));
            }
        }
        if checks.is_empty() {
            return Vec::new();
        }
        self.agent_checking
            .extend(checks.iter().map(|(k, ..)| k.clone()));
        vec![Cmd::run(move || {
            let results = checks
                .into_iter()
                .map(|(k, rec, mut state)| {
                    match launcher.check(Deadline::after(CHECK_TIMEOUT), &rec) {
                        Ok(check) => state.check = check,
                        Err(e) => state.err = Some(e.to_string()),
                    }
                    (k, state)
                })
                .collect();
            Msg::Checks(results)
        })]
    }

    /// Starts a check of the skills of each project that is due: never checked, checked for another
    /// repo or Claude config folder, or checked [`SKILL_INTERVAL`] ago or more. Archived projects,
    /// whose tasks do not launch, and projects whose check is running are skipped. Each project has
    /// its own command, so a slow check holds up no other.
    pub(crate) fn check_skills(&mut self) -> Vec<Cmd> {
        let Some(launcher) = self.launcher.clone() else {
            return Vec::new();
        };
        let now = (self.now)().timestamp();
        let mut cmds = Vec::new();
        for p in &self.config {
            let fresh = |c: &SkillCheck| c.covers(p) && !due(now, c.at, SKILL_INTERVAL);
            if p.archived
                || self.skill_checking.contains(&p.name)
                || self.skills.get(&p.name).is_some_and(fresh)
            {
                continue;
            }
            self.skill_checking.push(p.name.clone());
            let (launcher, p) = (launcher.clone(), p.clone());
            cmds.push(Cmd::run(move || {
                let (found, err) = launcher.skills(Deadline::after(SKILL_TIMEOUT), &p);
                let check = SkillCheck {
                    found,
                    err: err.map(|e| e.to_string()),
                    at: now,
                    repo: p.repo,
                    claude_config_dir: p.claude_config_dir,
                };
                Msg::Skills(p.name, Box::new(check))
            }));
        }
        cmds
    }

    /// Whether the last check of `p` found `skill`. The key that launches with it then works.
    pub(crate) fn has_skill(&self, p: &Project, skill: Skill) -> bool {
        self.skill_check(p)
            .is_some_and(|c| c.found.contains(&skill))
    }

    /// Why maestro does not know whether the agents of `p` have `skill`, which the last check did
    /// not find. It is `None` when they do not have it: its key then does nothing.
    fn skill_problem(&self, p: &Project, skill: Skill) -> Option<String> {
        let name = skill.name();
        let Some(check) = self.skill_check(p) else {
            return Some(format!(
                "still looking for the {name} skill: try {} again",
                skill_key(skill)
            ));
        };
        let err = check.err.as_ref()?;
        Some(format!("look for the {name} skill: {err}"))
    }

    /// The last check of `p`, or `None` before the first one that covers it.
    fn skill_check(&self, p: &Project) -> Option<&SkillCheck> {
        self.skills.get(&p.name).filter(|c| c.covers(p))
    }

    /// Takes the results of a round of agent checks.
    pub(crate) fn checked(&mut self, results: Vec<(TaskKey, AgentCheck)>) -> Vec<Cmd> {
        let keys: Vec<TaskKey> = results.iter().map(|(k, _)| k.clone()).collect();
        for (k, check) in results {
            self.agent_checking.retain(|x| *x != k);
            self.checks.insert(k, check);
        }
        // The PR check may have come first: its pane opens now.
        keys.iter().flat_map(|k| self.auto_open_pr(k)).collect()
    }

    /// Takes the results of a round of PR checks.
    pub(crate) fn pr_checked(&mut self, results: Vec<(TaskKey, PrState)>) -> Vec<Cmd> {
        let keys: Vec<TaskKey> = results.iter().map(|(k, _)| k.clone()).collect();
        for (k, state) in results {
            self.pr_checking.retain(|x| *x != k);
            // A check that started before the merge returned may still say open.
            if matches!(self.merging.get(&k), Some(Merge::Returned(at)) if state.at >= *at) {
                self.merging.remove(&k);
            }
            self.prs.insert(k, state);
        }
        let mut cmds = Vec::new();
        for k in &keys {
            let merged = self
                .prs
                .get(k)
                .and_then(|s| s.pr.as_ref())
                .is_some_and(|pr| pr.state == gh::STATE_MERGED);
            match self.task(k) {
                Some(t) if t.status != Status::Done => {}
                _ => continue,
            }
            if merged {
                cmds.extend(self.mark_done(k));
            } else {
                cmds.extend(self.auto_open_pr(k));
            }
        }
        cmds
    }

    /// The last check of task `k` when it says that the agent of the task's current launch record
    /// does not run.
    pub(crate) fn stopped(&self, k: &TaskKey) -> Option<Check> {
        let c = self.checks.get(k)?;
        let rec = self.launches.get(k)?;
        (c.err.is_none() && c.pane == rec.rex && !c.check.running).then_some(c.check)
    }

    /// Whether the last check of task `k` says that the agent of the task's current launch record
    /// runs. A check that started before the agent fell asleep does not count.
    fn running(&self, k: &TaskKey) -> bool {
        let (Some(c), Some(rec)) = (self.checks.get(k), self.launches.get(k)) else {
            return false;
        };
        c.err.is_none() && c.pane == rec.rex && c.check.running && !rec.asleep
    }

    /// Opens the PR pane of task `k` once per PR: when its agent runs and is ready, its PR is
    /// open, and neither the record nor this session opened a pane for that PR. Done tasks get
    /// none.
    fn auto_open_pr(&mut self, k: &TaskKey) -> Vec<Cmd> {
        let pr = self.prs.get(k).and_then(|s| s.pr.clone());
        let (Some(pr), Some(rec)) = (pr, self.launches.get(k).cloned()) else {
            return Vec::new();
        };
        let ready = self
            .agents
            .get(k)
            .is_some_and(|a| a.state == AgentState::Ready);
        if pr.state != gh::STATE_OPEN || !ready {
            return Vec::new();
        }
        if self.task(k).is_none_or(|t| t.status == Status::Done) || !self.running(k) {
            return Vec::new();
        }
        if rec.pr.number == pr.number || self.pr_opened.get(k) == Some(&pr.number) {
            return Vec::new();
        }
        self.pr_opened.insert(k.clone(), pr.number);
        self.open_pr(rec, pr)
    }

    fn open_pr(&self, rec: Launch, pr: gh::Pr) -> Vec<Cmd> {
        let Some(launcher) = self.launcher.clone() else {
            return Vec::new();
        };
        vec![Cmd::run(move || {
            let opened = launcher.open_pr(Deadline::after(FOCUS_TIMEOUT), &rec, &pr);
            wrote(Wrote {
                err: opened.err().map(|e| format!("PR pane {}: {e}", rec.id)),
                ..Wrote::default()
            })
        })]
    }

    /// The selected task's launch record and PR; else sets the action error.
    fn selected_pr(&mut self) -> Option<(TaskKey, Launch, gh::Pr)> {
        let t = self.selected_task()?;
        let k = key_of(t);
        let rec = self.launches.get(&k);
        let state = self.prs.get(&k);
        let refusal = if t.status == Status::Done {
            format!("{} is done", t.id)
        } else if rec.is_none() {
            format!("{} is not launched", t.id)
        } else if state.is_none() {
            format!("{}: its PR is not checked yet", t.id)
        } else if let (Some(rec), Some(pr)) = (rec, state.and_then(|s| s.pr.as_ref())) {
            return Some((k, rec.clone(), pr.clone()));
        } else {
            format!("{} has no PR", t.id)
        };
        self.action_err = Some(refusal);
        None
    }

    /// Shows the PR of the selected task beside the list.
    pub(crate) fn show_pr_selected(&mut self) -> Vec<Cmd> {
        if self.launcher.is_none() {
            return Vec::new();
        }
        let Some((k, rec, pr)) = self.selected_pr() else {
            return Vec::new();
        };
        let Some(launcher) = self.launcher.clone().filter(|_| !self.showing.contains(&k)) else {
            return Vec::new();
        };
        self.showing.push(k.clone());
        vec![Cmd::run(move || {
            let shown = launcher.show_pr(Deadline::after(SHOW_TIMEOUT), &rec, &pr);
            wrote(Wrote {
                err: shown.err().map(|e| format!("PR pane {}: {e}", rec.id)),
                shown: Some(k),
                ..Wrote::default()
            })
        })]
    }

    /// Opens the merge question for the selected task's open PR.
    pub(crate) fn ask_merge(&mut self) {
        if self.launcher.is_none() {
            return;
        }
        let Some((key, rec, pr)) = self.selected_pr() else {
            return;
        };
        if self.merging.contains_key(&key) {
            self.action_err = Some(format!("{}: PR #{} is merging", rec.id, pr.number));
        } else if pr.state != gh::STATE_OPEN {
            let word = pr_look(&pr).word;
            self.action_err = Some(format!("{}: PR #{} is {word}", rec.id, pr.number));
        } else if pr.is_draft {
            self.action_err = Some(format!("{}: PR #{} is a draft", rec.id, pr.number));
        } else {
            self.confirm = Some(Question::Merge {
                key,
                rec: Box::new(rec),
                pr,
            });
        }
    }

    /// Runs the action of a question answered yes.
    pub(crate) fn answer(&mut self, question: Question) -> Vec<Cmd> {
        match question {
            Question::Merge { key, rec, pr } => self.merge(key, *rec, pr),
            Question::Done { key, .. } => self.mark_done(&key),
            Question::Discard { key } => match self.task(&key).cloned() {
                Some(t) => self.clean_up(&t, true),
                None => Vec::new(),
            },
            Question::Delete { key, .. } => self.delete(key),
            Question::Sleep { key } => self.sleep(&key),
        }
    }

    fn merge(&mut self, key: TaskKey, rec: Launch, pr: gh::Pr) -> Vec<Cmd> {
        let Some(launcher) = self.launcher.clone() else {
            return Vec::new();
        };
        self.merging.insert(key.clone(), Merge::Running);
        let mut cmds = vec![Cmd::run(move || {
            let merged = launcher.merge(Deadline::after(MERGE_TIMEOUT), &rec, &pr);
            wrote(Wrote {
                err: merged.err().map(|e| format!("merge {}: {e}", rec.id)),
                merged: Some(key),
                ..Wrote::default()
            })
        })];
        cmds.extend(self.spin());
        cmds
    }

    /// Asks to mark the selected in-progress task done. On a done task that still has a launch
    /// record, it runs the cleanup again.
    pub(crate) fn done_selected(&mut self) -> Vec<Cmd> {
        let Some(t) = self.selected_task().cloned() else {
            return Vec::new();
        };
        let k = key_of(&t);
        let launched = self.launches.contains_key(&k);
        if t.status == Status::Done && launched {
            if self.cleaning.contains(&k) {
                self.action_err = Some(format!("{} is cleaning up", t.id));
                return Vec::new();
            }
            return self.clean_up(&t, false);
        }
        if t.status != Status::InProgress {
            self.action_err = Some(format!(
                "{} is {}: only in progress tasks are marked done",
                t.id,
                status_look(&t.status).word
            ));
        } else if self.launching.contains(&k) {
            self.action_err = Some(format!("{} is launching", t.id));
        } else if self.resuming.contains(&k) {
            self.action_err = Some(format!("{} is resuming", t.id));
        } else {
            self.confirm = Some(Question::Done { key: k, launched });
        }
        Vec::new()
    }

    /// Asks to delete the selected todo or backlog task, or the worktree that the cleanup of the
    /// selected done task kept, with the uncommitted changes in it.
    pub(crate) fn delete_selected(&mut self) {
        let Some(t) = self.selected_task() else {
            return;
        };
        let k = key_of(t);
        if t.status != Status::Done {
            match self.delete_refusal(t) {
                Some(refusal) => self.action_err = Some(refusal),
                None => {
                    let issue = t.issue.clone();
                    self.confirm = Some(Question::Delete { key: k, issue });
                }
            }
        } else if self.cleaning.contains(&k) {
            self.action_err = Some(format!("{} is cleaning up", k.id));
        } else if !self.keeps_worktree(t) {
            self.action_err = Some(format!("{} has no kept worktree to delete", k.id));
        } else {
            self.confirm = Some(Question::Discard { key: k });
        }
    }

    /// Deletes task `k` in a command. The read after the write takes it off the list.
    fn delete(&self, k: TaskKey) -> Vec<Cmd> {
        let store = self.store.clone();
        vec![Cmd::run(move || {
            let deleted = store.delete_task(&k.project, &k.id);
            wrote(Wrote {
                err: deleted.err().map(|e| format!("delete {}: {e}", k.id)),
                ..Wrote::default()
            })
        })]
    }

    /// Whether the cleanup of done task `t` stopped at a worktree with uncommitted changes.
    pub(crate) fn keeps_worktree(&self, t: &Task) -> bool {
        let rec = self.launches.get(&key_of(t));
        t.status == Status::Done && rec.is_some_and(|rec| !rec.cleanup.kept.is_empty())
    }

    /// Sets task `k` done. The read after the write starts its cleanup.
    fn mark_done(&self, k: &TaskKey) -> Vec<Cmd> {
        let store = self.store.clone();
        let id = k.id.clone();
        vec![Cmd::run(move || {
            let set = store.set_status(&id, Status::Done);
            wrote(Wrote {
                err: set.err().map(|e| format!("done {id}: {e}")),
                ..Wrote::default()
            })
        })]
    }

    /// Cleans up each done task that has a launch record and that this session has not cleaned up
    /// yet. A cleanup that failed, or that kept a worktree, waits for d or D.
    pub(crate) fn start_cleanups(&mut self) -> Vec<Cmd> {
        if self.launcher.is_none() {
            return Vec::new();
        }
        let due: Vec<Task> = self
            .tasks
            .iter()
            .filter(|t| {
                let k = key_of(t);
                t.status == Status::Done
                    && self.launches.contains_key(&k)
                    && !self.cleanups.contains_key(&k)
                    && !self.cleaning.contains(&k)
            })
            .cloned()
            .collect();
        due.iter().flat_map(|t| self.clean_up(t, false)).collect()
    }

    /// Runs the cleanup of done task `t` in a command. With `discard`, the cleanup removes the
    /// worktree with its uncommitted changes.
    fn clean_up(&mut self, t: &Task, discard: bool) -> Vec<Cmd> {
        let k = key_of(t);
        let Some(launcher) = self.launcher.clone() else {
            self.action_err = Some("cleaning up is not set up".into());
            return Vec::new();
        };
        let Some(project) = self.project(&t.project).cloned() else {
            let err = format!(
                "project {} is not in config.yml: add it to clean up its tasks",
                t.project
            );
            self.cleanups.insert(k, Some(err));
            return Vec::new();
        };
        self.cleaning.push(k.clone());
        vec![Cmd::run(move || {
            let deadline = Deadline::after(CLEANUP_TIMEOUT);
            let cleaned = if discard {
                launcher.discard(deadline, &project, &k.id)
            } else {
                launcher.cleanup(deadline, &project, &k.id)
            };
            wrote(Wrote {
                cleaned: Some(k),
                clean_err: cleaned.err().map(|e| e.to_string()),
                ..Wrote::default()
            })
        })]
    }

    /// The word of task `k` while it launches or resumes, or its PR merges.
    fn busy(&self, k: &TaskKey) -> Option<&'static str> {
        if self.launching.contains(k) {
            Some("launching")
        } else if self.resuming.contains(k) {
            Some("resuming")
        } else if self.merging.contains_key(k) {
            Some("merging")
        } else {
            None
        }
    }

    fn spinning(&self) -> bool {
        !self.launching.is_empty() || !self.resuming.is_empty() || !self.merging.is_empty()
    }

    /// Starts the spinner timer when a task launches, resumes or merges and no timer runs yet.
    pub(crate) fn spin(&mut self) -> Vec<Cmd> {
        if self.spin_timer || !self.spinning() {
            return Vec::new();
        }
        self.spin_timer = true;
        vec![Cmd::After(SPIN_INTERVAL, Msg::Spin)]
    }

    /// Moves the spinner one frame on, and returns the timer of the next frame while a task still
    /// launches, resumes or merges.
    pub(crate) fn turn(&mut self) -> Vec<Cmd> {
        self.spin_timer = false;
        if !self.spinning() {
            return Vec::new();
        }
        self.spin_frame = (self.spin_frame + 1) % SPINNER_FRAMES.len();
        self.spin()
    }

    /// How the agent column and the details show task `k`: the spinner while the task launches,
    /// resumes or merges, else that its agent sleeps, else its agent state, which is stopped when
    /// its last check says so. The look has no glyph when there is nothing to show.
    pub(crate) fn agent_shown(&self, k: &TaskKey) -> Look {
        if let Some(word) = self.busy(k) {
            return Look {
                glyph: SPINNER_FRAMES[self.spin_frame],
                word: word.into(),
                role: Role::Spinner,
                ..Look::default()
            };
        }
        if self.asleep(k) {
            return asleep_look();
        }
        let state = if self.stopped(k).is_some() {
            AgentState::parse(AGENT_STOPPED)
        } else {
            self.agents
                .get(k)
                .map(|a| a.state.clone())
                .unwrap_or_default()
        };
        if state.as_str().is_empty() {
            Look::default()
        } else {
            agent_look(&state)
        }
    }
}
