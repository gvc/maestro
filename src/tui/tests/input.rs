//! Ports of `internal/tui/input_test.go` and `fuzzy_test.go`.

use super::*;
use crate::tui::fuzzy::{match_projects, subsequence_gaps};
use crate::tui::input::{Input, graphemes, wrap};

fn input(value: &str, pos: usize) -> Input {
    Input {
        value: value.into(),
        pos,
        ..Input::default()
    }
}

/// The cursor after each of `n` calls of `step`.
fn stops(i: &mut Input, n: usize, step: fn(&mut Input)) -> Vec<usize> {
    (0..n)
        .map(|_| {
            step(i);
            i.pos
        })
        .collect()
}

// go: internal/tui TestInputMovesByGrapheme
#[test]
fn test_input_moves_by_grapheme() {
    let value = "café👍🏽!";
    let mut i = input(value, value.len());
    // ! then the thumb with its skin tone, é, f, a, c, and the start again.
    assert_eq!(stops(&mut i, 7, Input::left), [13, 5, 3, 2, 1, 0, 0]);
    assert_eq!(stops(&mut i, 7, Input::right), [1, 2, 3, 5, 13, 14, 14]);
    i.pos = 13;
    i.delete_back();
    i.insert("s");
    assert_eq!((i.value.as_str(), i.pos), ("cafés!", 6));
}

// go: internal/tui TestInputMovesByWord
#[test]
fn test_input_moves_by_word() {
    let s = "fix the login-redirect (MAE-1)  don't stop";
    let mut i = input(s, s.len());
    // stop, don't, 1, MAE, redirect, login, the, fix, then the start again.
    assert_eq!(
        stops(&mut i, 11, Input::word_left),
        [38, 32, 28, 24, 14, 8, 4, 0, 0, 0, 0]
    );
    assert_eq!(
        stops(&mut i, 10, Input::word_right),
        [3, 7, 13, 22, 27, 29, 37, 42, 42, 42]
    );
    let mut i = input("  ...  ", 3);
    i.word_left();
    assert_eq!(i.pos, 0, "word_left with no word");
    i.word_right();
    assert_eq!(i.pos, i.value.len(), "word_right with no word");
}

// go: internal/tui TestInputDeletesByWord
#[test]
fn test_input_deletes_by_word() {
    let s = "fix the login-redirect (MAE-1)";
    let mut i = input(s, s.len());
    // The punctuation after a word goes with it.
    let want = [
        "fix the login-redirect (MAE-",
        "fix the login-redirect (",
        "fix the login-",
        "fix the ",
        "fix ",
        "",
        "",
    ];
    for want in want {
        i.delete_word_back();
        assert_eq!((i.value.as_str(), i.pos), (want, want.len()));
    }

    // With no word left, the rest goes.
    let mut i = input(s, 0);
    let want = [
        " the login-redirect (MAE-1)",
        " login-redirect (MAE-1)",
        "-redirect (MAE-1)",
        " (MAE-1)",
        "-1)",
        ")",
        "",
    ];
    for want in want {
        i.delete_word_forward();
        assert_eq!((i.value.as_str(), i.pos), (want, 0));
    }

    // Inside a word, each delete takes its part on one side of the cursor.
    let mut i = input("naïve café", 2);
    i.delete_word_back();
    assert_eq!((i.value.as_str(), i.pos), ("ïve café", 0));
    let mut i = input("naïve café", 2);
    i.delete_word_forward();
    assert_eq!((i.value.as_str(), i.pos), ("na café", 2));
}

// go: internal/tui TestInputHomeAndEnd
#[test]
fn test_input_home_and_end() {
    let mut i = input("naïve café", 2);
    i.end();
    assert_eq!(i.pos, i.value.len());
    i.home();
    assert_eq!(i.pos, 0);
}

// go: internal/tui TestInputLayout
#[test]
fn test_input_layout() {
    // name, value, pos, start, width, shown, x, start after
    type Case = (
        &'static str,
        &'static str,
        usize,
        usize,
        usize,
        &'static str,
        usize,
        usize,
    );
    let tests: [Case; 11] = [
        ("fits", "hello", 2, 0, 10, "hello", 2, 0),
        ("empty", "", 0, 0, 10, "", 0, 0),
        ("end of a long value", "abcdefghij", 10, 0, 5, "…ghij", 5, 6),
        (
            "start of a long value",
            "abcdefghij",
            0,
            6,
            5,
            "abcd…",
            0,
            0,
        ),
        (
            "cursor inside the window",
            "abcdefghij",
            3,
            0,
            5,
            "abcd…",
            3,
            0,
        ),
        (
            "cursor past the window",
            "abcdefghij",
            4,
            0,
            5,
            "…cde…",
            3,
            2,
        ),
        (
            "cursor back inside the window",
            "abcdefghij",
            3,
            2,
            5,
            "…cde…",
            2,
            2,
        ),
        (
            "cursor before the window",
            "abcdefghij",
            1,
            2,
            5,
            "…bcd…",
            1,
            1,
        ),
        ("value shrank", "abcdefgh", 8, 6, 10, "abcdefgh", 8, 0),
        ("wide", "日本語テキスト", 21, 0, 6, "…スト", 5, 5),
        ("wide cursor", "日本語テキスト", 3, 0, 6, "日本…", 2, 0),
    ];
    for (name, value, pos, start, width, shown, x, after) in tests {
        let mut i = input(value, pos);
        i.start = start;
        assert_eq!(i.layout(width), (shown.into(), x, after), "{name}");
    }
}

// go: internal/tui TestWrap
#[test]
fn test_wrap() {
    let tests: [(&str, &str, usize, &[&str]); 11] = [
        ("empty", "", 5, &[""]),
        ("fits", "hello world", 11, &["hello world"]),
        (
            "breaks after a space",
            "hello world",
            8,
            &["hello ", "world"],
        ),
        (
            "a space past the end stays on the line",
            "hello world",
            5,
            &["hello ", "world"],
        ),
        (
            "spaces past the end stay on the line",
            "hello   world",
            5,
            &["hello   ", "world"],
        ),
        (
            "spaces at the end open a line",
            "hello ",
            5,
            &["hello ", ""],
        ),
        ("a full line opens none", "hello", 5, &["hello"]),
        (
            "a long word breaks at the end",
            "abcdefghij",
            4,
            &["abcd", "efgh", "ij"],
        ),
        (
            "a long word after a short one",
            "ab cdefghij",
            4,
            &["ab ", "cdef", "ghij"],
        ),
        ("wide", "日本語 テキスト", 6, &["日本語 ", "テキス", "ト"]),
        ("too wide for the line", "日本", 1, &["日", "本"]),
    ];
    for (name, value, width, lines) in tests {
        let gs = graphemes(value);
        let at = |i: usize| gs.get(i).map_or(value.len(), |g| g.start);
        let got: Vec<&str> = wrap(value, &gs, width)
            .iter()
            .map(|l| &value[at(l.start)..at(l.end)])
            .collect();
        assert_eq!(got, lines, "{name}");
    }
}

// go: internal/tui TestInputBox
#[test]
fn test_input_box() {
    // name, value, pos, top, width, rows, shown, x, y, top after
    type Case = (
        &'static str,
        &'static str,
        usize,
        usize,
        usize,
        usize,
        &'static [&'static str],
        usize,
        usize,
        usize,
    );
    let tests: [Case; 13] = [
        (
            "fits",
            "hello world",
            2,
            0,
            20,
            3,
            &["hello world"],
            2,
            0,
            0,
        ),
        ("empty", "", 0, 0, 20, 3, &[""], 0, 0, 0),
        (
            "wraps",
            "hello world",
            11,
            0,
            8,
            3,
            &["hello", "world"],
            5,
            1,
            0,
        ),
        (
            "cursor at the break",
            "hello world",
            6,
            0,
            8,
            3,
            &["hello", "world"],
            0,
            1,
            0,
        ),
        (
            "cursor after a space at the end",
            "hello ",
            6,
            0,
            5,
            3,
            &["hello", ""],
            0,
            1,
            0,
        ),
        (
            "cursor after a full line",
            "hello",
            5,
            0,
            5,
            3,
            &["hello"],
            5,
            0,
            0,
        ),
        (
            "cursor among spaces past the end",
            "hello   world",
            7,
            0,
            5,
            3,
            &["hello", "world"],
            5,
            0,
            0,
        ),
        (
            "end of a long value",
            "abcdefghijklmnop",
            16,
            0,
            4,
            2,
            &["…ijkl", "mnop"],
            4,
            1,
            2,
        ),
        (
            "start of a long value",
            "abcdefghijklmnop",
            0,
            2,
            4,
            2,
            &["abcd", "efgh…"],
            0,
            0,
            0,
        ),
        (
            "cursor below the window",
            "abcdefghijklmnop",
            9,
            0,
            4,
            2,
            &["…efgh", "ijkl…"],
            1,
            1,
            1,
        ),
        (
            "cursor inside the window",
            "abcdefghijklmnop",
            5,
            1,
            4,
            2,
            &["…efgh", "ijkl…"],
            2,
            0,
            1,
        ),
        (
            "value shrank",
            "abcdefgh",
            8,
            3,
            4,
            2,
            &["abcd", "efgh"],
            4,
            1,
            0,
        ),
        (
            "lines hidden on both sides",
            "abcdefghijkl",
            5,
            0,
            4,
            1,
            &["…efg…"],
            2,
            0,
            1,
        ),
    ];
    for (name, value, pos, top, width, rows, shown, x, y, after) in tests {
        let mut i = input(value, pos);
        i.top = top;
        let want: Vec<String> = shown.iter().map(|s| s.to_string()).collect();
        assert_eq!(i.boxed(width, rows), (want, x, y, after), "{name}");
    }
}

/// A config of seven projects, in `config.yml` order.
pub(super) fn many_projects() -> Vec<Project> {
    [
        ("dotfiles", "DOT"),
        ("extensions-platform", "EXT"),
        ("faststore-cloud", "FAS"),
        ("maestro", "MAE"),
        ("maestro-test", "MTR"),
        ("quiet", "QUI"),
        ("workbench", "WOR"),
    ]
    .map(|(name, prefix)| project(name, prefix))
    .to_vec()
}

// go: internal/tui TestMatchProjects
#[test]
fn test_match_projects() {
    let projects = many_projects();
    let all: Vec<&str> = projects.iter().map(|p| p.name.as_str()).collect();
    let tests: [(&str, &[&str]); 15] = [
        ("", &all),
        ("  ", &all),
        ("ext", &["extensions-platform"]),         // whole prefix
        ("MTR", &["maestro-test", "maestro"]),     // whole prefix, then m-t-r in maestro
        ("mae", &["maestro", "maestro-test"]),     // whole prefix beats the start of a name
        ("maes", &["maestro", "maestro-test"]),    // starts of names, shorter first
        ("maestro", &["maestro", "maestro-test"]), // whole name, then its start
        ("cloud", &["faststore-cloud"]),           // a run inside the name
        ("test", &["maestro-test", "extensions-platform"]), // a run, then e-x-t-e-n-s-…-t
        ("fs", &["faststore-cloud", "dotfiles"]),  // letters in order, fewer gaps first
        ("fast cloud", &["faststore-cloud"]),      // spaces ignored
        ("Wb", &["workbench"]),                    // case ignored
        ("ep", &["extensions-platform"]),
        ("zzz", &[]),
        // Earlier runs first: index 1, 6, 7.
        (
            "o",
            &[
                "dotfiles",
                "workbench",
                "faststore-cloud",
                "maestro",
                "maestro-test",
                "extensions-platform",
            ],
        ),
    ];
    for (query, want) in tests {
        let got: Vec<&str> = match_projects(query, &projects)
            .into_iter()
            .map(|i| projects[i].name.as_str())
            .collect();
        assert_eq!(got, want, "match_projects({query:?})");
    }
}

// go: internal/tui TestSubsequenceGapsFindsTheTightestMatch
#[test]
fn test_subsequence_gaps_finds_the_tightest_match() {
    // The first m-t pair has 4 characters between, the last none.
    assert_eq!(subsequence_gaps("mt", "maestro-mt"), Some(0));
    assert_eq!(subsequence_gaps("tm", "maestro"), None);
}
