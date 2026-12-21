//! Cleanup of a done task: its tab, worktree, branch and launch record.

use std::fs;
use std::io;
use std::path::Path;

use super::git::same_path;
use super::{Launcher, agent_pane, check_repo};
use crate::error::{Error, Result};
use crate::exec::Deadline;
use crate::gh;
use crate::store::{Cleanup, Launch, Project, Status};

impl Launcher {
    /// Removes what the launch of the done task `id` of project `p` made, in this order, and
    /// writes its progress to the launch record after each step, so an interrupted cleanup
    /// resumes where it stopped:
    ///
    /// 1. the Rex tab, closed with the agent and the PR pane in it, the agent state file, and the
    ///    review pane beside maestro with its page;
    /// 2. the worktree, removed only when git status shows no change. Else the worktree stays,
    ///    the record says why, and cleanup stops there without an error. The folder of a temp task
    ///    goes with all it holds;
    /// 3. the branch, deleted only when its pull request is merged and holds the branch's last
    ///    commit. Else, or when gh fails, it stays. A temp task has none;
    /// 4. the launch record.
    ///
    /// Only done tasks are cleaned up. Calls run one at a time, also those of other maestro
    /// processes.
    pub fn cleanup(&self, deadline: Deadline, p: &Project, id: &str) -> Result<()> {
        self.clean(deadline, p, id, false)
    }

    /// Cleans up the done task as [`Launcher::cleanup`] does, but removes the worktree with the
    /// uncommitted changes in it. They are lost. The commits stay on the branch, which follows the
    /// same rule as in a cleanup.
    pub fn discard(&self, deadline: Deadline, p: &Project, id: &str) -> Result<()> {
        self.clean(deadline, p, id, true)
    }

    fn clean(&self, deadline: Deadline, p: &Project, id: &str, discard: bool) -> Result<()> {
        // The lock holds no data, so a panic in another cleanup leaves nothing half done in it.
        let _one_at_a_time = self.clean.lock().unwrap_or_else(|e| e.into_inner());
        let _nor_elsewhere = self.store.lock_cleanup(deadline)?;

        let t = self.store.get(id)?;
        if t.project != p.name {
            return Err(Error::other(format!(
                "{id} is in project {}, not {}",
                t.project, p.name
            )));
        }
        if t.status != Status::Done {
            return Err(Error::other(format!(
                "{id} is {}: only done tasks are cleaned up",
                t.status
            )));
        }
        if !p.is_temp() {
            check_repo(p)?;
        }
        let rec = self.store.get_launch(&p.name, id)?;
        let progress = |c: &Cleanup| {
            self.store.update_launch(&p.name, id, |r| {
                r.cleanup = c.clone();
                Ok(())
            })
        };

        let mut c = rec.cleanup.clone();
        if !c.tab_closed {
            if !rec.rex.tab.is_empty() {
                self.rex.close_tab(deadline, &agent_pane(&rec.rex))?;
            }
            self.store.remove_agent(&p.name, id)?;
            self.close_review(deadline, &p.name, id)?;
            c.tab_closed = true;
            progress(&c)?;
        }
        if !c.worktree_removed && rec.is_temp() {
            self.remove_temp_folder(&rec)?;
            c.worktree_removed = true;
            progress(&c)?;
        }
        if !c.worktree_removed {
            let kept = self.remove_worktree(deadline, &p.repo, &rec.worktree, discard)?;
            if let Some(kept) = kept {
                c.kept = kept;
                return progress(&c);
            }
            c.worktree_removed = true;
            c.kept.clear();
            progress(&c)?;
        }
        self.delete_merged_branch(deadline, &p.repo, &rec.branch)?;
        self.store.remove_launch(&p.name, id)
    }

    /// Removes the worktree of `repo` at `path` when git status shows no change in it, and
    /// otherwise returns why it stays. Ignored files do not count. With `discard`, the worktree
    /// goes with its changes. A worktree that is gone already counts as removed.
    fn remove_worktree(
        &self,
        deadline: Deadline,
        repo: &str,
        path: &str,
        discard: bool,
    ) -> Result<Option<String>> {
        if path.is_empty() {
            return Ok(None);
        }
        let wts = self.worktrees(deadline, repo)?;
        let registered = wts.iter().any(|wt| same_path(&wt.path, path));
        let exists = match fs::symlink_metadata(path) {
            Ok(_) => true,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => return Err(Error::path("lstat", Path::new(path), &e)),
        };
        match (registered, exists) {
            (false, false) => return Ok(None),
            (false, true) => {
                return Err(Error::other(format!("{path} is not a worktree of {repo}")));
            }
            (true, true) if !discard => {
                let n = self.changed_files(deadline, path)?;
                if n > 0 {
                    let files = if n == 1 { "file" } else { "files" };
                    return Ok(Some(format!("uncommitted changes in {n} {files}")));
                }
            }
            (true, _) => {}
        }
        // git also drops a worktree whose folder is gone, and without --force it refuses a
        // worktree that changed since the check.
        let mut args = vec!["worktree", "remove"];
        if discard {
            args.push("--force");
        }
        args.push(path);
        self.git(deadline, repo, &args)?;
        Ok(None)
    }

    /// Deletes the folder of the temp task of `rec` with all it holds. It deletes only the folder
    /// that the launch made, in the maestro home, and a folder that is gone already counts as
    /// deleted.
    fn remove_temp_folder(&self, rec: &Launch) -> Result<()> {
        let folder = self.store.temp_folder(&rec.id);
        if rec.worktree != folder {
            return Err(Error::other(format!(
                "{}: its folder {} is not {folder}: delete it by hand",
                rec.id, rec.worktree
            )));
        }
        match fs::remove_dir_all(&folder) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                Err(Error::path("remove", Path::new(&folder), &e))
            }
            _ => Ok(()),
        }
    }

    /// Deletes `branch` from `repo` when gh reports its pull request merged and the branch's last
    /// commit is in that pull request. The branch stays when it has no merged pull request, when
    /// it holds a commit the pull request lacks, and when gh fails: only a merged pull request
    /// proves the work is safe.
    fn delete_merged_branch(&self, deadline: Deadline, repo: &str, branch: &str) -> Result<()> {
        let Some(gh) = &self.gh else { return Ok(()) };
        if branch.is_empty() || branch.starts_with('-') {
            return Ok(());
        }
        let r = format!("refs/heads/{branch}");
        let exists = self.git(deadline, repo, &["show-ref", "--verify", "--quiet", &r]);
        if exists.is_err() {
            return Ok(()); // gone already
        }
        let head = match gh.pr_for_branch(deadline, repo, branch) {
            Ok(Some(pr)) if pr.state == gh::STATE_MERGED && is_oid(&pr.head_ref_oid) => {
                pr.head_ref_oid
            }
            _ => return Ok(()),
        };
        let merged = self.git(deadline, repo, &["merge-base", "--is-ancestor", &r, &head]);
        if merged.is_err() {
            // The branch has commits the pull request lacks, or the head is unknown here.
            return Ok(());
        }
        self.git(deadline, repo, &["branch", "--quiet", "-D", branch])?;
        Ok(())
    }
}

/// Reports whether `s` is a full commit ID, SHA-1 or SHA-256.
fn is_oid(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
