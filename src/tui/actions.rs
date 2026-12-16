//! What the TUI does with a launched task: launch, focus and resume its agent, put it to sleep,
//! check that it runs, check, show and merge its pull request, mark it done and clean it up. Also
//! the spinner of a task that starts.

use std::time::Duration;

use super::model::{Model, TaskKey, key_of};
use super::theme::{AGENT_STOPPED, Look, Role, agent_look, asleep_look};
use super::{Cmd, Msg, Wrote};
use crate::exec::Deadline;
use crate::gh;
use crate::launch::{Check, Skill};
use crate::rules::{self, Busy, Delete, Done, Facts, Start};
use crate::store::{AgentState, IssueRef, Launch, Project, Status, Task};
use crate::watch::{
    AgentCheck, CHECK_TIMEOUT, CLEANUP_TIMEOUT, FOCUS_TIMEOUT, LAUNCH_TIMEOUT, MERGE_TIMEOUT,
    Merge, PR_TIMEOUT, PrState, SHOW_TIMEOUT, SKILL_TIMEOUT, SLEEP_TIMEOUT, SkillCheck,
};

// The spinner. From the press of enter, g or J until the launcher returns, a task that launches or
// resumes shows a spinning glyph and "launching" or "resuming" in its row and its details, where
// its agent state shows later. A task whose PR merges shows "merging" there, from the answer y until
// a PR check sees the outcome. Tasks that spin at the same time spin in step.
const SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// The time between two spinner frames: 12 frames a second.
const SPIN_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 12);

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
        let start = match self.facts(&t).start(skill) {
            Ok(start) => start,
            Err(refusal) => {
                self.action_err = Some(refusal);
                return Vec::new();
            }
        };
        let Some(launcher) = self.launcher.clone() else {
            self.action_err = Some("launching is not set up".into());
            return Vec::new();
        };
        match start {
            Start::Focus => {
                let Some(rec) = self.launches.get(&k).cloned() else {
                    return Vec::new();
                };
                return vec![Cmd::run(move || {
                    let focused = launcher.focus(Deadline::after(FOCUS_TIMEOUT), &rec);
                    wrote(Wrote {
                        err: focused.err().map(|e| format!("focus {}: {e}", rec.id)),
                        ..Wrote::default()
                    })
                })];
            }
            Start::Resume => return self.resume(&t),
            Start::Launch => {}
        }
        let Some(project) = self.project(&t.project) else {
            return Vec::new();
        };
        if let Some(skill) = skill.filter(|s| !self.has_skill(project, *s)) {
            let check = self.skills.get(&project.name);
            self.action_err = rules::skill_problem(check, project, skill)
                .map(|problem| format!("{}: {problem}", t.id));
            return Vec::new();
        }
        self.launch(k, skill)
    }

    /// Launches task `k` in a command, with an agent that uses `skill` before it builds when one is
    /// given. The list may not show the task yet.
    pub(super) fn launch(&mut self, k: TaskKey, skill: Option<Skill>) -> Vec<Cmd> {
        let (Some(project), Some(launcher)) =
            (self.project(&k.project).cloned(), self.launcher.clone())
        else {
            return Vec::new();
        };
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
        match self.facts(&t).sleep() {
            Err(refusal) => self.action_err = Some(refusal),
            Ok(false) => return self.sleep(&k),
            Ok(true) => self.confirm = Some(Question::Sleep { key: k }),
        }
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
        let (Some(project), Some(launcher)) =
            (self.project(&t.project).cloned(), self.launcher.clone())
        else {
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

    /// Starts a PR check for each launched task that is due (see [`PrState::due`]), or whose merge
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
            let agent = self.agents.get(k);
            if merge.is_some() || PrState::due(self.prs.get(k), agent, now) {
                let state = PrState::start(agent, now);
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

    /// Starts a check of the agent of each launched task that is due (see [`AgentCheck::due`]). Done
    /// tasks, and tasks whose launch, resume or check is running, are skipped.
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
            if AgentCheck::due(self.checks.get(k), rec, now) {
                let state = AgentCheck::start(rec, now);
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

    /// Starts a check of the skills of each project that is due (see [`SkillCheck::due`]). Projects
    /// whose check is running are skipped. Each project has its own command, so a slow check holds up
    /// no other.
    pub(crate) fn check_skills(&mut self) -> Vec<Cmd> {
        let Some(launcher) = self.launcher.clone() else {
            return Vec::new();
        };
        let now = (self.now)().timestamp();
        let mut cmds = Vec::new();
        for p in &self.config {
            if self.skill_checking.contains(&p.name)
                || !SkillCheck::due(self.skills.get(&p.name), p, now)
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
        rules::has_skill(self.skills.get(&p.name), p, skill)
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
            if self.merging.get(&k).is_some_and(|m| m.seen_by(&state)) {
                self.merging.remove(&k);
            }
            self.prs.insert(k, state);
        }
        let mut cmds = Vec::new();
        for k in &keys {
            let merged = self.prs.get(k).is_some_and(PrState::merged);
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
        self.checks.get(k)?.stopped(self.launches.get(k)?)
    }

    /// Whether the last check of task `k` says that the agent of the task's current launch record
    /// runs.
    fn running(&self, k: &TaskKey) -> bool {
        let (Some(c), Some(rec)) = (self.checks.get(k), self.launches.get(k)) else {
            return false;
        };
        c.running(rec)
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

    /// Shows the PR of the selected task beside the list.
    pub(crate) fn show_pr_selected(&mut self) -> Vec<Cmd> {
        if self.launcher.is_none() {
            return Vec::new();
        }
        let Some(t) = self.selected_task() else {
            return Vec::new();
        };
        let k = key_of(t);
        let (rec, pr) = match self.facts(t).pr() {
            Ok((rec, pr)) => (rec.clone(), pr.clone()),
            Err(refusal) => {
                self.action_err = Some(refusal);
                return Vec::new();
            }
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
        let Some(t) = self.selected_task() else {
            return;
        };
        match self.facts(t).merge() {
            Ok((rec, pr)) => {
                self.confirm = Some(Question::Merge {
                    key: key_of(t),
                    rec: Box::new(rec.clone()),
                    pr: pr.clone(),
                });
            }
            Err(refusal) => self.action_err = Some(refusal),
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
        match self.facts(&t).done() {
            Ok(Done::CleanUp) => return self.clean_up(&t, false),
            Ok(Done::Mark) => {
                let key = key_of(&t);
                let launched = self.launches.contains_key(&key);
                self.confirm = Some(Question::Done { key, launched });
            }
            Err(refusal) => self.action_err = Some(refusal),
        }
        Vec::new()
    }

    /// Asks to delete the selected todo or backlog task, or the worktree that the cleanup of the
    /// selected done task kept, with the uncommitted changes in it.
    pub(crate) fn delete_selected(&mut self) {
        let Some(t) = self.selected_task() else {
            return;
        };
        let key = key_of(t);
        match self.facts(t).delete() {
            Ok(Delete::Task) => {
                let issue = t.issue.clone();
                self.confirm = Some(Question::Delete { key, issue });
            }
            Ok(Delete::Worktree) => self.confirm = Some(Question::Discard { key }),
            Err(refusal) => self.action_err = Some(refusal),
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
        self.facts(t).keeps_worktree()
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

    /// What maestro does with task `k`: it launches or resumes it, or merges its PR.
    fn busy(&self, k: &TaskKey) -> Option<Busy> {
        if self.launching.contains(k) {
            Some(Busy::Launching)
        } else if self.resuming.contains(k) {
            Some(Busy::Resuming)
        } else if self.merging.contains_key(k) {
            Some(Busy::Merging)
        } else {
            None
        }
    }

    /// What the rules need to know about task `t`.
    pub(crate) fn facts<'a>(&'a self, t: &'a Task) -> Facts<'a> {
        let k = key_of(t);
        Facts {
            task: t,
            project: self.project(&t.project),
            launch: self.launches.get(&k),
            busy: self.busy(&k),
            agent: self.agents.get(&k),
            stopped: self.stopped(&k),
            pr: self.prs.get(&k).map(|s| s.pr.as_ref()),
            cleaning: self.cleaning.contains(&k),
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
        if let Some(busy) = self.busy(k) {
            return Look {
                glyph: SPINNER_FRAMES[self.spin_frame],
                word: busy.word().into(),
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
