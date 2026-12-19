//! Ports of `internal/tui/stats_test.go`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use super::launch::*;
use super::*;
use crate::error::Error;
use crate::tui::UsageReader;
use crate::tui::stats::{STATS_INTERVAL, format_cost, format_count};
use crate::tui::theme::{MIDORI_DARK, MIDORI_LIGHT};
use crate::usage::{Report, Usage};

/// A reader that returns canned reports and records its reads.
pub(super) struct FakeUsage {
    reports: BTreeMap<String, Report>, // by config folder
    err: Option<String>,
    reads: Mutex<Vec<(String, Vec<String>)>>,
}

impl FakeUsage {
    pub fn new(reports: BTreeMap<String, Report>) -> FakeUsage {
        FakeUsage {
            reports,
            err: None,
            reads: Mutex::default(),
        }
    }

    fn reads(&self) -> Vec<(String, Vec<String>)> {
        self.reads.lock().unwrap().clone()
    }
}

impl UsageReader for FakeUsage {
    fn read(&self, config_dir: &str, dirs: &[String]) -> (Report, Option<Error>) {
        self.reads
            .lock()
            .unwrap()
            .push((config_dir.into(), dirs.to_vec()));
        let report = self.reports.get(config_dir).cloned().unwrap_or_default();
        (report, self.err.clone().map(Error::other))
    }
}

const USER_HOME: &str = "/h";
const PERSONAL: &str = "/h/.claude-personal";
const WORK: &str = "/h/.claude";

/// Maestro on the personal Claude config, workbench and quiet on the default one.
pub(super) fn stats_config() -> Config {
    let m = Project {
        claude_config_dir: PERSONAL.into(),
        ..maestro()
    };
    Config {
        projects: vec![m, project("quiet", "QUI"), workbench()],
        ..Config::default()
    }
}

fn usage(sessions: usize, input: i64, output: i64, cw: i64, cr: i64, cost: f64) -> Usage {
    Usage {
        sessions,
        input,
        output,
        cache_write: cw,
        cache_read: cr,
        cost,
        ..Usage::default()
    }
}

/// Maestro sessions in both configs, workbench in the default one, and quiet none.
pub(super) fn stats_reports() -> BTreeMap<String, Report> {
    let m1 = usage(3, 1200, 45_000, 2_300_000, 98_000_000, 61.5);
    let m2 = usage(1, 10, 500, 40_000, 900_000, 0.75);
    let w = usage(2, 300, 12_000, 800_000, 9_000_000, 1234.5);
    let mut sum = m2.clone();
    sum.add(&w);
    let dirs = |pairs: &[(&str, &Usage)]| {
        pairs
            .iter()
            .map(|(k, u)| (k.to_string(), (*u).clone()))
            .collect()
    };
    BTreeMap::from([
        (
            PERSONAL.to_string(),
            Report {
                dirs: dirs(&[("/r/maestro", &m1)]),
                total: m1.clone(),
            },
        ),
        (
            WORK.to_string(),
            Report {
                dirs: dirs(&[("/r/maestro", &m2), ("/r/workbench", &w)]),
                total: sum,
            },
        ),
    ])
}

fn stats_model(f: &Arc<FakeUsage>) -> Model {
    let (_dir, mut s, _) = fixture();
    s.user_home = USER_HOME.into();
    // The store's directory must outlive the model.
    std::mem::forget(_dir);
    Model::new(s, stats_config(), "", None).with_usage(f.clone(), WORK)
}

/// Opens the fixture with the fake reader and a clock the test moves, then shows the Stats view
/// and runs its read.
pub(super) fn open_stats(f: &Arc<FakeUsage>, width: u16, height: u16) -> PrModel {
    let mut p = start_pr_at(stats_model(f), width, height);
    p.press("4");
    p
}

/// The lines of the Stats table on screen, without the empty lines below it.
fn table(m: &Model) -> Vec<String> {
    let mut lines = screen(m)[2..2 + m.list_height()].to_vec();
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
}

fn stats_line(m: &Model, prefix: &str) -> String {
    table(m)
        .into_iter()
        .find(|l| l.starts_with(prefix))
        .unwrap_or_else(|| panic!("no table line starts with {prefix:?}"))
}

// go: internal/tui TestStatsShowsProjectsConfigsAndTotal
#[test]
fn test_stats_shows_projects_configs_and_total() {
    let f = Arc::new(FakeUsage::new(stats_reports()));
    let p = open_stats(&f, 100, 24);

    assert_eq!(screen(&p.m)[0], tabs_row("all projects", 100));
    let want = [
        "Projects              Sessions   Input  Output  Cache write  Cache read  Tokens        Cost",
        "  workbench                  2     300     12k         800k        9.0M    9.8M   $1,234.50",
        "  maestro                    4    1.2k     46k         2.3M         99M    101M      $62.25",
        "  quiet                      0       0       0            0           0       0       $0.00",
        "Claude configs        Sessions   Input  Output  Cache write  Cache read  Tokens        Cost",
        "  ~/.claude                  3     310     12k         840k        9.9M     11M   $1,235.25",
        "  ~/.claude-personal         3    1.2k     45k         2.3M         98M    100M      $61.50",
        "Total                        6    1.5k     58k         3.1M        108M    111M   $1,296.75",
    ];
    assert_eq!(table(&p.m), want);
    let repos: Vec<String> = ["/r/maestro", "/r/quiet", "/r/workbench"]
        .map(String::from)
        .to_vec();
    assert_eq!(
        f.reads(),
        [
            (WORK.to_string(), repos.clone()),
            (PERSONAL.to_string(), repos)
        ]
    );
    assert_eq!(screen(&p.m)[1], "/ project  ↑↓ scroll  q quit");
    assert_eq!(
        detail(&p.m),
        [
            "Tokens and cost of the Claude Code sessions in each project's repo",
            "Cost at Anthropic API list prices: a Claude subscription bills its own way",
            "Read at 18:30:00",
            "",
        ]
    );
}

/// With the filter on a project, the config rows split that project's use and the total row goes.
// go: internal/tui TestStatsFilterSplitsAProjectByConfig
#[test]
fn test_stats_filter_splits_a_project_by_config() {
    let f = Arc::new(FakeUsage::new(stats_reports()));
    let mut p = open_stats(&f, 100, 24);
    filter_to(&mut p.m, "maestro");
    let want = [
        "Projects                  Sessions   Input  Output  Cache write  Cache read  Tokens        Cost",
        "  maestro                        4    1.2k     46k         2.3M         99M    101M      $62.25",
        "Claude configs · maestro  Sessions   Input  Output  Cache write  Cache read  Tokens        Cost",
        "  ~/.claude-personal             3    1.2k     45k         2.3M         98M    100M      $61.50",
        "  ~/.claude                      1      10     500          40k        900k    941k       $0.75",
    ];
    assert_eq!(table(&p.m), want);
}

/// A narrow screen drops the least telling columns first; Tokens and Cost stay.
// go: internal/tui TestStatsNarrowScreenDropsColumns
#[test]
fn test_stats_narrow_screen_drops_columns() {
    for (cells, want) in [
        (
            80,
            "Projects              Output  Cache write  Cache read  Tokens        Cost",
        ),
        (
            60,
            "Projects              Output  Cache read  Tokens        Cost",
        ),
        (40, "Projects              Tokens        Cost"),
    ] {
        let f = Arc::new(FakeUsage::new(stats_reports()));
        let p = open_stats(&f, cells, 24);
        assert_eq!(table(&p.m)[0], want, "width {cells}");
    }
}

/// The view reads the transcripts when it opens, then every interval while it shows, and never in
/// another view.
// go: internal/tui TestStatsReadsOnOpenAndEveryInterval
#[test]
fn test_stats_reads_on_open_and_every_interval() {
    let f = Arc::new(FakeUsage::new(stats_reports()));
    let mut p = open_stats(&f, 100, 24);
    assert_eq!(f.reads().len(), 2, "one per config");
    p.poll();
    assert_eq!(f.reads().len(), 2, "before the interval");
    p.advance(STATS_INTERVAL);
    p.poll();
    assert_eq!(f.reads().len(), 4, "after the interval");
    assert_eq!(detail(&p.m)[2], "Read at 18:30:10");

    p.press("1");
    p.advance(STATS_INTERVAL);
    p.poll();
    assert_eq!(f.reads().len(), 4, "in the Tasks view");
    p.press("4");
    assert_eq!(f.reads().len(), 6, "after coming back");
}

/// Until the first read ends, the view says it is reading; a second read does not start while one
/// runs.
// go: internal/tui TestStatsReadingInProgress
#[test]
fn test_stats_reading_in_progress() {
    let f = Arc::new(FakeUsage::new(stats_reports()));
    let mut m = stats_model(&f);
    start(&mut m, 100, 24);
    let mut cmds = m.update(key("4"));
    assert!(!cmds.is_empty(), "the Stats view started no read");
    assert_eq!(table(&m)[0], "Reading transcripts…");
    m.now = Arc::new(|| fixed_now().checked_add(jiff::ToSpan::hours(1)).unwrap());
    assert!(
        m.read_stats().is_none(),
        "a second read started while one runs"
    );
    let Some(Cmd::Run(read)) = cmds.pop() else {
        panic!("want a read command");
    };
    m.update(read());
    assert!(table(&m)[0].starts_with("Projects"), "{}", table(&m)[0]);
}

/// A read error and a model without a price show below the table; a cost that leaves out tokens
/// starts with ≥.
// go: internal/tui TestStatsShowsErrorsAndUnpricedModels
#[test]
fn test_stats_shows_errors_and_unpriced_models() {
    let mut reports = stats_reports();
    let mut u = reports[PERSONAL].dirs["/r/maestro"].clone();
    u.unpriced = vec!["claude-future-9".into()];
    reports.insert(
        PERSONAL.into(),
        Report {
            dirs: BTreeMap::from([("/r/maestro".to_string(), u.clone())]),
            total: u,
        },
    );
    let mut f = FakeUsage::new(reports);
    f.err = Some("permission denied".into());
    let p = open_stats(&Arc::new(f), 100, 24);

    assert!(stats_line(&p.m, "  maestro ").ends_with("≥$62.25"));
    assert!(stats_line(&p.m, "Total ").ends_with("≥$1,296.75"));
    assert!(stats_line(&p.m, "  workbench ").ends_with(" $1,234.50"));
    let d = detail(&p.m);
    assert_eq!(
        d[2],
        "stats: read /h/.claude: permission denied; read /h/.claude-personal: permission denied"
    );
    assert_eq!(
        d[3],
        "No price for claude-future-9: a cost marked ≥ leaves out their tokens"
    );
}

/// ↑↓ scroll a table taller than the screen; n opens no form.
// go: internal/tui TestStatsKeys
#[test]
fn test_stats_keys() {
    let f = Arc::new(FakeUsage::new(stats_reports()));
    let mut p = open_stats(&f, 100, 12); // 4 table lines show
    assert!(table(&p.m)[0].starts_with("Projects"));
    p.press("down");
    assert!(
        table(&p.m)[0].starts_with("  workbench"),
        "{:?}",
        table(&p.m)
    );
    for _ in 0..10 {
        p.press("j");
    }
    let lines = table(&p.m);
    assert!(lines.last().unwrap().starts_with("Total"), "{lines:?}");
    p.press("up");
    let lines = table(&p.m);
    assert!(!lines.last().unwrap().starts_with("Total"), "{lines:?}");
    for k in ["n", "P"] {
        p.press(k);
        assert!(!p.m.form.open(), "{k} opened a form in the Stats view");
    }
}

/// Without a reader, and for a project that is not in config.yml, the view says why it has no
/// numbers.
// go: internal/tui TestStatsWithoutNumbers
#[test]
fn test_stats_without_numbers() {
    let (_dir, s, mut cfg) = fixture();
    let mut m = open(&s, &cfg, 100, 24);
    press_run(&mut m, "4");
    assert_eq!(table(&m)[0], "Stats are not set up");

    cfg.projects.retain(|p| p.name != "workbench");
    let mut m = Model::new(s.clone(), cfg, "", None)
        .with_usage(Arc::new(FakeUsage::new(BTreeMap::new())), WORK);
    start(&mut m, 100, 24);
    press_run(&mut m, "4");
    filter_to(&mut m, "workbench"); // tasks on disk, no config
    assert_eq!(
        table(&m)[0],
        "workbench is not in config.yml: it has no repo to read stats for"
    );
}

// go: internal/tui TestFormatCount
#[test]
fn test_format_count() {
    for (n, want) in [
        (0, "0"),
        (999, "999"),
        (1000, "1.0k"),
        (9949, "9.9k"),
        (9950, "10k"),
        (999_499, "999k"),
        (999_500, "1.0M"),
        (12_345_678, "12M"),
        (3_400_000_000, "3.4B"),
        (2_000_000_000_000, "2.0T"),
    ] {
        assert_eq!(format_count(n), want, "format_count({n})");
    }
}

// go: internal/tui TestFormatCost
#[test]
fn test_format_cost() {
    let cost = |cost: f64, unpriced: &[&str]| Usage {
        cost,
        unpriced: unpriced.iter().map(|s| s.to_string()).collect(),
        ..Usage::default()
    };
    for (u, want) in [
        (cost(0.0, &[]), "$0.00"),
        (cost(0.005, &[]), "$0.01"),
        (cost(999.994, &[]), "$999.99"),
        (cost(1234567.891, &[]), "$1,234,567.89"),
        (cost(12.0, &["x"]), "≥$12.00"),
    ] {
        assert_eq!(format_cost(&u), want);
    }
}

/// The Stats view uses Midori colors only, in both modes.
// go: internal/tui TestStatsColorsComeFromThePalette
#[test]
fn test_stats_colors_come_from_the_palette() {
    let mut reports = stats_reports();
    let mut u = reports[WORK].total.clone();
    u.unpriced = vec!["claude-future-9".into()];
    let dirs = reports[WORK].dirs.clone();
    reports.insert(WORK.into(), Report { dirs, total: u });
    let mut f = FakeUsage::new(reports);
    f.err = Some("permission denied".into());
    let mut p = open_stats(&Arc::new(f), 100, 24);
    super::theme::check_colors(&p.m, &MIDORI_DARK);
    p.m.update(Msg::Background { dark: false });
    super::theme::check_colors(&p.m, &MIDORI_LIGHT);
}
