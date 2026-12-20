//! Port of `internal/rex/rex_test.go`.

use std::fs;
use std::path::Path;
use std::thread;

use tempfile::TempDir;

use super::*;
use crate::testkit::read_calls;

/// A client of `tests/fixtures/fake-rex`, which logs every call and replays the replies a test
/// sets. Tests never run the real rex.
struct Fake {
    dir: TempDir,
    c: Client,
}

impl Fake {
    fn new() -> Fake {
        let dir = tempfile::tempdir().unwrap();
        let c = Client {
            path: fixture("fake-rex"),
            env: vec![format!("FAKE_REX_DIR={}", dir.path().display())],
            ..Client::default()
        };
        Fake { dir, c }
    }

    fn write(&self, name: &str, data: &str) {
        fs::write(self.dir.path().join(name), data).unwrap();
    }

    /// Sets the stdout of call `n` (counting from 1).
    fn reply(&self, n: usize, stdout: &str) {
        self.write(&format!("{n}.out"), stdout);
    }

    /// Sets the stdout of call `n` to a fixture file.
    fn reply_fixture(&self, n: usize, name: &str) {
        self.reply(n, &fs::read_to_string(fixture(name)).unwrap());
    }

    /// Makes call `n` print `stderr` and exit with `code`.
    fn fail(&self, n: usize, code: i32, stderr: &str) {
        self.write(&format!("{n}.err"), stderr);
        self.write(&format!("{n}.code"), &code.to_string());
    }

    /// Returns the argv of every call so far, without the program name.
    fn calls(&self) -> Vec<Vec<String>> {
        read_calls(self.dir.path())
    }

    #[track_caller]
    fn want_calls(&self, want: &[&[&str]]) {
        assert_eq!(self.calls(), want);
    }
}

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
        .to_str()
        .unwrap()
        .to_owned()
}

const HOME_SESSION: &str = "session:01a1f427-2943-768f-8de3-442780073eb9";
const SPLIT_SESSION: &str = "session:01a2085c-ff59-77df-819e-6652362414b3";
const CTX: Deadline = Deadline::NONE;

/// The owner client in `tests/fixtures/size.json`.
const PHONE: &str = "client:01a26499-0e89-71b9-8fca-af7c29c4956b";

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|&s| s.to_owned()).collect()
}

fn pane(session: &str, tab: &str, id: &str) -> Pane {
    Pane {
        session: session.into(),
        tab: tab.into(),
        id: id.into(),
    }
}

fn claude(dir: &str) -> Command {
    Command {
        args: strings(&["claude"]),
        dir: dir.into(),
        ..Command::default()
    }
}

fn path_of(dir: &TempDir) -> String {
    dir.path().to_str().unwrap().to_owned()
}

/// The panes with the given IDs, labelled as Rex labels a pane without a label of its own.
fn shells(ids: &[&str]) -> Vec<TabPane> {
    ids.iter()
        .map(|&id| TabPane {
            id: id.into(),
            label: "shell".into(),
        })
        .collect()
}

/// The call that reads the owner of `pane`.
fn size_call(pane: &str) -> Vec<String> {
    let call = format!(r#"{{"block_id":"{pane}","method":"size"}}"#);
    strings(&["api", "call", "-s", pane, "block.method", &call])
}

// go: internal/rex TestSessionsParsesCapturedOutput
#[test]
fn test_sessions_parses_captured_output() {
    let f = Fake::new();
    f.reply_fixture(1, "ls.json");
    let got = f.c.sessions(CTX).unwrap();
    f.want_calls(&[&["ls", "--json"]]);
    assert_eq!(got.len(), 6, "{got:?}");
    let session = |id: &str, label: &str| Session {
        id: id.into(),
        label: label.into(),
    };
    assert_eq!(got[0], session(HOME_SESSION, "home"));
    assert_eq!(got[2], session(SPLIT_SESSION, "shop-api · review-pr"));
}

// go: internal/rex TestTabsParsesCapturedOutput
#[test]
fn test_tabs_parses_captured_output() {
    let f = Fake::new();
    f.reply_fixture(1, "window-ls.json");
    let got = f.c.tabs(CTX, HOME_SESSION).unwrap();
    f.want_calls(&[&["window", "ls", "-s", HOME_SESSION, "--json"]]);
    let tab = |id: &str, label: &str, pane: &str| Tab {
        session: HOME_SESSION.into(),
        id: id.into(),
        label: label.into(),
        panes: shells(&[pane]),
    };
    assert_eq!(
        got,
        [
            tab(
                "window:01a20d87-f3d2-7b7d-8cfe-bea8857deca7",
                "Window 857deca7",
                "block:01a20d87-f380-78a6-b154-571f3dea376b"
            ),
            tab(
                "window:01a257db-6b81-7728-8285-cdc1d9137e0c",
                "Window d9137e0c",
                "block:01a257db-6b36-741a-928d-e66262707ef8"
            ),
        ]
    );
}

// go: internal/rex TestTabsParsesSplitTab
#[test]
fn test_tabs_parses_split_tab() {
    let f = Fake::new();
    f.reply_fixture(1, "window-ls-split.json");
    let got = f.c.tabs(CTX, SPLIT_SESSION).unwrap();
    assert_eq!(
        got,
        [Tab {
            session: SPLIT_SESSION.into(),
            id: "window:01a213ef-72d1-71c9-aaa7-beb7b5931447".into(),
            label: "Window b5931447".into(),
            panes: shells(&[
                "block:01a213ef-72b2-7b33-b5ca-53a2445bd35e",
                "block:01a21d53-ddf0-7403-811b-ea09c49e66e6",
            ]),
        }]
    );
}

// go: internal/rex TestTabsOfGoneSessionIsEmpty
#[test]
fn test_tabs_of_gone_session_is_empty() {
    let f = Fake::new();
    f.fail(1, 3, "Error: session target \"session:gone\" not found\n");
    assert_eq!(f.c.tabs(CTX, "session:gone").unwrap(), []);
}

// go: internal/rex TestOpenInExistingSession
#[test]
fn test_open_in_existing_session() {
    let f = Fake::new();
    let tmp = tempfile::tempdir().unwrap();
    let dir = path_of(&tmp);
    f.reply(
        1,
        r#"{"sessions":[{"session_id":"session:h","label":"home"},{"session_id":"session:m","label":"maestro"}]}"#,
    );
    f.reply(
        2,
        r#"{"window_id":"window:w","block_ids":["block:b"],"revision":7}"#,
    );
    let prompt = "Work on MAE-12.\nOne PR per task.";
    let cmd = Command {
        args: strings(&["claude", "--session-id", "u-1", prompt]),
        env: strings(&["CLAUDE_CONFIG_DIR=/cfg dir", "EMPTY="]),
        dir: dir.clone(),
        keep_open: false,
    };
    let got = f.c.open(CTX, "maestro", "MAE-12 fix login", &cmd).unwrap();
    assert_eq!(got, pane("session:m", "window:w", "block:b"));
    f.want_calls(&[
        &["ls", "--json"],
        &[
            "window",
            "new",
            "-s",
            "session:m",
            "-c",
            &dir,
            "--focus=false",
            "--json",
            "MAE-12 fix login",
            "--",
            "env",
            "CLAUDE_CONFIG_DIR=/cfg dir",
            "EMPTY=",
            "claude",
            "--session-id",
            "u-1",
            prompt,
        ],
    ]);
}

// go: internal/rex TestOpenCreatesSession
#[test]
fn test_open_creates_session() {
    let f = Fake::new();
    let tmp = tempfile::tempdir().unwrap();
    let dir = path_of(&tmp);
    f.reply(
        1,
        r#"{"sessions":[{"session_id":"session:h","label":"maestro-old"}]}"#,
    );
    f.reply(
        2,
        r#"{"session_id":"session:n","initial_windows":[{"window_id":"window:w","block_ids":["block:b"],"revision":1}]}"#,
    );
    let got = f.c.open(CTX, "maestro", "MAE-3", &claude(&dir)).unwrap();
    assert_eq!(got, pane("session:n", "window:w", "block:b"));
    // No env: the command runs without the env wrapper.
    f.want_calls(&[
        &["ls", "--json"],
        &[
            "new",
            "-c",
            &dir,
            "--window=MAE-3",
            "--json",
            "maestro",
            "--",
            "claude",
        ],
    ]);
}

// go: internal/rex TestOpenCreatesOneSessionForParallelLaunches
#[test]
fn test_open_creates_one_session_for_parallel_launches() {
    let f = Fake::new();
    let tmp = tempfile::tempdir().unwrap();
    let dir = path_of(&tmp);
    f.reply(1, r#"{"sessions":[]}"#);
    f.reply(
        2,
        r#"{"session_id":"session:n","initial_windows":[{"window_id":"window:1","block_ids":["block:1"]}]}"#,
    );
    f.reply(
        3,
        r#"{"sessions":[{"session_id":"session:n","label":"maestro"}]}"#,
    );
    f.reply(4, r#"{"window_id":"window:2","block_ids":["block:2"]}"#);
    thread::scope(|s| {
        for label in ["MAE-1", "MAE-2"] {
            let (c, cmd) = (&f.c, claude(&dir));
            s.spawn(move || c.open(CTX, "maestro", label, &cmd).unwrap());
        }
    });
    let got: Vec<String> = f
        .calls()
        .iter()
        .map(|call| {
            let call: Vec<&str> = call.iter().map(String::as_str).collect();
            subcommand(&call)
        })
        .collect();
    assert_eq!(got, ["ls", "new", "ls", "window new"]);
}

// go: internal/rex TestOpenRejectsOutputWithoutIDs
#[test]
fn test_open_rejects_output_without_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let cmd = claude(&path_of(&tmp));
    let cases = [
        (
            r#"{"sessions":[{"session_id":"session:m","label":"maestro"}]}"#,
            r#"{"window_id":"window:w","block_ids":[]}"#,
        ),
        (
            r#"{"sessions":[{"session_id":"session:m","label":"maestro"}]}"#,
            "created",
        ),
        (
            r#"{"sessions":[]}"#,
            r#"{"session_id":"session:n","initial_windows":[]}"#,
        ),
    ];
    for (sessions, out) in cases {
        let f = Fake::new();
        f.reply(1, sessions);
        f.reply(2, out);
        assert!(f.c.open(CTX, "maestro", "MAE-3", &cmd).is_err(), "{out}");
    }
}

// go: internal/rex TestFocus
#[test]
fn test_focus() {
    let f = Fake::new();
    f.c.focus(CTX, &pane("session:m", "window:w", "block:b"))
        .unwrap();
    f.want_calls(&[
        &["window", "focus", "-s", "session:m", "window:w"],
        &[
            "do",
            "session.select",
            "--timeout=5s",
            "session_id=session:m",
            "window_id=window:w",
        ],
    ]);
}

// go: internal/rex TestFocusReportsAppRefusal
#[test]
fn test_focus_reports_app_refusal() {
    let f = Fake::new();
    f.fail(
        2,
        1,
        "Error: the client refused the action: Remote Control is off\n",
    );
    let err =
        f.c.focus(CTX, &pane("session:m", "window:w", "block:b"))
            .unwrap_err();
    assert_eq!(
        err.to_string(),
        "rex do session.select: the client refused the action: Remote Control is off"
    );
    assert_eq!(f.calls().len(), 2);
}

/// What Rex Rune answers to a `session.select` that comes less than 1.5 seconds after a key
/// reached a terminal, as `rex do` prints it.
const TYPING: &str = "Error: The person is typing; try again after a pause; nothing was done.\n";

#[test]
fn test_focus_asks_again_while_the_app_is_busy() {
    let f = Fake::new();
    f.fail(2, 1, TYPING);
    f.fail(
        3,
        1,
        "Error: Another navigation is still in progress; nothing was done.\n",
    );
    let start = std::time::Instant::now();
    f.c.focus(CTX, &pane("session:m", "window:w", "block:b"))
        .unwrap();
    assert!(start.elapsed() >= 2 * BUSY_PAUSE, "{:?}", start.elapsed());
    assert_eq!(
        f.calls(),
        [
            focus_call(),
            select_call(""),
            select_call(""),
            select_call("")
        ]
    );
}

#[test]
fn test_focus_stops_asking_at_the_deadline() {
    let f = Fake::new();
    for n in 2..=20 {
        f.fail(n, 1, TYPING);
    }
    let start = std::time::Instant::now();
    let deadline = Deadline::after(BUSY_PAUSE * 2);
    let err =
        f.c.focus(deadline, &pane("session:m", "window:w", "block:b"))
            .unwrap_err();
    assert!(start.elapsed() < BUSY_PAUSE * 2, "{:?}", start.elapsed());
    assert_eq!(
        err.to_string(),
        "rex do session.select: The person is typing; try again after a pause; nothing was done."
    );
    let calls = f.calls();
    assert!(calls.len() >= 2, "{calls:?}");
    assert_eq!(calls[0], focus_call());
    assert!(
        calls[1..].iter().all(|c| *c == select_call("")),
        "{calls:?}"
    );
}

/// Returns the `session.select` call for `window:w` of `session:m`, asking `client` when it is
/// not empty.
fn select_call(client: &str) -> Vec<String> {
    let mut call = strings(&["do", "session.select", "--timeout=5s"]);
    if !client.is_empty() {
        call.push(format!("--client={client}"));
    }
    call.extend(strings(&["session_id=session:m", "window_id=window:w"]));
    call
}

fn focus_call() -> Vec<String> {
    strings(&["window", "focus", "-s", "session:m", "window:w"])
}

// go: internal/rex TestFocusAsksTheAppThatShowsTheCaller
#[test]
fn test_focus_asks_the_app_that_shows_the_caller() {
    let mut f = Fake::new();
    f.c.caller = "block:tui".into();
    f.reply_fixture(2, "size.json");
    f.c.focus(CTX, &pane("session:m", "window:w", "block:b"))
        .unwrap();
    assert_eq!(
        f.calls(),
        [focus_call(), size_call("block:tui"), select_call(PHONE)]
    );
}

// go: internal/rex TestFocusWithoutOwnerAsksTheOnlyApp
#[test]
fn test_focus_without_owner_asks_the_only_app() {
    let mut f = Fake::new();
    f.c.caller = "block:tui".into();
    f.reply(
        2,
        r#"{"columns":80,"rows":24,"cell_width_px":8,"cell_height_px":16,"owner":null,"desired":[]}"#,
    );
    f.c.focus(CTX, &pane("session:m", "window:w", "block:b"))
        .unwrap();
    assert_eq!(
        f.calls(),
        [focus_call(), size_call("block:tui"), select_call("")]
    );
}

// go: internal/rex TestFocusOwnerLookupFails
#[test]
fn test_focus_owner_lookup_fails() {
    let gone = "Error: block target \"block:tui\" not found\n";
    let p = pane("session:m", "window:w", "block:b");
    let mut f = Fake::new();
    f.c.caller = "block:tui".into();
    f.fail(2, 3, gone);
    f.c.focus(CTX, &p).expect("one app connected");
    assert_eq!(
        f.calls(),
        [focus_call(), size_call("block:tui"), select_call("")]
    );

    let mut f = Fake::new();
    f.c.caller = "block:tui".into();
    f.fail(2, 3, gone);
    f.fail(
        3,
        3,
        "Error: client target default is ambiguous: multiple app clients are connected\n",
    );
    let err = f.c.focus(CTX, &p).unwrap_err();
    assert_eq!(
        err.to_string(),
        "rex do session.select: client target default is ambiguous: multiple app clients are \
         connected (find the app that shows maestro: rex api call: block target \"block:tui\" \
         not found)"
    );
}

// go: internal/rex TestOwner
#[test]
fn test_owner() {
    let f = Fake::new();
    f.reply_fixture(1, "size.json");
    assert_eq!(f.c.owner(CTX, "block:tui").unwrap(), PHONE);
    assert_eq!(f.calls(), [size_call("block:tui")]);

    let f = Fake::new();
    f.reply(1, "not json");
    let err = f.c.owner(CTX, "block:tui").unwrap_err();
    assert!(err.to_string().contains("parse output"), "{err}");
}

// go: internal/rex TestFocusStopsWhenTabIsGone
#[test]
fn test_focus_stops_when_tab_is_gone() {
    let f = Fake::new();
    f.fail(1, 3, "Error: window target \"window:w\" not found\n");
    let err =
        f.c.focus(CTX, &pane("session:m", "window:w", "block:b"))
            .unwrap_err();
    assert!(is_not_found(&err), "{err}");
    assert_eq!(f.calls().len(), 1);
}

#[test]
fn test_split_with_focus() {
    let f = Fake::new();
    let tmp = tempfile::tempdir().unwrap();
    f.reply(1, r#"{"block_ids":["block:pr"]}"#);
    let anchor = pane("session:m", "window:w", "block:b");
    f.c.split(CTX, &anchor, "PR #4", &claude(&path_of(&tmp)), true)
        .unwrap();
    assert!(f.calls()[0].contains(&"--focus=true".to_owned()));
}

#[test]
fn test_caller_tab() {
    let window = |id: &str, block: &str| {
        format!(
            r#"{{"window_id":"{id}","layers":[{{"blocks":[{{"block_id":"{block}","label":"shell"}}]}}]}}"#
        )
    };
    let tabs = format!(
        r#"{{"session_id":"session:m","windows":[{},{}]}}"#,
        window("window:a", "block:other"),
        window("window:b", "block:me")
    );
    let mut f = Fake::new();
    assert_eq!(f.c.caller_tab(CTX).unwrap(), None);
    assert!(f.calls().is_empty(), "asked rex without a caller");

    f.c.caller = "block:me".into();
    f.reply(1, &tabs);
    let got = f.c.caller_tab(CTX).unwrap().unwrap();
    f.want_calls(&[&["window", "ls", "-s", "block:me", "--json"]]);
    assert_eq!(
        (got.session.as_str(), got.id.as_str()),
        ("session:m", "window:b")
    );
    assert_eq!(got.panes, shells(&["block:me"]));

    f.fail(2, 3, "Error: session target \"block:me\" not found\n");
    assert_eq!(f.c.caller_tab(CTX).unwrap(), None);
}

#[test]
fn test_focus_and_close_pane() {
    let f = Fake::new();
    let p = pane("session:m", "window:w", "block:pr");
    f.c.focus_pane(CTX, &p).unwrap();
    f.c.close_pane(CTX, &p).unwrap();
    f.want_calls(&[
        &["block", "focus", "-s", "session:m", "block:pr"],
        &["block", "close", "-s", "session:m", "block:pr"],
    ]);
    // A pane that is gone cannot get the focus, but it is closed.
    for n in [3, 4] {
        f.fail(n, 3, "Error: block target \"block:pr\" not found\n");
    }
    assert!(is_not_found(&f.c.focus_pane(CTX, &p).unwrap_err()));
    f.c.close_pane(CTX, &p).unwrap();
    f.fail(5, 1, "Error: cannot connect to the server\n");
    assert!(f.c.close_pane(CTX, &p).is_err());
}

// go: internal/rex TestSplit
#[test]
fn test_split() {
    let f = Fake::new();
    let tmp = tempfile::tempdir().unwrap();
    let dir = path_of(&tmp);
    f.reply(
        1,
        r#"{"anchor_id":"block:b","block_ids":["block:pr"],"split_ids":["split:s"],"revision":9}"#,
    );
    let anchor = pane("session:m", "window:w", "block:b");
    let cmd = Command {
        args: strings(&["gh", "pr", "view", "4"]),
        env: strings(&["GH_PAGER=cat"]),
        dir: dir.clone(),
        keep_open: false,
    };
    let got = f.c.split(CTX, &anchor, "PR #4", &cmd, false).unwrap();
    assert_eq!(got, pane("session:m", "window:w", "block:pr"));
    f.want_calls(&[&[
        "split",
        "-s",
        "session:m",
        "-b",
        "block:b",
        "--split=right",
        "--focus=false",
        "--label=PR #4",
        "-c",
        &dir,
        "--json",
        "--",
        "env",
        "GH_PAGER=cat",
        "gh",
        "pr",
        "view",
        "4",
    ]]);
}

// go: internal/rex TestKeepOpen
#[test]
fn test_keep_open() {
    let f = Fake::new();
    let tmp = tempfile::tempdir().unwrap();
    let dir = path_of(&tmp);
    let cmd = Command {
        args: strings(&["gh", "pr", "view", "4"]),
        dir: dir.clone(),
        keep_open: true,
        ..Command::default()
    };
    let window = r#"{"window_id":"window:w","block_ids":["block:b"]}"#;
    let new = r#"{"session_id":"session:n","initial_windows":[{"window_id":"window:w","block_ids":["block:b"]}]}"#;
    f.reply(1, r#"{"block_ids":["block:pr"]}"#);
    let anchor = pane("session:m", "window:w", "block:b");
    f.c.split(CTX, &anchor, "PR #4", &cmd, false).unwrap();
    f.reply(
        2,
        r#"{"sessions":[{"session_id":"session:m","label":"maestro"}]}"#,
    );
    f.reply(3, window);
    f.c.open(CTX, "maestro", "logs", &cmd).unwrap();
    f.reply(4, r#"{"sessions":[]}"#);
    f.reply(5, new);
    f.c.open(CTX, "other", "logs", &cmd).unwrap();
    f.want_calls(&[
        &[
            "split",
            "-s",
            "session:m",
            "-b",
            "block:b",
            "--split=right",
            "--focus=false",
            "--label=PR #4",
            "-c",
            &dir,
            "--keep-open",
            "--json",
            "--",
            "gh",
            "pr",
            "view",
            "4",
        ],
        &["ls", "--json"],
        &[
            "window",
            "new",
            "-s",
            "session:m",
            "-c",
            &dir,
            "--focus=false",
            "--keep-open",
            "--json",
            "logs",
            "--",
            "gh",
            "pr",
            "view",
            "4",
        ],
        &["ls", "--json"],
        &[
            "new",
            "-c",
            &dir,
            "--window=logs",
            "--keep-open",
            "--json",
            "other",
            "--",
            "gh",
            "pr",
            "view",
            "4",
        ],
    ]);
}

// go: internal/rex TestCloseTab
#[test]
fn test_close_tab() {
    let f = Fake::new();
    f.c.close_tab(CTX, &pane("session:m", "window:w", "block:b"))
        .unwrap();
    f.want_calls(&[&["window", "close", "-s", "session:m", "window:w"]]);
}

// go: internal/rex TestCloseTabAlreadyGone
#[test]
fn test_close_tab_already_gone() {
    let f = Fake::new();
    f.fail(1, 3, "Error: window target \"window:w\" not found\n");
    f.c.close_tab(CTX, &pane("session:m", "window:w", ""))
        .unwrap();
}

// go: internal/rex TestCloseTabFailure
#[test]
fn test_close_tab_failure() {
    let f = Fake::new();
    f.fail(1, 1, "Error: connect: no server\n");
    let err =
        f.c.close_tab(CTX, &pane("session:m", "window:w", ""))
            .unwrap_err();
    assert_eq!(err.to_string(), "rex window close: connect: no server");
    assert!(!is_not_found(&err));
}

// go: internal/rex TestErrorUsesFirstStderrLine
#[test]
fn test_error_uses_first_stderr_line() {
    let f = Fake::new();
    f.fail(
        1,
        2,
        "Error: unknown flag: --bogus\n\nUsage:\n  rex ls [flags]\n",
    );
    let err = f.c.sessions(CTX).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Rex(2));
    assert_eq!(err.to_string(), "rex ls: unknown flag: --bogus");
}

// go: internal/rex TestErrorWithoutStderr
#[test]
fn test_error_without_stderr() {
    let f = Fake::new();
    f.write("1.code", "4");
    let err = f.c.tabs(CTX, "session:m").unwrap_err();
    assert_eq!(err.to_string(), "rex window ls: exit status 4");
}

// go: internal/rex TestMissingBinary
#[test]
fn test_missing_binary() {
    let tmp = tempfile::tempdir().unwrap();
    let c = Client {
        path: tmp.path().join("rex").to_str().unwrap().to_owned(),
        ..Client::default()
    };
    let err = c.sessions(CTX).unwrap_err();
    assert!(err.to_string().starts_with("rex ls: "), "{err}");
}

// go: internal/rex TestInvalidInputCallsNothing
#[test]
fn test_invalid_input_calls_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = path_of(&tmp);
    let file = tmp.path().join("file");
    fs::write(&file, "").unwrap();
    let cmd = claude(&dir);
    let p = pane("session:m", "window:w", "block:b");

    type Call<'a> = Box<dyn Fn(&Client) -> bool + 'a>;
    let open = |session: &'static str, label: &'static str, cmd: Command| -> Call<'_> {
        Box::new(move |c| c.open(CTX, session, label, &cmd).is_err())
    };
    let with = |edit: &dyn Fn(&mut Command)| {
        let mut c = cmd.clone();
        edit(&mut c);
        open("maestro", "MAE-1", c)
    };
    let gone = format!("{dir}/gone");
    let file = file.to_str().unwrap();
    let tests: Vec<(&str, Call<'_>)> = vec![
        ("open empty session label", open("", "MAE-1", cmd.clone())),
        ("open dash session label", open("-s", "MAE-1", cmd.clone())),
        ("open empty tab label", open("maestro", "", cmd.clone())),
        (
            "open dash tab label",
            open("maestro", "--help", cmd.clone()),
        ),
        ("open no args", with(&|c| c.args.clear())),
        ("open relative dir", with(&|c| c.dir = "repo".into())),
        ("open missing dir", with(&|c| c.dir = gone.clone())),
        ("open dir is a file", with(&|c| c.dir = file.into())),
        ("open env without =", with(&|c| c.env = strings(&["PATH"]))),
        ("open env option", with(&|c| c.env = strings(&["-i=1"]))),
        (
            "open program with = after env",
            with(&|c| {
                c.env = strings(&["A=1"]);
                c.args = strings(&["B=2"]);
            }),
        ),
        (
            "split no anchor",
            Box::new(|c| c.split(CTX, &Pane::default(), "PR", &cmd, false).is_err()),
        ),
        (
            "split no pane ID",
            Box::new(|c| {
                c.split(CTX, &pane("session:m", "window:w", ""), "PR", &cmd, false)
                    .is_err()
            }),
        ),
        (
            "split empty label",
            Box::new(|c| c.split(CTX, &p, "", &cmd, false).is_err()),
        ),
        (
            "focus no tab",
            Box::new(|c| c.focus(CTX, &pane("session:m", "", "")).is_err()),
        ),
        ("owner no pane", Box::new(|c| c.owner(CTX, "").is_err())),
        ("owner dash pane", Box::new(|c| c.owner(CTX, "-A").is_err())),
        (
            "close no session",
            Box::new(|c| c.close_tab(CTX, &pane("", "window:w", "")).is_err()),
        ),
        ("tabs no session", Box::new(|c| c.tabs(CTX, "").is_err())),
        (
            "tabs dash session",
            Box::new(|c| c.tabs(CTX, "-A").is_err()),
        ),
    ];
    for (name, call) in tests {
        let f = Fake::new();
        assert!(call(&f.c), "{name}: no error");
        assert!(f.calls().is_empty(), "{name}: rex was called");
    }
}
