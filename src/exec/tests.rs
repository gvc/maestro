//! The texts and limits this module takes from Go (Go 1.27.5 prints the texts pinned here).

use std::process::Command;
use std::time::{Duration, Instant};

use super::*;

fn sh(script: &str) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", script]);
    cmd
}

#[test]
fn output_kills_at_the_deadline() {
    let started = Instant::now();
    let out = output(
        &mut sh("echo late >&2; exec sleep 30"),
        Deadline::after(Duration::from_millis(300)),
    )
    .unwrap();
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(exit_text(out.status), "signal: killed");
    assert_eq!(first_line(&out.stderr), "late");
}

#[test]
fn output_reads_both_pipes_before_the_deadline() {
    let script = "i=0; while [ $i -lt 3000 ]; do echo 0123456789012345678901234567890; \
                  echo 0123456789012345678901234567890 >&2; i=$((i+1)); done; exit 4";
    let out = output(&mut sh(script), Deadline::after(Duration::from_secs(60))).unwrap();
    assert_eq!(exit_text(out.status), "exit status 4");
    assert_eq!((out.stdout.len(), out.stderr.len()), (96_000, 96_000));
}

#[test]
fn output_refuses_a_passed_deadline() {
    let err = output(&mut sh("true"), Deadline::after(Duration::ZERO)).unwrap_err();
    assert_eq!(err.to_string(), "context deadline exceeded");
}

#[test]
fn start_errors_read_like_go() {
    let cases: [(&str, Option<&str>, &str); 4] = [
        (
            "/nonexist/rex",
            None,
            "fork/exec /nonexist/rex: no such file or directory",
        ),
        (
            "no-such-rex",
            None,
            "exec: \"no-such-rex\": executable file not found in $PATH",
        ),
        (
            "/bin/echo",
            Some("/nonexist/dir"),
            "chdir /nonexist/dir: no such file or directory",
        ),
        (
            "/bin/echo",
            Some("/etc/hosts"),
            "fork/exec /bin/echo: not a directory",
        ),
    ];
    for (program, dir, want) in cases {
        let mut cmd = Command::new(program);
        if let Some(dir) = dir {
            cmd.current_dir(dir);
        }
        let err = output(&mut cmd, Deadline::NONE).unwrap_err();
        assert_eq!(err.to_string(), want);
    }
}

#[test]
fn look_in_finds_executables_only() {
    let path = std::ffi::OsStr::new("/nonexist:/bin");
    assert_eq!(look_in("sh", path).unwrap(), PathBuf::from("/bin/sh"));
    assert_eq!(
        look_in("hosts", std::ffi::OsStr::new("/etc"))
            .unwrap_err()
            .to_string(),
        "exec: \"hosts\": executable file not found in $PATH"
    );
}

#[test]
fn output_stops_waiting_for_a_held_pipe() {
    let started = Instant::now();
    let err = output_with_wait_delay(
        &mut sh("sleep 30 & echo started"),
        Deadline::NONE,
        Duration::from_millis(200),
    )
    .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(
        err.to_string(),
        "exec: WaitDelay expired before I/O complete"
    );
}
