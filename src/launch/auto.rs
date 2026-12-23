//! `maestro start`: a launch that no key press asked for. A script, a scheduled job or another agent
//! runs it, so the project must allow it, and a limit keeps the agents from piling up.

use super::Launcher;
use crate::error::{Error, Result};
use crate::exec::Deadline;
use crate::plugin::{AUTO, Plugins};
use crate::store::{self, Launch, Project, Status};

/// What a repository needs before maestro starts agents in it by itself: its rules, one command for
/// every check, how to try the result, and what a reviewer looks for.
const GUIDES: [&str; 4] = ["AGENTS.md", "QA.md", "REVIEW.md", "scripts/agent-check"];

impl Launcher {
    /// Launches the task `id` of project `p` as [`Launcher::launch_with`] does with the plugin
    /// `auto`, whose rules make the agent work alone, and marks its record as started this way.
    ///
    /// `auto_agents` of the project is the number of such tasks that may be open at once. A task
    /// counts until it is done or asleep, so work that waits for the user's review counts too. At
    /// the limit nothing starts, and the task stays in its list. Nothing starts either in a
    /// repository that lacks one of [`GUIDES`]: an agent there could not judge its own work.
    pub fn launch_auto(&self, deadline: Deadline, p: &Project, id: &str) -> Result<Launch> {
        if p.archived {
            return Err(Error::other(format!("project {} is archived", p.name)));
        }
        if p.auto_agents <= 0 {
            return Err(Error::other(format!(
                "project {} lets only you launch tasks: set its auto_agents in {}",
                p.name,
                store::CONFIG_FILE
            )));
        }
        let settings = self.store.config()?.plugins;
        let plugins = Plugins::load(Some(&self.store.home), &settings);
        let Some(plugin) = plugins.get(AUTO) else {
            // A replacement of the user with an error leaves the built-in plugin, so it is off, or
            // another plugin has its key.
            return Err(Error::other(format!("the plugin {AUTO} is not on")));
        };
        let missing = self.missing_guides(deadline, p)?;
        if !missing.is_empty() {
            return Err(Error::other(format!(
                "the repository of project {} has no {} on its default branch, as of the last fetch: launch {id} yourself",
                p.name,
                missing.join(", ")
            )));
        }
        let _lock = self.store.lock_start(deadline)?;
        let open = self.auto_tasks(p)?;
        // The task itself can be open already: the launch then says so.
        if !open.iter().any(|open| open == id) && open.len() as i64 >= p.auto_agents {
            return Err(Error::other(format!(
                "{id} stays in its list: {} of {} started tasks of project {} are open: {}",
                open.len(),
                p.auto_agents,
                p.name,
                open.join(", ")
            )));
        }
        self.start(deadline, p, id, Some(plugin), true)
    }

    /// The files of [`GUIDES`] that the default branch of `p`'s repository lacks, as the last fetch
    /// left it. The built-in project has no repository, so it lacks none.
    fn missing_guides(&self, deadline: Deadline, p: &Project) -> Result<Vec<&'static str>> {
        if p.is_temp() {
            return Ok(Vec::new());
        }
        let origin = "refs/remotes/origin/HEAD";
        let has_origin = self.git(
            deadline,
            &p.repo,
            &["rev-parse", "--verify", "--quiet", origin],
        );
        let from = if has_origin.is_ok() { origin } else { "HEAD" };
        let mut args = vec!["ls-tree", "--name-only", from, "--"];
        args.extend(GUIDES);
        let found = self.git(deadline, &p.repo, &args)?;
        let found = String::from_utf8_lossy(&found);
        Ok(GUIDES
            .into_iter()
            .filter(|guide| !found.lines().any(|line| line == *guide))
            .collect())
    }

    /// The tasks of project `p` that `maestro start` launched and that are neither done nor asleep.
    fn auto_tasks(&self, p: &Project) -> Result<Vec<String>> {
        let (launches, err) = self.store.launches();
        if let Some(err) = err {
            // A record that cannot be read may be one of them.
            return Err(err);
        }
        let done = |id: &str| {
            let task = self.store.get(id);
            task.is_ok_and(|t| t.status == Status::Done)
        };
        Ok(launches
            .into_iter()
            .filter(|rec| rec.project == p.name && rec.auto && !rec.asleep && !done(&rec.id))
            .map(|rec| rec.id)
            .collect())
    }
}
