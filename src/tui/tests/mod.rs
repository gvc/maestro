//! Helpers for the TUI tests, as `internal/tui/model_test.go` has them.

mod keys;
mod theme;

use jiff::ZonedDateTime;
use jiff::civil::date;
use jiff::tz::{Offset, TimeZone};
use ratatui::text::Line;
use std::sync::Arc;
use tempfile::TempDir;

use super::*;
use crate::store::{Config, Status, Store};

pub(super) fn fixed_now() -> ZonedDateTime {
    date(2026, 12, 8)
        .at(18, 30, 0, 0)
        .to_zoned_datetime(TimeZone::fixed(Offset::constant(-3)))
        .unwrap()
}

pub(super) fn project(name: &str, prefix: &str) -> Project {
    Project {
        name: name.into(),
        repo: format!("/r/{name}"),
        prefix: prefix.into(),
        ..Project::default()
    }
}

pub(super) fn maestro() -> Project {
    project("maestro", "MAE")
}

pub(super) fn workbench() -> Project {
    project("workbench", "WOR")
}

/// An empty store in a temporary home, its clock stopped at [`fixed_now`].
pub(super) fn new_store() -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Store::new(dir.path());
    s.now = Some(Arc::new(fixed_now));
    (dir, s)
}

pub(super) fn create(s: &Store, p: &Project, title: &str, status: Status) -> Task {
    s.create(p, title, "", status).unwrap()
}

/// One task in progress, two todo, one in backlog and one done, across two projects, plus a
/// configured project with no tasks.
pub(super) fn fixture() -> (TempDir, Store, Config) {
    let (dir, s) = new_store();
    create(&s, &maestro(), "Write the README", Status::Todo); // MAE-1
    create(&s, &maestro(), "Fix the login redirect", Status::InProgress); // MAE-2
    create(&s, &maestro(), "Try a dark theme", Status::Backlog); // MAE-3
    create(&s, &maestro(), "Ship v0", Status::Done); // MAE-4
    create(&s, &workbench(), "Clean the inbox", Status::Todo); // WOR-1
    let cfg = Config {
        projects: vec![maestro(), project("quiet", "QUI"), workbench()],
    };
    (dir, s, cfg)
}

/// Sizes `m` and runs its first load. The background color request gets no answer, as from a
/// terminal that does not report it.
pub(super) fn start(m: &mut Model, width: u16, height: u16) {
    m.now = Arc::new(fixed_now);
    m.update(Msg::Size(width, height));
    for cmd in m.init() {
        if let Cmd::Run(work) = cmd {
            m.update(work());
        }
    }
}

/// A loaded model at the given size.
pub(super) fn open(s: &Store, cfg: &Config, width: u16, height: u16) -> Model {
    let mut m = Model::new(s.clone(), cfg.clone(), "", None);
    start(&mut m, width, height);
    m
}

pub(super) fn plain(line: &Line) -> String {
    line.spans.iter().map(|s| s.content.as_ref()).collect()
}

/// The text of the screen's lines.
pub(super) fn screen(m: &Model) -> Vec<String> {
    m.screen().iter().map(plain).collect()
}

/// The index of the first line that contains `substr`.
pub(super) fn index_of(lines: &[String], substr: &str) -> usize {
    lines
        .iter()
        .position(|l| l.contains(substr))
        .unwrap_or_else(|| panic!("no line contains {substr:?} in:\n{}", lines.join("\n")))
}
