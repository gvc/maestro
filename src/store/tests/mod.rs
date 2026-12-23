//! Ports of the Go tests of `internal/store`, one file per Go test file, the tables that pin the
//! store's output to Go's, and the tests that every back-end must pass.

mod agent;
mod backend;
mod config;
mod differential;
mod draft;
mod github;
mod launch;
mod lock;
mod look;
mod moves;
mod project;
mod store;
mod task;
mod todoist;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jiff::civil::date;
use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, ZonedDateTime};
use tempfile::TempDir;

use super::{
    AgentCli, AgentState, Backend, Clock, Config, PROJECTS_DIR, Project, Store, TaskBackend,
};
use crate::error::{Error, Result};
use crate::testkit::github::Github;
use crate::testkit::todoist::Todoist;

/// 2026-12-08 18:30 at -03:00, the clock of every store test.
fn fixed_now() -> ZonedDateTime {
    date(2026, 12, 8)
        .at(18, 30, 0, 0)
        .to_zoned_datetime(TimeZone::fixed(Offset::constant(-3)))
        .unwrap()
}

/// Returns a store in a new temporary home, its clock at [`fixed_now`]. The home lives as long
/// as the returned directory.
fn new_test_store() -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Store::new(dir.path());
    s.now = Some(Arc::new(fixed_now));
    (dir, s)
}

/// Returns the built-in project of store `s`, as its config has it without an entry.
fn temp_project(s: &Store) -> Project {
    Project {
        name: super::TEMP_PROJECT.into(),
        repo: super::temp_dir(&s.home),
        prefix: super::TEMP_PREFIX.into(),
        ..Project::default()
    }
}

/// Returns the projects of [`github_store`].
fn github_projects() -> [Project; 2] {
    [("maestro", "MAE"), ("workbench", "WOR")].map(|(name, prefix)| Project {
        name: name.into(),
        repo: "/repo".into(),
        prefix: prefix.into(),
        backend: Backend::Github,
        issues_repo: format!("gvc/{name}"),
        ..Project::default()
    })
}

/// Returns a store whose projects `maestro` and `workbench` have their new tasks in the issues of a
/// fake GitHub.
fn github_store() -> (TempDir, Github, Store) {
    let (home, mut s) = new_test_store();
    let hub = Github::new(&["gvc/maestro", "gvc/workbench"]);
    s.gh = hub.client();
    s.open_backends(&Config {
        projects: github_projects().into(),
        ..Config::default()
    });
    (home, hub, s)
}

/// Returns the projects of [`todoist_store`].
fn todoist_projects() -> [Project; 2] {
    [("maestro", "MAE", "P1"), ("workbench", "WOR", "P2")].map(|(name, prefix, id)| Project {
        name: name.into(),
        repo: "/repo".into(),
        prefix: prefix.into(),
        backend: Backend::Todoist,
        todoist_project: id.into(),
        ..Project::default()
    })
}

/// Returns a store whose projects `maestro` and `workbench` have their new tasks in a fake Todoist.
fn todoist_store() -> (TempDir, Todoist, Store) {
    let (home, mut s) = new_test_store();
    let hub = Todoist::new(&["P1", "P2"]);
    s.todoist = hub.client();
    s.open_backends(&Config {
        projects: todoist_projects().into(),
        ..Config::default()
    });
    (home, hub, s)
}

/// Copies a fixture file into the store as the task `id`.
fn put_fixture(s: &Store, project: &str, id: &str, fixture: &str) -> PathBuf {
    let data = fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(fixture),
    )
    .unwrap();
    let dir = s.home.join(PROJECTS_DIR).join(project);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{id}.md"));
    fs::write(&path, data).unwrap();
    path
}

/// Returns a clock that always says `t`.
fn clock_at(t: ZonedDateTime) -> Clock {
    Arc::new(move || t.clone())
}

/// Returns [`fixed_now`] plus `seconds`.
fn fixed_now_plus(seconds: i64) -> ZonedDateTime {
    fixed_now()
        .checked_add(SignedDuration::from_secs(seconds))
        .unwrap()
}

fn read_file(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap()
}

fn maestro_project() -> Project {
    Project {
        name: "maestro".into(),
        repo: "/repo".into(),
        prefix: "MAE".into(),
        ..Project::default()
    }
}

/// Returns `s` with the first `from` replaced by `to`, as Go's `bytes.Replace(s, from, to, 1)`.
fn replace_once(s: &[u8], from: &str, to: &str) -> Vec<u8> {
    let text = String::from_utf8(s.to_vec()).unwrap();
    text.replacen(from, to, 1).into_bytes()
}
