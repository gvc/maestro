//! What the browser shows, as JSON. `web/src/types.ts` has the same types.

use std::collections::BTreeMap;

use jiff::{Timestamp, ZonedDateTime};
use serde::Serialize;

use super::board::{State, key_of};
use crate::gotime::format_rfc3339;
use crate::review::markdown::to_html_with_links;
use crate::rules::{self, Delete, Done, Start};
use crate::store::{self, AgentCli, Backend, Look, Status};

/// The whole page. The server sends it again when it changes.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Page<'a> {
    /// Why a part of the tasks or the projects could not be read.
    error: Option<&'a str>,
    look: Look,
    /// The plugins that are on, in the order of their keys.
    plugins: Vec<Plugin<'a>>,
    projects: Vec<Project<'a>>,
    /// The tasks of the active projects, and the launched ones of the archived projects. Done tasks
    /// are here until their keep period and their cleanup end.
    tasks: Vec<Task<'a>>,
}

/// A key that launches a task with the rules of a plugin.
#[derive(Serialize)]
struct Plugin<'a> {
    name: &'a str,
    key: &'a str,
    label: &'a str,
    /// Its line in the key help, as `launch to grill`.
    help: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Project<'a> {
    name: &'a str,
    prefix: &'a str,
    /// The CLI of its agents: `claude`, `codex` or `opencode`.
    agent_cli: AgentCli,
    /// The paths have `~` for the home folder.
    repo: String,
    claude_config_dir: String,
    permission_mode: &'a str,
    model: &'a str,
    /// Zero means the default.
    keep_done_days: i64,
    archived: bool,
    /// Where new tasks go.
    backend: Backend,
    /// The built-in project, whose tasks run in empty folders. Its repo cannot change.
    built_in: bool,
    /// How many tasks have each status.
    counts: BTreeMap<&'a str, usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Task<'a> {
    id: &'a str,
    project: &'a str,
    title: &'a str,
    status: &'a str,
    created: Option<String>,
    done: Option<String>,
    description: &'a str,
    description_html: String,
    checklist: Vec<Item<'a>>,
    comments: Vec<Comment<'a>>,
    issue: Option<Issue<'a>>,
    /// The address of the task in Todoist.
    link: Option<&'a str>,
    /// The done task is inside its keep period.
    kept: bool,
    /// The task's own agent CLI. None follows the project.
    agent_cli: Option<AgentCli>,
    /// What its agent does, or what maestro does with it: `working`, `waiting`, `ready`, `stopped`,
    /// `sleeping`, `launching`, `resuming` or `merging`.
    agent: Option<&'a str>,
    launch: Option<Launch<'a>>,
    can: Can<'a>,
    /// Why the actions that are not in `can` do not apply now, by the name they have there.
    cannot: BTreeMap<&'static str, String>,
    /// For each plugin that is on, by name: `None` when the task can launch with it now, else why
    /// not.
    plugins: BTreeMap<&'a str, Option<String>>,
}

#[derive(Serialize)]
struct Item<'a> {
    text: &'a str,
    done: bool,
}

#[derive(Serialize)]
struct Comment<'a> {
    time: String,
    author: &'a str,
    html: String,
}

#[derive(Serialize)]
struct Issue<'a> {
    number: i64,
    url: &'a str,
    mine: bool,
}

/// Where the work of a launched task is.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Launch<'a> {
    /// The CLI that the agent runs.
    agent_cli: AgentCli,
    /// The task is of the built-in project: the worktree is a folder without git, and there is no
    /// branch or PR.
    temp: bool,
    /// `maestro start` launched the task.
    auto: bool,
    branch: &'a str,
    worktree: &'a str,
    /// Why the last check of the agent failed.
    agent_error: Option<&'a str>,
    /// The worktree of a stopped agent.
    stopped: Option<Stopped>,
    pr: Option<Pr<'a>>,
    pr_error: Option<&'a str>,
    /// The PR check has run.
    pr_checked: bool,
    cleanup: Option<Cleanup<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Stopped {
    worktree_missing: bool,
    /// The number of files with changes that are not committed.
    changes: usize,
}

#[derive(Serialize)]
struct Pr<'a> {
    number: i64,
    title: &'a str,
    url: &'a str,
    /// `open`, `draft`, `merged` or `closed`.
    state: String,
    /// The last commit.
    head: &'a str,
}

/// How the cleanup of a done task goes.
#[derive(Serialize)]
struct Cleanup<'a> {
    running: bool,
    error: Option<&'a str>,
    /// Why the worktree stayed.
    kept: &'a str,
}

/// What the user can do with a task now.
#[derive(Serialize)]
struct Can<'a> {
    /// `launch`, `focus` or `resume`.
    start: Option<&'static str>,
    /// `ask` when the agent may be in the middle of a turn, else `now`.
    sleep: Option<&'static str>,
    pr: bool,
    merge: bool,
    /// `mark`, or `cleanUp` for a done task.
    done: Option<&'static str>,
    /// The `task`, or the kept `worktree` of a done one.
    delete: Option<&'static str>,
    /// The projects that the task can move to.
    r#move: Vec<&'a str>,
}

impl<'a> Page<'a> {
    pub fn new(st: &'a State, now: Timestamp) -> Page<'a> {
        Page {
            error: st.load_err.as_deref(),
            look: st.look,
            plugins: st
                .plugins
                .iter()
                .map(|p| Plugin {
                    name: &p.name,
                    key: &p.key,
                    label: &p.label,
                    help: &p.help,
                })
                .collect(),
            projects: st.config.iter().map(|p| Project::new(st, p)).collect(),
            tasks: st
                .tasks
                .iter()
                .filter(|t| shown(st, t, now))
                .map(|t| Task::new(st, t, now))
                .collect(),
        }
    }
}

/// Whether the page has task `t`, in one of its views.
fn shown(st: &State, t: &store::Task, now: Timestamp) -> bool {
    if st.launches.contains_key(&key_of(t)) {
        return true; // its agent may run
    }
    let project = st.project(&t.project);
    let archived = project.is_some_and(|p| p.archived);
    !archived && (t.status != Status::Done || rules::kept(t, project, now))
}

impl<'a> Project<'a> {
    fn new(st: &'a State, p: &'a store::Project) -> Project<'a> {
        let mut counts = BTreeMap::new();
        for t in st.tasks.iter().filter(|t| t.project == p.name) {
            *counts.entry(t.status.as_str()).or_default() += 1;
        }
        Project {
            name: &p.name,
            prefix: &p.prefix,
            agent_cli: p.agent,
            repo: st.store.tilde(&p.repo),
            claude_config_dir: st.store.tilde(&p.claude_config_dir),
            permission_mode: &p.permission_mode,
            model: &p.model,
            keep_done_days: p.keep_done_days,
            archived: p.archived,
            backend: p.backend,
            built_in: p.is_temp(),
            counts,
        }
    }
}

impl<'a> Task<'a> {
    fn new(st: &'a State, t: &'a store::Task, now: Timestamp) -> Task<'a> {
        let (can, cannot) = actions(st, t);
        let plugins = st
            .plugins
            .iter()
            .map(|plugin| {
                let refusal = st.facts(t).start(Some(plugin)).err();
                (
                    plugin.name.as_str(),
                    refusal.or_else(|| st.lacks(t, plugin)),
                )
            })
            .collect();
        Task {
            id: &t.id,
            project: &t.project,
            title: &t.title,
            status: t.status.as_str(),
            created: time(&t.created),
            done: time(&t.done),
            description: &t.description,
            description_html: to_html_with_links(&t.description),
            checklist: t
                .checklist
                .iter()
                .map(|item| Item {
                    text: &item.text,
                    done: item.done,
                })
                .collect(),
            comments: t
                .comments
                .iter()
                .map(|c| Comment {
                    time: format_rfc3339(&c.time),
                    author: &c.author,
                    html: to_html_with_links(&c.text),
                })
                .collect(),
            issue: t.issue.as_ref().map(|i| Issue {
                number: i.number,
                url: &i.url,
                mine: i.mine,
            }),
            link: t.link.as_deref(),
            kept: t.status == Status::Done && rules::kept(t, st.project(&t.project), now),
            agent_cli: t.agent,
            agent: agent(st, t),
            launch: launch(st, t),
            can,
            cannot,
            plugins,
        }
    }
}

fn time(t: &Option<ZonedDateTime>) -> Option<String> {
    t.as_ref().map(format_rfc3339)
}

/// What the page shows where the agent state goes, as `Model::agent_shown` of the TUI.
fn agent<'a>(st: &'a State, t: &'a store::Task) -> Option<&'a str> {
    let facts = st.facts(t);
    if let Some(busy) = facts.busy {
        return Some(busy.word());
    }
    if facts.asleep() {
        return Some("sleeping");
    }
    if facts.stopped.is_some() {
        return Some("stopped");
    }
    let state = st.agents.get(&key_of(t))?.state.as_str();
    (!state.is_empty()).then_some(state)
}

fn launch<'a>(st: &'a State, t: &'a store::Task) -> Option<Launch<'a>> {
    let k = key_of(t);
    let rec = st.launches.get(&k)?;
    let check = st.checks.get(&k).filter(|c| c.pane == rec.rex);
    let pr = st.prs.get(&k);
    let done = t.status == Status::Done;
    Some(Launch {
        agent_cli: rec.agent,
        temp: rec.is_temp(),
        auto: rec.auto,
        branch: &rec.branch,
        worktree: &rec.worktree,
        agent_error: check.and_then(|c| c.err.as_deref()).filter(|_| !done),
        stopped: st.facts(t).stopped.map(|c| Stopped {
            worktree_missing: c.worktree_missing,
            changes: c.changes,
        }),
        pr: pr.and_then(|s| s.pr.as_ref()).map(|pr| Pr {
            number: pr.number,
            title: &pr.title,
            url: &pr.url,
            state: rules::pr_word(pr),
            head: &pr.head_ref_oid,
        }),
        pr_error: pr.and_then(|s| s.err.as_deref()),
        pr_checked: pr.is_some(),
        cleanup: done.then(|| Cleanup {
            running: st.cleaning.contains(&k),
            error: st.cleanups.get(&k).and_then(|err| err.as_deref()),
            kept: &rec.cleanup.kept,
        }),
    })
}

fn actions<'a>(st: &'a State, t: &'a store::Task) -> (Can<'a>, BTreeMap<&'static str, String>) {
    let facts = st.facts(t);
    let mut cannot = BTreeMap::new();
    let mut no = |action: &'static str, why: String| {
        cannot.insert(action, why);
    };
    let start = match facts.start(None) {
        Ok(Start::Launch) => Some("launch"),
        Ok(Start::Focus) => Some("focus"),
        Ok(Start::Resume) => Some("resume"),
        Err(why) => {
            no("start", why);
            None
        }
    };
    let sleep = match facts.sleep() {
        Ok(ask) => Some(if ask { "ask" } else { "now" }),
        Err(why) => {
            no("sleep", why);
            None
        }
    };
    let pr = facts.pr().map_err(|why| no("pr", why)).is_ok();
    let merge = facts.merge().map_err(|why| no("merge", why)).is_ok();
    let done = match facts.done() {
        Ok(Done::Mark) => Some("mark"),
        Ok(Done::CleanUp) => Some("cleanUp"),
        Err(why) => {
            no("done", why);
            None
        }
    };
    let delete = match facts.delete() {
        Ok(Delete::Task) => Some("task"),
        Ok(Delete::Worktree) => Some("worktree"),
        Err(why) => {
            no("delete", why);
            None
        }
    };
    let r#move = match facts.change_project(&st.config) {
        Ok(()) => {
            let projects = st.config.iter().filter(|p| rules::takes(p, t));
            projects.map(|p| p.name.as_str()).collect()
        }
        Err(why) => {
            no("move", why);
            Vec::new()
        }
    };
    let can = Can {
        start,
        sleep,
        pr,
        merge,
        done,
        delete,
        r#move,
    };
    (can, cannot)
}
