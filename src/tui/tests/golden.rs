//! The golden screens of `tests/golden/`, which the Go TUI wrote first. Each state's recipe is its
//! doc comment in `internal/tui/golden_test.go`.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use tempfile::TempDir;

use super::cyber::cyber_fixture;
use super::launch::{Fake, pr12};
use super::recover::{record, set_agent};
use super::stats::{FakeUsage, stats_config, stats_reports};
use super::*;
use crate::launch::Check;
use crate::store::{Cleanup, Launch, RexPane};
use crate::tui::theme::Theme;

const SIZES: [(u16, u16); 3] = [(80, 24), (60, 20), (120, 40)];

/// A state: its model, and the temporary home that the model reads.
type State = (TempDir, Model);

type Build = fn((u16, u16)) -> State;

/// Sizes a model, runs its first read and every command that follows.
fn begin(
    dir: TempDir,
    s: &Store,
    cfg: Config,
    launcher: Option<Arc<Fake>>,
    size: (u16, u16),
) -> State {
    let launcher = launcher.map(|f| f as Arc<dyn Launcher>);
    let mut m = Model::new(s.clone(), cfg, "", launcher);
    m.now = Arc::new(fixed_now);
    find_grilling(&mut m);
    m.update(Msg::Size(size.0, size.1));
    let cmds = m.init();
    run(&mut m, cmds, true);
    (dir, m)
}

fn keys(state: &mut State, keys: &[&str]) {
    for k in keys {
        let cmds = state.1.update(key(k));
        run(&mut state.1, cmds, true);
    }
}

fn plain_fixture(size: (u16, u16), pressed: &[&str]) -> State {
    let (dir, s, cfg) = fixture();
    let mut state = begin(dir, &s, cfg, None, size);
    keys(&mut state, pressed);
    state
}

fn tasks(size: (u16, u16)) -> State {
    plain_fixture(size, &[])
}

fn backlog(size: (u16, u16)) -> State {
    plain_fixture(size, &["2"])
}

fn done(size: (u16, u16)) -> State {
    plain_fixture(size, &["3"])
}

fn scrolled(size: (u16, u16)) -> State {
    let (dir, s, cfg) = fixture();
    for i in 1..=40 {
        let title = format!("Scroll task {i:02}");
        create(&s, &workbench(), &title, Status::Todo);
    }
    let mut state = begin(dir, &s, cfg, None, size);
    press(&mut state.1, &["down"; 50]);
    state
}

fn filter(size: (u16, u16)) -> State {
    let mut state = plain_fixture(size, &[]);
    filter_to(&mut state.1, "maestro");
    state
}

fn empty(size: (u16, u16)) -> State {
    let (_, _, cfg) = fixture();
    let (dir, s) = new_store();
    begin(dir, &s, cfg, None, size)
}

fn error(size: (u16, u16)) -> State {
    let (dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    f.calls().err = Some("rex new: server not running".into());
    let mut state = begin(dir, &s, cfg, Some(f), size);
    keys(&mut state, &["down", "enter"]);
    state
}

fn task_form(size: (u16, u16)) -> State {
    let mut state = plain_fixture(size, &[]);
    press(&mut state.1, &["n"]);
    type_text(
        &mut state.1,
        "Port the task store to Rust and keep every file it writes the same as the Go store writes it",
    );
    press(&mut state.1, &["tab"]);
    type_text(
        &mut state.1,
        "Read the Go store first. Task files keep their front matter keys in the same order, \
         comments keep their time stamps with the local offset, and a hand-written file still parses. \
         Run the old and the new binary on one home and compare the files.",
    );
    state
}

fn project_form(size: (u16, u16)) -> State {
    let mut state = plain_fixture(size, &["N"]);
    type_text(&mut state.1, "new-app");
    state
}

fn move_form(size: (u16, u16)) -> State {
    let mut state = plain_fixture(size, &[]);
    press(&mut state.1, &["down", "P"]);
    state
}

fn filter_form(size: (u16, u16)) -> State {
    let mut state = plain_fixture(size, &[]);
    press(&mut state.1, &["/"]);
    type_text(&mut state.1, "wor");
    state
}

fn help(size: (u16, u16)) -> State {
    let mut state = plain_fixture(size, &[]);
    press(&mut state.1, &["?"]);
    state
}

/// The fixture with an agent in each state: MAE-2 working, MAE-1 waiting, WOR-1 ready, MAE-5
/// stopped with 2 uncommitted files, and MAE-6 todo. The fake reports every other agent running.
fn agents_fixture(size: (u16, u16)) -> State {
    let (dir, s, cfg) = fixture();
    create(
        &s,
        &maestro(),
        "Resume the stopped agent",
        Status::InProgress,
    ); // MAE-5
    create(&s, &maestro(), "Grill the plan", Status::Todo); // MAE-6
    set_agent(&s, "MAE-2", "working");
    set_agent(&s, "MAE-1", "waiting");
    set_agent(&s, "WOR-1", "ready");
    record(&s, "MAE-5", 5, Cleanup::default());
    let f = Arc::new(Fake::new(&s));
    let stopped = Check {
        changes: 2,
        ..Check::default()
    };
    f.calls().stopped.insert("maestro/MAE-5".into(), stopped);
    begin(dir, &s, cfg, Some(f), size)
}

fn select(state: &mut State, id: &str) {
    for _ in 0..10 {
        if selected_line(&state.1).contains(&format!("{id} ")) {
            return;
        }
        keys(state, &["down"]);
    }
    panic!("{id} is not in the list");
}

/// Down to MAE-6 and enter, with the launch not returned yet.
fn agents(size: (u16, u16)) -> State {
    let mut state = agents_fixture(size);
    select(&mut state, "MAE-6");
    state.1.update(key("enter"));
    state
}

fn stopped(size: (u16, u16)) -> State {
    let mut state = agents_fixture(size);
    select(&mut state, "MAE-5");
    state
}

/// MAE-5 put to sleep.
fn sleeping(size: (u16, u16)) -> State {
    let mut state = stopped(size);
    keys(&mut state, &["s", "up"]); // back to MAE-5 from the task below it
    state
}

/// The fixture with MAE-2 launched and selected, its PR open, unless `edit` changes the store or
/// the fake.
fn pr_fixture(size: (u16, u16), edit: fn(&Fake)) -> State {
    let (dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    f.calls().prs.insert("maestro/MAE-2".into(), pr12());
    s.create_launch(&Launch {
        project: "maestro".into(),
        id: "MAE-2".into(),
        worktree: "/r/maestro/.claude/worktrees/MAE-2".into(),
        branch: "dev/mae-2-fix".into(),
        rex: RexPane {
            session: "session:1".into(),
            tab: "window:1".into(),
            pane: "block:1".into(),
        },
        ..Launch::default()
    })
    .unwrap();
    edit(&f);
    begin(dir, &s, cfg, Some(f), size)
}

fn pr(size: (u16, u16)) -> State {
    pr_fixture(size, |_| {})
}

fn merge(size: (u16, u16)) -> State {
    let mut state = pr_fixture(size, |_| {});
    keys(&mut state, &["m"]);
    state
}

/// The merge of MAE-2's PR, which has not returned.
fn merging(size: (u16, u16)) -> State {
    let mut state = merge(size);
    press(&mut state.1, &["y"]);
    state
}

/// MAE-2 done before the start, so its cleanup runs at once, then down to it.
fn cleanup_kept(size: (u16, u16)) -> State {
    let mut state = pr_fixture(size, |f| {
        f.store.set_status("MAE-2", Status::Done).unwrap();
        f.calls().kept = "uncommitted changes in 2 files".into();
    });
    select(&mut state, "MAE-2");
    state
}

fn cleanup_failed(size: (u16, u16)) -> State {
    let mut state = pr_fixture(size, |f| {
        f.store.set_status("MAE-2", Status::Done).unwrap();
        f.calls().clean_err = Some("rex window close: server not running".into());
    });
    select(&mut state, "MAE-2");
    state
}

/// The fixture with user home /h, the config of `stats_config`, and a usage reader that returns
/// `stats_reports`, with /h/.claude for projects that set no Claude dir. Then 4.
fn stats(size: (u16, u16)) -> State {
    let (dir, mut s, _) = fixture();
    s.user_home = "/h".into();
    let f = Arc::new(FakeUsage::new(stats_reports()));
    let mut m = Model::new(s, stats_config(), "", None).with_usage(f, "/h/.claude");
    m.now = Arc::new(fixed_now);
    m.update(Msg::Size(size.0, size.1));
    let cmds = m.init();
    run(&mut m, cmds, true);
    let mut state = (dir, m);
    keys(&mut state, &["4"]);
    state
}

/// The fixture with user home /r, an agent setup for maestro, and the archived project old-app. Then
/// 5.
fn projects(size: (u16, u16)) -> State {
    let (dir, mut s, mut cfg) = fixture();
    s.user_home = "/r".into();
    cfg.projects[0].claude_config_dir = "/r/.claude-work".into();
    cfg.projects[0].permission_mode = "acceptEdits".into();
    cfg.projects.insert(
        1,
        Project {
            archived: true,
            ..project("old-app", "OLD")
        },
    );
    let mut state = begin(dir, &s, cfg, None, size);
    keys(&mut state, &["5"]);
    state
}

fn edit_form(size: (u16, u16)) -> State {
    let mut state = projects(size);
    press(&mut state.1, &["e"]);
    state
}

/// The states, by name. A state whose golden file is pending has no builder yet.
const STATES: [(&str, Build); 23] = [
    ("tasks", tasks),
    ("backlog", backlog),
    ("done", done),
    ("scrolled", scrolled),
    ("filter", filter),
    ("empty", empty),
    ("error", error),
    ("task-form", task_form),
    ("project-form", project_form),
    ("move-form", move_form),
    ("filter-form", filter_form),
    ("help", help),
    ("agents", agents),
    ("stopped", stopped),
    ("sleeping", sleeping),
    ("pr", pr),
    ("merge", merge),
    ("merging", merging),
    ("cleanup-kept", cleanup_kept),
    ("cleanup-failed", cleanup_failed),
    ("stats", stats),
    ("projects", projects),
    ("edit-form", edit_form),
];

/// The screen as a golden file holds it: no styles, no spaces at the ends of lines.
fn golden_text(m: &Model) -> String {
    screen(m)
        .iter()
        .map(|l| format!("{}\n", l.trim_end_matches(' ')))
        .collect()
}

/// Compares the screens of `states` with the files of `tests/<dir>/`, after `change`. Each file
/// must be a state that is built or still pending.
fn check_screens(dir: &str, states: &[(&str, Build)], pending: &[&str], change: fn(&mut Model)) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(dir);
    let mut wrong = Vec::new();
    for (name, build) in states {
        assert!(!pending.contains(name), "{name} is built but pending");
        for size in SIZES {
            let file = format!("{name}-{}x{}.txt", size.0, size.1);
            let (_dir, mut m) = build(size);
            change(&mut m);
            check_widths(&m, size.0.into(), size.1.into());
            let got = golden_text(&m);
            let want = fs::read_to_string(dir.join(&file)).unwrap_or_default();
            if got != want {
                wrong.push(format!("{file}:\n{got}\nwant\n{want}"));
            }
        }
    }
    assert!(wrong.is_empty(), "screens differ:\n{}", wrong.join("\n"));

    for entry in fs::read_dir(&dir).unwrap() {
        let file = entry.unwrap().file_name().into_string().unwrap();
        let name = file.rsplit_once('-').unwrap().0;
        assert!(
            states.iter().any(|(n, _)| *n == name) || pending.contains(&name),
            "{file} is no golden state"
        );
    }
}

#[test]
fn test_golden_screens() {
    let pending = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden-pending.txt");
    let pending = fs::read_to_string(pending).unwrap();
    let pending: Vec<&str> = pending.lines().collect();
    check_screens("golden", &STATES, &pending, |_| {});
}

fn checklists(size: (u16, u16)) -> State {
    let (dir, s, cfg) = cyber_fixture();
    begin(dir, &s, cfg, None, size)
}

/// The states of the cyber look that differ in their layout.
const CYBER_STATES: [(&str, Build); 9] = [
    ("checklists", checklists),
    ("scrolled", scrolled),
    ("empty", empty),
    ("error", error),
    ("task-form", task_form),
    ("help", help),
    ("merge", merge),
    ("stats", stats),
    ("projects", projects),
];

/// The cyber look at rest, as it is without focus.
#[test]
fn test_cyber_golden_screens() {
    check_screens("golden-cyber", &CYBER_STATES, &[], |m| {
        m.cyber.on = true;
        m.cyber.effects.clear();
        m.theme = Theme::cyber(true);
        m.update(Msg::Paste(String::new())); // the form fits its text to the frame
        m.update(Msg::Blur);
    });
}
