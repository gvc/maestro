//! Ports of `internal/tui/launch_test.go`: the fake launcher, the model whose clock the test moves,
//! and the launch tests.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use jiff::ZonedDateTime;

use crate::error::{Error, Result};
use crate::exec::Deadline;
use crate::gh;
use crate::launch;
use crate::launch::Check;
use crate::plugin::Plugin;
use crate::store::{Cleanup, Launch, PrPane, Project, RexPane, Status, Store};
use crate::testkit;
use crate::tui::Launcher;

use super::moves::err_line;
use super::*;

/// What the fake was asked to do, and how it answers.
#[derive(Default)]
pub(super) struct Calls {
    pub launched: Vec<String>, // project/ID
    pub grilled: Vec<String>,
    pub planned: Vec<String>,
    /// The launches with another plugin: plugin:project/ID.
    pub with: Vec<String>,
    /// The projects without the grilling skill, those with the junji skill, and the projects whose
    /// skills were looked for, with the skills sought.
    pub no_grilling: Vec<String>,
    pub junji: Vec<String>,
    pub skill_checks: Vec<String>,
    pub sought: Vec<Vec<String>>,
    pub skill_err: Option<String>,
    pub focused: Vec<String>,
    pub err: Option<String>,

    pub prs: HashMap<String, gh::Pr>, // by project/ID; missing: no PR
    pub pr_err: Option<String>,
    pub pr_checks: Vec<String>,
    pub shown: Vec<String>, // project/ID#number
    pub show_err: Option<String>,
    pub browsed: Vec<String>, // URL
    pub browse_err: Option<String>,
    pub merged: Vec<String>, // project/ID#number
    pub merge_err: Option<String>,

    pub cleaned: Vec<String>,
    /// The cleanups that delete a worktree with its changes.
    pub discarded: Vec<String>,
    pub clean_err: Option<String>,
    /// When set, a cleanup keeps the worktree for this reason.
    pub kept: String,

    pub stopped: HashMap<String, Check>, // by project/ID: the agent stopped
    pub check_err: Option<String>,
    pub checked: Vec<String>, // project/ID
    pub resumed: Vec<String>,
    pub resume_err: Option<String>,
    pub slept: Vec<String>, // project/ID
    pub sleep_err: Option<String>,
}

/// Records calls. A launch writes the record and the status, a resume the new pane, a sleep its
/// mark, and a cleanup removes the record or keeps it, the way the real launcher does. An agent
/// runs unless `stopped` holds its check.
pub(super) struct Fake {
    pub store: Store,
    calls: Mutex<Calls>,
}

fn fail(message: &Option<String>) -> Result<()> {
    match message {
        Some(m) => Err(Error::other(m.clone())),
        None => Ok(()),
    }
}

fn pane(name: &str) -> RexPane {
    RexPane {
        session: format!("session:{name}"),
        tab: format!("window:{name}"),
        pane: format!("block:{name}"),
    }
}

impl Fake {
    pub fn new(store: &Store) -> Fake {
        Fake {
            store: store.clone(),
            calls: Mutex::default(),
        }
    }

    pub fn calls(&self) -> MutexGuard<'_, Calls> {
        self.calls.lock().unwrap()
    }

    fn start(&self, err: &Option<String>, p: &Project, id: &str) -> Result<Launch> {
        fail(err)?;
        let rec = Launch {
            project: p.name.clone(),
            id: id.into(),
            rex: pane("1"),
            ..Launch::default()
        };
        self.store.create_launch(&rec)?;
        self.store.set_status(id, Status::InProgress)?;
        Ok(rec)
    }
}

impl Launcher for Fake {
    fn launch(&self, _: Deadline, p: &Project, id: &str) -> Result<Launch> {
        let mut calls = self.calls();
        calls.launched.push(format!("{}/{id}", p.name));
        self.start(&calls.err, p, id)
    }

    fn skills(&self, _: Deadline, p: &Project, skills: &[String]) -> (Vec<String>, Option<Error>) {
        let mut calls = self.calls();
        calls.skill_checks.push(p.name.clone());
        calls.sought.push(skills.to_vec());
        let has = |skill: &String| match skill.as_str() {
            "grilling" => !calls.no_grilling.contains(&p.name),
            "junji" => calls.junji.contains(&p.name),
            _ => false,
        };
        let found = skills.iter().filter(|s| has(s)).cloned().collect();
        (found, fail(&calls.skill_err).err())
    }

    fn launch_with(&self, _: Deadline, p: &Project, id: &str, plugin: &Plugin) -> Result<Launch> {
        let mut calls = self.calls();
        let task = format!("{}/{id}", p.name);
        match plugin.name.as_str() {
            "grilling" => calls.grilled.push(task),
            "junji" => calls.planned.push(task),
            name => calls.with.push(format!("{name}:{task}")),
        }
        self.start(&calls.err, p, id)
    }

    fn focus(&self, _: Deadline, rec: &Launch) -> Result<()> {
        let mut calls = self.calls();
        calls.focused.push(format!("{}/{}", rec.project, rec.id));
        fail(&calls.err)
    }

    fn check(&self, _: Deadline, rec: &Launch) -> Result<Check> {
        let key = format!("{}/{}", rec.project, rec.id);
        let mut calls = self.calls();
        calls.checked.push(key.clone());
        fail(&calls.check_err)?;
        Ok(calls.stopped.get(&key).copied().unwrap_or(Check {
            running: true,
            ..Check::default()
        }))
    }

    fn resume(&self, _: Deadline, p: &Project, id: &str) -> Result<Launch> {
        let key = format!("{}/{id}", p.name);
        let mut calls = self.calls();
        calls.resumed.push(key.clone());
        fail(&calls.resume_err)?;
        calls.stopped.remove(&key);
        self.store.update_launch(&p.name, id, |r| {
            r.rex = pane("r");
            (r.pr, r.cleanup) = (PrPane::default(), Cleanup::default());
            r.asleep = false;
            Ok(())
        })?;
        self.store.get_launch(&p.name, id)
    }

    fn sleep(&self, _: Deadline, rec: &Launch) -> Result<()> {
        let key = format!("{}/{}", rec.project, rec.id);
        let mut calls = self.calls();
        calls.slept.push(key.clone());
        fail(&calls.sleep_err)?;
        calls.stopped.entry(key).or_default();
        self.store.update_launch(&rec.project, &rec.id, |r| {
            r.asleep = true;
            Ok(())
        })
    }

    fn pr(&self, _: Deadline, rec: &Launch) -> Result<Option<gh::Pr>> {
        let key = format!("{}/{}", rec.project, rec.id);
        let mut calls = self.calls();
        calls.pr_checks.push(key.clone());
        fail(&calls.pr_err)?;
        Ok(calls.prs.get(&key).cloned())
    }

    fn show_pr(&self, _: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<()> {
        let mut calls = self.calls();
        let shown = format!("{}/{}#{}", rec.project, rec.id, pr.number);
        calls.shown.push(shown);
        fail(&calls.show_err)
    }

    fn browse_pr(&self, _: Deadline, pr: &gh::Pr) -> Result<()> {
        let mut calls = self.calls();
        calls.browsed.push(pr.url.clone());
        fail(&calls.browse_err)
    }

    fn merge(&self, _: Deadline, rec: &Launch, pr: &gh::Pr) -> Result<()> {
        let mut calls = self.calls();
        let merged = format!("{}/{}#{}", rec.project, rec.id, pr.number);
        calls.merged.push(merged);
        fail(&calls.merge_err)
    }

    fn discard(&self, _: Deadline, p: &Project, id: &str) -> Result<()> {
        let mut calls = self.calls();
        calls.discarded.push(format!("{}/{id}", p.name));
        fail(&calls.clean_err)?;
        self.store.remove_launch(&p.name, id)
    }

    fn cleanup(&self, _: Deadline, p: &Project, id: &str) -> Result<()> {
        let mut calls = self.calls();
        calls.cleaned.push(format!("{}/{id}", p.name));
        fail(&calls.clean_err)?;
        if calls.kept.is_empty() {
            return self.store.remove_launch(&p.name, id);
        }
        let kept = calls.kept.clone();
        self.store.update_launch(&p.name, id, |r| {
            r.cleanup = Cleanup {
                tab_closed: true,
                kept,
                ..Cleanup::default()
            };
            Ok(())
        })
    }
}

pub(super) fn open_with_launcher(s: &Store, cfg: &Config, launcher: Arc<dyn Launcher>) -> Model {
    let mut m = Model::new(s.clone(), cfg.clone(), "", Some(launcher));
    start(&mut m, 80, 24);
    m
}

/// An open pull request of MAE-2.
pub(super) fn pr12() -> gh::Pr {
    gh::Pr {
        number: 12,
        state: gh::STATE_OPEN.into(),
        url: "https://github.com/o/r/pull/12".into(),
        head_ref_name: "dev/mae-2-fix".into(),
        head_ref_oid: "0123abcd".into(),
        ..gh::Pr::default()
    }
}

/// A model whose clock the test moves.
pub(super) struct PrModel {
    pub m: Model,
    clock: Arc<Mutex<ZonedDateTime>>,
}

/// Sizes the model, runs its first read and everything it starts.
pub(super) fn start_pr(m: Model) -> PrModel {
    start_pr_at(m, 80, 24)
}

/// [`start_pr`] at the given screen size.
pub(super) fn start_pr_at(mut m: Model, width: u16, height: u16) -> PrModel {
    let clock = Arc::new(Mutex::new(fixed_now()));
    let now = clock.clone();
    m.now = Arc::new(move || now.lock().unwrap().clone());
    m.update(Msg::Size(width, height));
    let cmds = m.init();
    run(&mut m, cmds, true);
    PrModel { m, clock }
}

/// Opens the fixture with MAE-2 launched and selected, runs the first read and the PR checks it
/// starts.
pub(super) fn open_pr(f: &Arc<Fake>) -> PrModel {
    let cfg = Config {
        projects: vec![maestro(), workbench()],
        ..Config::default()
    };
    f.store
        .create_launch(&Launch {
            project: "maestro".into(),
            id: "MAE-2".into(),
            worktree: "/r/maestro/.claude/worktrees/MAE-2".into(),
            branch: "dev/mae-2-fix".into(),
            rex: pane("1"),
            ..Launch::default()
        })
        .unwrap();
    start_pr(Model::new(f.store.clone(), cfg, "", Some(f.clone())))
}

/// The fixture and a fake launcher over its store.
pub(super) fn new_pr_fixture() -> (TempDir, Arc<Fake>) {
    let (dir, s, _) = fixture();
    (dir, Arc::new(Fake::new(&s)))
}

pub(super) fn work_line(m: &Model) -> String {
    detail(m)[2].clone()
}

impl PrModel {
    /// Moves the clock on.
    pub fn advance(&self, by: std::time::Duration) {
        let mut now = self.clock.lock().unwrap();
        *now = now.checked_add(by).unwrap();
    }

    /// Runs one timer read and everything it starts.
    pub fn poll(&mut self) {
        let cmds = self.m.update(Msg::Tick);
        run(&mut self.m, cmds, true);
    }

    pub fn press(&mut self, k: &str) {
        let cmds = self.m.update(key(k));
        run(&mut self.m, cmds, true);
    }

    /// Moves the selection to the top of the list, then down to task `id`.
    pub fn select(&mut self, id: &str) {
        for _ in 0..10 {
            self.press("up");
        }
        for _ in 0..10 {
            if selected_line(&self.m).contains(&format!("{id} ")) {
                return;
            }
            self.press("down");
        }
        panic!("{id} is not in the list");
    }
}

/// The rex calls other than the agent checks (window ls).
pub(super) fn actions(calls: Vec<Vec<String>>) -> Vec<Vec<String>> {
    calls
        .into_iter()
        .filter(|c| c.len() < 2 || c[0] != "window" || c[1] != "ls")
        .collect()
}

/// The real launcher over `s`, with a fake rex, claude and gh.
pub(super) fn real_launcher(
    s: &Store,
    rex: &testkit::Rex,
    claude: &testkit::Claude,
    gh_fake: &testkit::Gh,
) -> launch::Launcher {
    let mut l = launch::Launcher::new(s.clone(), rex.client(), "/opt/maestro/maestro");
    l.gh = Some(gh::Client {
        path: gh_fake.path.clone(),
        env: Vec::new(),
    });
    l.claude = claude.path.clone();
    l.user = "dev".into();
    l.git_env = testkit::GIT_ENV.map(str::to_owned).to_vec();
    l.now = s.now.clone();
    l
}

fn hints(m: &Model) -> String {
    screen(m)[1].clone()
}

// go: internal/tui TestEnterLaunchesThenFocuses
#[test]
fn test_enter_launches_then_focuses() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    press(&mut m, &["down"]); // MAE-1, todo
    press_run(&mut m, "enter");

    assert_eq!(f.calls().launched, ["maestro/MAE-1"]);
    assert!(selected_line(&m).contains("MAE-1"), "MAE-1 not kept");
    index_of(&screen(&m), "◐ In progress 2");
    assert!(hints(&m).contains("enter focus") && !hints(&m).contains("b backlog"));

    press_run(&mut m, "enter");
    assert_eq!(f.calls().focused, ["maestro/MAE-1"]);
    assert_eq!(f.calls().launched.len(), 1);
    assert_eq!(err_line(&m), "");
}

// go: internal/tui TestEnterLaunchesFromBacklog
#[test]
fn test_enter_launches_from_backlog() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    press(&mut m, &["2"]);
    press_run(&mut m, "enter");
    assert_eq!(f.calls().launched, ["maestro/MAE-3"]);
    assert_eq!(screen(&m)[2], "No tasks");
}

/// Opens the new-task form of view `view` and types a title.
fn fill_task_form(m: &mut Model, view: &str) {
    press(m, &[view, "n"]);
    type_text(m, "Start me now");
}

#[test]
fn test_ctrl_enter_creates_and_launches() {
    for view in ["1", "2"] {
        let (_dir, s, cfg) = fixture();
        let f = Arc::new(Fake::new(&s));
        let mut m = open_with_launcher(&s, &cfg, f.clone());
        fill_task_form(&mut m, view);
        press_run(&mut m, "ctrl+enter");

        assert!(!m.form.open(), "view {view}: form still open");
        assert_eq!(f.calls().launched, ["maestro/MAE-5"], "view {view}");
        let task = s.get("MAE-5").unwrap();
        assert_eq!(
            (task.title.as_str(), task.status),
            ("Start me now", Status::InProgress)
        );
        assert_eq!(err_line(&m), "");
        press(&mut m, &["1"]);
        index_of(&screen(&m), "◐ In progress 2");
    }
}

#[test]
fn test_a_task_that_launches_from_the_form_spins() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    fill_task_form(&mut m, "1");
    let mut create = m.update(key("ctrl+enter"));
    let Some(Cmd::Run(create)) = create.pop() else {
        panic!("ctrl+enter ran no command");
    };
    let mut launch = m.update(create());
    let Cmd::Run(read) = launch.remove(0) else {
        panic!("no read after the write");
    };
    m.update(read()); // the launch has not returned
    assert!(f.calls().launched.is_empty());
    let row = selected_line(&m);
    assert!(
        row.contains("MAE-5") && row.contains("⠋ launching"),
        "{row}"
    );

    run(&mut m, launch, false);
    assert_eq!(f.calls().launched, ["maestro/MAE-5"]);
    let row = selected_line(&m);
    assert!(row.contains("MAE-5") && !row.contains("launching"), "{row}");
}

#[test]
fn test_a_failed_launch_from_the_form_keeps_the_task() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    f.calls().err = Some("rex new: server not running".into());
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    fill_task_form(&mut m, "1");
    press_run(&mut m, "ctrl+enter");
    assert_eq!(
        err_line(&m),
        "error: launch MAE-5: rex new: server not running"
    );
    assert!(!m.form.open(), "the task is there: the form must close");
    assert_eq!(s.get("MAE-5").unwrap().status, Status::Todo);

    f.calls().err = None;
    press_run(&mut m, "enter"); // the new task is selected
    assert_eq!(f.calls().launched, ["maestro/MAE-5", "maestro/MAE-5"]);
    assert_eq!(s.get("MAE-5").unwrap().status, Status::InProgress);
}

#[test]
fn test_ctrl_enter_launches_only_a_created_task() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    press(&mut m, &["n"]);
    press_run(&mut m, "ctrl+enter");
    index_of(&screen(&m), "│  title is required ");
    press(&mut m, &["esc", "N"]);
    press_run(&mut m, "ctrl+enter"); // no key of the other forms
    assert!(m.form.open() && err_line(&m).is_empty());

    // The write fails: the form stays and nothing launches.
    press(&mut m, &["esc"]);
    fill_task_form(&mut m, "1");
    let dir = s.home.join("projects/maestro");
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, "").unwrap();
    press_run(&mut m, "ctrl+enter");
    assert!(m.form.open() && !m.form.busy);
    index_of(&screen(&m), "file exists");
    assert!(f.calls().launched.is_empty());

    // Without a launcher, the form stays and makes no task.
    let (_dir, s, cfg) = fixture();
    let mut m = open(&s, &cfg, 80, 24);
    fill_task_form(&mut m, "1");
    press_run(&mut m, "ctrl+enter");
    index_of(&screen(&m), "│  launching is not set up ");
    assert!(m.form.open() && s.get("MAE-5").is_err());
}

// go: internal/tui TestGLaunchesWithGrilling
#[test]
fn test_g_launches_with_grilling() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    press(&mut m, &["down"]); // MAE-1, todo
    assert!(hints(&m).contains("enter launch  g grill"), "{}", hints(&m));
    press_run(&mut m, "g");
    assert_eq!(f.calls().grilled, ["maestro/MAE-1"]);
    assert!(f.calls().launched.is_empty());
    index_of(&screen(&m), "◐ In progress 2");
    assert!(hints(&m).contains("enter focus") && !hints(&m).contains("g grill"));

    // A launched task: g refuses, enter still focuses.
    press(&mut m, &["g"]);
    assert_eq!(
        err_line(&m),
        "error: MAE-1 is launched: g grills only at launch; ask its agent in its tab"
    );
    assert_eq!(f.calls().grilled.len(), 1);
    assert!(f.calls().focused.is_empty());

    // From the backlog.
    press(&mut m, &["2"]);
    press_run(&mut m, "g");
    assert_eq!(f.calls().grilled, ["maestro/MAE-1", "maestro/MAE-3"]);

    // An in-progress task without a record does not launch.
    let (_dir, s, cfg) = fixture();
    let mut m = open_with_launcher(&s, &cfg, Arc::new(Fake::new(&s)));
    press(&mut m, &["g"]); // MAE-2
    assert_eq!(
        err_line(&m),
        "error: MAE-2 is in progress: only todo and backlog tasks launch"
    );
}

// go: internal/tui TestGrillErrorNamesGrill
#[test]
fn test_grill_error_names_grill() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    f.calls().err = Some("rex new: server not running".into());
    let mut m = open_with_launcher(&s, &cfg, f);
    press(&mut m, &["down"]);
    press_run(&mut m, "g");
    assert_eq!(
        err_line(&m),
        "error: grill MAE-1: rex new: server not running"
    );
}

// go: internal/tui TestEnterWhileLaunchingIsRefused
#[test]
fn test_enter_while_launching_is_refused() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    press(&mut m, &["down"]);
    let cmds = m.update(key("enter"));
    assert!(!cmds.is_empty(), "enter returned no command");
    assert!(!hints(&m).contains("enter"), "{}", hints(&m));
    assert!(
        m.update(key("enter")).is_empty(),
        "second enter ran a command"
    );
    assert_eq!(err_line(&m), "error: MAE-1 is launching");
    run(&mut m, cmds, false);
    assert_eq!(f.calls().launched.len(), 1);
    assert!(m.launching.is_empty());
}

// go: internal/tui TestEnterRefusals
#[test]
fn test_enter_refusals() {
    let (_dir, s, mut cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    let mut m = open_with_launcher(&s, &cfg, f.clone());

    press(&mut m, &["enter"]); // MAE-2: in progress, no record
    assert_eq!(
        err_line(&m),
        "error: MAE-2 is in progress: only todo and backlog tasks launch"
    );

    // WOR-1, with workbench no longer configured.
    cfg.projects.truncate(1);
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    press(&mut m, &["down", "down", "enter"]);
    assert_eq!(
        err_line(&m),
        "error: project workbench is not in config.yml: add it to launch its tasks"
    );

    let mut m = open(&s, &cfg, 80, 24); // no launcher
    press(&mut m, &["down", "enter"]);
    assert_eq!(err_line(&m), "error: launching is not set up");
    assert!(f.calls().launched.is_empty());
}

// go: internal/tui TestLaunchErrorShowsAndAllowsRetry
#[test]
fn test_launch_error_shows_and_allows_retry() {
    let (_dir, s, cfg) = fixture();
    let f = Arc::new(Fake::new(&s));
    f.calls().err = Some("rex new: server not running".into());
    let mut m = open_with_launcher(&s, &cfg, f.clone());
    press(&mut m, &["down"]);
    press_run(&mut m, "enter");
    assert_eq!(
        err_line(&m),
        "error: launch MAE-1: rex new: server not running"
    );
    assert!(hints(&m).contains("enter launch"), "{}", hints(&m));
    f.calls().err = None;
    press_run(&mut m, "enter");
    assert_eq!(f.calls().launched.len(), 2, "want a retry");
}

/// Launches a task through the TUI with the real launcher, a real git repository, a fake rex and
/// a fake claude, then presses enter again.
// go: internal/tui TestEnterRunsTheRealLauncher
#[test]
fn test_enter_runs_the_real_launcher() {
    let (_dir, s) = new_store();
    let (_repo, repo) = testkit::git_repo();
    let p = Project {
        repo: repo.clone(),
        ..maestro()
    };
    create(&s, &p, "Fix the login redirect", Status::Todo);
    let (rex, claude, gh_fake) = (
        testkit::Rex::new(),
        testkit::Claude::new(),
        testkit::Gh::new(),
    );
    let l = real_launcher(&s, &rex, &claude, &gh_fake);
    let cfg = Config {
        projects: vec![p.clone()],
        ..Config::default()
    };
    let mut m = open_with_launcher(&s, &cfg, Arc::new(l));

    press_run(&mut m, "enter");
    assert_eq!(err_line(&m), "", "launch failed");
    let wt = Path::new(&repo).join(".claude/worktrees/MAE-1");
    let wt = wt.to_str().unwrap();
    assert_eq!(
        testkit::git(wt, &["branch", "--show-current"]),
        "dev/fix-the-login-redirect"
    );
    assert!(s.launch_path("maestro", "MAE-1").exists());
    index_of(&screen(&m), "◐ In progress 1");
    assert!(hints(&m).contains("enter focus"), "{}", hints(&m));
    let runs = claude.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].dir, wt);

    press_run(&mut m, "enter");
    let calls = actions(rex.calls());
    assert_eq!(calls.len(), 4, "want ls, new, window focus, do: {calls:?}");
    assert_eq!(calls[1][0], "new");
    assert_eq!(calls[2][..2], ["window", "focus"]);
    assert_eq!(calls[3][1], "session.select");
    assert_eq!(claude.runs().len(), 1);

    // The Rex app has Remote Control off: the error shows.
    let next = rex.calls().len() + 2; // the do after window focus
    rex.fail(next, 1, "Error: no client connected\n");
    press_run(&mut m, "enter");
    assert_eq!(
        err_line(&m),
        "error: focus MAE-1: rex do session.select: no client connected"
    );
    check_widths(&m, 80, 24);
}
