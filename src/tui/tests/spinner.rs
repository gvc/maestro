//! Ports of `internal/tui/spinner_test.go`.

use std::sync::Arc;

use super::agent::colored;
use super::launch::*;
use super::moves::err_line;
use super::*;
use crate::launch::Check;

fn row_of(m: &Model, id: &str) -> String {
    let lines = screen(m);
    lines[index_of(&lines, &format!("{id} "))].clone()
}

/// The fixture with a fake launcher, MAE-1 selected.
fn on_todo() -> (TempDir, Arc<Fake>, Model) {
    let (dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    press(&mut m, &["down"]); // MAE-1, todo
    (dir, f, m)
}

// go: internal/tui TestSpinnerWhileLaunching
#[test]
fn test_spinner_while_launching() {
    let (_dir, _f, mut m) = on_todo();
    let cmds = m.update(key("enter")); // the launch has not returned

    let row = selected_line(&m);
    assert!(
        row.starts_with("› MAE-1    ⠋ launching  Write the README "),
        "{row:?}"
    );
    assert_eq!(detail(&m)[1], "MAE-1 · ○ todo · maestro · ⠋ launching");
    let meta = screen(&m).len() - 3;
    assert!(
        colored(&m, meta, "⠋", m.theme.accent),
        "spinner not in the accent color"
    );
    check_widths(&m, 80, 24);

    // Each tick turns the spinner one frame on and sets the next tick.
    for want in ["⠙", "⠹"] {
        assert!(
            !m.update(Msg::Spin).is_empty(),
            "no next tick while launching"
        );
        let row = selected_line(&m);
        assert!(row.contains(&format!("{want} launching")), "{row:?}");
    }

    // The launch returns: the spinner stops, and its last tick sets no other.
    run(&mut m, cmds, false);
    assert!(!selected_line(&m).contains("launching"));
    assert!(!m.spin_timer, "the spinner timer still runs");
    assert!(m.update(Msg::Spin).is_empty(), "a tick set another tick");
}

// go: internal/tui TestSpinnerWhileGrilling
#[test]
fn test_spinner_while_grilling() {
    let (_dir, _f, mut m) = on_todo();
    let cmds = m.update(key("g"));
    assert!(selected_line(&m).contains("⠋ launching"));
    run(&mut m, cmds, false);
    assert!(!selected_line(&m).contains("launching"));
}

// go: internal/tui TestSpinnerStopsOnALaunchError
#[test]
fn test_spinner_stops_on_a_launch_error() {
    let (_dir, f, mut m) = on_todo();
    f.calls().err = Some("rex new: server not running".into());
    press_run(&mut m, "enter");
    assert_eq!(
        err_line(&m),
        "error: launch MAE-1: rex new: server not running"
    );
    assert!(!selected_line(&m).contains("launching"));
    assert!(!m.spin_timer, "the spinner timer still runs");
}

// go: internal/tui TestSpinnerWhileResuming
#[test]
fn test_spinner_while_resuming() {
    let (_dir, f) = new_pr_fixture();
    f.calls()
        .stopped
        .insert("maestro/MAE-2".into(), Check::default());
    let mut p = open_pr(&f);
    assert!(row_of(&p.m, "MAE-2").contains("■ stopped"));
    let cmds = p.m.update(key("enter")); // the resume has not returned
    assert!(row_of(&p.m, "MAE-2").contains("⠋ resuming"));
    assert_eq!(
        detail(&p.m)[1],
        "MAE-2 · ◐ in progress · maestro · ⠋ resuming"
    );
    run(&mut p.m, cmds, false);
    assert!(!row_of(&p.m, "MAE-2").contains("resuming"));
}

/// Launches a second task while the first one launches: both spin in step on the timer of the
/// first.
// go: internal/tui TestTasksStartingTogetherShareOneTimer
#[test]
fn test_tasks_starting_together_share_one_timer() {
    let (_dir, f, mut m) = on_todo();
    let first = m.update(key("enter"));
    m.update(Msg::Spin);
    press(&mut m, &["2"]); // Backlog: MAE-3
    let mut second = m.update(key("enter"));
    let row = selected_line(&m);
    assert!(
        row.contains("⠙ launching"),
        "want the frame of MAE-1: {row:?}"
    );
    // The second command is the launch alone, with no timer beside it.
    let Some(Cmd::Run(work)) = second.pop().filter(|_| second.is_empty()) else {
        panic!("second enter: want the launch alone");
    };
    let msg = work();
    assert!(matches!(msg, Msg::Wrote(_)));
    m.update(msg);
    run(&mut m, first, false);
    assert_eq!(f.calls().launched.len(), 2);
    assert!(m.launching.is_empty() && m.resuming.is_empty() && !m.spin_timer);
}
