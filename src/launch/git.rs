//! The git work of a launch: worktrees, branch names and the branches recorded for each task.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use super::Launcher;
use crate::error::{Error, Result, quote};
use crate::exec::{self, Deadline};
use crate::filepath;

/// One entry of `git worktree list --porcelain`.
pub(super) struct Worktree {
    pub path: String,
    /// Without `refs/heads/`; empty when detached.
    pub branch: String,
}

/// The remote whose default branch new branches start from.
const ORIGIN: &str = "origin";

/// Bounds the fetch of origin, and the query of its default branch, at a launch.
const FETCH_TIMEOUT: Duration = Duration::from_secs(60);

/// The most names [`Launcher::new_branch_name`] tries.
const MAX_BRANCH_TRIES: usize = 100;

/// Returns the local git config key, in a project repository, that records the branches of task
/// `id`, as in `maestro.MAE-12.branch`. Git keeps the case of the ID.
pub(super) fn branch_key(id: &str) -> String {
    format!("maestro.{id}.branch")
}

impl Launcher {
    /// Runs git in `repo` and returns its stdout.
    pub(super) fn git(&self, deadline: Deadline, repo: &str, args: &[&str]) -> Result<Vec<u8>> {
        self.run_git(deadline, repo, false, args)
    }

    /// Runs a git command that talks to a remote, such as fetch. It never waits for a password:
    /// `GIT_TERMINAL_PROMPT=0` stops git's own prompts, and a new session with no controlling
    /// terminal stops ssh's. A prompt would draw over the TUI and wait for keys that the TUI
    /// reads.
    fn git_remote(&self, deadline: Deadline, repo: &str, args: &[&str]) -> Result<Vec<u8>> {
        self.run_git(deadline, repo, true, args)
    }

    fn run_git(
        &self,
        deadline: Deadline,
        repo: &str,
        remote: bool,
        args: &[&str],
    ) -> Result<Vec<u8>> {
        let mut cmd = Command::new("git");
        cmd.args(["-C", repo]).args(args);
        exec::add_env(&mut cmd, &self.git_env);
        let out = if remote {
            cmd.env("GIT_TERMINAL_PROMPT", "0");
            // SAFETY: setsid is async-signal-safe and touches no memory of this process, so it
            // may run between fork and exec. It fails only for a group leader, which a child
            // just forked is not.
            unsafe {
                cmd.pre_exec(|| {
                    libc::setsid();
                    Ok(())
                });
            }
            // At the deadline git is killed, but ssh may still hold its output open: stop
            // waiting for it.
            exec::output_with_wait_delay(&mut cmd, deadline, Duration::from_secs(1))
        } else {
            exec::output(&mut cmd, deadline)
        };
        let failed = |msg: String| Error::other(format!("git {}: {msg}", args[0]));
        let out = out.map_err(|e| failed(e.to_string()))?;
        if out.status.success() {
            return Ok(out.stdout);
        }
        let mut msg = exec::first_line(&out.stderr);
        if msg.is_empty() {
            msg = exec::exit_text(out.status);
        }
        Err(failed(msg))
    }

    pub(super) fn worktrees(&self, deadline: Deadline, repo: &str) -> Result<Vec<Worktree>> {
        let out = self.git(deadline, repo, &["worktree", "list", "--porcelain"])?;
        let mut wts: Vec<Worktree> = Vec::new();
        for line in String::from_utf8_lossy(&out).split('\n') {
            if let Some(path) = line.strip_prefix("worktree ") {
                wts.push(Worktree {
                    path: path.to_owned(),
                    branch: String::new(),
                });
            } else if let (Some(r), Some(last)) = (line.strip_prefix("branch "), wts.last_mut()) {
                last.branch = r.strip_prefix("refs/heads/").unwrap_or(r).to_owned();
            }
        }
        Ok(wts)
    }

    /// Returns the branch checked out in a worktree at `path` for task `id`, making it when
    /// needed:
    ///
    /// - a worktree of `repo` already at `path` is kept with its branch;
    /// - else the task's branch recorded in `repo`'s git config, when it still exists, is checked
    ///   out in a new worktree, as it is;
    /// - else a new branch is created from the default branch of origin, fetched first, or from
    ///   `repo`'s HEAD when `repo` has no origin (see [`Launcher::start_point`]). It is named
    ///   `base` or, when that name is taken, `base-2`, `base-3` and so on.
    ///
    /// The branch is then recorded under [`branch_key`] in `repo`'s local git config. The key
    /// keeps every branch the task got, the current one last, and stays when a branch is deleted,
    /// so no later task gets that name.
    pub(super) fn ensure_worktree(
        &self,
        deadline: Deadline,
        repo: &str,
        path: &str,
        id: &str,
        base: &str,
    ) -> Result<String> {
        let wts = self.worktrees(deadline, repo)?;
        let records = self.branch_records(deadline, repo)?;
        let own: &[String] = records.get(id).map_or(&[], Vec::as_slice);
        if let Some(wt) = wts.iter().find(|wt| same_path(&wt.path, path)) {
            if wt.branch.is_empty() {
                return Err(Error::other(format!(
                    "worktree {path} has no branch checked out"
                )));
            }
            self.record_branch(deadline, repo, id, own, &wt.branch)?;
            return Ok(wt.branch.clone());
        }
        match fs::symlink_metadata(path) {
            Ok(_) => {
                return Err(Error::other(format!(
                    "{path} exists and is not a worktree of {repo}"
                )));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(Error::path("lstat", Path::new(path), &e)),
        }
        if let Some(last) = own.last() {
            let r = format!("refs/heads/{last}");
            let exists = self.git(deadline, repo, &["show-ref", "--verify", "--quiet", &r]);
            if exists.is_ok() {
                self.git(deadline, repo, &["worktree", "add", "--quiet", path, last])?;
                return Ok(last.clone());
            }
        }
        let start = self.start_point(deadline, repo)?;
        // Read after the fetch, so the names see branches pushed from other clones.
        let refs = self.git(
            deadline,
            repo,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/heads",
                "refs/remotes",
            ],
        )?;
        let refs = String::from_utf8_lossy(&refs);
        let refs: Vec<&str> = refs.split_whitespace().collect();
        let branch = self.new_branch_name(deadline, repo, base, &records, &refs)?;
        // --no-track: a branch made from origin's main must not get it as its upstream, or a
        // plain git push could push to main.
        self.git(
            deadline,
            repo,
            &[
                "worktree",
                "add",
                "--quiet",
                "--no-track",
                "-b",
                &branch,
                path,
                &start,
            ],
        )?;
        self.record_branch(deadline, repo, id, own, &branch)?;
        Ok(branch)
    }

    /// Returns the commit a new branch of `repo` starts from. When `repo` has an origin remote,
    /// this fetches it and returns its default branch, the target of `refs/remotes/origin/HEAD`,
    /// so the branch holds the work merged on origin even when the local main is behind. Without
    /// origin, the branch starts from `repo`'s HEAD.
    ///
    /// When the fetch fails, this fetches the default branch alone: a configured refspec that names
    /// one branch, as in a single-branch clone, fails the whole fetch once origin deletes that
    /// branch. If that fails too, the error of the first fetch is returned: a branch from a stale
    /// commit would go unnoticed.
    fn start_point(&self, deadline: Deadline, repo: &str) -> Result<String> {
        let remotes = self.git(deadline, repo, &["remote"])?;
        if !String::from_utf8_lossy(&remotes)
            .split_whitespace()
            .any(|r| r == ORIGIN)
        {
            return Ok("HEAD".into());
        }
        let fetch = deadline.within(FETCH_TIMEOUT);
        match self.git_origin(fetch, repo, &["fetch", "--quiet", ORIGIN]) {
            Ok(()) => self.default_branch(deadline, fetch, repo),
            // Both fetches share one time limit, so after a timeout the second one fails at once.
            Err(first) => self
                .fetch_default_branch(deadline, fetch, repo)
                .map_err(|_| first),
        }
    }

    /// Runs a git command that talks to origin, within the time limit `fetch`.
    fn git_origin(&self, fetch: Deadline, repo: &str, args: &[&str]) -> Result<()> {
        match self.git_remote(fetch, repo, args) {
            Err(_) if fetch.passed() => Err(Error::other(format!(
                "git {}: {ORIGIN} did not answer in 1m0s",
                args[0]
            ))),
            result => result.map(drop),
        }
    }

    /// Returns the target of `refs/remotes/origin/HEAD`, such as `refs/remotes/origin/main`.
    fn default_branch(&self, deadline: Deadline, fetch: Deadline, repo: &str) -> Result<String> {
        let head = format!("refs/remotes/{ORIGIN}/HEAD");
        let query = ["symbolic-ref", "--quiet", &head];
        let found = match self.git(deadline, repo, &query) {
            Ok(found) => found,
            Err(_) => {
                // git clone sets origin/HEAD, but a remote added later may lack it: ask origin.
                let context = format!("find the default branch of {ORIGIN}");
                self.git_origin(fetch, repo, &["remote", "set-head", ORIGIN, "--auto"])
                    .map_err(|e| e.wrap(&context))?;
                self.git(deadline, repo, &query)
                    .map_err(|e| e.wrap(&context))?
            }
        };
        Ok(String::from_utf8_lossy(&found).trim().to_owned())
    }

    /// Fetches only the default branch of origin, whatever refspecs `repo` configures, and
    /// returns its remote-tracking branch.
    fn fetch_default_branch(
        &self,
        deadline: Deadline,
        fetch: Deadline,
        repo: &str,
    ) -> Result<String> {
        let tracking = self.default_branch(deadline, fetch, repo)?;
        let name = tracking
            .strip_prefix(&format!("refs/remotes/{ORIGIN}/"))
            .ok_or_else(|| Error::other(format!("{tracking} is not a branch of {ORIGIN}")))?;
        let refspec = format!("+refs/heads/{name}:{tracking}");
        self.git_origin(fetch, repo, &["fetch", "--quiet", ORIGIN, &refspec])?;
        Ok(tracking)
    }

    /// Returns the branches that `repo`'s local git config records for each task, by task ID,
    /// oldest first.
    fn branch_records(
        &self,
        deadline: Deadline,
        repo: &str,
    ) -> Result<BTreeMap<String, Vec<String>>> {
        let out = self.git(deadline, repo, &["config", "--local", "--null", "--list"])?;
        let mut records: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for entry in String::from_utf8_lossy(&out).split('\0') {
            let Some((key, value)) = entry.split_once('\n') else {
                continue;
            };
            // git prints the section and the variable name in lower case.
            let id = key
                .strip_prefix("maestro.")
                .and_then(|k| k.strip_suffix(".branch"));
            if let Some(id) = id.filter(|_| !value.is_empty()) {
                records
                    .entry(id.to_owned())
                    .or_default()
                    .push(value.to_owned());
            }
        }
        Ok(records)
    }

    /// Adds `branch` to the branches of task `id` in `repo`'s local git config, unless it is the
    /// last of `own`, the branches recorded already.
    fn record_branch(
        &self,
        deadline: Deadline,
        repo: &str,
        id: &str,
        own: &[String],
        branch: &str,
    ) -> Result<()> {
        if own.last().is_some_and(|last| last == branch) {
            return Ok(());
        }
        let key = branch_key(id);
        self.git(
            deadline,
            repo,
            &["config", "--local", "--add", &key, branch],
        )?;
        Ok(())
    }

    /// Returns the first of `base`, `base-2`, `base-3` and so on that is free: no task recorded
    /// it, it clashes with none of `refs` (see [`ref_taken`]), and gh finds no pull request for
    /// it.
    fn new_branch_name(
        &self,
        deadline: Deadline,
        repo: &str,
        base: &str,
        records: &BTreeMap<String, Vec<String>>,
        refs: &[&str],
    ) -> Result<String> {
        self.git(deadline, repo, &["check-ref-format", "--branch", base])
            .map_err(|e| e.wrap(format_args!("branch name {}", quote(base))))?;
        let recorded: BTreeSet<&String> = records.values().flatten().collect();
        for i in 1..=MAX_BRANCH_TRIES {
            let name = if i > 1 {
                format!("{base}-{i}")
            } else {
                base.to_owned()
            };
            if !recorded.contains(&name)
                && !ref_taken(refs, &name)
                && !self.has_pr(deadline, repo, &name)
            {
                return Ok(name);
            }
        }
        Err(Error::other(format!(
            "no free branch name from {base} to {base}-{MAX_BRANCH_TRIES}"
        )))
    }

    /// Reports whether gh finds a pull request, in any state, for the branch `name`. gh pr view
    /// finds pull requests by branch name, merged ones too, so a task on the branch of an old
    /// merged pull request would look merged at once. When gh is not set up or fails, as in a
    /// repository that is not on GitHub, this is false.
    fn has_pr(&self, deadline: Deadline, repo: &str, name: &str) -> bool {
        self.gh
            .as_ref()
            .is_some_and(|gh| matches!(gh.pr_for_branch(deadline, repo, name), Ok(Some(_))))
    }
}

/// Reports whether a new branch name clashes with one of `refs`, the full names of the local and
/// remote-tracking branches: a local branch of that name or under it (`name/...`), or a
/// remote-tracking branch that ends in it or has it as a folder. The test on remote-tracking
/// branches cannot tell where the remote's name ends, so it errs toward taken.
fn ref_taken(refs: &[&str], name: &str) -> bool {
    let (under, end, folder) = (format!("{name}/"), format!("/{name}"), format!("/{name}/"));
    refs.iter().any(|r| match r.strip_prefix("refs/heads/") {
        Some(b) => b == name || b.starts_with(&under),
        None => r.ends_with(&end) || r.contains(&folder),
    })
}

/// Reports whether `a` and `b` name the same file, after resolving symlinks when they exist.
pub(super) fn same_path(a: &str, b: &str) -> bool {
    let resolve = |p: &str| {
        fs::canonicalize(p)
            .map(|r| r.to_string_lossy().into_owned())
            .unwrap_or_else(|_| filepath::clean(p))
    };
    resolve(a) == resolve(b)
}
