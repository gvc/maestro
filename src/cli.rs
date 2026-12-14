//! The maestro command line: with no arguments it opens the TUI; agents use its commands to write
//! back to their task.

use std::io::{Read, Write};
use std::path::Path;

use crate::claude::{self, Payload};
use crate::error::{Error, ErrorKind, Result, quote};
use crate::store::{self, Status, Store, valid_id};

/// The usage text, printed by `maestro help` and after a usage error.
pub const USAGE_TEXT: &str = "usage:
  maestro                          open the task list
  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)
  maestro check <ID> <N>           tick checklist item N of the task
  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree
  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends
  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin
";

// Exit codes.
const EXIT_OK: i32 = 0;
const EXIT_ERROR: i32 = 1;
const EXIT_USAGE: i32 = 2;

/// Why a command failed.
enum Failure {
    /// The command line is wrong: the message, then the usage text, exit 2.
    Usage(String),
    /// The command failed: the message, exit 1.
    Error(Error),
}

impl From<Error> for Failure {
    fn from(err: Error) -> Failure {
        Failure::Error(err)
    }
}

/// Runs the maestro command line with `args` (without the program name) and returns the process
/// exit code. `getenv` returns an empty string for a variable that is not set.
pub fn main(
    args: &[&str],
    stdin: impl Read,
    stdout: impl Write,
    mut stderr: impl Write,
    getenv: impl Fn(&str) -> String,
) -> i32 {
    // As Go's fmt.Fprintf, a failed write to stderr is ignored: there is nowhere to report it.
    match run(args, stdin, stdout, &getenv) {
        Ok(()) => EXIT_OK,
        Err(Failure::Usage(msg)) => {
            let _ = write!(stderr, "maestro: {msg}\n{USAGE_TEXT}");
            EXIT_USAGE
        }
        Err(Failure::Error(err)) => {
            let _ = writeln!(stderr, "maestro: {err}");
            EXIT_ERROR
        }
    }
}

fn run(
    args: &[&str],
    mut stdin: impl Read,
    mut stdout: impl Write,
    getenv: &impl Fn(&str) -> String,
) -> Result<(), Failure> {
    let Some((&cmd, rest)) = args.split_first() else {
        // The TUI arrives with the TUI phases of the port.
        return Err(Error::other("the TUI is not ported yet").into());
    };
    match cmd {
        "help" | "-h" | "--help" => {
            // Go's os.Stdout is not buffered: a failed write is the error of the command.
            stdout
                .write_all(USAGE_TEXT.as_bytes())
                .and_then(|()| stdout.flush())
                .map_err(|e| Error::path("write", Path::new("/dev/stdout"), &e))?;
            Ok(())
        }
        "comment" => {
            let Some((&id, words)) = rest.split_first() else {
                return Err(Failure::Usage("comment needs a task ID".into()));
            };
            let mut text = words.join(" ");
            if words.is_empty() {
                let mut b = Vec::new();
                stdin.read_to_end(&mut b).map_err(|e| {
                    Error::path("read", Path::new("/dev/stdin"), &e).wrap("read comment from stdin")
                })?;
                text = String::from_utf8_lossy(&b).into_owned();
            }
            if text.trim().is_empty() {
                return Err(Failure::Usage("comment text is empty".into()));
            }
            Ok(open_store(getenv)?.add_comment(id, &text)?)
        }
        "check" => {
            let &[id, item] = rest else {
                return Err(Failure::Usage(
                    "check needs a task ID and an item number".into(),
                ));
            };
            // Go's strconv.Atoi: an optional sign, then ASCII digits that fit in 64 bits.
            let n = match item
                .parse::<i64>()
                .ok()
                .and_then(|n| usize::try_from(n).ok())
            {
                Some(n) if n >= 1 => n,
                _ => {
                    return Err(Failure::Usage(format!(
                        "item number {} is not a number from 1",
                        quote(item)
                    )));
                }
            };
            Ok(open_store(getenv)?.set_checked(id, n, true)?)
        }
        "done" => {
            let &[id] = rest else {
                return Err(Failure::Usage("done needs exactly one task ID".into()));
            };
            Ok(open_store(getenv)?.set_status(id, Status::Done)?)
        }
        "waiting" => {
            let &[id] = rest else {
                return Err(Failure::Usage("waiting needs exactly one task ID".into()));
            };
            Ok(open_store(getenv)?.ask(id)?)
        }
        "hook" => Ok(run_hook(rest, stdin, getenv)?),
        _ => Err(Failure::Usage(format!("unknown command {}", quote(cmd)))),
    }
}

/// Records the agent state that a Claude Code hook payload reports for the task. Claude Code
/// runs it for every hook event in [`claude::settings`], so it must not disturb the agent: it
/// writes nothing on stdout (Claude Code adds the stdout of some events to the agent's context),
/// and every error, usage mistakes included, exits 1, never 2 (exit 2 blocks a prompt or a tool
/// call, or keeps the agent from stopping).
fn run_hook(args: &[&str], mut stdin: impl Read, getenv: &impl Fn(&str) -> String) -> Result<()> {
    let &[id] = args else {
        return Err(Error::other("hook needs exactly one task ID"));
    };
    if !valid_id(id) {
        return Err(Error::new(
            ErrorKind::InvalidId,
            format!("invalid task ID {}", quote(id)),
        ));
    }
    // Reading to the end lets Claude Code finish its write. Go stopped reading at the end of the
    // first value, so a read error after a whole value does not count.
    let mut data = Vec::new();
    let read = stdin.read_to_end(&mut data);
    let p = Payload::from_json(&data)
        .map_err(|err| match read {
            Err(e) if is_eof(&err) => Error::path("read", Path::new("/dev/stdin"), &e),
            _ => err,
        })
        .map_err(|err| err.wrap("hook payload"))?;
    let Some(state) = claude::state_for(&p) else {
        return Ok(());
    };
    open_store(getenv)?.set_agent(id, state, &p.event, &p.session_id, claude::starts_turn(&p))
}

/// Reports whether a payload error says the input ended before a whole value.
fn is_eof(err: &Error) -> bool {
    let msg = err.to_string();
    msg == "EOF" || msg == "unexpected EOF"
}

fn open_store(getenv: &impl Fn(&str) -> String) -> Result<Store> {
    let mut s = Store::new(store::home(getenv)?);
    s.user_home = getenv("HOME");
    Ok(s)
}

#[cfg(test)]
mod tests;
