//! A fake rex, a fake claude, a fake gh, fakes of other programs and real temporary git repositories. Tests never run the
//! real rex, claude or gh. The scripts of those three are the Go test kit's, byte for byte.

#![allow(
    dead_code,
    reason = "the launcher and TUI tests use what the client tests do not"
)]

pub mod github;
pub mod todoist;

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use crate::rex;

/// Logs every call and answers it. The n-th call (from 1) prints `$FAKE_REX_DIR/n.err` to stderr
/// and exits with the status in `n.code` when that file exists. Otherwise it prints `n.out`, or a
/// default answer for ls, new, window new, split and window ls. A command after `--` runs to its
/// end in the `-c` directory, with a clean environment as a fresh login shell would have it (HOME,
/// PATH, FAKE_REX_DIR); its output goes to `n.pane`.
///
/// The fake keeps the panes it opened with a default answer in `panes`, one
/// `<session> <tab> <pane>` line each: new, window new and split add one, window close drops the
/// tab's lines, and window ls lists the session's tabs from them. A pane stays listed after its
/// command ends.
const FAKE_REX: &str = r#"#!/bin/sh
set -eu
dir=${FAKE_REX_DIR:?FAKE_REX_DIR is not set}
panes="$dir/panes"
n=$(($(cat "$dir/count" 2>/dev/null || echo 0) + 1))
printf '%s\n' "$n" >"$dir/count"
printf '%s\0' "$#" "$@" >>"$dir/calls"
if [ -f "$dir/$n.err" ]; then cat "$dir/$n.err" >&2; fi
if [ -f "$dir/$n.code" ]; then exit "$(cat "$dir/$n.code")"; fi
sub=$1
if [ "$sub" = window ]; then sub="window ${2-}"; fi
cwd= session= block= last=
while [ $# -gt 0 ] && [ "$1" != -- ]; do
	case $1 in
	-c) cwd=$2 ;;
	-s) session=$2 ;;
	-b) block=$2 ;;
	esac
	last=$1
	shift
done
touch "$panes"
if [ -f "$dir/$n.out" ]; then
	cat "$dir/$n.out"
else
	case $sub in
	ls) printf '{"sessions":[]}\n' ;;
	new)
		printf '{"session_id":"session:%s","initial_windows":[{"window_id":"window:%s","block_ids":["block:%s"]}]}\n' "$n" "$n" "$n"
		printf 'session:%s window:%s block:%s\n' "$n" "$n" "$n" >>"$panes"
		;;
	"window new")
		printf '{"window_id":"window:%s","block_ids":["block:%s"]}\n' "$n" "$n"
		printf '%s window:%s block:%s\n' "$session" "$n" "$n" >>"$panes"
		;;
	split)
		printf '{"block_ids":["block:%s"]}\n' "$n"
		tab=$(awk -v s="$session" -v b="$block" '$1 == s && $3 == b { print $2; exit }' "$panes")
		printf '%s %s block:%s\n' "$session" "$tab" "$n" >>"$panes"
		;;
	"window close")
		awk -v s="$session" -v w="$last" '!($1 == s && $2 == w)' "$panes" >"$panes.tmp"
		mv "$panes.tmp" "$panes"
		;;
	"window ls")
		awk -v s="$session" '
			$1 == s {
				if (!($2 in blocks)) { tabs[++k] = $2; blocks[$2] = "" }
				blocks[$2] = blocks[$2] (blocks[$2] == "" ? "" : ",") "{\"block_id\":\"" $3 "\"}"
			}
			END {
				printf "{\"session_id\":\"%s\",\"windows\":[", s
				for (i = 1; i <= k; i++) {
					printf "%s{\"window_id\":\"%s\",\"label\":\"\",\"layers\":[{\"blocks\":[%s]}]}", (i > 1 ? "," : ""), tabs[i], blocks[tabs[i]]
				}
				print "]}"
			}' "$panes"
		;;
	esac
fi
if [ $# -gt 0 ]; then
	shift
	(cd "$cwd" && exec env -i HOME="$dir" PATH="$PATH" FAKE_REX_DIR="$dir" "$@") >"$dir/$n.pane" 2>&1 || true
fi
"#;

/// Records each run in `run-<k>/` next to itself: argv (NUL-terminated), the working directory
/// and the environment.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
set -eu
log=$(dirname "$0")
k=$(($(cat "$log/count" 2>/dev/null || echo 0) + 1))
printf '%s\n' "$k" >"$log/count"
mkdir "$log/run-$k"
printf '%s\0' "$@" >"$log/run-$k/argv"
pwd -P >"$log/run-$k/cwd"
env >"$log/run-$k/env"
"#;

/// Logs each call next to itself: argv to `calls` (argc, then each argument, NUL-terminated) and
/// the physical working directory to `cwds`, one line per call. The answer of call n comes from
/// `n.out`, `n.err` and `n.code`; else from `<sub>.out`, `.err` and `.code`, where sub is the
/// first two arguments joined with `-` (as in pr-view); else gh pr view says the branch has no
/// pull request and every other call succeeds silently.
const FAKE_GH: &str = r#"#!/bin/sh
set -eu
dir=$(dirname "$0")
n=$(($(cat "$dir/count" 2>/dev/null || echo 0) + 1))
printf '%s\n' "$n" >"$dir/count"
printf '%s\0' "$#" "$@" >>"$dir/calls"
pwd -P >>"$dir/cwds"
sub="${1-}-${2-}"
for f in "$dir/$n" "$dir/$sub"; do
	if [ -f "$f.out" ] || [ -f "$f.err" ] || [ -f "$f.code" ]; then
		if [ -f "$f.out" ]; then cat "$f.out"; fi
		if [ -f "$f.err" ]; then cat "$f.err" >&2; fi
		if [ -f "$f.code" ]; then exit "$(cat "$f.code")"; fi
		exit 0
	fi
done
if [ "$sub" = pr-view ]; then
	printf 'no pull requests found for branch "%s"\n' "${3-}" >&2
	exit 1
fi
"#;

/// Logs each call next to itself as [`FAKE_GH`] does. It prints `out` when that file exists, and
/// prints `err` and fails when that one does.
pub const FAKE_TOOL: &str = r#"#!/bin/sh
set -eu
dir=$(dirname "$0")
printf '%s\0' "$#" "$@" >>"$dir/calls"
if [ -f "$dir/err" ]; then cat "$dir/err" >&2; exit 1; fi
if [ -f "$dir/out" ]; then cat "$dir/out"; fi
"#;

/// Writes an executable `script` named `name` in a new temporary directory, and returns the
/// directory and the script's path.
fn script_dir(name: &str, script: &str) -> (TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let path = path.to_str().unwrap().to_owned();
    (dir, path)
}

/// Returns the file at `path` as text, or `None` when there is none.
fn read(path: &Path) -> Option<String> {
    match fs::read(path) {
        Ok(data) => Some(String::from_utf8_lossy(&data).into_owned()),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => panic!("read {}: {e}", path.display()),
    }
}

/// Returns the argv of every call a fake logged in `dir`, without the program name: argc, then
/// each argument, every field followed by a NUL byte.
pub fn read_calls(dir: &Path) -> Vec<Vec<String>> {
    let Some(data) = read(&dir.join("calls")) else {
        return Vec::new();
    };
    let mut fields = data.strip_suffix('\0').unwrap_or(&data).split('\0');
    let mut calls = Vec::new();
    while let Some(n) = fields.next() {
        let n: usize = n.parse().expect("bad calls log");
        let args: Vec<String> = fields.by_ref().take(n).map(str::to_owned).collect();
        assert_eq!(args.len(), n, "bad calls log {data:?}");
        calls.push(args);
    }
    calls
}

/// A fake rex and a client that runs it.
pub struct Rex {
    tmp: TempDir,
    /// The path of the fake.
    pub path: String,
}

impl Rex {
    /// Writes a fake rex into a temporary directory.
    pub fn new() -> Rex {
        let (tmp, path) = script_dir("rex", FAKE_REX);
        Rex { tmp, path }
    }

    /// Returns the fake's directory.
    pub fn dir(&self) -> &Path {
        self.tmp.path()
    }

    /// Returns a client that runs the fake.
    pub fn client(&self) -> rex::Client {
        rex::Client {
            path: self.path.clone(),
            env: vec![format!("FAKE_REX_DIR={}", self.dir().display())],
            ..rex::Client::default()
        }
    }

    fn write(&self, name: &str, data: &str) {
        fs::write(self.dir().join(name), data).unwrap();
    }

    /// Sets the stdout of call `n` (counting from 1).
    pub fn reply(&self, n: usize, stdout: &str) {
        self.write(&format!("{n}.out"), stdout);
    }

    /// Makes call `n` print `stderr` and exit with `code`, without running its command.
    pub fn fail(&self, n: usize, code: i32, stderr: &str) {
        self.write(&format!("{n}.err"), stderr);
        self.write(&format!("{n}.code"), &code.to_string());
    }

    /// Makes window ls list `pane` in `tab` of `session`, as if the fake had opened it.
    pub fn add_pane(&self, session: &str, tab: &str, pane: &str) {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.dir().join("panes"))
            .unwrap();
        writeln!(file, "{session} {tab} {pane}").unwrap();
    }

    /// Takes `pane` off the panes window ls lists, as if its program had exited.
    pub fn close_pane(&self, pane: &str) {
        let path = self.dir().join("panes");
        let data = fs::read_to_string(&path).unwrap();
        let kept: String = data
            .lines()
            .filter(|line| {
                let fields: Vec<&str> = line.split_whitespace().collect();
                fields.len() == 3 && fields[2] != pane
            })
            .map(|line| format!("{line}\n"))
            .collect();
        fs::write(path, kept).unwrap();
    }

    /// Returns the argv of every call so far, without the program name.
    pub fn calls(&self) -> Vec<Vec<String>> {
        read_calls(self.dir())
    }
}

/// A fake claude.
pub struct Claude {
    tmp: TempDir,
    /// The absolute path of the fake.
    pub path: String,
}

/// One run of the fake claude.
pub struct ClaudeRun {
    /// The arguments, without the program name.
    pub args: Vec<String>,
    /// The physical working directory.
    pub dir: String,
    pub env: BTreeMap<String, String>,
}

impl Claude {
    /// Writes a fake claude into a temporary directory.
    pub fn new() -> Claude {
        let (tmp, path) = script_dir("claude", FAKE_CLAUDE);
        Claude { tmp, path }
    }

    /// Returns every run of the fake so far.
    pub fn runs(&self) -> Vec<ClaudeRun> {
        let mut runs = Vec::new();
        for k in 1.. {
            let dir = self.tmp.path().join(format!("run-{k}"));
            let Some(argv) = read(&dir.join("argv")) else {
                break;
            };
            let cwd = read(&dir.join("cwd")).expect("cwd");
            let env = read(&dir.join("env")).expect("env");
            let argv = argv.strip_suffix('\0').unwrap_or(&argv);
            runs.push(ClaudeRun {
                args: if argv.is_empty() {
                    Vec::new()
                } else {
                    argv.split('\0').map(str::to_owned).collect()
                },
                dir: cwd.trim_end_matches('\n').to_owned(),
                env: env
                    .lines()
                    .filter_map(|line| line.split_once('='))
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect(),
            });
        }
        runs
    }
}

/// A fake gh.
pub struct Gh {
    tmp: TempDir,
    /// The absolute path of the fake.
    pub path: String,
}

/// One call of the fake gh.
#[derive(Debug, PartialEq, Eq)]
pub struct GhCall {
    /// The arguments, without the program name.
    pub args: Vec<String>,
    /// The physical working directory.
    pub dir: String,
}

impl Gh {
    /// Writes a fake gh into a temporary directory.
    pub fn new() -> Gh {
        let (tmp, path) = script_dir("gh", FAKE_GH);
        Gh { tmp, path }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.tmp.path().join(name)
    }

    fn write(&self, name: &str, data: &str) {
        fs::write(self.file(name), data).unwrap();
    }

    /// Removes the answer set for `key`: a call number (`3`) or a subcommand (`pr-view`).
    pub fn clear(&self, key: &str) {
        for ext in ["out", "err", "code"] {
            let path = self.file(&format!("{key}.{ext}"));
            match fs::remove_file(&path) {
                Err(e) if e.kind() != ErrorKind::NotFound => {
                    panic!("remove {}: {e}", path.display())
                }
                _ => {}
            }
        }
    }

    /// Makes the calls of `key` print `stdout` and succeed.
    pub fn reply(&self, key: &str, stdout: &str) {
        self.clear(key);
        self.write(&format!("{key}.out"), stdout);
    }

    /// Makes the calls of `key` print `stderr` and exit with `code`.
    pub fn fail(&self, key: &str, code: i32, stderr: &str) {
        self.clear(key);
        self.write(&format!("{key}.err"), stderr);
        self.write(&format!("{key}.code"), &code.to_string());
    }

    /// Returns every call so far.
    pub fn calls(&self) -> Vec<GhCall> {
        let calls = read_calls(self.tmp.path());
        if calls.is_empty() {
            return Vec::new();
        }
        let cwds = read(&self.file("cwds")).expect("cwds");
        let dirs: Vec<&str> = cwds.trim_end_matches('\n').split('\n').collect();
        assert!(dirs.len() >= calls.len(), "bad calls log");
        calls
            .into_iter()
            .zip(dirs)
            .map(|(args, dir)| GhCall {
                args,
                dir: dir.to_owned(),
            })
            .collect()
    }
}

/// A fake of a program that only gets arguments, such as scena or terminal-browser.
pub struct Tool {
    tmp: TempDir,
    /// The absolute path of the fake.
    pub path: String,
}

impl Tool {
    /// Writes a fake of the program `name` into a temporary directory.
    pub fn new(name: &str) -> Tool {
        let (tmp, path) = script_dir(name, FAKE_TOOL);
        Tool { tmp, path }
    }

    /// Makes every call print `stdout` and succeed.
    pub fn reply(&self, stdout: &str) {
        fs::write(self.tmp.path().join("out"), stdout).unwrap();
    }

    /// Makes every call print `stderr` and fail.
    pub fn fail(&self, stderr: &str) {
        fs::write(self.tmp.path().join("err"), stderr).unwrap();
    }

    /// Returns the arguments of every call so far.
    pub fn calls(&self) -> Vec<Vec<String>> {
        read_calls(self.tmp.path())
    }
}

/// Keeps the user's and the system's git configuration, such as hooks or signing, out of the
/// tests.
pub const GIT_ENV: [&str; 2] = ["GIT_CONFIG_GLOBAL=/dev/null", "GIT_CONFIG_NOSYSTEM=1"];

/// Runs git in `dir` with [`GIT_ENV`] and returns its trimmed output.
pub fn git(dir: &str, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    cmd.args(["-C", dir]).args(args);
    cmd.envs(GIT_ENV.iter().filter_map(|kv| kv.split_once('=')));
    let out = cmd.output().unwrap();
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "git {}: {text}", args.join(" "));
    text.trim().to_owned()
}

/// Creates a git repository with one commit on main, in a temporary directory, and returns the
/// directory and the repository's path with symlinks resolved.
pub fn git_repo() -> (TempDir, String) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = fs::canonicalize(tmp.path()).unwrap().join("repo");
    fs::create_dir(&dir).unwrap();
    let dir = dir.to_str().unwrap().to_owned();
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(Path::new(&dir).join("README.md"), "# repo\n").unwrap();
    git(&dir, &["add", "README.md"]);
    git(
        &dir,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-q",
            "-m",
            "first",
        ],
    );
    (tmp, dir)
}

#[cfg(test)]
mod tests;
