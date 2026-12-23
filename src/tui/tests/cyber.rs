//! Tests of the cyber look. The other tests run in the plain one, the default.

use std::collections::BTreeSet;
use std::fs;
use std::sync::Arc;

use ratatui::buffer::Buffer;
use ratatui::style::Color;

use super::launch::*;
use super::recover::{record, set_agent};
use super::stats::{FakeUsage, open_stats, stats_reports};
use super::*;
use crate::store::{AgentState, Cleanup, LOOK_FILE, Look};
use crate::tui::cyber::{DONE_WORDS, Kind, LAUNCH_WORDS, MERGED_WORDS, STARTED_WORDS, Tone};
use crate::tui::model::TaskKey;
use crate::tui::theme::{MIDORI_DARK, MIDORI_LIGHT, Theme};

const CORNERS: [char; 4] = ['┏', '┓', '┗', '┛'];

/// Two tasks in progress, with agents and checklists, and two todo, in a store with the cyber look.
pub(super) fn cyber_fixture() -> (TempDir, Store, Config) {
    let (dir, s) = new_store();
    let add = |p: &Project, title: &str, boxes: &str, status| {
        let items = boxes.chars().map(|c| format!("- [{c}] Step\n"));
        let description = format!("Words.\n\n## Checklist\n\n{}", items.collect::<String>());
        s.create(p, title, &description, status).unwrap();
    };
    add(&maestro(), "Write the README", "", Status::Todo); // MAE-1
    add(
        &maestro(),
        "Fix the login redirect",
        "xx   ",
        Status::InProgress,
    ); // MAE-2
    add(&workbench(), "Sort the bookmarks", "   ", Status::Todo); // WOR-1
    add(
        &workbench(),
        "Clean the inbox rules",
        "xxxx",
        Status::InProgress,
    ); // WOR-2
    set_agent(&s, "MAE-2", "working");
    set_agent(&s, "WOR-2", "waiting");
    s.set_look(Look::Cyber).unwrap();
    let cfg = Config {
        projects: vec![maestro(), workbench()],
        ..Config::default()
    };
    (dir, s, cfg)
}

/// The cyber look at rest: without focus, nothing moves.
fn still(width: u16, height: u16) -> (TempDir, Store, Model) {
    let (dir, s, cfg) = cyber_fixture();
    let mut m = open(&s, &cfg, width, height);
    m.update(Msg::Blur);
    (dir, s, m)
}

fn mae(id: &str) -> TaskKey {
    TaskKey {
        project: "maestro".into(),
        id: id.into(),
    }
}

fn row_of(m: &Model, id: &str) -> usize {
    let lines = screen(m);
    let row = |l: &String| l.contains(&format!("{id} ")) && l.contains("Dec 08");
    lines.iter().position(row).unwrap()
}

/// The words of the strip that shows, when they are some of `words`.
fn strip(m: &Model, words: &[&str]) -> Option<&'static str> {
    m.cyber.effects.iter().find_map(|e| match &e.kind {
        Kind::Strip { words: w, .. } if words.contains(w) => Some(*w),
        _ => None,
    })
}

fn flashes(m: &Model, id: &str) -> Vec<Tone> {
    let effects = m.cyber.effects.iter();
    effects
        .filter_map(|e| match &e.kind {
            Kind::Flash { key, tone } if key.id == id => Some(*tone),
            _ => None,
        })
        .collect()
}

#[test]
fn test_c_switches_the_look_and_saves_it() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    let plain = screen(&m);
    assert!(plain[0].contains("1 Tasks") && !m.cyber.on);

    let cmds = m.update(key("c"));
    assert!(m.cyber.on && m.animating(), "c did not start the sweep");
    // The old screen goes line by line.
    assert!(screen(&m)[2..].iter().any(|l| plain.contains(l)));
    run(&mut m, cmds, false);
    assert!(screen(&m)[0].contains("1 TASKS"), "{:?}", screen(&m)[0]);
    assert_eq!(s.look().unwrap(), Look::Cyber);

    // The next start has it, and c takes it away again.
    let mut m = open(&s, &cfg, 80, 24);
    assert!(m.cyber.on);
    let cmds = m.update(key("c"));
    run(&mut m, cmds, false);
    assert_eq!(screen(&m), plain);
    assert_eq!(s.look().unwrap(), Look::Plain);
}

#[test]
fn test_c_types_in_a_form_and_does_nothing_in_the_key_help() {
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["n", "c", "esc", "?", "c", "esc"]);
    assert!(!m.cyber.on);
}

#[test]
fn test_a_look_that_cannot_be_saved_shows_why() {
    let (_dir, s, cfg) = fixture();
    let path = s.home.join(LOOK_FILE);
    fs::create_dir(&path).unwrap();
    let mut m = open(&s, &cfg, 80, 24);
    assert!(!m.cyber.on, "a look that cannot be read is plain");
    let cmds = m.update(key("c"));
    run(&mut m, cmds, false);
    assert!(m.cyber.on);
    let line = &screen(&m)[2];
    assert!(line.starts_with("▲ error: save the look: "), "{line:?}");
}

#[test]
fn test_every_fact_of_the_plain_look_shows() {
    let (_dir, _s, mut m) = still(120, 30);
    let words = |m: &Model| -> BTreeSet<String> {
        // The edges of the active tab touch its text.
        let text = screen(m).join(" ").replace(['▌', '▐'], " ");
        let text = text.to_lowercase();
        text.split_whitespace().map(String::from).collect()
    };
    for view in ["1", "2", "3", "?"] {
        press(&mut m, &[view]);
        finish(&mut m);
        let cyber = words(&m);
        m.cyber.on = false;
        m.theme = Theme::new(true);
        let mut plain = words(&m);
        m.cyber.on = true;
        m.theme = Theme::cyber(true);
        plain.retain(|w| *w != "›" && !w.starts_with('─'));
        let missing: Vec<_> = plain.difference(&cyber).collect();
        assert!(missing.is_empty(), "view {view}: no {missing:?}");
    }
}

#[test]
fn test_the_frame_is_whole_at_every_size() {
    let (_dir, _s, mut m) = still(80, 24);
    for (w, h) in [(64, 14), (80, 24), (81, 25), (120, 40), (200, 60)] {
        m.update(Msg::Size(w, h));
        for keys in [&[][..], &["n"], &["esc", "4"], &["1"]] {
            press(&mut m, keys);
            finish(&mut m);
            let lines = screen(&m);
            check_widths(&m, w.into(), h.into());
            let (first, last) = (&lines[2], lines.last().unwrap());
            assert!(first.starts_with('┏') && first.ends_with('┓'), "{first:?}");
            assert!(last.starts_with('┗') && last.ends_with('┛'), "{last:?}");
            for l in &lines[3..lines.len() - 1] {
                assert_eq!(width(l), usize::from(w), "{l:?}");
                let edges = (l.chars().next().unwrap(), l.chars().last().unwrap());
                assert!(matches!(edges, ('┃', '┃') | ('┣', '┫')), "{l:?}");
            }
        }
    }
}

/// A long form and an error leave the list two lines. The selected row keeps one of them, the
/// heading above it goes before the row does, and the padding below it goes first.
#[test]
fn test_the_padding_gives_way_to_the_selected_row() {
    let (_dir, s, mut m) = still(80, 20);
    let mut heights = BTreeSet::new();
    for broken in [false, true] {
        if broken {
            fs::write(s.task_path("maestro", "MAE-9"), "no front matter\n").unwrap();
            refresh(&mut m);
        }
        press(&mut m, &["N"]);
        for field in ["tab", "tab", "esc"] {
            for _ in 0..8 {
                type_text(&mut m, &"word ".repeat(16));
                let top = 2 + usize::from(broken);
                let height = m.list_height();
                let row = row_of(&m, "MAE-2") - top;
                assert_eq!(row, 2.min(height - 1), "{:#?}", screen(&m));
                heights.insert(height);
            }
            press(&mut m, &[field]);
        }
    }
    assert!(heights.is_superset(&[2, 3, 4].into()), "{heights:?}");
}

#[test]
fn test_a_small_screen_has_no_frame() {
    let (_dir, s, mut m) = still(80, 24);
    s.add_comment("MAE-2", &"long ".repeat(60)).unwrap();
    refresh(&mut m);
    for (w, h) in [
        (63, 24),
        (80, 13),
        (40, 12),
        (30, 8),
        (12, 4),
        (3, 2),
        (1, 1),
    ] {
        m.update(Msg::Size(w, h));
        for keys in [&[][..], &["n"], &["esc", "?"], &["esc", "4"], &["1", "c"]] {
            press(&mut m, keys);
            finish(&mut m);
            let lines = screen(&m);
            // The dialog has a frame of its own.
            let framed = lines.concat().contains(CORNERS);
            assert!(!framed || m.form.open(), "{w}x{h}: {lines:#?}");
            for l in &lines {
                assert!(width(l) <= w.into(), "{w}x{h}: {l:?}");
            }
        }
        press(&mut m, &["c"]);
        finish(&mut m);
    }
}

/// Every effect and the idle motion draw at every size without a panic and inside the screen.
#[test]
fn test_effects_stay_on_the_screen() {
    let (_dir, s, cfg) = cyber_fixture();
    for (w, h) in [(1, 1), (7, 3), (20, 6), (50, 12), (64, 14), (80, 24)] {
        for dark in [true, false] {
            let mut m = open(&s, &cfg, w, h);
            m.update(Msg::Background { dark });
            let effects: [fn(&mut Model); 5] = [
                |m| m.show_launch(&mae("MAE-1")),
                |m| m.show_started(&mae("MAE-2")),
                |m| m.show_done(&mae("MAE-2")),
                |m| {
                    m.action_err = Some("rex new: server not running".into());
                    m.show_error("");
                },
                |m| drop(m.update(key("c"))),
            ];
            for start in effects {
                start(&mut m);
                for _ in 0..80 {
                    for l in screen(&m) {
                        assert!(width(&l) <= w.into(), "{w}x{h}: {l:?}");
                    }
                    m.update(Msg::Frame);
                    m.update(Msg::Idle);
                }
                assert!(!m.animating(), "an effect did not end");
            }
        }
    }
}

/// An effect that keeps a part of the old screen still draws after the screen changes its size.
#[test]
fn test_a_resize_during_an_effect() {
    let (_dir, _s, mut m) = still(80, 24);
    for (w, h) in [(40, 8), (1, 1), (120, 40), (80, 24)] {
        m.show_done(&mae("MAE-2"));
        m.update(key("c"));
        m.show_done(&mae("MAE-2"));
        m.update(key("c"));
        m.show_done(&mae("MAE-2"));
        m.update(Msg::Size(w, h));
        for _ in 0..80 {
            for l in screen(&m) {
                assert!(width(&l) <= w.into(), "{w}x{h}: {l:?}");
            }
            m.update(Msg::Frame);
        }
        assert!(m.cyber.on && !m.animating());
    }
}

#[test]
fn test_gauges_show_the_checklists() {
    let (_dir, _s, mut m) = still(80, 24);
    let lines = screen(&m);
    for (id, gauge) in [("MAE-2", "▰▰▱▱▱"), ("WOR-2", "▰▰▰▰▰"), ("WOR-1", "▱▱▱▱▱")]
    {
        assert!(lines[row_of(&m, id)].contains(gauge), "{id}: {lines:#?}");
    }
    // A task with no checklist has none.
    assert!(!lines[row_of(&m, "MAE-1")].contains(['▰', '▱']));
    let meta = &lines[lines.len() - 4];
    assert!(meta.contains("● working · ▰▰▰▱▱▱▱▱ 2/5"), "{meta:?}");

    // The gauges leave a narrow screen first.
    m.update(Msg::Size(66, 24));
    let row = &screen(&m)[row_of(&m, "MAE-2")];
    assert!(!row.contains('▰') && row.contains("maestro"), "{row:?}");
}

#[test]
fn test_a_gauge_is_full_only_when_all_is_done() {
    let th = Theme::cyber(true);
    for (done, all, want) in [
        (0, 3, "▱▱▱▱▱"),
        (1, 100, "▰▱▱▱▱"),
        (1, 2, "▰▰▰▱▱"),
        (99, 100, "▰▰▰▰▱"),
        (3, 3, "▰▰▰▰▰"),
    ] {
        let gauge: String = th
            .gauge(done, all, 5)
            .map(|s| s.content.into_owned())
            .concat();
        assert_eq!(gauge, want, "{done}/{all}");
    }
}

#[test]
fn test_japanese_shows_in_the_dark_mode_only() {
    let (_dir, _s, mut m) = still(80, 24);
    let text = |m: &Model| screen(m).join("\n");
    for word in ["進行中", "未着手", "電脳"] {
        assert!(text(&m).contains(word), "no {word}:\n{}", text(&m));
    }
    m.update(Msg::Background { dark: false });
    m.update(Msg::Focus);
    press(&mut m, &["2", "1", "3", "1"]);
    for _ in 0..100 {
        m.update(Msg::Idle);
        m.update(Msg::Frame);
        let shown = text(&m);
        let japanese = |c: char| matches!(c, '\u{3000}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}');
        assert!(!shown.contains(japanese), "{shown}");
    }
}

/// MAE-2 launched, put to sleep in the middle of a turn and selected again, with the cyber look at
/// rest.
fn asleep(width: u16, height: u16) -> (TempDir, Model) {
    let (dir, s, cfg) = cyber_fixture();
    record(&s, "MAE-2", 2, Cleanup::default());
    let mut m = open_with_launcher(&s, &cfg, Arc::new(Fake::new(&s)));
    m.update(Msg::Size(width, height));
    for k in ["s", "y", "down"] {
        let cmds = m.update(key(k));
        run(&mut m, cmds, true);
    }
    finish(&mut m);
    m.update(Msg::Blur);
    (dir, m)
}

#[test]
fn test_a_sleeping_agent_has_its_own_group() {
    let (_dir, mut m) = asleep(80, 24);
    let lines = screen(&m);
    let awake = index_of(&lines, "━ ◐ IN PROGRESS 1 ━");
    let y = index_of(&lines, "━ ☾ SLEEPING 1 ━");
    assert!(awake < y && y < index_of(&lines, "━ ○ TODO 2 ━"));
    assert!(lines[y].contains("━ 睡眠中 ━"), "{}", lines[y]);
    assert!(lines[y + 2].contains("► MAE-2    ☾ sleeping"));
    assert_eq!(lines.concat().matches("進行中").count(), 1);
    assert!(lines[1].contains("enter resume  d done"), "{}", lines[1]);
    check_widths(&m, 80, 24);

    m.update(key("enter"));
    assert!(strip(&m, LAUNCH_WORDS).is_some());
}

/// The last state of an agent that sleeps can be working.
#[test]
fn test_a_sleeping_agent_adds_no_falling_characters() {
    let (_dir, mut m) = asleep(80, 40);
    let key = mae("MAE-2");
    assert_eq!(m.agents[&key].state, AgentState::Working);
    m.checks.clear(); // as between the sleep and the next check
    m.update(Msg::Focus);
    let mut screens = BTreeSet::new();
    for _ in 0..100 {
        m.update(Msg::Idle);
        let shown = screen(&m);
        let agent = m.agents.remove(&key).unwrap();
        assert_eq!(shown, screen(&m));
        m.agents.insert(key.clone(), agent);
        screens.insert(shown);
    }
    assert!(screens.len() > 10, "nothing falls");
}

#[test]
fn test_the_idle_motion_needs_focus() {
    let (_dir, s, cfg) = cyber_fixture();
    let mut m = open(&s, &cfg, 80, 24);
    let still = {
        m.update(Msg::Blur);
        screen(&m)
    };
    // A timer that was on its way moves nothing and starts no other.
    let clock = m.cyber.clock;
    for _ in 0..3 {
        assert!(m.update(Msg::Idle).is_empty());
    }
    assert_eq!((m.cyber.clock, screen(&m)), (clock, still.clone()));

    let idle = |cmds: &[Cmd]| {
        let timer = |c: &&Cmd| matches!(c, Cmd::After(_, Msg::Idle));
        cmds.iter().filter(timer).count()
    };
    assert_eq!(idle(&m.update(Msg::Focus)), 1);
    assert_eq!(idle(&m.update(key("j"))), 0, "a second timer runs");
    m.update(key("k"));
    let mut screens = BTreeSet::new();
    for _ in 0..200 {
        assert_eq!(idle(&m.update(Msg::Idle)), 1);
        let lines = screen(&m);
        // Only blank cells get characters: the rows and the details keep their text.
        assert_eq!(lines[..12], still[..12]);
        assert_eq!(lines[18..], still[18..]);
        screens.insert(lines);
    }
    assert!(screens.len() > 20, "{} screens", screens.len());

    // The plain look has no idle motion.
    let cmds = m.update(key("c"));
    run(&mut m, cmds, false);
    m.update(Msg::Idle);
    assert_eq!(idle(&m.update(Msg::Focus)), 0);
}

#[test]
fn test_a_waiting_agent_is_orange_and_blinks() {
    let (_dir, _s, mut m) = still(80, 24);
    let glyph = |m: &Model| {
        let row = &m.screen()[row_of(m, "WOR-2")];
        let at = row.spans.iter().find(|s| s.content == "◆").unwrap();
        at.style.fg.unwrap()
    };
    assert_eq!(glyph(&m), MIDORI_DARK.orange, "steady without focus");
    m.update(Msg::Focus);
    let mut colors = Vec::new();
    for _ in 0..24 {
        colors.push(glyph(&m));
        m.update(Msg::Idle);
    }
    colors.dedup();
    assert!(colors.len() >= 3, "it does not blink: {colors:?}");
    assert!(colors.contains(&MIDORI_DARK.orange));
}

#[test]
fn test_a_launch_jacks_in_and_its_agent_starts() {
    let (_dir, s, cfg) = cyber_fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    press(&mut m, &["down", "down"]); // MAE-1, todo
    let mut cmds = m.update(key("enter"));
    let words = strip(&m, LAUNCH_WORDS).expect("no strip for the launch");
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Frame)));
    for _ in 0..30 {
        m.update(Msg::Frame);
    }
    let lines = screen(&m);
    let y = index_of(&lines, &format!("{words}   MAE-1 "));
    assert!(lines[y - 1].contains('▀') && lines[y + 1].contains('▄'));

    cmds.retain(|c| matches!(c, Cmd::Run(_)));
    let Some(Cmd::Run(launch)) = cmds.pop() else {
        panic!("no launch");
    };
    m.update(launch());
    let words = strip(&m, STARTED_WORDS).expect("no strip for the agent");
    assert_eq!(strip(&m, LAUNCH_WORDS), None);
    assert_eq!(flashes(&m, "MAE-1"), [Tone::Gold]);

    for _ in 0..30 {
        m.update(Msg::Frame);
    }
    index_of(&screen(&m), &format!("{words}   MAE-1 RUNNING"));

    // A launch that fails starts no agent.
    finish(&mut m);
    f.calls().err = Some("rex new: server not running".into());
    press(&mut m, &["down"]);
    let cmds = m.update(key("enter"));
    run_frames(&mut m, cmds, false, false);
    assert_eq!(strip(&m, STARTED_WORDS), None);
    let mut effects = m.cyber.effects.iter();
    assert!(effects.any(|e| matches!(e.kind, Kind::Glitch)));
}

/// The strip has as many lines above it, up to the top of the frame, as below it, down to the
/// details, however many tasks there are.
#[test]
fn test_the_strip_lies_in_the_middle_of_the_list() {
    for (tasks, height) in [
        (0, 69),
        (1, 69),
        (3, 69),
        (10, 69),
        (80, 69),
        (3, 24),
        (80, 25),
    ] {
        for (view, status) in [("1", Status::InProgress), ("2", Status::Backlog)] {
            let (_dir, s) = new_store();
            for _ in 0..tasks {
                s.create(&maestro(), "Task", "", status.clone()).unwrap();
            }
            s.set_look(Look::Cyber).unwrap();
            let cfg = Config {
                projects: vec![maestro()],
                ..Config::default()
            };
            let mut m = open(&s, &cfg, 120, height);
            press(&mut m, &[view]);
            finish(&mut m);
            m.show_launch(&mae("MAE-1"));
            let words = strip(&m, LAUNCH_WORDS).unwrap();
            for _ in 0..30 {
                m.update(Msg::Frame);
            }
            let lines = screen(&m);
            let y = index_of(&lines, &format!("{words}   MAE-1 "));
            let details = lines.iter().position(|l| l.starts_with('┣')).unwrap();
            let (above, below) = (y - 1 - 3, details - (y + 2));
            assert!(
                below == above || below == above + 1,
                "view {view}, {tasks} tasks, {height} lines: {above} above, {below} below: {lines:#?}"
            );
            assert!(lines[2].starts_with("┏━ "), "{:?}", lines[2]);
        }
    }
}

#[test]
fn test_a_small_screen_gets_the_words_on_one_line() {
    let (_dir, _s, mut m) = still(40, 24);
    m.show_launch(&mae("MAE-1"));
    let words = strip(&m, LAUNCH_WORDS).unwrap();
    for _ in 0..30 {
        m.update(Msg::Frame);
    }
    index_of(&screen(&m), &format!("{words}   MAE-1 "));
    m.update(Msg::Size(40, 10));
    let lines = screen(&m);
    index_of(&lines, &format!("{words} MAE-1 "));
    assert!(!lines.concat().contains('▀'));
}

/// Each strip has other words than the one before, and in time all of them show. Only a merged PR
/// gets the words about a merge.
#[test]
fn test_the_words_of_a_strip_change() {
    let (_dir, _s, mut m) = still(80, 24);
    let merged = PrState {
        pr: Some(gh::Pr {
            state: gh::STATE_MERGED.into(),
            ..pr12()
        }),
        err: None,
        at: jiff::Timestamp::now(),
        agent: Agent::default(),
    };
    m.prs.insert(mae("MAE-2"), merged);
    let done = [DONE_WORDS, MERGED_WORDS].concat();
    type Event = fn(&mut Model);
    let events: [(Event, &[&str]); 4] = [
        (|m| m.show_launch(&mae("MAE-1")), LAUNCH_WORDS),
        (|m| m.show_started(&mae("MAE-1")), STARTED_WORDS),
        (|m| m.show_done(&mae("MAE-1")), DONE_WORDS),
        (|m| m.show_done(&mae("MAE-2")), &done),
    ];
    for (event, all) in events {
        let mut seen = BTreeSet::new();
        let mut last = None;
        for _ in 0..1000 {
            m.cyber.effects.clear();
            event(&mut m);
            let words = strip(&m, all);
            assert!(words.is_some() && words != last, "{words:?} after {last:?}");
            seen.extend(words);
            last = words;
        }
        assert_eq!(seen, BTreeSet::from_iter(all.iter().copied()));
        assert_eq!(seen.len(), all.len(), "the same words twice in {all:?}");
        for words in all {
            assert!(width(words) <= 20, "{words:?} is too wide");
        }
    }
}

#[test]
fn test_a_done_task_jacks_out() {
    let (_dir, s, mut m) = still(80, 24);
    let y = row_of(&m, "MAE-2");
    s.set_status("MAE-2", Status::Done).unwrap();
    refresh(&mut m);
    let words = strip(&m, DONE_WORDS).expect("no strip for the done task");
    // The row breaks up where it was, and the badge flies as in the plain look.
    let old = |m: &Model| {
        let mut effects = m.cyber.effects.iter();
        effects.any(|e| matches!(e.kind, Kind::Burst { line, .. } if line == y))
    };
    assert!(old(&m) && m.flights.len() == 1);
    assert!(screen(&m)[y].contains("login redirect"), "{:?}", screen(&m));
    for _ in 0..28 {
        m.update(Msg::Frame);
    }
    assert!(!old(&m) && !screen(&m)[y].contains("login redirect"));
    index_of(&screen(&m), &format!("{words}   MAE-2 DONE"));
    finish(&mut m);
    assert!(m.cyber.effects.is_empty());
}

#[test]
fn test_rows_light_up_when_an_agent_needs_the_user() {
    let (_dir, s, mut m) = still(80, 24);
    assert!(m.cyber.effects.is_empty(), "the first read lit a row");
    set_agent(&s, "MAE-2", "waiting");
    set_agent(&s, "WOR-2", "ready");
    set_agent(&s, "MAE-1", "ready"); // its first state: the agent only starts
    refresh(&mut m);
    assert_eq!(flashes(&m, "MAE-2"), [Tone::Orange]);
    assert_eq!(flashes(&m, "WOR-2"), [Tone::Moss]);
    assert!(flashes(&m, "MAE-1").is_empty());
    finish(&mut m);
    refresh(&mut m);
    assert!(m.cyber.effects.is_empty(), "the same states lit a row");
}

#[test]
fn test_another_view_decodes_but_another_task_does_not() {
    let (_dir, _s, mut m) = still(80, 24);
    let cmds = m.update(key("j"));
    assert!(cmds.is_empty() && !m.animating());
    press(&mut m, &["2"]);
    let noisy = screen(&m);
    finish(&mut m);
    assert_ne!(noisy, screen(&m));
    index_of(&screen(&m), "NO TASKS");
}

/// A new task flies to its row in the frame and lights it up.
#[test]
fn test_a_new_task_lands_on_its_row() {
    let (_dir, _s, mut m) = still(80, 24);
    press(&mut m, &["n"]);
    type_text(&mut m, "Trim the log");
    let cmds = m.update(key("enter"));
    run_frames(&mut m, cmds, false, false);
    assert_eq!(m.flights.len(), 1);
    while !m.flights.is_empty() {
        m.update(Msg::Frame);
    }
    let row = &m.screen()[row_of(&m, "MAE-3")];
    let lit = row.spans[3].style.bg.unwrap();
    assert_ne!(Some(lit), Some(m.theme.surface), "the row is not lit");
    finish(&mut m);
    let row = &m.screen()[row_of(&m, "MAE-3")];
    assert_eq!(row.spans[3].style.bg, Some(m.theme.surface));
}

#[test]
fn test_the_cursor_follows_the_text_in_the_frame() {
    let (_dir, _s, mut m) = still(80, 24);
    press(&mut m, &["n"]);
    type_text(&mut m, "Trim");
    let area = ratatui::layout::Rect::new(0, 0, 80, 24);
    let (x, y) = m.draw(area, &mut Buffer::empty(area)).unwrap();
    let line = &screen(&m)[usize::from(y)];
    let before: String = line.chars().take(x.into()).collect();
    assert!(before.ends_with("┃  ▌Trim"), "{before:?}");
}

#[test]
fn test_the_stats_show_bars_on_a_wide_screen() {
    let f = Arc::new(FakeUsage::new(stats_reports()));
    for (w, bars) in [(80, false), (120, true)] {
        let mut p = open_stats(&f, w, 24);
        p.press("c");
        let lines = screen(&p.m);
        let total = &lines[index_of(&lines, "Total")];
        assert_eq!(total.contains(&"▰".repeat(14)), bars, "{w}: {total:?}");
        assert!(total.contains('$'), "{total:?}");
        index_of(&lines, "PROJECTS");
        index_of(&lines, "CLAUDE CONFIGS");
        check_widths(&p.m, w.into(), 24);
    }
}

/// The relative luminance of WCAG 2.
fn luminance(c: Color) -> f64 {
    let Color::Rgb(r, g, b) = c else {
        panic!("{c:?} is no RGB color");
    };
    let part = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b)
}

pub(super) fn contrast(a: Color, b: Color) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The text colors of the cyber look pass WCAG AA on the page, and those of a row on the selected
/// row too.
#[test]
fn test_cyber_text_has_contrast() {
    for (mode, p) in [(true, MIDORI_DARK), (false, MIDORI_LIGHT)] {
        let th = Theme::cyber(mode);
        for (name, color) in [
            ("ink", p.ink),
            ("ink2", p.ink2),
            ("cool", p.cool),
            ("orange", p.orange),
            ("gold", p.gold),
            ("moss", p.moss),
            ("earth", p.earth),
        ] {
            for (on, bg) in [("page", p.page), ("selected row", th.surface)] {
                let ratio = contrast(color, bg);
                assert!(ratio >= 4.5, "dark {mode}: {name} on the {on}: {ratio:.2}");
            }
        }
        for color in [p.muted, p.red, p.green] {
            assert!(contrast(color, p.page) >= 4.5, "dark {mode}: {color:?}");
        }
    }
}

/// The web page says the words of the TUI. It has its own copy of them.
#[test]
fn test_the_web_page_has_the_same_words() {
    let web: serde_json::Value =
        serde_json::from_str(include_str!("../../../web/src/cyber/words.json")).unwrap();
    let here = serde_json::json!({
        "launch": LAUNCH_WORDS,
        "started": STARTED_WORDS,
        "done": DONE_WORDS,
        "merged": MERGED_WORDS,
    });
    assert_eq!(web, here, "copy the words to web/src/cyber/words.json");
}
