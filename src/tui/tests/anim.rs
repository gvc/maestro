//! Ports of `internal/tui/anim_test.go`.

use std::sync::Arc;

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::launch::*;
use super::write::work;
use super::*;
use crate::tui::anim::{
    FPS, FRAME_INTERVAL, Flight, Light, Motion, ROW_MOTION, TAB_MOTION, Target, overlay,
};
use crate::tui::model::{TaskKey, VIEWS};
use crate::tui::theme::{MIDORI_DARK, MIDORI_LIGHT, Theme};

const DONE_VIEW: usize = 2;

fn tab_key(id: &str) -> TaskKey {
    TaskKey {
        project: "maestro".into(),
        id: id.into(),
    }
}

/// Moves the animations one frame on and returns the timer of the next frame.
fn frame(m: &mut Model) -> Vec<Cmd> {
    m.update(Msg::Frame)
}

/// Moves the animations `n` frames on.
fn frames(m: &mut Model, n: usize) {
    for _ in 0..n {
        frame(m);
    }
}

/// Settles `cmds` but leaves an animation they start at its first frame.
fn settle_first_frame(m: &mut Model, cmds: Vec<Cmd>) {
    run_frames(m, cmds, false, false);
}

/// Presses one key and settles its commands, leaving an animation it starts at its first frame.
fn press_first_frame(m: &mut Model, k: &str) {
    let cmds = m.update(key(k));
    settle_first_frame(m, cmds);
}

/// The text of the screen line `i` with its spans.
fn spans(m: &Model, i: usize) -> Vec<Span<'static>> {
    m.screen()[i].spans.clone()
}

/// Whether screen line `i` shows `text` as one span in `style`.
fn has_look(m: &Model, i: usize, text: &str, style: Style) -> bool {
    spans(m, i)
        .iter()
        .any(|s| s.content == text && s.style == style)
}

/// The screen line and column of a flying badge with the given text, and `None` when none shows.
fn badge_at(m: &Model, text: &str) -> Option<(usize, usize)> {
    for (i, line) in screen(m).iter().enumerate() {
        if let Some(j) = line.find(text)
            && has_look(m, i, text, m.theme.flight)
        {
            return Some((i, width(&line[..j])));
        }
    }
    None
}

/// Plays a flight of the given number of frames: the badge starts on line `from_y` at column 0,
/// moves toward line `to_y` and column `to_x` at each frame, and ends there.
fn fly(
    m: &mut Model,
    badge: &str,
    (from_x, from_y): (usize, usize),
    to_y: usize,
    to_x: usize,
    frames: usize,
) {
    let (mut last_y, mut last_x) = badge_at(m, badge).expect("badge on the first frame");
    assert_eq!(
        (last_y, last_x),
        (from_y, from_x),
        "first frame: badge {badge:?}"
    );
    for _ in 0..frames - 1 {
        assert!(
            !frame(m).is_empty(),
            "a flight frame scheduled no next frame"
        );
        let (y, x) = badge_at(m, badge).expect("badge in flight");
        let toward = |from: usize, last: usize, at: usize, to: usize| {
            (at as isize - last as isize) * (to as isize - from as isize) >= 0
        };
        assert!(
            toward(from_y, last_y, y, to_y) && toward(from_x, last_x, x, to_x),
            "badge went from line {last_y}, column {last_x} to line {y}, column {x}"
        );
        (last_y, last_x) = (y, x);
        check_widths(m, 80, 24);
    }
    assert_eq!(
        (last_y, last_x),
        (to_y, to_x),
        "last frame: badge at line {last_y}, column {last_x}"
    );
}

/// The column where `badge` ends its flight to view `i`'s tab: centered on it.
fn tab_landing(m: &Model, i: usize, badge: &str) -> usize {
    let (x, w) = m.tab_span(i);
    (x + (w as isize - width(badge) as isize) / 2) as usize
}

/// Checks that a flight to view `i`'s tab lands: the badge goes, the tab is lit in the badge look,
/// then fades through the tab look to `look`, and the animation stops.
fn check_tab_landing(m: &mut Model, i: usize, badge: &str, look: fn(&Model) -> Style) {
    let label = format!(" {} {} ", VIEWS[i].key, VIEWS[i].name);
    frame(m);
    assert!(badge_at(m, badge).is_none(), "landed badge still shows");
    assert!(
        has_look(m, 0, &label, m.theme.badge),
        "tab {label:?} is not lit"
    );
    assert_eq!(screen(m)[0], tabs_row("all projects", 80));
    frames(m, TAB_MOTION.lit - TAB_MOTION.fade);
    assert!(
        has_look(m, 0, &label, m.theme.tab),
        "tab {label:?} is not in the tab look"
    );
    frames(m, TAB_MOTION.fade - 1);
    let cmds = frame(m);
    assert!(
        cmds.is_empty() && !m.animating(),
        "the animation did not stop"
    );
    assert!(
        has_look(m, 0, &label, look(m)),
        "tab {label:?} after the landing"
    );
}

fn ms(frames: usize) -> u64 {
    (FRAME_INTERVAL.as_secs_f64() * frames as f64 * 1000.0).round() as u64
}

/// The animations run at 60 frames a second. A task that changes tab flies for half a second and
/// lights its tab for 0.6 s; a new task flies and lights its row for half those times.
// go: internal/tui TestAnimationTiming
#[test]
fn test_animation_timing() {
    assert_eq!(FPS, 60);
    for (name, m, want, durations) in [
        (
            "tab",
            TAB_MOTION,
            Motion {
                flight: 30,
                lit: 36,
                fade: 12,
            },
            [500, 600, 200],
        ),
        (
            "row",
            ROW_MOTION,
            Motion {
                flight: 15,
                lit: 18,
                fade: 6,
            },
            [250, 300, 100],
        ),
    ] {
        assert_eq!(m, want, "{name} motion");
        for (frames, want) in [m.flight, m.lit, m.fade].into_iter().zip(durations) {
            assert_eq!(ms(frames), want, "{name}: {frames} frames");
        }
    }
}

/// A task marked done with d y flies from its row to the Done tab as a badge with its ID. The Done
/// tab then lights up and fades back.
// go: internal/tui TestDoneTaskFliesToTheDoneTab
#[test]
fn test_done_task_flies_to_the_done_tab() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    let row = index_of(&screen(&m), "MAE-2");
    assert!(!m.animating(), "the first read started the animation");

    press(&mut m, &["d"]);
    let write = work(m.update(key("y")));
    let load = work(m.update(write)); // the write
    m.update(load); // the read after it
    assert_eq!(m.flights.len(), 1, "want MAE-2 in flight");

    // The badge starts on the row MAE-2 left, over the row now there.
    const BADGE: &str = " ✓ MAE-2 ";
    let line = &screen(&m)[row];
    assert!(
        line.starts_with(BADGE) && line.contains("Write the README"),
        "first frame: line {row} = {line:?}"
    );
    check_widths(&m, 80, 24);
    super::theme::check_colors(&m, &MIDORI_DARK);

    // It moves up and right, one frame at a time, onto the Done tab, then lands.
    let landing = tab_landing(&m, DONE_VIEW, BADGE);
    fly(&mut m, BADGE, (0, row), 0, landing, TAB_MOTION.flight);
    check_tab_landing(&mut m, DONE_VIEW, BADGE, |m| m.theme.muted);
}

/// t moves a backlog task to todo: its badge flies from its row in the Backlog view to the Tasks
/// tab, with the todo glyph.
// go: internal/tui TestBacklogTaskFliesToTheTasksTab
#[test]
fn test_backlog_task_flies_to_the_tasks_tab() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["2"]);
    let row = index_of(&screen(&m), "MAE-3");
    press_first_frame(&mut m, "t");

    const BADGE: &str = " ○ MAE-3 ";
    let landing = tab_landing(&m, 0, BADGE);
    fly(&mut m, BADGE, (0, row), 0, landing, TAB_MOTION.flight);
    check_tab_landing(&mut m, 0, BADGE, |m| m.theme.muted);
}

/// b moves a todo task to backlog: its badge flies to the Backlog tab, with the backlog glyph.
// go: internal/tui TestTodoTaskFliesToTheBacklogTab
#[test]
fn test_todo_task_flies_to_the_backlog_tab() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down"]); // MAE-1
    let row = index_of(&screen(&m), "MAE-1 ");
    press_first_frame(&mut m, "b");

    const BADGE: &str = " ◌ MAE-1 ";
    let landing = tab_landing(&m, 1, BADGE);
    fly(&mut m, BADGE, (0, row), 0, landing, TAB_MOTION.flight);
    check_tab_landing(&mut m, 1, BADGE, |m| m.theme.muted);
}

/// A backlog task launched from the Backlog view goes in progress: its badge flies to the Tasks
/// tab, with the in-progress glyph.
// go: internal/tui TestLaunchFromBacklogFliesToTheTasksTab
#[test]
fn test_launch_from_backlog_flies_to_the_tasks_tab() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    press(&mut m, &["2"]);
    let row = index_of(&screen(&m), "MAE-3");
    press_first_frame(&mut m, "enter");
    assert_eq!(f.calls().launched.len(), 1);

    const BADGE: &str = " ◐ MAE-3 ";
    let landing = tab_landing(&m, 0, BADGE);
    fly(&mut m, BADGE, (0, row), 0, landing, TAB_MOTION.flight);
    check_tab_landing(&mut m, 0, BADGE, |m| m.theme.muted);
}

/// A task created with the form, in the Tasks or the Backlog view, flies from the dialog's title
/// field to its row, at the left edge. The row then lights up and fades back, in half the time of a
/// tab.
// go: internal/tui TestNewTaskFliesToItsRow
#[test]
fn test_new_task_flies_to_its_row() {
    for (view, badge) in [("1", " ○ MAE-5 "), ("2", " ◌ MAE-5 ")] {
        let (_dir, s, cfg) = fixture();
        let mut m = open(&s, &cfg, 80, 24);
        press(&mut m, &[view, "n"]);
        type_text(&mut m, "Animate new tasks");
        let line = index_of(&screen(&m), "▌Animate new tasks");
        let from = m.dialog().unwrap().title_at();
        assert_eq!(from, (5, line));
        press_first_frame(&mut m, "enter");
        assert!(!m.form.open() && m.flights.len() == 1, "view {view}");

        // The badge may cover the title in the row.
        let row = m.row_line(&tab_key("MAE-5")).unwrap();
        fly(&mut m, badge, from, row, 0, ROW_MOTION.flight);

        // It lands: the badge goes and the row lights up.
        frame(&mut m);
        assert!(badge_at(&m, badge).is_none(), "landed badge still shows");
        let plain = screen(&m)[row].clone();
        let lit = |m: &Model, style: Style| {
            let s = spans(m, row);
            s.len() == 1 && s[0].style == style
        };
        assert!(lit(&m, m.theme.badge), "landing: row is not lit");
        assert!(plain.starts_with("› MAE-5"), "row = {plain:?}");
        frames(&mut m, ROW_MOTION.lit - ROW_MOTION.fade);
        assert!(lit(&m, m.theme.tab), "fade: row is not in the tab look");
        frames(&mut m, ROW_MOTION.fade - 1);
        let cmds = frame(&mut m);
        assert!(
            cmds.is_empty() && !m.animating(),
            "the animation did not stop"
        );
        assert!(!lit(&m, m.theme.tab), "row still lit");
        assert_eq!(screen(&m)[row], plain);
    }
}

/// A refresh read can show a new task before the form's write reports back. Its flight then
/// starts with the report, and the read after it starts no second one.
// go: internal/tui TestNewTaskSeenByARefreshFirst
#[test]
fn test_new_task_seen_by_a_refresh_first() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n"]);
    type_text(&mut m, "Animate new tasks");
    let create = work(m.update(key("enter")));
    refresh(&mut m);
    index_of(&screen(&m), "Animate new tasks");
    assert!(
        !m.animating(),
        "the refresh started an animation before the write reported back"
    );

    let cmds = m.update(create);
    assert_eq!(m.flights.len(), 1);
    assert_eq!(m.flights[0].to, Target::Row(tab_key("MAE-5")));
    settle_first_frame(&mut m, cmds);
    assert_eq!(m.flights.len(), 1, "want MAE-5 alone");
}

/// A task file written outside the TUI does not animate, and a task that changes status inside
/// its tab does not either.
// go: internal/tui TestNoAnimationWithoutAMove
#[test]
fn test_no_animation_without_a_move() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    create(&s, &maestro(), "Written by hand", Status::Todo);
    refresh(&mut m);
    assert!(
        !m.animating(),
        "a task written outside the TUI started an animation"
    );
    index_of(&screen(&m), "Written by hand");

    s.set_status("MAE-1", Status::InProgress).unwrap();
    refresh(&mut m);
    assert!(
        !m.animating(),
        "a todo task going in progress started an animation"
    );
}

/// A task done out of sight, here from the CLI while the Backlog view shows, lights up the Done
/// tab without a flight. So does a backlog task moved to todo while the Done view shows, for the
/// Tasks tab.
// go: internal/tui TestMoveOutOfSightLightsItsTab
#[test]
fn test_move_out_of_sight_lights_its_tab() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["2"]);
    s.set_status("MAE-2", Status::Done).unwrap();
    refresh(&mut m);
    let want = vec![Light {
        at: Target::Tab(DONE_VIEW),
        left: TAB_MOTION.lit,
    }];
    assert!(
        m.flights.is_empty() && m.lights == want,
        "lights {:?}",
        m.lights
    );
    assert!(
        has_look(&m, 0, " 3 Done ", m.theme.badge),
        "Done tab is not lit"
    );

    // A refresh with nothing new starts nothing more.
    m.lights.clear();
    refresh(&mut m);
    assert!(
        !m.animating(),
        "a refresh without a move started the animation"
    );

    press(&mut m, &["3"]);
    s.set_status("MAE-3", Status::Todo).unwrap();
    refresh(&mut m);
    let want = vec![Light {
        at: Target::Tab(0),
        left: TAB_MOTION.lit,
    }];
    assert!(
        m.flights.is_empty() && m.lights == want,
        "lights {:?}",
        m.lights
    );
}

/// A second task that moves during the animation joins it on the same timer.
// go: internal/tui TestMovesShareOneTimer
#[test]
fn test_moves_share_one_timer() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    s.set_status("MAE-1", Status::InProgress).unwrap();
    refresh(&mut m);

    let next = |id: &str, status: Status| {
        s.set_status(id, status).unwrap();
        s.list().0
    };
    let tasks = next("MAE-2", Status::Done);
    assert!(
        m.animate(&tasks).is_some(),
        "the first move started no timer"
    );
    m.tasks = tasks;
    assert!(
        m.animate(&next("WOR-1", Status::Backlog)).is_none(),
        "the second move started a second timer"
    );
    assert!(
        m.flights.len() == 2 && m.flights[1].to == Target::Tab(1),
        "want MAE-2 to Done and WOR-1 to Backlog"
    );
}

/// The badge and the lit tab use Midori colors in both modes, and flights survive a terminal that
/// shrinks under them.
// go: internal/tui TestAnimationColorsAndTinyTerminal
#[test]
fn test_animation_colors_and_tiny_terminal() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    m.update(Msg::Background { dark: false });
    s.set_status("MAE-2", Status::Done).unwrap();
    refresh(&mut m);
    super::theme::check_colors(&m, &MIDORI_LIGHT);
    frames(&mut m, TAB_MOTION.flight);
    super::theme::check_colors(&m, &MIDORI_LIGHT);

    // A screen under five lines is taller than the terminal, so only the width is checked.
    let mut m = open(&s, &cfg, 80, 24);
    m.flights = vec![
        Flight {
            id: "MAE-2".into(),
            glyph: "✓",
            from: (0, 20),
            to: Target::Tab(DONE_VIEW),
            frame: 0,
        },
        Flight {
            id: "MAE-1".into(),
            glyph: "○",
            from: (0, 20),
            to: Target::Row(tab_key("MAE-1")),
            frame: 0,
        },
    ];
    for (w, h) in [(80, 3), (80, 1), (6, 24)] {
        m.update(Msg::Size(w, h));
        for (i, l) in screen(&m).iter().enumerate() {
            assert!(
                width(l) <= usize::from(w),
                "{w}x{h}: line {i} is {} columns wide: {l:?}",
                width(l)
            );
        }
    }
}

/// A flight to a row ends when the row leaves the screen, here when the view changes.
// go: internal/tui TestRowFlightEndsOffScreen
#[test]
fn test_row_flight_ends_off_screen() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n"]);
    type_text(&mut m, "Animate new tasks");
    press_first_frame(&mut m, "enter");
    assert_eq!(m.flights.len(), 1, "want the new task");
    press(&mut m, &["2"]);
    assert!(
        badge_at(&m, " ○ MAE-5 ").is_none(),
        "badge shows with its row off screen"
    );
    frame(&mut m);
    assert!(
        !m.animating(),
        "flights {:?}, lights {:?}",
        m.flights,
        m.lights
    );
}

/// overlay keeps the cells around the drawn text, with their styles.
// go: internal/tui TestOverlay
#[test]
fn test_overlay() {
    let th = Theme::new(true);
    let line = Line::from(vec![
        Span::styled("abc", th.muted),
        Span::styled("defgh", th.text),
    ]);
    let got = overlay(line, 2, Span::raw("XY"));
    let plain: String = got.spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(plain, "abXYefgh");
    let last = got.spans.last().unwrap();
    assert_eq!((last.content.as_ref(), last.style), ("efgh", th.text));

    let got = overlay(Line::from("ab"), 4, Span::raw("XY"));
    let plain: String = got.spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(plain, "ab  XY");
}
