//! The `TestNoArgs*` tests of `internal/cli/cli_test.go`: `maestro` with no arguments.

use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;
use crate::rex;

/// Output that another thread reads while the TUI writes it.
#[derive(Clone, Default)]
struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

impl Write for SharedBuffer {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The text written to an 80×24 terminal: the characters at the cells the cursor moves put them
/// in. It skips every other escape sequence.
fn text(data: &[u8]) -> String {
    let mut cells = vec![vec![' '; 80]; 24];
    let (mut x, mut y) = (0, 0);
    let data = String::from_utf8_lossy(data);
    let mut chars = data.chars();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            if !c.is_control() && x < 80 && y < 24 {
                cells[y][x] = c;
                x += 1;
            }
            continue;
        }
        match chars.next() {
            Some('[') => {
                let mut params = String::new();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        if c == 'H' {
                            let mut at = params.split(';').map(|n| n.parse().unwrap_or(1));
                            y = at.next().unwrap_or(1usize).saturating_sub(1);
                            x = at.next().unwrap_or(1usize).saturating_sub(1);
                        }
                        break;
                    }
                    params.push(c);
                }
            }
            // A title or a status report ends with BEL or ST.
            Some(']') => {
                for c in chars.by_ref() {
                    if c == '\x07' || c == '\\' {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    cells
        .iter()
        .map(|row| row.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

// go: internal/cli TestNoArgsOpensTUI
#[test]
fn test_no_args_opens_tui() {
    let e = new_env();
    e.create("maestro", "MAE", "Fix the login redirect");
    let (input, mut typed) = io::pipe().unwrap();
    let out = SharedBuffer::default();
    let (mut shown, home) = (out.clone(), e.home.clone());
    let run = thread::spawn(move || {
        let mut err_out = Vec::new();
        let code = main(&[], input, &mut shown, &mut err_out, |k| match k {
            store::HOME_ENV => home.clone(),
            _ => String::new(),
        });
        (code, err_out)
    });

    let deadline = Instant::now() + Duration::from_secs(5);
    while !text(&out.0.lock().unwrap()).contains("Fix the login redirect") {
        assert!(
            Instant::now() < deadline,
            "TUI did not show the task:\n{}",
            text(&out.0.lock().unwrap())
        );
        thread::sleep(Duration::from_millis(10));
    }
    typed.write_all(b"q").unwrap();
    while !run.is_finished() {
        assert!(Instant::now() < deadline, "TUI did not quit on q");
        thread::sleep(Duration::from_millis(10));
    }
    let (code, err_out) = run.join().unwrap();
    assert_eq!((code, String::from_utf8_lossy(&err_out).as_ref()), (0, ""));
    let shown = text(&out.0.lock().unwrap());
    assert!(
        shown.contains("Tasks") && shown.contains("Backlog"),
        "stdout has no view tabs:\n{shown}"
    );
}

/// `q` quits as soon as the TUI starts.
fn quit_at_once(e: &Env, pane: &str) -> (i32, String, String) {
    let (mut out, mut err_out) = (Vec::new(), Vec::new());
    let code = main(&[], Cursor::new("q"), &mut out, &mut err_out, |k| {
        if k == rex::PANE_ENV {
            pane.into()
        } else {
            e.getenv(k)
        }
    });
    (
        code,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err_out).into_owned(),
    )
}

// go: internal/cli TestNoArgsInRexShowsMiseIcon
#[test]
fn test_no_args_in_rex_shows_mise_icon() {
    let e = new_env();
    let (code, out, err_out) = quit_at_once(&e, "block:01a2649f-bcf4-7dd3-ad60-8095883b4732");
    assert_eq!(code, 0, "stderr {err_out:?}");
    let report = "\x1b]7501;state=idle:app=mise\x1b\\";
    let clear = "\x1b]7501;state=clear\x1b\\";
    assert!(
        out.starts_with(report) && out.ends_with(clear),
        "stdout does not start with {report:?} and end with {clear:?}:\n{out:?}"
    );
}

// go: internal/cli TestNoArgsOutsideRexReportsNothing
#[test]
fn test_no_args_outside_rex_reports_nothing() {
    let e = new_env();
    let (code, out, err_out) = quit_at_once(&e, "");
    assert_eq!(code, 0, "stderr {err_out:?}");
    assert!(
        !out.contains("7501"),
        "stdout has a Rex status report:\n{out:?}"
    );
}

// go: internal/cli TestNoArgsBadConfig
#[test]
fn test_no_args_bad_config() {
    let e = new_env();
    let path = Path::new(&e.home).join(store::CONFIG_FILE);
    fs::write(path, "projects:\n  x:\n    bogus: 1\n").unwrap();
    let (code, _, err_out) = quit_at_once(&e, "");
    assert!(
        code == 1 && err_out.contains("config.yml"),
        "exit {code}, stderr {err_out:?}; want exit 1 naming config.yml"
    );
}
