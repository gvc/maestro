//! Ports of `internal/tui/agent_test.go`.

use std::fs;

use ratatui::style::Style;

use super::recover::set_agent;
use super::*;
use crate::store::AgentState;
use crate::tui::view::{Columns, columns};

fn write_agent_file(s: &Store, project: &str, id: &str, data: &str) {
    let path = s.agent_path(project, id);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

/// Whether line `i` of the screen shows `glyph` in the color of `style`.
pub(super) fn colored(m: &Model, i: usize, glyph: &str, style: Style) -> bool {
    m.screen()[i]
        .spans
        .iter()
        .any(|sp| sp.content.contains(glyph) && sp.style.fg == style.fg)
}

// go: internal/tui TestAgentStateInRows
#[test]
fn test_agent_state_in_rows() {
    let (_dir, s, cfg) = fixture();
    set_agent(&s, "MAE-2", "working");
    set_agent(&s, "MAE-1", "waiting");
    set_agent(&s, "WOR-1", "ready");
    let mut m = open(&s, &cfg, 80, 24);
    let lines = screen(&m);

    for (id, glyph, word, style) in [
        ("MAE-2", "●", "working", m.theme.working),
        ("MAE-1", "◆", "waiting", m.theme.text),
        ("WOR-1", "✓", "ready", m.theme.done),
    ] {
        let i = index_of(&lines, id);
        // Agent column: after the ID, before the title.
        let row = &lines[i];
        assert!(
            row.contains(&format!(" {id}    {glyph} {word} ")),
            "{id} row = {row:?}"
        );
        assert!(
            id == "MAE-2" || colored(&m, i, glyph, style),
            "{id} glyph not styled"
        );
    }
    check_widths(&m, 80, 24);

    // No task of the Backlog view has an agent, so the view has no agent column.
    press(&mut m, &["2"]);
    let row = selected_line(&m);
    assert!(
        row.starts_with("› MAE-3    Try a dark theme "),
        "row in a view without agents = {row:?}"
    );
}

#[test]
fn test_row_without_agent_keeps_titles_aligned() {
    let (_dir, s, cfg) = fixture();
    set_agent(&s, "MAE-2", "working");
    let m = open(&s, &cfg, 80, 24);
    let lines = screen(&m);
    let row = |id| &lines[index_of(&lines, id)];
    assert!(
        row("MAE-2").starts_with("› MAE-2    ● working    Fix the login redirect "),
        "{:?}",
        row("MAE-2")
    );
    let blank = " ".repeat(13);
    assert!(
        row("MAE-1").starts_with(&format!("  MAE-1    {blank}Write the README ")),
        "{:?}",
        row("MAE-1")
    );
    check_widths(&m, 80, 24);
}

// go: internal/tui TestAgentStateInDetail
#[test]
fn test_agent_state_in_detail() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24); // MAE-2 selected
    let meta = |m: &Model| detail(m)[1].clone();
    assert_eq!(meta(&m), "MAE-2 · ◐ in progress · maestro");
    for (state, want) in [
        ("working", "● working"),
        ("waiting", "◆ waiting"),
        ("ready", "✓ ready"),
        ("sleeping", "? sleeping"),
    ] {
        let valid = AgentState::parse(state).valid();
        if valid {
            set_agent(&s, "MAE-2", state);
        } else {
            write_agent_file(
                &s,
                "maestro",
                "MAE-2",
                &format!("{{\"state\":\"{state}\"}}"),
            );
        }
        refresh(&mut m);
        assert_eq!(
            meta(&m),
            format!("MAE-2 · ◐ in progress · maestro · {want}")
        );
        assert!(!valid || selected_line(&m).contains(want), "{state} row");
        if state == "working" {
            let i = screen(&m).len() - 3;
            assert!(
                colored(&m, i, "●", m.theme.working),
                "working glyph not gold"
            );
        }
    }
}

// go: internal/tui TestBrokenAgentFileShowsError
#[test]
fn test_broken_agent_file_shows_error() {
    let (_dir, s, cfg) = fixture();
    write_agent_file(&s, "maestro", "MAE-2", "{");
    let m = open(&s, &cfg, 80, 24);
    let lines = screen(&m);
    assert!(
        lines[2].starts_with("error: agent state MAE-2: "),
        "{}",
        lines[2]
    );
    index_of(&lines, "Fix the login redirect"); // tasks still listed
    check_widths(&m, 80, 24);
}

// go: internal/tui TestNarrowTerminalKeepsAgentLongest
#[test]
fn test_narrow_terminal_keeps_agent_longest() {
    let (_dir, s, cfg) = fixture();
    set_agent(&s, "MAE-2", "working");
    let m = open(&s, &cfg, 35, 12);
    check_widths(&m, 35, 12);
    let row = selected_line(&m);
    assert!(
        row.contains("● working") && !row.contains("Dec 08") && !row.contains("maestro"),
        "35 columns: want the agent column only: {row:?}"
    );
    let m = open(&s, &cfg, 24, 12);
    check_widths(&m, 24, 12);
    assert!(
        !selected_line(&m).contains("working"),
        "24 columns kept the agent column"
    );
}

// go: internal/tui TestLayoutDropOrder
#[test]
fn test_layout_drop_order() {
    // width, whether a task has an agent state, then agent, title, project, date
    for (cells, agents, agent, title, project, date) in [
        (80, true, 11, 34, 12, 6),
        (56, true, 11, 10, 12, 6),
        (55, true, 11, 23, 0, 6),
        (42, true, 11, 10, 0, 6),
        (41, true, 11, 17, 0, 0),
        (34, true, 11, 10, 0, 0),
        (33, true, 0, 22, 0, 0),
        (5, true, 0, 1, 0, 0),
        (80, false, 0, 47, 12, 6),
        (43, false, 0, 10, 12, 6),
        (42, false, 0, 23, 0, 6),
        (29, false, 0, 10, 0, 6),
        (28, false, 0, 17, 0, 0),
    ] {
        let want = Columns {
            issue: 0,
            agent,
            title,
            project,
            date,
        };
        let got = columns(cells, agents, false);
        assert_eq!(got, want, "columns({cells}, {agents})");
        // The icon of an issue takes its cells from the title, at any width.
        let got = columns(cells + 2, agents, true);
        assert_eq!(got, Columns { issue: 2, ..want });
    }
}

#[test]
fn the_details_say_that_maestro_start_launched_the_task() {
    let (_dir, s, cfg) = fixture();
    super::recover::record(&s, "MAE-2", 1, Default::default());
    let meta = |m: &Model| detail(m)[1].clone();
    let mut m = open(&s, &cfg, 80, 24); // MAE-2 selected
    assert!(!meta(&m).contains("auto-started"), "{}", meta(&m));
    s.update_launch("maestro", "MAE-2", |r| {
        r.auto = true;
        Ok(())
    })
    .unwrap();
    refresh(&mut m);
    assert_eq!(meta(&m), "MAE-2 · ◐ in progress · maestro · auto-started");
}
