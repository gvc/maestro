//! Ports of the Go tests of `internal/launch`, one file per Go test file.

mod agents;
mod auto;
mod cleanup;
mod launch;
mod pr;
mod prompt;
mod recover;
mod review;
mod skill;
mod temp;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use jiff::ZonedDateTime;
use jiff::civil::date;
use jiff::tz::{Offset, TimeZone};
use tempfile::TempDir;

use super::{Launcher, Prompts};
use crate::exec::Deadline;
use crate::store::{Project, Status, Store, Task};
use crate::testkit::{self, Claude, Rex, git};

const CTX: Deadline = Deadline::NONE;

/// Where the launcher says maestro lives. Tests never run it.
const MAESTRO_BIN: &str = "/opt/maestro tools/maestro";

/// 2026-12-09 10:00 at -03:00.
fn fixed_now() -> ZonedDateTime {
    date(2026, 12, 9)
        .at(10, 0, 0, 0)
        .to_zoned_datetime(TimeZone::fixed(Offset::constant(-3)))
        .unwrap()
}

/// A store, a project in a real repository, the fakes and a launcher that uses them.
struct Env {
    store: Store,
    project: Project,
    rex: Rex,
    claude: Claude,
    launcher: Launcher,
    _home: TempDir,
    _repo: TempDir,
}

impl Env {
    fn new() -> Env {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::new(home.path());
        store.now = Some(Arc::new(fixed_now));
        let (repo_dir, repo) = testkit::git_repo();
        let project = Project {
            name: "maestro".into(),
            repo,
            prefix: "MAE".into(),
            ..Project::default()
        };
        let rex = Rex::new();
        let claude = Claude::new();
        let mut launcher = Launcher::new(store.clone(), rex.client(), MAESTRO_BIN);
        launcher.claude = claude.path.clone();
        launcher.user = "Dev".into();
        launcher.git_env = testkit::GIT_ENV.map(str::to_owned).to_vec();
        launcher.now = store.now.clone();
        Env {
            store,
            project,
            rex,
            claude,
            launcher,
            _home: home,
            _repo: repo_dir,
        }
    }

    fn task(&self, title: &str, description: &str, status: Status) -> Task {
        self.store
            .create(&self.project, title, description, status)
            .unwrap()
    }

    fn status(&self, id: &str) -> Status {
        self.store.get(id).unwrap().status
    }

    fn home(&self) -> String {
        self.store.home.to_str().unwrap().to_owned()
    }

    /// Returns the path of the worktree of MAE-1.
    fn worktree(&self) -> String {
        format!("{}/.claude/worktrees/MAE-1", self.project.repo)
    }
}

/// The default prompt of a task.
fn prompt(t: &Task, branch: &str, maestro: &str) -> String {
    let home = tempfile::tempdir().unwrap();
    Prompts::load(home.path()).unwrap().task(t, branch, maestro)
}

/// The default prompt of a task of the built-in project.
fn temp_prompt(t: &Task, folder: &str, maestro: &str) -> String {
    let home = tempfile::tempdir().unwrap();
    Prompts::load(home.path()).unwrap().temp(t, folder, maestro)
}

/// Writes `content` to the file `name` in the repository `dir` and commits it.
fn commit(dir: &str, name: &str, content: &str) {
    fs::write(Path::new(dir).join(name), content).unwrap();
    git(dir, &["add", name]);
    let message = format!("add {name}");
    git(
        dir,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-q",
            "-m",
            &message,
        ],
    );
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|&s| s.to_owned()).collect()
}
