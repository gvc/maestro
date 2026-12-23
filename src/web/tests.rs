//! Tests of the web server, with the real launcher on fakes of rex, claude and gh and on a real git
//! repository.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::board::{Board, Failure};
use super::{Options, serve};
use crate::gh;
use crate::launch::Launcher;
use crate::store::{
    AgentCli, AgentState, CONFIG_FILE, Change, Launch, Look, Project, RexPane, Status, Store, Task,
    TaskEdit,
};
use crate::testkit::{self, Claude, Gh, Rex, Tool};

const PR: &str = "https://github.com/o/r/pull/12";

/// A store with the projects `maestro`, in a real repository, and `notes`, and the fakes.
struct Env {
    store: Store,
    rex: Rex,
    claude: Claude,
    gh: Gh,
    open: Tool,
    _dirs: [TempDir; 2],
}

impl Env {
    fn new() -> Env {
        let home = tempfile::tempdir().unwrap();
        let store = Store::new(home.path());
        let (repo_dir, repo) = testkit::git_repo();
        let config = format!(
            "projects:\n  maestro:\n    repo: {repo}\n    prefix: MAE\n  notes:\n    repo: {repo}\n"
        );
        fs::write(home.path().join(CONFIG_FILE), config).unwrap();
        Env {
            store,
            rex: Rex::new(),
            claude: Claude::new(),
            gh: Gh::new(),
            open: Tool::new("open"),
            _dirs: [home, repo_dir],
        }
    }

    fn launcher(&self) -> Launcher {
        let mut l = Launcher::new(self.store.clone(), self.rex.client(), "/opt/maestro");
        l.claude = self.claude.path.clone();
        l.user = "dev".into();
        l.git_env = testkit::GIT_ENV.map(str::to_owned).to_vec();
        l.gh = Some(gh::Client {
            path: self.gh.path.clone(),
            ..gh::Client::default()
        });
        l
    }

    fn options(&self) -> Options {
        Options {
            port: 0,
            launcher: self.launcher(),
            show_rex: vec![self.open.path.clone(), "rex".into()],
        }
    }

    fn board(&self) -> Arc<Board> {
        let Options {
            launcher, show_rex, ..
        } = self.options();
        Board::new(launcher, show_rex)
    }

    fn project(&self, name: &str) -> Project {
        self.store.config().unwrap().project(name).unwrap().clone()
    }

    fn create(&self, title: &str, status: Status) -> Task {
        let p = self.project("maestro");
        self.store.create(&p, title, "", status).unwrap()
    }

    /// A task in progress with an agent in Rex that has the state `ready`.
    fn launched(&self, title: &str) -> Task {
        let t = self.create(title, Status::InProgress);
        let rec = Launch {
            project: t.project.clone(),
            id: t.id.clone(),
            session_id: "6ff2c2a3-0f5b-4b8c-9f0a-0a4b6a3f1c11".into(),
            worktree: self.project("maestro").repo,
            branch: "dev/task".into(),
            rex: RexPane {
                session: "session:s".into(),
                tab: "window:w".into(),
                pane: "block:a".into(),
            },
            ..Launch::default()
        };
        self.store.create_launch(&rec).unwrap();
        self.rex.add_pane("session:s", "window:w", "block:a");
        self.agent(&t.id, AgentState::Ready);
        t
    }

    fn agent(&self, id: &str, state: AgentState) {
        self.store.set_agent(id, state, "Stop", "", false).unwrap();
    }

    /// Makes gh answer that the branch has a PR in `state` whose last commit is `head`.
    fn pr(&self, state: &str, head: &str) {
        let pr = json!({
            "number": 12, "state": state, "url": PR, "title": "Fix it", "isDraft": false,
            "baseRefName": "main", "headRefName": "dev/task", "headRefOid": head,
        });
        self.gh.reply("pr-view", &pr.to_string());
    }

    fn status(&self, id: &str) -> Status {
        self.store.get(id).unwrap().status
    }
}

/// The page that the browsers have now.
fn page(board: &Board) -> Value {
    serde_json::from_str(&board.pages().borrow()).unwrap()
}

fn task(board: &Board, id: &str) -> Value {
    let page = page(board);
    let tasks = page["tasks"].as_array().unwrap();
    let found = tasks.iter().find(|t| t["id"] == id);
    found
        .unwrap_or_else(|| panic!("no task {id} in {page:#}"))
        .clone()
}

/// Runs the board's timer by hand until `seen`.
fn work_until(board: &Arc<Board>, what: &str, seen: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !seen() {
        assert!(Instant::now() < end, "never: {what}\n{:#}", page(board));
        board.tick();
        thread::sleep(Duration::from_millis(20));
    }
}

fn refusal(outcome: Result<impl std::fmt::Debug, Failure>) -> String {
    match outcome.unwrap_err() {
        Failure::Refused(why) => why,
        other => panic!("want a refusal, got {other:?}"),
    }
}

#[test]
fn the_page_has_the_tasks_and_what_they_can_do() {
    let e = Env::new();
    let todo = e.create("Write the README", Status::Todo);
    let done = e.create("Ship it", Status::Done);
    e.store.set_status(&done.id, Status::Done).unwrap();
    let launched = e.launched("Fix the login");
    let board = e.board();

    let t = task(&board, &todo.id);
    assert_eq!(t["can"]["start"], "launch");
    assert_eq!(t["can"]["move"], json!(["notes", "temp"]));
    assert_eq!(t["can"]["delete"], "task");
    assert_eq!(t["can"]["done"], Value::Null);
    assert_eq!(
        t["cannot"]["done"],
        "MAE-1 is todo: only in progress tasks are marked done"
    );
    assert_eq!(t["launch"], Value::Null);

    assert_eq!(task(&board, &done.id)["kept"], true);

    let t = task(&board, &launched.id);
    assert_eq!(t["agent"], "ready");
    assert_eq!(t["can"]["start"], "focus");
    assert_eq!(t["can"]["sleep"], "now");
    assert_eq!(t["launch"]["branch"], "dev/task");

    let projects = page(&board)["projects"].clone();
    assert_eq!(projects[0]["prefix"], "MAE");
    let counts = json!({"todo": 1, "in-progress": 1, "done": 1});
    assert_eq!(projects[0]["counts"], counts);
}

#[test]
fn the_page_leaves_out_archived_projects_and_old_done_tasks() {
    let e = Env::new();
    let old = e.create("Ship it", Status::Done);
    let path = e.store.home.join("projects/maestro/MAE-1.md");
    let text = fs::read_to_string(&path).unwrap();
    let line = text.lines().find(|l| l.starts_with("done: ")).unwrap();
    fs::write(&path, text.replace(line, "done: 2020-01-01T00:00:00Z")).unwrap();
    let notes = e.project("notes");
    let hidden = e.store.create(&notes, "Sort", "", Status::Todo).unwrap();
    let board = e.board();
    let ids = |board: &Board| -> Vec<String> {
        let page = page(board);
        let tasks = page["tasks"].as_array().unwrap().iter();
        tasks.map(|t| t["id"].as_str().unwrap().into()).collect()
    };
    assert_eq!(ids(&board), [hidden.id.as_str()], "{} is old", old.id);

    let archive = crate::store::ProjectEdit {
        archived: Some(true),
        ..Default::default()
    };
    board.edit_project("notes", archive).unwrap();
    assert!(ids(&board).is_empty());
    assert_eq!(page(&board)["projects"][1]["archived"], true);
    assert_eq!(
        refusal(board.create("notes", "More", "", &[], Status::Todo, None)),
        "project notes is archived"
    );
}

#[test]
fn start_launches_a_task_then_shows_its_tab() {
    let e = Env::new();
    let t = e.create("Fix the login", Status::Todo);
    let board = e.board();
    board.start(&t.id, None).unwrap();
    assert_eq!(e.claude.runs().len(), 1);
    assert_eq!(e.status(&t.id), Status::InProgress);
    let shown = task(&board, &t.id);
    assert_eq!(shown["status"], "in-progress");
    assert_eq!(shown["launch"]["branch"], "dev/fix-the-login");
    assert!(e.open.calls().is_empty(), "a launch leaves the browser");

    board.start(&t.id, None).unwrap();
    let calls = e.rex.calls();
    assert_eq!(calls.last().unwrap()[..2], ["do", "session.select"]);
    assert_eq!(e.open.calls(), [["rex"]], "Rex comes to the front");
}

#[test]
fn a_launch_with_a_plugin_needs_its_skill() {
    let e = Env::new();
    let t = e.create("Fix the login", Status::Todo);
    let skills = std::path::Path::new(&e.project("maestro").repo).join(".claude/skills/grilling");
    fs::create_dir_all(&skills).unwrap();
    fs::write(skills.join("SKILL.md"), "").unwrap();
    let board = e.board();
    assert_eq!(
        refusal(board.start(&t.id, Some("grilling"))),
        "MAE-1: still looking for the grilling skill: try g again"
    );
    work_until(&board, "a skill check", || {
        task(&board, &t.id)["plugins"]["grilling"] == Value::Null
    });
    assert_eq!(
        task(&board, &t.id)["plugins"]["junji"],
        "MAE-1: the agents of maestro have no junji skill"
    );
    board.start(&t.id, Some("grilling")).unwrap();
    let prompt = e.claude.runs()[0].args.last().unwrap().clone();
    assert!(prompt.contains("Grilling rules"), "{prompt}");
    assert_eq!(
        task(&board, &t.id)["plugins"]["grilling"],
        "MAE-1 is launched: g grills only at launch; ask its agent in its tab"
    );
}

#[test]
fn the_page_has_the_plugins_that_are_on() {
    let e = Env::new();
    let t = e.create("Fix the login", Status::Todo);
    let dir = e.store.home.join("plugins/review");
    fs::create_dir_all(&dir).unwrap();
    let manifest = "key: r\nlabel: review\nverb: reviews\nhelp: launch to review\n";
    fs::write(dir.join("plugin.yml"), manifest).unwrap();
    fs::write(
        dir.join("rules.md"),
        "Review rules: run {{maestro}} waiting {{id}}.\n",
    )
    .unwrap();
    let config = fs::read_to_string(e.store.home.join(CONFIG_FILE)).unwrap();
    let off = format!("plugins:\n  junji:\n    enabled: false\n{config}");
    fs::write(e.store.home.join(CONFIG_FILE), off).unwrap();

    let board = e.board();
    let page = page(&board);
    let plugins = json!([
        {"name": "grilling", "key": "g", "label": "grill", "help": "launch to grill"},
        {"name": "auto", "key": "A", "label": "auto", "help": "launch to work alone"},
        {"name": "review", "key": "r", "label": "review", "help": "launch to review"},
    ]);
    assert_eq!(page["plugins"], plugins);
    assert_eq!(page["error"], Value::Null);
    // The review plugin needs no skill.
    let plugins = task(&board, &t.id)["plugins"].clone();
    assert_eq!(plugins["review"], Value::Null, "{plugins}");
    assert_eq!(plugins.get("junji"), None, "{plugins}");
    assert_eq!(
        refusal(board.start(&t.id, Some("junji"))),
        "no plugin named junji is on"
    );
    board.start(&t.id, Some("review")).unwrap();
    let prompt = e.claude.runs()[0].args.last().unwrap().clone();
    assert!(
        prompt.ends_with("\n\nReview rules: run /opt/maestro waiting MAE-1.\n"),
        "{prompt}"
    );

    // A bad plugin shows where the errors of config.yml show.
    fs::write(
        dir.join("plugin.yml"),
        "key: rr\nlabel: a\nverb: b\nhelp: c\n",
    )
    .unwrap();
    board.refresh();
    let page = super::tests::page(&board);
    let error = page["error"].as_str().unwrap();
    assert!(
        error.contains("plugin review: ") && error.contains("key must be one character"),
        "{error}"
    );
    assert_eq!(page["plugins"].as_array().unwrap().len(), 2);
}

#[test]
fn a_failed_launch_says_why_and_can_run_again() {
    let e = Env::new();
    let t = e.create("Fix the login", Status::Todo);
    for n in 1..=8 {
        e.rex.fail(n, 1, "Error: no server");
    }
    let board = e.board();
    let Err(Failure::Failed(why)) = board.start(&t.id, None) else {
        panic!("the launch did not fail");
    };
    assert!(why.starts_with("launch MAE-1: rex"), "{why}");
    assert_eq!(task(&board, &t.id)["agent"], Value::Null);
    assert_eq!(task(&board, &t.id)["can"]["start"], "launch");
}

#[test]
fn a_stopped_agent_resumes() {
    let e = Env::new();
    let t = e.launched("Fix the login");
    e.rex.close_pane("block:a");
    let board = e.board();
    work_until(&board, "an agent check", || {
        task(&board, &t.id)["agent"] == "stopped"
    });
    let shown = task(&board, &t.id);
    assert_eq!(shown["can"]["start"], "resume");
    assert_eq!(shown["launch"]["stopped"]["worktreeMissing"], false);
    board.start(&t.id, None).unwrap();
    assert_eq!(e.claude.runs()[0].args[0], "--resume");
    assert!(e.open.calls().is_empty(), "it stays in the background");
}

#[test]
fn an_agent_in_a_turn_sleeps_only_when_the_user_is_sure() {
    let e = Env::new();
    let t = e.launched("Fix the login");
    e.agent(&t.id, AgentState::Working);
    let board = e.board();
    assert_eq!(task(&board, &t.id)["can"]["sleep"], "ask");
    assert_eq!(refusal(board.sleep(&t.id, false)), "MAE-1 is not ready");
    board.sleep(&t.id, true).unwrap();
    let shown = task(&board, &t.id);
    assert_eq!(shown["agent"], "sleeping");
    assert_eq!(shown["can"]["start"], "resume");
}

#[test]
fn a_sleeping_agent_wakes_and_shows_its_tab() {
    let e = Env::new();
    let t = e.launched("Fix the login");
    e.agent(&t.id, AgentState::Ready);
    let board = e.board();
    board.sleep(&t.id, false).unwrap();
    assert!(e.open.calls().is_empty());
    board.start(&t.id, None).unwrap();
    assert_eq!(e.claude.runs()[0].args[0], "--resume");
    let calls = e.rex.calls();
    assert_eq!(calls.last().unwrap()[..2], ["do", "session.select"]);
    assert_eq!(e.open.calls(), [["rex"]], "Rex comes to the front");
}

#[test]
fn a_merge_makes_the_task_done_and_cleans_it_up() {
    let e = Env::new();
    let t = e.create("Fix the login", Status::Todo);
    let board = e.board();
    board.start(&t.id, None).unwrap();
    e.agent(&t.id, AgentState::Ready);
    e.pr(gh::STATE_OPEN, "abc1");
    work_until(&board, "a PR check", || {
        task(&board, &t.id)["can"]["merge"] == true
    });
    assert_eq!(task(&board, &t.id)["launch"]["pr"]["state"], "open");
    assert_eq!(
        refusal(board.merge(&t.id, "abc0")),
        "MAE-1: PR #12 has new commits: read them first"
    );

    e.pr(gh::STATE_MERGED, "abc1");
    board.merge(&t.id, "abc1").unwrap();
    let merge = e.gh.calls().into_iter().find(|c| c.args[1] == "merge");
    assert!(merge.unwrap().args.contains(&"--squash".into()));
    assert_eq!(e.status(&t.id), Status::Done);
    work_until(&board, "the cleanup", || {
        task(&board, &t.id)["launch"] == Value::Null
    });
    assert!(
        !std::path::Path::new(&e.project("maestro").repo)
            .join(".claude/worktrees/MAE-1")
            .exists()
    );
}

#[test]
fn an_open_tui_finishes_the_tasks() {
    let e = Env::new();
    let merged = e.launched("Fix the login");
    let tui = e.store.lock_tui().unwrap();
    e.pr(gh::STATE_MERGED, "abc1");
    let board = e.board();
    work_until(&board, "a PR check", || {
        task(&board, &merged.id)["launch"]["pr"]["state"] == "merged"
    });
    assert_eq!(e.status(&merged.id), Status::InProgress);

    board.done(&merged.id).unwrap();
    board.tick();
    assert_eq!(
        task(&board, &merged.id)["launch"]["cleanup"]["running"],
        false
    );

    // The TUI closes before it is done with the task.
    drop(tui);
    work_until(&board, "a cleanup", || {
        let cleanup = task(&board, &merged.id)["launch"]["cleanup"].clone();
        cleanup == Value::Null || cleanup["error"].is_string()
    });
}

#[test]
fn a_kept_worktree_goes_only_on_request() {
    let e = Env::new();
    let t = e.create("Fix the login", Status::Todo);
    let board = e.board();
    board.start(&t.id, None).unwrap();
    let worktree = task(&board, &t.id)["launch"]["worktree"].clone();
    let worktree = std::path::Path::new(worktree.as_str().unwrap()).to_owned();
    fs::write(worktree.join("new.txt"), "work").unwrap();
    board.done(&t.id).unwrap();
    work_until(&board, "a kept worktree", || {
        task(&board, &t.id)["can"]["delete"] == "worktree"
    });
    assert_eq!(
        task(&board, &t.id)["launch"]["cleanup"]["kept"],
        "uncommitted changes in 1 file"
    );
    assert!(worktree.join("new.txt").exists());
    board.discard(&t.id).unwrap();
    assert!(!worktree.exists());
    assert_eq!(task(&board, &t.id)["launch"], Value::Null);
}

#[test]
fn an_edit_does_not_undo_the_change_of_an_agent() {
    let e = Env::new();
    let p = e.project("maestro");
    let text = "Old.\n\n## Checklist\n\n- [ ] One\n- [ ] Two";
    let t = e.store.create(&p, "Title", text, Status::Todo).unwrap();
    let board = e.board();
    let change = |from: &str, to: &str| {
        Some(Change {
            from: from.to_owned(),
            to: to.to_owned(),
        })
    };
    let edit = TaskEdit {
        title: change("Title", "New title"),
        description: change("Old.", "New."),
        ..TaskEdit::default()
    };
    board.edit(&t.id, &edit).unwrap();
    let shown = task(&board, &t.id);
    assert_eq!(shown["title"], "New title");
    assert_eq!(shown["descriptionHtml"], "<p>New.</p>\n");

    let late = TaskEdit {
        description: change("Old.", "Mine."),
        ..TaskEdit::default()
    };
    let Err(Failure::Failed(why)) = board.edit(&t.id, &late) else {
        panic!("the late edit did not fail");
    };
    assert!(
        why.ends_with("the description changed during the edit"),
        "{why}"
    );
    let empty = TaskEdit {
        title: change("New title", ""),
        ..TaskEdit::default()
    };
    assert!(board.edit(&t.id, &empty).is_err());

    board.check(&t.id, 2, "Two", true).unwrap();
    assert_eq!(task(&board, &t.id)["checklist"][1]["done"], true);
    assert_eq!(
        refusal(board.check(&t.id, 1, "Two", true)),
        "the checklist of MAE-1 changed"
    );
    board
        .comment(&t.id, "See https://example.com/a_b.")
        .unwrap();
    assert_eq!(
        task(&board, &t.id)["comments"][0]["html"],
        "<p>See <a href=\"https://example.com/a_b\" target=\"_blank\" rel=\"noreferrer\">\
         https://example.com/a_b</a>.</p>\n"
    );
}

#[test]
fn tasks_move_between_lists_and_projects() {
    let e = Env::new();
    let board = e.board();
    let items = ["One".to_owned(), "Two".to_owned()];
    let made = board.create("maestro", " Sort ", "All.", &items, Status::Todo, None);
    let id = made.unwrap();
    let t = task(&board, &id);
    assert_eq!(
        (&t["title"], &t["description"]),
        (&json!("Sort"), &json!("All."))
    );
    assert_eq!(
        t["checklist"],
        json!([{"text": "One", "done": false}, {"text": "Two", "done": false}])
    );
    assert_eq!(
        refusal(board.set_status(&id, Status::Todo)),
        "MAE-1 is todo: only backlog tasks move to todo"
    );
    board.set_status(&id, Status::Backlog).unwrap();
    assert_eq!(task(&board, &id)["status"], "backlog");
    refusal(board.set_status(&id, Status::Done));
    let moved = board.move_task(&id, "notes").unwrap();
    assert_eq!(moved, "NOT-1");
    board.delete(&moved).unwrap();
    assert!(page(&board)["tasks"].as_array().unwrap().is_empty());
    assert!(matches!(board.delete(&moved), Err(Failure::NotFound(_))));
}

#[test]
fn a_launched_task_keeps_its_agent_cli() {
    let e = Env::new();
    let board = e.board();
    let t = e.launched("Fix it");
    board.refresh();
    let shown = task(&board, &t.id);
    assert_eq!(shown["agentCli"], json!(null));
    assert_eq!(shown["launch"]["agentCli"], "claude");
    let edit = TaskEdit {
        agent: Some(Change {
            from: None,
            to: Some(AgentCli::Opencode),
        }),
        ..TaskEdit::default()
    };
    assert_eq!(
        refusal(board.edit(&t.id, &edit)),
        format!("{} is launched: its agent keeps its CLI", t.id)
    );
    assert_eq!(e.store.get(&t.id).unwrap().agent, None);
}

#[test]
fn the_page_has_the_look_of_the_tui() {
    let e = Env::new();
    let board = e.board();
    assert_eq!(page(&board)["look"], "plain");
    e.store.set_look(Look::Cyber).unwrap(); // `c` in the TUI
    board.refresh();
    assert_eq!(page(&board)["look"], "cyber");
    board.set_look(Look::Plain).unwrap();
    assert_eq!(page(&board)["look"], "plain");
    assert_eq!(e.store.look().unwrap(), Look::Plain);
}

#[test]
fn the_pr_page_has_the_look_and_the_mode_of_the_browser() {
    let e = Env::new();
    let t = e.launched("Fix the login");
    e.pr(gh::STATE_OPEN, "abc1");
    e.gh.reply("pr-diff", "");
    let board = e.board();
    work_until(&board, "a PR check", || {
        task(&board, &t.id)["can"]["pr"] == true
    });
    let dark = board.pr_page(&t.id, Look::Plain, true).unwrap();
    assert!(dark.contains("<h1>Fix it</h1>") && dark.contains("@media not all {"));
    let calls = e.gh.calls().len();
    let light = board.pr_page(&t.id, Look::Plain, false).unwrap();
    assert!(light.contains("@media all {"));
    assert_eq!(e.gh.calls().len(), calls, "the page is ready");
    let saved = e.store.read_review("maestro", &t.id).unwrap();
    assert_eq!(saved, None, "the TUI has pages of its own");
    let cyber = board.pr_page(&t.id, Look::Cyber, false).unwrap();
    assert!(cyber.contains("--chip:") && !light.contains("--chip:"));
}

/// Gives what `serve` prints to the test.
struct Lines(mpsc::Sender<String>);

impl Write for Lines {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let _ = self.0.send(String::from_utf8_lossy(data).into_owned());
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Sends a request and returns the connection, to read the answer from.
fn send(host: &str, method: &str, path: &str, headers: &str, body: &str) -> BufReader<TcpStream> {
    let mut stream = TcpStream::connect(host).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {}\r\n\
         {headers}\r\n{body}",
        body.len()
    )
    .unwrap();
    BufReader::new(stream)
}

fn answer(mut reader: BufReader<TcpStream>) -> (u16, String) {
    let mut text = String::new();
    reader.read_to_string(&mut text).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, body.to_owned())
}

#[test]
fn the_server_streams_the_page_and_takes_json() {
    let e = Env::new();
    let (tx, rx) = mpsc::channel();
    let options = e.options();
    // It serves until the tests end.
    thread::spawn(move || serve(options, &mut Lines(tx)));
    let mut said = String::new();
    while !said.ends_with('\n') {
        said += &rx.recv_timeout(Duration::from_secs(20)).unwrap();
    }
    let host = said.trim().strip_prefix("maestro web: http://").unwrap();

    let events = send(host, "GET", "/api/events", "", "");
    let mut pages = events.lines().filter_map(|line| {
        let line = line.unwrap();
        let page = line.strip_prefix("data: ")?;
        Some(serde_json::from_str::<Value>(page).unwrap())
    });
    assert_eq!(pages.next().unwrap()["tasks"], json!([]));

    let json = "Content-Type: application/json\r\n";
    let body = r#"{"project": "maestro", "title": "Sort", "status": "todo"}"#;
    let made = answer(send(host, "POST", "/api/tasks", json, body));
    assert_eq!(made, (200, "\"MAE-1\"".into()));
    assert!(pages.any(|p| p["tasks"][0]["id"] == "MAE-1"));

    // A task with its own agent CLI, then back to the project's.
    let body = r#"{"project": "maestro", "title": "Port", "status": "backlog", "agent": "codex"}"#;
    assert_eq!(
        answer(send(host, "POST", "/api/tasks", json, body)),
        (200, "\"MAE-2\"".into())
    );
    assert!(pages.any(|p| {
        let port = p["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == "MAE-2")
            .cloned();
        port.is_some_and(|t| t["agentCli"] == "codex") && p["projects"][0]["agentCli"] == "claude"
    }));
    let body = r#"{"project": "maestro", "title": "X", "status": "todo", "agent": "gemini"}"#;
    assert_eq!(answer(send(host, "POST", "/api/tasks", json, body)).0, 422);
    let body = r#"{"agent": {"from": "codex", "to": null}}"#;
    assert_eq!(
        answer(send(host, "POST", "/api/tasks/MAE-2/edit", json, body)).0,
        200
    );
    assert_eq!(e.store.get("MAE-2").unwrap().agent, None);

    let refused = answer(send(host, "POST", "/api/tasks/MAE-1/sleep", json, "{}"));
    let why = r#"{"error":"MAE-1 is todo: only in progress tasks sleep"}"#;
    assert_eq!(refused, (409, why.into()));
    let unknown = answer(send(host, "POST", "/api/tasks/MAE-9/done", json, "{}"));
    assert_eq!(unknown.0, 404);

    let look = answer(send(
        host,
        "POST",
        "/api/look",
        json,
        r#"{"look": "cyber"}"#,
    ));
    assert_eq!(look, (200, "null".into()));
    assert!(pages.any(|p| p["look"] == "cyber"));

    // What a form or a script of another site can send.
    let form = "Content-Type: text/plain\r\n";
    assert_eq!(answer(send(host, "POST", "/api/tasks", form, body)).0, 415);
    let other = "Content-Type: application/json\r\nOrigin: https://evil.example\r\n";
    assert_eq!(answer(send(host, "POST", "/api/tasks", other, body)).0, 403);
    assert_eq!(e.store.list().0.len(), 2);

    assert_eq!(answer(send(host, "GET", "/", "", "")).0, 200);
    assert_eq!(answer(send(host, "GET", "/nothing", "", "")).0, 404);
}

#[test]
fn a_port_in_use_is_an_error() {
    let e = Env::new();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut options = e.options();
    options.port = taken.local_addr().unwrap().port();
    let err = serve(options, &mut io::sink()).unwrap_err().to_string();
    assert!(err.contains("is in use"), "{err}");
}

#[test]
fn the_page_marks_the_built_in_project_and_its_tasks() {
    let e = Env::new();
    let temp = e.project("temp");
    let t = e
        .store
        .create(&temp, "Quick question", "", Status::InProgress)
        .unwrap();
    let folder = e.store.temp_folder(&t.id);
    e.store
        .create_launch(&Launch {
            project: temp.name.clone(),
            id: t.id.clone(),
            worktree: folder.clone(),
            rex: RexPane {
                session: "session:s".into(),
                tab: "window:t".into(),
                pane: "block:t".into(),
            },
            ..Launch::default()
        })
        .unwrap();
    e.rex.add_pane("session:s", "window:t", "block:t");
    e.agent(&t.id, AgentState::Ready);
    let board = e.board();
    board.tick();

    let page = page(&board);
    let projects = page["projects"].as_array().unwrap();
    let built_in: Vec<&Value> = projects.iter().filter(|p| p["builtIn"] == true).collect();
    assert_eq!(built_in.len(), 1, "{projects:#?}");
    assert_eq!(built_in[0]["name"], "temp");
    assert_eq!(built_in[0]["prefix"], "TMP");
    assert_eq!(built_in[0]["repo"], temp.repo);

    let t = task(&board, "TMP-1");
    assert_eq!(t["launch"]["temp"], true);
    assert_eq!(t["launch"]["worktree"], folder);
    assert_eq!(t["launch"]["branch"], "");
    assert_eq!(t["cannot"]["pr"], "TMP-1 is a temp task: it has no PR");
    assert!(e.gh.calls().is_empty(), "gh ran: {:?}", e.gh.calls());
}
