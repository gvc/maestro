//! Reads and merges a task's pull request, and reads and changes issues, through the GitHub CLI.

pub mod issue;

use std::path::Path;
use std::process::Command;

use serde::Deserialize;

use crate::error::{Error, Result};
use crate::exec::{self, Deadline};
use crate::gojson::{self, or_default};

/// Runs the gh command. The default runs `gh` from `PATH`.
#[derive(Clone, Debug, Default)]
pub struct Client {
    /// The gh binary. Empty means `gh`, looked up in `PATH`.
    pub path: String,
    /// `NAME=VALUE` pairs added to the environment of every gh process.
    pub env: Vec<String>,
}

/// The [`Pr::state`] of an open pull request, as gh reports it.
pub const STATE_OPEN: &str = "OPEN";
/// The [`Pr::state`] of a pull request closed without a merge.
pub const STATE_CLOSED: &str = "CLOSED";
/// The [`Pr::state`] of a merged pull request.
pub const STATE_MERGED: &str = "MERGED";

/// The part of a pull request that maestro reads.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Pr {
    #[serde(deserialize_with = "or_default")]
    pub number: i64,
    /// [`STATE_OPEN`], [`STATE_CLOSED`] or [`STATE_MERGED`].
    #[serde(deserialize_with = "or_default")]
    pub state: String,
    #[serde(deserialize_with = "or_default")]
    pub url: String,
    #[serde(deserialize_with = "or_default")]
    pub title: String,
    #[serde(deserialize_with = "or_default")]
    pub is_draft: bool,
    #[serde(deserialize_with = "or_default")]
    pub base_ref_name: String,
    #[serde(deserialize_with = "or_default")]
    pub head_ref_name: String,
    /// The commit at the head of the pull request.
    #[serde(deserialize_with = "or_default")]
    pub head_ref_oid: String,
}

/// The `--json` fields of [`Pr`].
const PR_FIELDS: &str = "number,state,url,title,isDraft,baseRefName,headRefName,headRefOid";

/// What the review page shows of a pull request, besides its diff.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Detail {
    #[serde(deserialize_with = "or_default")]
    pub number: i64,
    /// As [`Pr::state`].
    #[serde(deserialize_with = "or_default")]
    pub state: String,
    #[serde(deserialize_with = "or_default")]
    pub url: String,
    #[serde(deserialize_with = "or_default")]
    pub title: String,
    /// The description, in Markdown.
    #[serde(deserialize_with = "or_default")]
    pub body: String,
    #[serde(deserialize_with = "or_default")]
    pub is_draft: bool,
    #[serde(deserialize_with = "or_default")]
    pub author: Author,
    #[serde(deserialize_with = "or_default")]
    pub base_ref_name: String,
    #[serde(deserialize_with = "or_default")]
    pub head_ref_name: String,
    /// As [`Pr::head_ref_oid`].
    #[serde(deserialize_with = "or_default")]
    pub head_ref_oid: String,
    #[serde(deserialize_with = "or_default")]
    pub additions: usize,
    #[serde(deserialize_with = "or_default")]
    pub deletions: usize,
    #[serde(deserialize_with = "or_default")]
    pub changed_files: usize,
}

impl Detail {
    /// The part that a check of the pull request reads too.
    pub fn pr(&self) -> Pr {
        Pr {
            number: self.number,
            state: self.state.clone(),
            url: self.url.clone(),
            title: self.title.clone(),
            is_draft: self.is_draft,
            base_ref_name: self.base_ref_name.clone(),
            head_ref_name: self.head_ref_name.clone(),
            head_ref_oid: self.head_ref_oid.clone(),
        }
    }
}

/// The GitHub user who opened a pull request.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Author {
    #[serde(deserialize_with = "or_default")]
    pub login: String,
}

/// The `--json` fields of [`Detail`].
const DETAIL_FIELDS: &str = "number,state,url,title,body,isDraft,author,baseRefName,headRefName,headRefOid,additions,deletions,changedFiles";

/// The `gh pr merge` option maestro merges with.
pub const MERGE_METHOD: &str = "--squash";

/// Starts the error gh prints when a branch has no pull request.
const NOT_FOUND: &str = "no pull requests found";

impl Client {
    /// Returns the pull request of `branch`, as `gh pr view` finds it from the repository in
    /// `dir`: the open one first, else the newest. `None` when the branch has none.
    pub fn pr_for_branch(&self, deadline: Deadline, dir: &str, branch: &str) -> Result<Option<Pr>> {
        if branch.is_empty() || branch.starts_with('-') {
            return Err(Error::other(format!(
                "gh: invalid branch {}",
                crate::error::quote(branch)
            )));
        }
        let out = match self.run(deadline, dir, &["pr", "view", branch, "--json", PR_FIELDS]) {
            Ok(out) => out,
            Err(e) if e.to_string().contains(NOT_FOUND) => return Ok(None),
            Err(e) => return Err(e),
        };
        let pr: Pr = gojson::decode(&out).map_err(|e| e.wrap("gh pr view: parse output"))?;
        if pr.number == 0 || pr.url.is_empty() {
            return Err(Error::other("gh pr view: no number or URL in output"));
        }
        Ok(Some(pr))
    }

    /// Returns what the review page shows of the pull request at `url`.
    pub fn detail(&self, deadline: Deadline, url: &str) -> Result<Detail> {
        check_url(url)?;
        let out = self.run(deadline, "", &["pr", "view", url, "--json", DETAIL_FIELDS])?;
        gojson::decode(&out).map_err(|e| e.wrap("gh pr view: parse output"))
    }

    /// Returns the unified diff of the pull request at `url`. GitHub refuses a very large one.
    pub fn diff(&self, deadline: Deadline, url: &str) -> Result<String> {
        check_url(url)?;
        let out = self.run(deadline, "", &["pr", "diff", url, "--color", "never"])?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// Merges the pull request at `url` with [`MERGE_METHOD`]. A non-empty `head_oid` makes
    /// GitHub refuse the merge when the head moved past it.
    pub fn merge(&self, deadline: Deadline, dir: &str, url: &str, head_oid: &str) -> Result<()> {
        check_url(url)?;
        let mut args = vec!["pr", "merge", url, MERGE_METHOD];
        if !head_oid.is_empty() {
            args.extend(["--match-head-commit", head_oid]);
        }
        self.run(deadline, dir, &args)?;
        Ok(())
    }

    /// Opens the pull request at `url` on GitHub, in the default browser.
    pub fn browse(&self, deadline: Deadline, url: &str) -> Result<()> {
        check_url(url)?;
        self.run(deadline, "", &["pr", "view", url, "--web"])?;
        Ok(())
    }

    /// Returns the absolute path of gh: [`Client::path`], or `gh` looked up in `PATH`.
    pub fn bin(&self) -> Result<String> {
        if !self.path.is_empty() {
            return exec::absolute(&self.path);
        }
        let found = exec::look_path("gh").map_err(|e| e.wrap("find gh"))?;
        exec::absolute(&found.to_string_lossy())
    }

    fn run(&self, deadline: Deadline, dir: &str, args: &[&str]) -> Result<Vec<u8>> {
        let path = if self.path.is_empty() {
            "gh"
        } else {
            &self.path
        };
        let mut cmd = Command::new(path);
        cmd.args(args);
        if !dir.is_empty() {
            cmd.current_dir(Path::new(dir));
            // Go sets PWD for a command with a directory and no environment of its own.
            if self.env.is_empty() {
                cmd.env("PWD", dir);
            }
        }
        exec::add_env(&mut cmd, &self.env);
        let failed = |msg: String| Error::other(format!("gh {} {}: {msg}", args[0], args[1]));
        let out = exec::output(&mut cmd, deadline).map_err(|e| failed(e.to_string()))?;
        if out.status.success() {
            return Ok(out.stdout);
        }
        let mut msg = exec::first_line(&out.stderr);
        if msg.is_empty() {
            msg = exec::exit_text(out.status);
        }
        Err(failed(msg))
    }
}

/// Refuses a URL that gh would read as an option, or as "the pull request of this branch".
fn check_url(url: &str) -> Result<()> {
    if url.is_empty() || url.starts_with('-') {
        return Err(Error::other(format!(
            "gh: invalid pull request URL {}",
            crate::error::quote(url)
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
