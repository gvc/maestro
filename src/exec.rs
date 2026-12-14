//! What the clients of other programs need from Go's `os/exec` and `context`: a deadline that
//! kills the program, a `PATH` lookup, and the text Go gave a program that did not start or did
//! not succeed.

use std::env;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::{self, Error, Result};
use crate::filepath;

/// When a command must have ended, as the deadline of a Go `context`. The default is no
/// deadline.
#[derive(Clone, Copy, Debug, Default)]
pub struct Deadline(Option<Instant>);

impl Deadline {
    /// No deadline, as Go's `context.Background()`.
    pub const NONE: Deadline = Deadline(None);

    /// Returns the deadline `timeout` from now, as `context.WithTimeout`.
    pub fn after(timeout: Duration) -> Deadline {
        Deadline(Instant::now().checked_add(timeout))
    }

    /// Returns the earlier of this deadline and `timeout` from now, as `context.WithTimeout` of a
    /// context that has a deadline.
    #[must_use]
    pub fn within(self, timeout: Duration) -> Deadline {
        match (self.0, Deadline::after(timeout).0) {
            (Some(a), Some(b)) => Deadline(Some(a.min(b))),
            (a, b) => Deadline(a.or(b)),
        }
    }

    fn passed(self) -> bool {
        self.0.is_some_and(|at| Instant::now() >= at)
    }
}

/// Runs `cmd` with no input and returns what it printed and how it ended. At `deadline` the
/// program is killed. The error is Go's text for a command that did not run.
pub(crate) fn output(cmd: &mut Command, deadline: Deadline) -> Result<Output> {
    if deadline.passed() {
        return Err(Error::other("context deadline exceeded"));
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| start_error(cmd, &e))?;
    let Some(at) = deadline.0 else {
        return child
            .wait_with_output()
            .map_err(|e| Error::other(error::reason(&e)));
    };
    let stdout = read_all(child.stdout.take());
    let stderr = read_all(child.stderr.take());
    let mut pause = Duration::from_micros(100);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < at => {
                thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(10));
            }
            Ok(None) => {
                // A kill fails only when the program has ended; wait reports how.
                let _ = child.kill();
                break child.wait().map_err(|e| Error::other(error::reason(&e)))?;
            }
            Err(e) => return Err(Error::other(error::reason(&e))),
        }
    };
    Ok(Output {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

/// Reads `pipe` to its end on a thread, so a program that fills one pipe does not block.
fn read_all(pipe: Option<impl Read + Send + 'static>) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut data = Vec::new();
        if let Some(mut pipe) = pipe {
            // What was read before an error is all there is.
            let _ = pipe.read_to_end(&mut data);
        }
        data
    })
}

/// Returns Go's text for a command that did not start.
fn start_error(cmd: &Command, err: &io::Error) -> Error {
    if let Some(dir) = cmd.get_current_dir()
        && let Err(e) = dir.metadata()
    {
        return Error::path("chdir", dir, &e);
    }
    let program = Path::new(cmd.get_program());
    if err.kind() == io::ErrorKind::NotFound
        && !program.as_os_str().as_encoded_bytes().contains(&b'/')
    {
        return not_in_path(&program.display().to_string());
    }
    Error::path("fork/exec", program, err)
}

fn not_in_path(name: &str) -> Error {
    Error::other(format!(
        "exec: {}: executable file not found in $PATH",
        error::quote(name)
    ))
}

/// Returns the file `name` in the first directory of `PATH` that holds an executable of that
/// name, as Go's `exec.LookPath`. A relative directory in `PATH` is refused, as Go refuses it.
pub(crate) fn look_path(name: &str) -> Result<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    look_in(name, &path)
}

fn look_in(name: &str, path: &std::ffi::OsStr) -> Result<PathBuf> {
    for dir in env::split_paths(path) {
        let dir = if dir.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            dir
        };
        let file = dir.join(name);
        let executable = file
            .metadata()
            .is_ok_and(|m| !m.is_dir() && m.permissions().mode() & 0o111 != 0);
        if !executable {
            continue;
        }
        if file.is_absolute() {
            return Ok(file);
        }
        return Err(Error::other(format!(
            "exec: {}: cannot run executable found relative to current directory",
            error::quote(name)
        )));
    }
    Err(not_in_path(name))
}

/// Returns `path` made absolute against the working directory, as Go's `filepath.Abs`.
pub(crate) fn absolute(path: &str) -> Result<String> {
    if path.starts_with('/') {
        return Ok(filepath::clean(path));
    }
    let cwd =
        env::current_dir().map_err(|e| Error::other(format!("getwd: {}", error::reason(&e))))?;
    Ok(filepath::join(&[&cwd.to_string_lossy(), path]))
}

/// Returns how a program ended, as Go's `*exec.ExitError` words it.
pub(crate) fn exit_text(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("exit status {code}"),
        (None, Some(9)) => "signal: killed".into(),
        (None, Some(signal)) => format!("signal: {signal}"),
        (None, None) => status.to_string(),
    }
}

/// Returns the first line of a program's error output, without the spaces around it.
pub(crate) fn first_line(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let text = text.trim();
    text.split_once('\n')
        .map_or(text, |(line, _)| line)
        .to_owned()
}

/// Sets the `NAME=VALUE` entries of `env` in the environment of `cmd`.
pub(crate) fn add_env(cmd: &mut Command, env: &[String]) {
    for (name, value) in env.iter().filter_map(|kv| kv.split_once('=')) {
        cmd.env(name, value);
    }
}

#[cfg(test)]
mod tests;
