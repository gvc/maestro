//! The review pane: the pull request of a task, shown beside the task list.

use std::path::PathBuf;

use super::Launcher;
use crate::error::{Error, Result};
use crate::exec::Deadline;
use crate::gh;
use crate::review;
use crate::rex;
use crate::scena;
use crate::store::{Launch, Look};

/// Between the PR number and the task ID in the label of a review pane.
const LABEL_SEP: &str = " · ";

impl Launcher {
    /// Shows pull request `pr` of the launched task beside maestro, in maestro's own tab, and gives
    /// that pane the keys. The task's tab stays where it is, and its agent does not have to run.
    ///
    /// The pane shows the review page (see [`review::page`]) in terminal-browser, through scena
    /// when there is one. Without terminal-browser it runs `gh pr view`. maestro's tab has one
    /// review pane at a time, known by its label, so it is found again after a restart. When it
    /// shows `pr` already, scena gives it a new page in place. Otherwise a new pane replaces it,
    /// with the page that [`Launcher::prepare_review`] left, if that one is current.
    ///
    /// Outside Rex maestro has no tab, so this shows `pr` beside the agent instead, as
    /// [`Launcher::open_pr`] does.
    pub fn show_pr(&self, deadline: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<()> {
        // The lock holds no data, so a panic in another call leaves nothing half done in it.
        let _one_at_a_time = self.review.lock().unwrap_or_else(|e| e.into_inner());
        let Some(tab) = self.rex.caller_tab(deadline)? else {
            return self.open_pr(deadline, rec, pr).map_err(|e| {
                if rex::is_not_found(&e) {
                    Error::other("its agent is stopped: enter resumes it")
                } else {
                    e
                }
            });
        };
        let label = review_label(pr.number, &rec.id);
        let old = review_panes(&tab);
        if let (Some(_), Some(scena)) = (&self.terminal_browser, &self.scena)
            && let Some((_, pane)) = old.iter().find(|(l, _)| *l == label)
        {
            self.rex.focus_pane(deadline, pane)?;
            let page = self.write_review(deadline, rec, pr)?;
            scena::open(deadline, scena, &page)?;
            return Ok(());
        }

        // The old pane closes only when there is something to show in the new one.
        let cmd = self.review_command(deadline, rec, pr)?;
        for (_, pane) in &old {
            self.rex.close_pane(deadline, pane)?;
        }
        let maestro = rex::Pane {
            session: tab.session,
            tab: tab.id,
            id: self.rex.caller.clone(),
        };
        self.rex.split(deadline, &maestro, &label, &cmd, true)?;
        Ok(())
    }

    /// Makes the review page of the launched task's pull request and gives it to scena, so that
    /// [`Launcher::show_pr`] finds it ready. A review that is open shows the new page at once. It
    /// opens nothing.
    pub fn prepare_review(&self, deadline: Deadline, rec: &Launch) -> Result<()> {
        let pr = self
            .pr(deadline, rec)?
            .ok_or_else(|| Error::other(format!("{}: {} has no PR", rec.id, rec.branch)))?;
        let page = self.write_review(deadline, rec, &pr)?;
        if let Some(scena) = &self.scena {
            scena::open(deadline, scena, &page)?;
        }
        Ok(())
    }

    /// Returns the command of a new review pane for `pr`.
    fn review_command(
        &self,
        deadline: Deadline,
        rec: &Launch,
        pr: &gh::Pr,
    ) -> Result<rex::Command> {
        let dir = self.store.home.to_string_lossy();
        let Some(browser) = &self.terminal_browser else {
            return self.gh_view(pr, &dir);
        };
        let page = match self.ready_review(rec, pr)? {
            Some(page) => page,
            None => self.write_review(deadline, rec, pr)?,
        };
        let address = match &self.scena {
            Some(scena) => scena::open(deadline, scena, &page)?,
            None => page.to_string_lossy().into_owned(),
        };
        Ok(rex::Command {
            args: vec![browser.clone(), "open".into(), address],
            dir: dir.into_owned(),
            ..rex::Command::default()
        })
    }

    /// Returns the path of the task's review page when it shows `pr` as it is now, in the look that
    /// the user chose.
    fn ready_review(&self, rec: &Launch, pr: &gh::Pr) -> Result<Option<PathBuf>> {
        let Some(page) = self.store.read_review(&rec.project, &rec.id)? else {
            return Ok(None);
        };
        let task = self.store.get(&rec.id)?;
        Ok(review::is_current(
            &page,
            pr,
            &task.comments,
            self.store.look().unwrap_or_default(),
        )
        .then(|| self.store.review_path(&rec.project, &rec.id)))
    }

    /// Returns the review page of `pr` in `look`, for the web page. It takes the page that
    /// [`Launcher::prepare_review`] left, if that one is current. Nothing is saved: the web server
    /// keeps its pages itself.
    pub fn pr_page(
        &self,
        deadline: Deadline,
        rec: &Launch,
        pr: &gh::Pr,
        look: Look,
    ) -> Result<String> {
        let saved = self.store.read_review(&rec.project, &rec.id)?;
        if let Some(page) = saved {
            let task = self.store.get(&rec.id)?;
            if review::is_current(&page, pr, &task.comments, look) {
                return Ok(page);
            }
        }
        self.render_review(deadline, rec, pr, look)
    }

    /// Writes the review page of `pr` and returns its path.
    fn write_review(&self, deadline: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<PathBuf> {
        let look = self.store.look().unwrap_or_default();
        let page = self.render_review(deadline, rec, pr, look)?;
        self.store.save_review(&rec.project, &rec.id, &page)
    }

    /// Returns the review page of `pr`. A diff that gh does not give, such as one too large for
    /// GitHub, leaves a page that says why.
    fn render_review(
        &self,
        deadline: Deadline,
        rec: &Launch,
        pr: &gh::Pr,
        look: Look,
    ) -> Result<String> {
        let gh = self.gh_client()?;
        let detail = gh.detail(deadline, &pr.url)?;
        let diff = gh.diff(deadline, &pr.url).map_err(|e| e.to_string());
        let task = self.store.get(&rec.id)?;
        Ok(review::page(
            &detail,
            &task.comments,
            diff.as_deref().map_err(String::as_str),
            look,
        ))
    }

    /// Closes the review pane of task `id`, if there is one, and deletes its page.
    pub(super) fn close_review(&self, deadline: Deadline, project: &str, id: &str) -> Result<()> {
        let _one_at_a_time = self.review.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tab) = self.rex.caller_tab(deadline)? {
            let end = format!("{LABEL_SEP}{id}");
            for (label, pane) in review_panes(&tab) {
                if label.ends_with(&end) {
                    self.rex.close_pane(deadline, &pane)?;
                }
            }
        }
        self.store.remove_review(project, id)
    }
}

fn review_label(number: i64, id: &str) -> String {
    format!("PR #{number}{LABEL_SEP}{id}")
}

/// Returns the review panes in `tab`, each with its label.
fn review_panes(tab: &rex::Tab) -> Vec<(&str, rex::Pane)> {
    tab.panes
        .iter()
        .filter(|p| p.label.starts_with("PR #") && p.label.contains(LABEL_SEP))
        .map(|p| {
            let pane = rex::Pane {
                session: tab.session.clone(),
                tab: tab.id.clone(),
                id: p.id.clone(),
            };
            (p.label.as_str(), pane)
        })
        .collect()
}
