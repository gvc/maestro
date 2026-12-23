//! Helpers for the TUI tests, as `internal/tui/model_test.go` has them.

mod agent;
mod anim;
mod cyber;
mod dialog;
mod done;
mod golden;
mod help;
mod input;
mod issues;
mod keys;
mod launch;
mod list;
mod moves;
mod plugins;
mod pr;
mod project;
mod projects;
mod recover;
mod skills;
mod sleep;
mod spinner;
mod stats;
mod temp;
mod theme;
mod todoist;
mod write;

use jiff::ZonedDateTime;
use jiff::civil::date;
use jiff::tz::{Offset, TimeZone};
use ratatui::text::Line;
use std::sync::Arc;
use tempfile::TempDir;

use super::*;
use crate::store::{Config, Status, Store};
use crate::tui::text::width;
use crate::tui::theme::MARKER;
use crate::tui::view::{ADD_PROJECT_HINT, HELP_HINT};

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
        ..Config::default()
    };
    (dir, s, cfg)
}

/// Gives every project of `m` the grilling skill, as a check at [`fixed_now`] that found it.
pub(super) fn find_grilling(m: &mut Model) {
    for p in &m.config {
        let check = SkillCheck {
            found: vec!["grilling".into()],
            sought: vec!["grilling".into(), "junji".into()],
            err: None,
            at: fixed_now().timestamp(),
            repo: p.repo.clone(),
            claude_config_dir: p.claude_config_dir.clone(),
        };
        m.skills.insert(p.name.clone(), check);
    }
}

/// Sizes `m`, whose projects have the grilling skill, and runs its first load. The background
/// color request gets no answer, as from a terminal that does not report it.
pub(super) fn start(m: &mut Model, width: u16, height: u16) {
    m.now = Arc::new(fixed_now);
    find_grilling(m);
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

/// The key press that `k` names, as `ctrl+a`, `alt+left` or `x`.
pub(super) fn key(k: &str) -> Msg {
    let named = |name: &str| Key {
        name: name.into(),
        text: String::new(),
    };
    let mut chars = k.chars();
    Msg::Key(match (chars.next(), chars.next()) {
        (Some(c), None) => Key::typed(c),
        _ => named(k),
    })
}

/// Presses each key and drops what it starts.
pub(super) fn press(m: &mut Model, keys: &[&str]) {
    for k in keys {
        m.update(key(k));
    }
}

pub(super) fn type_text(m: &mut Model, s: &str) {
    for c in s.chars() {
        m.update(Msg::Key(Key::typed(c)));
    }
}

/// Runs `cmds`, and the commands that follow each message, until none is left. With `timer`
/// false, a refresh-timer read fails the test; with `timer` true, a timer that fires is dropped.
pub(super) fn run(m: &mut Model, cmds: Vec<Cmd>, timer: bool) {
    run_frames(m, cmds, timer, true);
}

/// [`run`]. With `play` false, the frame timer is dropped, so an animation stays at its first
/// frame; with `play` true, the first frame plays the rest of it at once.
pub(super) fn run_frames(m: &mut Model, cmds: Vec<Cmd>, timer: bool, play: bool) {
    let mut queue = std::collections::VecDeque::from(cmds);
    for _ in 0..500 {
        let Some(cmd) = queue.pop_front() else {
            return;
        };
        let msg = match cmd {
            Cmd::Run(work) => work(),
            Cmd::Exec(mut program, done) => {
                let status = program.status().unwrap();
                done((!status.success()).then(|| crate::exec::exit_text(status)))
            }
            Cmd::After(_, Msg::Tick) => {
                assert!(timer, "a write started a second refresh timer");
                continue;
            }
            // The idle motion of the cyber look never ends.
            Cmd::After(_, Msg::Idle) => continue,
            Cmd::After(_, msg) => msg,
            Cmd::Frame => {
                while play && m.animating() {
                    m.update(Msg::Frame);
                }
                continue;
            }
            Cmd::Quit | Cmd::QueryBackground => continue,
        };
        queue.extend(m.update(msg));
    }
    panic!("commands did not settle");
}

/// Presses one key and runs what it starts.
pub(super) fn press_run(m: &mut Model, k: &str) {
    let cmds = m.update(key(k));
    run(m, cmds, false);
}

/// Runs one store reload the way the timer does.
pub(super) fn refresh(m: &mut Model) {
    let mut cmds = m.update(Msg::Tick);
    let Some(Cmd::Run(load)) = cmds.pop() else {
        panic!("tick returned no load command");
    };
    let next = m.update(load());
    assert!(!next.is_empty(), "load did not schedule the next tick");
}

/// Plays the animations to their end.
pub(super) fn finish(m: &mut Model) {
    while m.animating() {
        m.update(Msg::Frame);
    }
}

/// The one screen line that starts with the selection marker.
pub(super) fn selected_line(m: &Model) -> String {
    let mut found: Vec<String> = screen(m)
        .into_iter()
        .filter(|l| l.starts_with(MARKER))
        .collect();
    assert_eq!(found.len(), 1, "want one selected line, got {found:?}");
    found.remove(0)
}

pub(super) fn not_on_screen(m: &Model, substr: &str) {
    let s = screen(m).join("\n");
    assert!(!s.contains(substr), "screen shows {substr:?}:\n{s}");
}

/// The lines below the rule.
pub(super) fn detail(m: &Model) -> Vec<String> {
    let lines = screen(m);
    lines[lines.len() - 4..].to_vec()
}

/// The start of the tabs row: the views, each padded by a space, then the gap before the project
/// filter.
pub(super) const VIEW_TABS: &str = " 1 Tasks   2 Backlog   3 Done   4 Stats   5 Projects   ";

/// The tabs line at `cells`: the views, the project filter, then, at the right end, the keys that
/// add a project and open the key help, or only the second one when both do not fit.
pub(super) fn tabs_row(filter: &str, cells: usize) -> String {
    let line = format!("{VIEW_TABS}/ {filter}");
    let mut hints = format!("{ADD_PROJECT_HINT}  {HELP_HINT}");
    if width(&line) + 2 + width(&hints) > cells {
        hints = HELP_HINT.into();
    }
    let pad = " ".repeat(cells - width(&line) - width(&hints));
    format!("{line}{pad}{hints}")
}

/// The screen line of the first line of the dialog's field `label`.
fn field_top(m: &Model, label: &str) -> usize {
    let left = m.dialog().expect("no dialog").title_at().0;
    let is_label = |l: &String| l.chars().skip(left).collect::<String>().starts_with(label);
    let lines = screen(m);
    let found = lines.iter().position(is_label);
    found.unwrap_or_else(|| panic!("no {label} in:\n{}", lines.join("\n"))) + 1
}

/// The lines of the dialog's field `label`, from edge to edge, without the blanks at the end. The
/// focused field has bright edges.
pub(super) fn field(m: &Model, label: &str) -> Vec<String> {
    let dialog = m.dialog().expect("no dialog");
    let i = m.form.kind.fields().iter().position(|f| f.label == label);
    let top = field_top(m, label);
    let lines = &screen(m)[top..top + dialog.rows[i.unwrap()]];
    let text = |l: &String| {
        let line = l.chars().skip(dialog.title_at().0);
        let line: String = line.take(dialog.value_cells() + 2).collect();
        line.trim_end().to_string()
    };
    lines.iter().map(text).collect()
}

/// The first line of the dialog's field `label`, between its edges and without the blanks.
pub(super) fn field_text(m: &Model, label: &str) -> String {
    let line = field(m, label).remove(0);
    line.trim_matches(['▌', '▐', ' ']).to_string()
}

/// Checks that the cursor shows after `x` columns of text, in line `y` of the field `label`.
pub(super) fn field_cursor_is(m: &Model, label: &str, x: usize, y: usize) {
    let (width, height) = m.size();
    let area = ratatui::layout::Rect::new(0, 0, width as u16, height as u16);
    let got = m.draw(area, &mut ratatui::buffer::Buffer::empty(area));
    let left = m.dialog().expect("no dialog").title_at().0 + 1;
    let want = ((left + x) as u16, (field_top(m, label) + y) as u16);
    assert_eq!(got, Some(want), "cursor in {label}");
}

pub(super) fn check_widths(m: &Model, cells: usize, height: usize) {
    let lines = screen(m);
    assert_eq!(lines.len(), height, "screen lines");
    for (i, l) in lines.iter().enumerate() {
        assert!(width(l) <= cells, "line {i} is over {cells} columns: {l:?}");
    }
}

/// Filters the views to project `name` through the `/` form.
pub(super) fn filter_to(m: &mut Model, name: &str) {
    press(m, &["/"]);
    type_text(m, name);
    press(m, &["enter"]);
    assert_eq!(m.filter, name, "typing {name:?}");
}
