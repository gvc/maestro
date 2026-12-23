//! The maestro command line: with no arguments it opens the TUI; agents and scripts use its commands
//! to create tasks and to write back to them.

use std::ffi::CStr;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crate::agents::{self, TASK_ENV};
use crate::claude::Payload;
use crate::error::{Error, ErrorKind, Result, quote};
use crate::exec::{self, Deadline};
use crate::launch::{Launcher, Prompts, write_missing_prompts};
use crate::store::{self, AgentCli, Config, Status, Store, valid_id};
use crate::watch::LAUNCH_TIMEOUT;
use crate::{gh, rex, tui, usage, web};

/// The usage text, printed by `maestro help` and after a usage error.
pub const USAGE_TEXT: &str = "usage:
  maestro                          open the task list
  maestro setup                    write the missing prompt files to the maestro home, to edit them there
  maestro new <project> <title> [--backlog] [--agent <CLI>] [-]
                                   create a task and print its ID (with -, its description is read from stdin)
  maestro start <ID>               launch the task with an agent that works alone, when its project allows it
  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)
  maestro check <ID> <N>           tick checklist item N of the task
  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree
  maestro review <ID>              make the review page of the task's PR, so that it is ready to show
  maestro open <URL>               show the agent tab of the task in a maestro://task/<ID> link
  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends
  maestro web [--port <N>]         serve a web page with the tasks on this computer, until ctrl+c
  maestro login todoist            keep your Todoist API token, and list your Todoist projects
  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin
  maestro hook --agent <CLI> [<ID>]
                                   the same from a hook of codex or opencode; without an ID, $MAESTRO_TASK's
";

// Exit codes.
const EXIT_OK: i32 = 0;
const EXIT_ERROR: i32 = 1;
const EXIT_USAGE: i32 = 2;

/// How long `maestro review` may take: three calls of gh and one of scena.
const REVIEW_TIMEOUT: Duration = Duration::from_secs(90);

/// How long `maestro open` may take to show a tab.
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);

/// The URL scheme that the maestro app bundle registers (see the Makefile).
const URL_SCHEME: &str = "maestro";

/// Brings the Rex app to the front, as the maestro app bundle does.
#[cfg(target_os = "macos")]
const SHOW_REX: [&str; 3] = ["/usr/bin/open", "-b", "com.superlogical.rex"];
#[cfg(not(target_os = "macos"))]
const SHOW_REX: [&str; 0] = [];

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
    stdin: impl tui::Input,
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
    mut stdin: impl tui::Input,
    mut stdout: impl Write,
    getenv: &impl Fn(&str) -> String,
) -> Result<(), Failure> {
    let Some((&cmd, rest)) = args.split_first() else {
        return Ok(run_tui(stdin, &mut stdout, getenv)?);
    };
    match cmd {
        "help" | "-h" | "--help" => Ok(print(&mut stdout, USAGE_TEXT)?),
        "setup" => {
            if !rest.is_empty() {
                return Err(Failure::Usage("setup takes no arguments".into()));
            }
            let store = open_store(getenv)?;
            for (path, written) in write_missing_prompts(&store.home)? {
                let what = if written { "wrote" } else { "kept" };
                print(&mut stdout, &format!("{what} {}\n", path.display()))?;
            }
            // A kept file may have an error, which would stop the next launch.
            Prompts::load(&store.home)?;
            Ok(())
        }
        "new" => {
            let mut status = Status::Todo;
            // Stdin is read only on request. The stdin of an agent's shell can be a socket that
            // never ends, and in a shell loop it can be the list that the loop reads.
            let mut from_stdin = false;
            let mut agent = None;
            let mut words = Vec::new();
            let mut args = rest.iter();
            while let Some(&arg) = args.next() {
                match arg {
                    "--backlog" => status = Status::Backlog,
                    "--agent" => {
                        let Some(&name) = args.next() else {
                            return Err(Failure::Usage("--agent needs a CLI".into()));
                        };
                        agent =
                            Some(AgentCli::parse(name).map_err(|e| Failure::Usage(e.to_string()))?);
                    }
                    "-" => from_stdin = true,
                    // A mistyped option must not become the title of a task.
                    _ if arg.starts_with('-') => {
                        return Err(Failure::Usage(format!("unknown option {}", quote(arg))));
                    }
                    _ => words.push(arg),
                }
            }
            let &[project, title] = words.as_slice() else {
                return Err(Failure::Usage(
                    "new needs a project and a title, the title as one argument".into(),
                ));
            };
            if title.trim().is_empty() {
                return Err(Failure::Usage("title is empty".into()));
            }
            let store = open_store(getenv)?;
            let cfg = store.config()?;
            let project = cfg.find(project)?;
            if project.archived {
                return Err(Error::other(format!(
                    "project {} is archived: restore it in the TUI first",
                    project.name
                ))
                .into());
            }
            let description = if from_stdin {
                read_text(&mut stdin, "description")?
            } else {
                String::new()
            };
            let task = store.create_with(project, title, &description, status, agent)?;
            // The task exists even when its ID cannot be printed, so the error names it.
            print(&mut stdout, &format!("{}\n", task.id))
                .map_err(|err| err.wrap(format_args!("created {}", task.id)))?;
            Ok(())
        }
        "start" => {
            let &[id] = rest else {
                return Err(Failure::Usage("start needs exactly one task ID".into()));
            };
            let store = open_store(getenv)?;
            let cfg = store.config()?;
            let task = store.get(id)?;
            let project = cfg.project(&task.project).ok_or_else(|| {
                Error::other(format!("project {} is not in config.yml", task.project))
            })?;
            // A scheduled job runs this outside Rex, where PATH may have no rex.
            let client = rex::Client {
                path: rex::find(&getenv("PATH"), &getenv("HOME")),
                ..rex::Client::default()
            };
            let launcher = new_launcher(store, client, getenv)?;
            launcher.launch_auto(Deadline::after(LAUNCH_TIMEOUT), project, id)?;
            Ok(())
        }
        "comment" => {
            let Some((&id, words)) = rest.split_first() else {
                return Err(Failure::Usage("comment needs a task ID".into()));
            };
            let mut text = words.join(" ");
            if words.is_empty() {
                text = read_text(&mut stdin, "comment")?;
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
        "review" => {
            let &[id] = rest else {
                return Err(Failure::Usage("review needs exactly one task ID".into()));
            };
            let store = open_store(getenv)?;
            let rec = launched(&store, id)?;
            let launcher = new_launcher(store, rex::Client::default(), getenv)?;
            Ok(launcher.prepare_review(Deadline::after(REVIEW_TIMEOUT), &rec)?)
        }
        "open" => {
            let &[url] = rest else {
                return Err(Failure::Usage("open needs exactly one URL".into()));
            };
            let id = task_in_url(url)?;
            let store = open_store(getenv)?;
            let rec = launched(&store, id)?;
            // The link app, a browser and Terminal run this outside Rex, where PATH has no rex.
            let client = rex::Client {
                path: rex::find(&getenv("PATH"), &getenv("HOME")),
                ..rex::Client::default()
            };
            let launcher = new_launcher(store, client, getenv)?;
            Ok(launcher.focus(Deadline::after(OPEN_TIMEOUT), &rec)?)
        }
        "waiting" => {
            let &[id] = rest else {
                return Err(Failure::Usage("waiting needs exactly one task ID".into()));
            };
            Ok(open_store(getenv)?.ask(id)?)
        }
        "web" => {
            let port = match rest {
                [] => web::DEFAULT_PORT,
                ["--port", port] => port.parse().map_err(|_| {
                    Failure::Usage(format!("port {} is not a number to 65535", quote(port)))
                })?,
                _ => return Err(Failure::Usage("web takes only --port <N>".into())),
            };
            let store = open_store(getenv)?;
            // A launch uses the default text of a prompt that could not be written.
            let _ = write_missing_prompts(&store.home);
            // In a Rex pane, focus goes to the app that shows the pane. Elsewhere PATH may have no
            // rex.
            let client = rex::Client {
                path: rex::find(&getenv("PATH"), &getenv("HOME")),
                caller: getenv(rex::PANE_ENV),
                ..rex::Client::default()
            };
            let options = web::Options {
                port,
                launcher: new_launcher(store, client, getenv)?,
                show_rex: SHOW_REX.map(String::from).to_vec(),
            };
            Ok(web::serve(options, &mut stdout)?)
        }
        "login" => {
            if rest != ["todoist"] {
                return Err(Failure::Usage("login needs a service: todoist".into()));
            }
            Ok(login_todoist(&open_store(getenv)?, stdin, &mut stdout)?)
        }
        "hook" => Ok(run_hook(rest, stdin, getenv)?),
        _ => Err(Failure::Usage(format!("unknown command {}", quote(cmd)))),
    }
}

/// Returns the launch record of task `id`, or an error when the task does not exist or has not
/// been launched.
fn launched(store: &Store, id: &str) -> Result<store::Launch> {
    let task = store.get(id)?;
    match store.get_launch(&task.project, id) {
        Err(err) if err.kind() == ErrorKind::NotExist => {
            Err(Error::other(format!("{id} is not launched")))
        }
        rec => rec,
    }
}

/// Returns the task ID in a `maestro://task/<ID>` URL. The scheme is not case sensitive. A
/// trailing slash is allowed. A query or a fragment is not.
fn task_in_url(url: &str) -> Result<&str, Failure> {
    let wrong = || {
        Failure::Usage(format!(
            "{} is not a {URL_SCHEME}://task/<ID> URL",
            quote(url)
        ))
    };
    let (scheme, rest) = url.split_once("://").ok_or_else(wrong)?;
    if !scheme.eq_ignore_ascii_case(URL_SCHEME) {
        return Err(wrong());
    }
    let id = rest
        .strip_prefix("task/")
        .ok_or_else(wrong)?
        .trim_end_matches('/');
    if !valid_id(id) {
        return Err(wrong());
    }
    Ok(id)
}

/// Reads the text of a `what`, such as a comment, from stdin to its end.
fn read_text(stdin: &mut impl Read, what: &str) -> Result<String> {
    let mut b = Vec::new();
    stdin.read_to_end(&mut b).map_err(|e| {
        Error::path("read", Path::new("/dev/stdin"), &e)
            .wrap(format_args!("read {what} from stdin"))
    })?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}

/// Reads the API token of the user from stdin, keeps it when Todoist takes it, and prints the
/// projects of the user, whose IDs `config.yml` needs. A terminal does not show the token.
fn login_todoist(store: &Store, mut stdin: impl tui::Input, stdout: &mut impl Write) -> Result<()> {
    let token = if stdin.is_terminal() {
        let prompt =
            "Your API token is in the Todoist settings, under Integrations > Developer.\nToken: ";
        print(stdout, prompt)?;
        let line = {
            let _hidden = HiddenInput::new()?;
            read_line(&mut stdin)?
        };
        print(stdout, "\n")?;
        line
    } else {
        read_text(&mut stdin, "token")?
    };
    let (user, projects) = store.login_todoist(token.trim())?;
    let mut text = format!("Logged in to Todoist as {}.\n", user.full_name);
    if !projects.is_empty() {
        text.push_str("\nThe todoist_project of each of your projects:\n");
    }
    for p in projects {
        text.push_str(&format!("  {}  {}\n", p.id, p.name));
    }
    print(stdout, &text)
}

/// Reads one line. A terminal gives no end of input after it.
fn read_line(stdin: &mut impl Read) -> Result<String> {
    let mut line = Vec::new();
    let mut byte = [0];
    loop {
        match stdin.read(&mut byte) {
            Ok(1) if byte[0] != b'\n' => line.push(byte[0]),
            Ok(_) => return Ok(String::from_utf8_lossy(&line).into_owned()),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(Error::path("read", Path::new("/dev/stdin"), &e)),
        }
    }
}

/// Keeps the terminal of stdin from showing what the user types, until it is dropped.
struct HiddenInput(libc::termios);

impl HiddenInput {
    fn new() -> Result<HiddenInput> {
        let failed = || {
            let err = std::io::Error::last_os_error();
            Error::other(format!("cannot hide the token: {err}"))
        };
        // SAFETY: tcgetattr fills the termios that it gets, and it is read only when that worked.
        unsafe {
            let mut old = std::mem::zeroed::<libc::termios>();
            if libc::tcgetattr(libc::STDIN_FILENO, &mut old) != 0 {
                return Err(failed());
            }
            let mut hidden = old;
            hidden.c_lflag &= !libc::ECHO;
            if libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &hidden) != 0 {
                return Err(failed());
            }
            Ok(HiddenInput(old))
        }
    }
}

impl Drop for HiddenInput {
    fn drop(&mut self) {
        // SAFETY: the settings are those that tcgetattr gave.
        unsafe {
            libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &self.0);
        }
    }
}

/// Writes `text` to stdout. Go's os.Stdout is not buffered: a failed write is the error of the
/// command.
fn print(stdout: &mut impl Write, text: &str) -> Result<()> {
    stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
        .map_err(|e| Error::path("write", Path::new("/dev/stdout"), &e))
}

/// Records the agent state that a hook payload of an agent CLI reports for the task. The CLI runs
/// it for every hook event that maestro registers, so it must not disturb the agent: it writes
/// nothing on stdout (Claude Code and Codex add the stdout of some events to the agent's context),
/// and every error, usage mistakes included, exits 1, never 2 (exit 2 blocks a prompt or a tool
/// call, or keeps the agent from stopping).
///
/// `--agent` names the CLI, Claude Code by default. Without an ID, the task is the one in
/// [`TASK_ENV`], else the one whose worktree the payload names as its folder.
fn run_hook(args: &[&str], mut stdin: impl Read, getenv: &impl Fn(&str) -> String) -> Result<()> {
    let mut cli = AgentCli::Claude;
    let mut id = None;
    let mut rest = args;
    while let Some((&arg, more)) = rest.split_first() {
        rest = more;
        match arg {
            "--agent" => {
                let Some((&name, more)) = rest.split_first() else {
                    return Err(Error::other("hook --agent needs a CLI"));
                };
                cli = AgentCli::parse(name)?;
                rest = more;
            }
            _ if id.is_none() && !arg.starts_with('-') => id = Some(arg.to_owned()),
            _ => return Err(Error::other("hook needs exactly one task ID")),
        }
    }
    if let Some(id) = &id
        && !valid_id(id)
    {
        return Err(Error::new(
            ErrorKind::InvalidId,
            format!("invalid task ID {}", quote(id)),
        ));
    }
    // Reading to the end lets the CLI finish its write. Go stopped reading at the end of the
    // first value, so a read error after a whole value does not count.
    let mut data = Vec::new();
    let read = stdin.read_to_end(&mut data);
    let p = Payload::from_json(&data)
        .map_err(|err| match read {
            Err(e) if is_eof(&err) => Error::path("read", Path::new("/dev/stdin"), &e),
            _ => err,
        })
        .map_err(|err| err.wrap("hook payload"))?;
    let id = match id {
        Some(id) => id,
        None => hook_task(&p, getenv)?,
    };
    let Some(state) = agents::state_for(cli, &p) else {
        return Ok(());
    };
    let starts_turn = agents::starts_turn(cli, &p);
    open_store(getenv)?.set_agent(&id, state, &p.event, &p.session_id, starts_turn)
}

/// Returns the task of a hook that names none: the one in [`TASK_ENV`], else the one whose worktree
/// is the payload's folder.
fn hook_task(p: &Payload, getenv: &impl Fn(&str) -> String) -> Result<String> {
    let id = getenv(TASK_ENV);
    if id.is_empty() {
        return agents::task_of_worktree(&p.cwd)
            .map(str::to_owned)
            .ok_or_else(|| Error::other("hook needs exactly one task ID"));
    }
    if !valid_id(&id) {
        return Err(Error::new(
            ErrorKind::InvalidId,
            format!("invalid task ID {} in {TASK_ENV}", quote(&id)),
        ));
    }
    Ok(id)
}

/// Reports whether a payload error says the input ended before a whole value.
fn is_eof(err: &Error) -> bool {
    let msg = err.to_string();
    msg == "EOF" || msg == "unexpected EOF"
}

/// The app name the TUI reports to Rex, which shows its icon for that name on the TUI's pane. Rex
/// has no maestro icon, so the pane borrows mise's.
const REX_ICON: &str = "mise";

/// Opens the TUI on stdin and stdout. A missing config.yml is allowed: the TUI then lists the
/// projects found on disk, and adding a project creates the file.
fn run_tui(
    stdin: impl tui::Input,
    stdout: &mut dyn Write,
    getenv: &impl Fn(&str) -> String,
) -> Result<()> {
    let store = open_store(getenv)?;
    let cfg = match store.config() {
        Ok(cfg) => cfg,
        Err(err) if err.kind() == ErrorKind::NotExist => Config::default(),
        Err(err) => return Err(err),
    };
    // While it holds, a web server leaves the merged and done tasks to this TUI. A home where files
    // cannot be locked is no reason not to open.
    let _open = store.lock_tui();
    // A launch uses the default text of a prompt that could not be written.
    let _ = write_missing_prompts(&store.home);
    let pane = getenv(rex::PANE_ENV);
    // Inside Rex, focus goes to the app that shows the TUI.
    let client = rex::Client {
        caller: pane.clone(),
        ..rex::Client::default()
    };
    let launcher = new_launcher(store.clone(), client, getenv)?;
    let editor = getenv("EDITOR");
    let model = tui::Model::new(store, cfg, &editor, Some(Arc::new(launcher))).with_usage(
        Arc::new(usage::Reader::default()),
        &usage::default_config_dir(getenv),
    );
    if pane.is_empty() {
        return tui::run(model, stdin, stdout);
    }
    rex::report_app(stdout, REX_ICON)?;
    let ran = tui::run(model.in_rex(), stdin, stdout);
    let _ = rex::clear_status(stdout);
    ran
}

/// Returns a launcher that runs the programs in `PATH`.
fn new_launcher(
    store: Store,
    client: rex::Client,
    getenv: &impl Fn(&str) -> String,
) -> Result<Launcher> {
    let exe = std::env::current_exe()
        .map_err(|e| Error::other(format!("find the maestro binary: {e}")))?;
    let mut launcher = Launcher::new(store, client, exe.to_string_lossy());
    launcher.gh = Some(gh::Client::default());
    launcher.scena = find_program("scena");
    launcher.terminal_browser = find_program("terminal-browser");
    launcher.claude_dir = usage::default_config_dir(getenv);
    launcher.user = user_name(getenv);
    Ok(launcher)
}

/// Returns the absolute path of the program `name`, or `None` when `PATH` has none.
fn find_program(name: &str) -> Option<String> {
    let found = exec::look_path(name).ok()?;
    exec::absolute(&found.to_string_lossy()).ok()
}

/// The login name that starts branch names: `$USER`, else the current user's.
fn user_name(getenv: &impl Fn(&str) -> String) -> String {
    let name = getenv("USER");
    if !name.is_empty() {
        return name;
    }
    // SAFETY: getpwuid returns null or a record whose name is a NUL-terminated string. The name is
    // copied before any other call could reuse the record, and nothing else calls it.
    unsafe {
        let record = libc::getpwuid(libc::getuid());
        if record.is_null() {
            return String::new();
        }
        CStr::from_ptr((*record).pw_name)
            .to_string_lossy()
            .into_owned()
    }
}

/// Returns the store, with the back-ends that the projects name. Without a readable `config.yml`,
/// every project has its tasks in files: agents must still be able to write to their tasks.
fn open_store(getenv: &impl Fn(&str) -> String) -> Result<Store> {
    let mut s = Store::new(store::home(getenv)?);
    s.user_home = getenv("HOME");
    if let Ok(cfg) = s.config() {
        s.open_backends(&cfg);
    }
    Ok(s)
}

#[cfg(test)]
mod tests;
