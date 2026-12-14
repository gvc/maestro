//! The fake launcher of `internal/tui/launch_test.go`.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};

use crate::error::{Error, Result};
use crate::exec::Deadline;
use crate::gh;
use crate::launch::Check;
use crate::store::{Cleanup, Launch, PrPane, Project, RexPane, Status, Store};
use crate::tui::Launcher;

/// What the fake was asked to do, and how it answers.
#[derive(Default)]
#[allow(dead_code)] // The launch, recovery, PR and done tests use the rest.
pub(super) struct Calls {
    pub launched: Vec<String>, // project/ID
    pub grilled: Vec<String>,
    pub focused: Vec<String>,
    pub err: Option<String>,

    pub prs: HashMap<String, gh::Pr>, // by project/ID; missing: no PR
    pub pr_err: Option<String>,
    pub pr_checks: Vec<String>,
    pub opened: Vec<String>, // project/ID#number
    pub open_err: Option<String>,
    pub merged: Vec<String>, // project/ID#number
    pub merge_err: Option<String>,

    pub cleaned: Vec<String>,
    pub clean_err: Option<String>,
    /// When set, a cleanup keeps the worktree for this reason.
    pub kept: String,

    pub stopped: HashMap<String, Check>, // by project/ID: the agent stopped
    pub check_err: Option<String>,
    pub checked: HashSet<String>,
    pub resumed: Vec<String>,
    pub resume_err: Option<String>,
}

/// Records calls. A launch writes the record and the status, an opened PR pane its PR, a resume
/// the new pane, and a cleanup removes the record or keeps it, the way the real launcher does. An
/// agent runs unless `stopped` holds its check.
pub(super) struct Fake {
    pub store: Store,
    calls: Mutex<Calls>,
}

fn fail(message: &Option<String>) -> Result<()> {
    match message {
        Some(m) => Err(Error::other(m.clone())),
        None => Ok(()),
    }
}

fn pane(name: &str) -> RexPane {
    RexPane {
        session: format!("session:{name}"),
        tab: format!("window:{name}"),
        pane: format!("block:{name}"),
    }
}

impl Fake {
    pub fn new(store: &Store) -> Fake {
        Fake {
            store: store.clone(),
            calls: Mutex::default(),
        }
    }

    pub fn calls(&self) -> MutexGuard<'_, Calls> {
        self.calls.lock().unwrap()
    }

    fn start(&self, err: &Option<String>, p: &Project, id: &str) -> Result<Launch> {
        fail(err)?;
        let rec = Launch {
            project: p.name.clone(),
            id: id.into(),
            rex: pane("1"),
            ..Launch::default()
        };
        self.store.create_launch(&rec)?;
        self.store.set_status(id, Status::InProgress)?;
        Ok(rec)
    }
}

impl Launcher for Fake {
    fn launch(&self, _: Deadline, p: &Project, id: &str) -> Result<Launch> {
        let mut calls = self.calls();
        calls.launched.push(format!("{}/{id}", p.name));
        self.start(&calls.err, p, id)
    }

    fn grill(&self, _: Deadline, p: &Project, id: &str) -> Result<Launch> {
        let mut calls = self.calls();
        calls.grilled.push(format!("{}/{id}", p.name));
        self.start(&calls.err, p, id)
    }

    fn focus(&self, _: Deadline, rec: &Launch) -> Result<()> {
        let mut calls = self.calls();
        calls.focused.push(format!("{}/{}", rec.project, rec.id));
        fail(&calls.err)
    }

    fn check(&self, _: Deadline, rec: &Launch) -> Result<Check> {
        let key = format!("{}/{}", rec.project, rec.id);
        let mut calls = self.calls();
        calls.checked.insert(key.clone());
        fail(&calls.check_err)?;
        Ok(calls.stopped.get(&key).copied().unwrap_or(Check {
            running: true,
            ..Check::default()
        }))
    }

    fn resume(&self, _: Deadline, p: &Project, id: &str) -> Result<Launch> {
        let key = format!("{}/{id}", p.name);
        let mut calls = self.calls();
        calls.resumed.push(key.clone());
        fail(&calls.resume_err)?;
        calls.stopped.remove(&key);
        self.store.update_launch(&p.name, id, |r| {
            r.rex = pane("r");
            (r.pr, r.cleanup) = (PrPane::default(), Cleanup::default());
            Ok(())
        })?;
        self.store.get_launch(&p.name, id)
    }

    fn pr(&self, _: Deadline, rec: &Launch) -> Result<Option<gh::Pr>> {
        let key = format!("{}/{}", rec.project, rec.id);
        let mut calls = self.calls();
        calls.pr_checks.push(key.clone());
        fail(&calls.pr_err)?;
        Ok(calls.prs.get(&key).cloned())
    }

    fn open_pr(&self, _: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<()> {
        let mut calls = self.calls();
        let opened = format!("{}/{}#{}", rec.project, rec.id, pr.number);
        calls.opened.push(opened);
        fail(&calls.open_err)?;
        let number = pr.number;
        self.store.update_launch(&rec.project, &rec.id, |r| {
            r.pr = PrPane {
                number,
                pane: "block:pr".into(),
            };
            Ok(())
        })
    }

    fn merge(&self, _: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<()> {
        let mut calls = self.calls();
        let merged = format!("{}/{}#{}", rec.project, rec.id, pr.number);
        calls.merged.push(merged);
        fail(&calls.merge_err)
    }

    fn cleanup(&self, _: Deadline, p: &Project, id: &str) -> Result<()> {
        let mut calls = self.calls();
        calls.cleaned.push(format!("{}/{id}", p.name));
        fail(&calls.clean_err)?;
        if calls.kept.is_empty() {
            return self.store.remove_launch(&p.name, id);
        }
        let kept = calls.kept.clone();
        self.store.update_launch(&p.name, id, |r| {
            r.cleanup = Cleanup {
                tab_closed: true,
                kept,
                ..Cleanup::default()
            };
            Ok(())
        })
    }
}
