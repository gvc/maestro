//! Drives the Rex terminal multiplexer through its `rex` command.
//!
//! In Rex, a session holds windows and a window holds blocks. The Rex app shows a window as a tab
//! and a block as a pane. This module uses the app's words: [`Tab`] for a window, [`Pane`] for a
//! block.

mod status;

use std::path::Path;
use std::process::Command as Process;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use serde::Deserialize;

pub use status::{clear_status, report_app};

use crate::error::{Error, ErrorKind, Result, quote};
use crate::exec::{self, Deadline};
use crate::gojson::{self, or_default};

/// The exit status of rex when a target does not resolve.
const EXIT_NOT_FOUND: i32 = 3;

/// Bounds the wait for the Rex app in [`Client::focus`]: `rex do` otherwise waits for a client
/// action without a limit.
const FOCUS_TIMEOUT: &str = "5s";

/// The reasons Rex Rune, a Rex app for Linux, gives when it refuses to show a tab only for now.
/// It refuses for 1.5 seconds after the last key that reached a terminal, so that keys never land
/// in a tab the person did not pick. The `enter` that asks maestro for the tab is such a key. It
/// also refuses while it still switches to another tab, as after a second `enter`.
const BUSY_REASONS: [&str; 2] = [
    "The person is typing",
    "Another navigation is still in progress",
];

/// How long [`Client::focus`] keeps asking an app that refuses for one of [`BUSY_REASONS`]. A
/// person who types on for longer has moved on, and the tab should not jump in front of them.
const BUSY_WAIT: Duration = Duration::from_secs(5);

/// The pause between two asks of [`Client::focus`] to an app that refused for now.
const BUSY_PAUSE: Duration = Duration::from_millis(250);

/// The environment variable that holds the ID of the pane a program runs in. Rex sets it in
/// every pane.
pub const PANE_ENV: &str = "REX_BLOCK";

/// Where the Rex app keeps the rex of its running server, under the user's home. Rex adds this
/// directory to `PATH` only for the programs in its own panes.
pub(crate) const INSTALLED: &str = "Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex";

/// Returns the rex binary for a program that can run outside Rex: the one in `path`, a `PATH`
/// value, else the one that the Rex app installed under `home`. Returns an empty string, which
/// [`Client::path`] takes as `rex`, when there is neither.
pub fn find(path: &str, home: &str) -> String {
    if let Ok(found) = exec::look_in("rex", path.as_ref()) {
        return found.to_string_lossy().into_owned();
    }
    let installed = Path::new(home).join(INSTALLED);
    if !home.is_empty() && installed.is_file() {
        return installed.to_string_lossy().into_owned();
    }
    String::new()
}

/// Reports whether a rex command failed because a session, tab or pane it named does not exist.
pub fn is_not_found(err: &Error) -> bool {
    err.kind() == ErrorKind::Rex(EXIT_NOT_FOUND)
}

/// Reports whether an app refused a client action only for now: for one of [`BUSY_REASONS`].
/// Rex gives an app's refusal the exit status of any failure, so only its text tells.
fn is_busy(err: &Error) -> bool {
    let message = err.to_string();
    BUSY_REASONS.iter().any(|reason| message.contains(reason))
}

/// Runs the rex command. The default runs `rex` from `PATH`.
#[derive(Debug, Default)]
pub struct Client {
    /// The rex binary. Empty means `rex`, looked up in `PATH`.
    pub path: String,
    /// `NAME=VALUE` pairs added to the environment of every rex process.
    pub env: Vec<String>,
    /// The ID of the pane this program runs in, read from [`PANE_ENV`]. [`Client::focus`] asks
    /// the Rex app that owns this pane to show the tab, so the tab opens on the device in use.
    /// Empty means the program runs outside Rex: focus then asks the only connected Rex app.
    pub caller: String,
    /// One [`Client::open`] at a time, so a session is created only once.
    pub(crate) open: Mutex<()>,
}

/// A program to run in a new pane.
#[derive(Clone, Debug, Default)]
pub struct Command {
    /// The program and its arguments. Rex runs it through the login shell's environment, so the
    /// program is looked up in the `PATH` the login profile sets, not the `PATH` of `~/.zshrc`.
    pub args: Vec<String>,
    /// `NAME=VALUE` pairs set for the program only.
    pub env: Vec<String>,
    /// The working directory: an absolute path to a directory.
    pub dir: String,
    /// Keeps the pane open after the program exits, so its output stays on screen.
    pub keep_open: bool,
}

/// A Rex session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub label: String,
}

/// A Rex window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tab {
    /// The session ID.
    pub session: String,
    /// The window ID.
    pub id: String,
    pub label: String,
    /// The blocks, in the order rex lists them.
    pub panes: Vec<TabPane>,
}

/// A Rex block, as its tab lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabPane {
    pub id: String,
    pub label: String,
}

/// A Rex block, with the tab and session that hold it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pane {
    /// The session ID.
    pub session: String,
    /// The window ID.
    pub tab: String,
    /// The block ID.
    pub id: String,
}

/// The `--json` output of `rex ls`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct SessionList {
    #[serde(deserialize_with = "or_default")]
    sessions: Vec<SessionItem>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SessionItem {
    #[serde(deserialize_with = "or_default")]
    session_id: String,
    #[serde(deserialize_with = "or_default")]
    label: String,
}

/// The `--json` output of `rex window ls`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct WindowList {
    #[serde(deserialize_with = "or_default")]
    session_id: String,
    #[serde(deserialize_with = "or_default")]
    windows: Vec<Window>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Window {
    #[serde(deserialize_with = "or_default")]
    window_id: String,
    #[serde(deserialize_with = "or_default")]
    label: String,
    #[serde(deserialize_with = "or_default")]
    layers: Vec<Layer>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Layer {
    #[serde(deserialize_with = "or_default")]
    blocks: Vec<Block>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Block {
    #[serde(deserialize_with = "or_default")]
    block_id: String,
    #[serde(deserialize_with = "or_default")]
    label: String,
}

/// The `--json` output of `rex window new` and `rex split` (which has no `window_id`), and one
/// element of `initial_windows` in `rex new`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Created {
    #[serde(deserialize_with = "or_default")]
    window_id: String,
    #[serde(deserialize_with = "or_default")]
    block_ids: Vec<String>,
}

/// The `--json` output of `rex new`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct NewSession {
    #[serde(deserialize_with = "or_default")]
    session_id: String,
    #[serde(deserialize_with = "or_default")]
    initial_windows: Vec<Created>,
}

/// The answer of the `size` method of a block.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Size {
    owner: Option<String>,
}

impl Created {
    fn pane(mut self, session: &str, command: &str) -> Result<Pane> {
        if self.window_id.is_empty() || self.block_ids.first().is_none_or(String::is_empty) {
            return Err(Error::other(format!(
                "rex {command}: no window or block in output"
            )));
        }
        Ok(Pane {
            session: session.to_owned(),
            tab: self.window_id,
            id: self.block_ids.swap_remove(0),
        })
    }
}

impl Client {
    /// Lists the sessions of the Rex server.
    pub fn sessions(&self, deadline: Deadline) -> Result<Vec<Session>> {
        let out = self.run(deadline, &["ls", "--json"])?;
        let list: SessionList = decode(&out, "ls")?;
        Ok(list
            .sessions
            .into_iter()
            .map(|s| Session {
                id: s.session_id,
                label: s.label,
            })
            .collect())
    }

    /// Lists the live tabs of a session. A session that no longer exists has no tabs.
    pub fn tabs(&self, deadline: Deadline, session: &str) -> Result<Vec<Tab>> {
        check_id("session", session)?;
        let out = match self.run(deadline, &["window", "ls", "-s", session, "--json"]) {
            Ok(out) => out,
            Err(e) if is_not_found(&e) => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let list: WindowList = decode(&out, "window ls")?;
        let session_id = list.session_id;
        Ok(list
            .windows
            .into_iter()
            .map(|w| Tab {
                session: session_id.clone(),
                id: w.window_id,
                label: w.label,
                panes: w
                    .layers
                    .into_iter()
                    .flat_map(|l| l.blocks)
                    .map(|b| TabPane {
                        id: b.block_id,
                        label: b.label,
                    })
                    .collect(),
            })
            .collect())
    }

    /// Opens a tab named `label` that runs `cmd`, in the first session labelled `session`. It
    /// creates the session when none has that label; the tab is then the session's first tab.
    /// The new tab does not take focus. Returns the pane that runs `cmd`.
    pub fn open(
        &self,
        deadline: Deadline,
        session: &str,
        label: &str,
        cmd: &Command,
    ) -> Result<Pane> {
        check_label("session label", session)?;
        check_label("tab label", label)?;
        let argv = cmd.argv()?;

        // A panic in another open leaves nothing half done here: the lock holds no data.
        let _one_at_a_time = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let sessions = self.sessions(deadline)?;
        if let Some(s) = sessions.iter().find(|s| s.label == session) {
            let mut args = vec![
                "window",
                "new",
                "-s",
                &s.id,
                "-c",
                &cmd.dir,
                "--focus=false",
            ];
            args.extend(cmd.options());
            args.extend(["--json", label, "--"]);
            args.extend(argv.iter().map(String::as_str));
            let out = self.run(deadline, &args)?;
            let v: Created = decode(&out, "window new")?;
            return v.pane(&s.id, "window new");
        }

        let window = format!("--window={label}");
        let mut args = vec!["new", "-c", &cmd.dir, &window];
        args.extend(cmd.options());
        args.extend(["--json", session, "--"]);
        args.extend(argv.iter().map(String::as_str));
        let out = self.run(deadline, &args)?;
        let v: NewSession = decode(&out, "new")?;
        match v.initial_windows.into_iter().next() {
            Some(w) if !v.session_id.is_empty() => w.pane(&v.session_id, "new"),
            _ => Err(Error::other("rex new: no session or window in output")),
        }
    }

    /// Makes the pane's tab the active tab of its session, then asks a Rex app to show that
    /// session and tab. The app is the owner of the caller's pane: the device that shows the
    /// caller, such as a phone, or the Rex app of another computer. Without a caller, or when its
    /// pane has no owner, the app is the only one connected.
    ///
    /// The second step is a client action. It fails when the app has Remote Control off, and,
    /// without an owner, when several apps are connected. When the app refuses only for now (see
    /// [`BUSY_REASONS`]), it asks again every [`BUSY_PAUSE`] for up to [`BUSY_WAIT`].
    pub fn focus(&self, deadline: Deadline, p: &Pane) -> Result<()> {
        p.check_tab()?;
        self.run(deadline, &["window", "focus", "-s", &p.session, &p.tab])?;
        let timeout = format!("--timeout={FOCUS_TIMEOUT}");
        let mut args = vec!["do", "session.select", &timeout];
        let mut owner_error = None;
        let client;
        if !self.caller.is_empty() {
            match self.owner(deadline, &self.caller) {
                Ok(app) if !app.is_empty() => {
                    client = format!("--client={app}");
                    args.push(&client);
                }
                Ok(_) => {}
                Err(e) => owner_error = Some(e),
            }
        }
        let session = format!("session_id={}", p.session);
        let tab = format!("window_id={}", p.tab);
        args.extend([session.as_str(), tab.as_str()]);
        let busy_until = deadline.within(BUSY_WAIT);
        let mut selected = self.run(deadline, &args);
        while selected.as_ref().is_err_and(is_busy) && busy_until.allows(BUSY_PAUSE) {
            thread::sleep(BUSY_PAUSE);
            selected = self.run(deadline, &args);
        }
        match (selected, owner_error) {
            (Ok(_), _) => Ok(()),
            (Err(e), Some(owner)) => Err(Error::new(
                e.kind(),
                format!("{e} (find the app that shows maestro: {owner})"),
            )),
            (Err(e), None) => Err(e),
        }
    }

    /// Returns the ID of the client that owns `pane`, or `""` when no client does. The owner is
    /// the Rex app whose size the pane takes: an app takes the pane when it shows it and its user
    /// works in it.
    pub fn owner(&self, deadline: Deadline, pane: &str) -> Result<String> {
        check_id("pane", pane)?;
        // Go marshals a map, so the keys are in order.
        let call = format!(
            r#"{{"block_id":{},"method":"size"}}"#,
            crate::store::record::marshal(&pane)?
        );
        // -s takes a pane ID too and names the session that holds it.
        let out = self.run(
            deadline,
            &["api", "call", "-s", pane, "block.method", &call],
        )?;
        let size: Size = decode(&out, "block.method size")?;
        let Some(owner) = size.owner else {
            return Ok(String::new());
        };
        check_arg("owner client ID", &owner)?;
        Ok(owner)
    }

    /// Returns the tab that holds the caller's pane, or `None` without a caller and when its pane is
    /// gone.
    pub fn caller_tab(&self, deadline: Deadline) -> Result<Option<Tab>> {
        if self.caller.is_empty() {
            return Ok(None);
        }
        // -s takes a pane ID too and names the session that holds it.
        let tabs = self.tabs(deadline, &self.caller)?;
        Ok(tabs
            .into_iter()
            .find(|tab| tab.panes.iter().any(|p| p.id == self.caller)))
    }

    /// Opens a pane named `label` that runs `cmd`, on the right of `anchor`. Focus goes to the new
    /// pane when `focus` is set, and else stays where it was. Returns the new pane.
    pub fn split(
        &self,
        deadline: Deadline,
        anchor: &Pane,
        label: &str,
        cmd: &Command,
        focus: bool,
    ) -> Result<Pane> {
        anchor.check_tab()?;
        check_id("pane", &anchor.id)?;
        if label.is_empty() {
            return Err(Error::other("rex: empty pane label"));
        }
        let argv = cmd.argv()?;
        let label = format!("--label={label}");
        let focus = format!("--focus={focus}");
        let mut args = vec![
            "split",
            "-s",
            &anchor.session,
            "-b",
            &anchor.id,
            "--split=right",
            &focus,
            &label,
            "-c",
            &cmd.dir,
        ];
        args.extend(cmd.options());
        args.extend(["--json", "--"]);
        args.extend(argv.iter().map(String::as_str));
        let out = self.run(deadline, &args)?;
        let v: Created = decode(&out, "split")?;
        match v.block_ids.into_iter().next() {
            Some(id) if !id.is_empty() => Ok(Pane {
                session: anchor.session.clone(),
                tab: anchor.tab.clone(),
                id,
            }),
            _ => Err(Error::other("rex split: no block in output")),
        }
    }

    /// Makes the pane the one of its tab that takes the keys.
    pub fn focus_pane(&self, deadline: Deadline, p: &Pane) -> Result<()> {
        self.block(deadline, "focus", p)
    }

    /// Closes the pane. A pane that is already gone is not an error.
    pub fn close_pane(&self, deadline: Deadline, p: &Pane) -> Result<()> {
        match self.block(deadline, "close", p) {
            Err(e) if !is_not_found(&e) => Err(e),
            _ => Ok(()),
        }
    }

    fn block(&self, deadline: Deadline, command: &str, p: &Pane) -> Result<()> {
        check_id("session", &p.session)?;
        check_id("pane", &p.id)?;
        self.run(deadline, &["block", command, "-s", &p.session, &p.id])?;
        Ok(())
    }

    /// Closes the pane's tab and every pane in it. A tab that is already gone is not an error.
    pub fn close_tab(&self, deadline: Deadline, p: &Pane) -> Result<()> {
        p.check_tab()?;
        match self.run(deadline, &["window", "close", "-s", &p.session, &p.tab]) {
            Err(e) if !is_not_found(&e) => Err(e),
            _ => Ok(()),
        }
    }

    fn run(&self, deadline: Deadline, args: &[&str]) -> Result<Vec<u8>> {
        let path = if self.path.is_empty() {
            "rex"
        } else {
            &self.path
        };
        let mut cmd = Process::new(path);
        cmd.args(args);
        exec::add_env(&mut cmd, &self.env);
        let out = exec::output(&mut cmd, deadline)
            .map_err(|e| e.wrap(format_args!("rex {}", subcommand(args))))?;
        if out.status.success() {
            return Ok(out.stdout);
        }
        let code = out.status.code().unwrap_or(-1);
        let line = exec::first_line(&out.stderr);
        let message = line.strip_prefix("Error: ").unwrap_or(&line);
        let subcommand = subcommand(args);
        Err(Error::new(
            ErrorKind::Rex(code),
            if message.is_empty() {
                format!("rex {subcommand}: exit status {code}")
            } else {
                format!("rex {subcommand}: {message}")
            },
        ))
    }
}

impl Pane {
    fn check_tab(&self) -> Result<()> {
        check_id("session", &self.session)?;
        check_id("tab", &self.tab)
    }
}

impl Command {
    /// Returns the rex options that the command asks for.
    fn options(&self) -> Option<&'static str> {
        self.keep_open.then_some("--keep-open")
    }

    /// Returns the words rex runs for the command. Rex has no option to set the environment of a
    /// pane, so `env` sets it.
    fn argv(&self) -> Result<Vec<String>> {
        let Some(program) = self.args.first().filter(|a| !a.is_empty()) else {
            return Err(Error::other("rex: empty command"));
        };
        if !self.dir.starts_with('/') {
            return Err(Error::other(format!(
                "rex: working directory {} is not an absolute path",
                quote(&self.dir)
            )));
        }
        // Rex starts a pane in the home directory when its directory is missing.
        let dir = std::path::Path::new(&self.dir);
        let info = dir
            .metadata()
            .map_err(|e| Error::path("stat", dir, &e).wrap("rex: working directory"))?;
        if !info.is_dir() {
            return Err(Error::other(format!(
                "rex: working directory {} is not a directory",
                self.dir
            )));
        }
        if self.env.is_empty() {
            return Ok(self.args.clone());
        }
        for kv in &self.env {
            if !kv
                .split_once('=')
                .is_some_and(|(name, _)| is_env_name(name))
            {
                return Err(Error::other(format!(
                    "rex: environment entry {} is not NAME=VALUE",
                    quote(kv)
                )));
            }
        }
        if program.contains('=') {
            return Err(Error::other(format!(
                "rex: program {} contains '='",
                quote(program)
            )));
        }
        let mut argv = vec!["env".to_owned()];
        argv.extend_from_slice(&self.env);
        argv.extend_from_slice(&self.args);
        Ok(argv)
    }
}

fn is_env_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Refuses an empty ID: rex reads a missing target as "the current one".
fn check_id(what: &str, id: &str) -> Result<()> {
    if id.is_empty() {
        return Err(Error::other(format!("rex: empty {what} ID")));
    }
    check_arg(&format!("{what} ID"), id)
}

/// Refuses a label rex would read as an option.
fn check_label(what: &str, label: &str) -> Result<()> {
    if label.is_empty() {
        return Err(Error::other(format!("rex: empty {what}")));
    }
    check_arg(what, label)
}

fn check_arg(what: &str, v: &str) -> Result<()> {
    if v.starts_with('-') {
        return Err(Error::other(format!(
            "rex: {what} {} starts with '-'",
            quote(v)
        )));
    }
    Ok(())
}

fn decode<T: serde::de::DeserializeOwned + Default>(out: &[u8], command: &str) -> Result<T> {
    gojson::decode(out).map_err(|e| e.wrap(format_args!("rex {command}: parse output")))
}

/// Returns the words of `args` before the first option.
fn subcommand(args: &[&str]) -> String {
    let words: Vec<&str> = args
        .iter()
        .take_while(|a| !a.starts_with('-'))
        .copied()
        .collect();
    words.join(" ")
}

#[cfg(test)]
mod tests;
