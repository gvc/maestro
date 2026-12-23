//! A table that pins the command line's exit codes, stdout and stderr to Go's. A scratch Go
//! program over a copy of the Go tree at the baseline ran `cli.Main` with Go 1.27.5 and printed it.

use super::*;

/// One run of the command line.
struct Case {
    /// `home`: `MAESTRO_HOME` and `HOME` set; `none`: no variable set.
    env: &'static str,
    args: &'static [&'static str],
    stdin: &'static [u8],
    code: i32,
    stdout: &'static str,
    stderr: &'static str,
}

/// Hook payloads Go refuses with a syntax error. Rust refuses them too, with `serde_json`'s text
/// after the same `maestro: hook payload: `.
const SYNTAX_GAPS: &[&[u8]] = &[b"Stop"];

/// `cli.Main` runs (Go 1.27.5), in order, on a home holding MAE-1 (a checklist of two) and
/// OTH-1: environment, arguments, stdin, then the exit code, stdout and stderr with the home
/// path written as `<home>`.
const CLI: &[Case] = &[
    Case {
        env: "home",
        args: &["help"],
        stdin: b"",
        code: 0,
        stdout: "usage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["-h"],
        stdin: b"",
        code: 0,
        stdout: "usage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["--help"],
        stdin: b"",
        code: 0,
        stdout: "usage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["help", "extra"],
        stdin: b"",
        code: 0,
        stdout: "usage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["frobnicate"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: unknown command \"frobnicate\"\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["fro\nb\"x\u{e9}\u{200b}"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: unknown command \"fro\\nb\\\"x\u{e9}\\u200b\"\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &[""],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: unknown command \"\"\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["HELP"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: unknown command \"HELP\"\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["--version"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: unknown command \"--version\"\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["comment"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: comment needs a task ID\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["comment", "MAE-1"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: comment text is empty\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["comment", "MAE-1"],
        stdin: b" \n\t",
        code: 2,
        stdout: "",
        stderr: "maestro: comment text is empty\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["comment", "MAE-1", "", " "],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: comment text is empty\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["comment", "MAE-1", "\u{a0}\u{3000}"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: comment text is empty\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["comment", "MAE-1", "\u{200b}"],
        stdin: b"",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["comment", "MAE-99", "hi"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: unknown task MAE-99\n",
    },
    Case {
        env: "home",
        args: &["comment", "mae-1", "hi"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: invalid task ID \"mae-1\": want the form ABC-12\n",
    },
    Case {
        env: "home",
        args: &["comment", "../x", "hi"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: invalid task ID \"../x\": want the form ABC-12\n",
    },
    Case {
        env: "home",
        args: &["comment", "MAE-1", "hello", "world"],
        stdin: b"",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["comment", "MAE-1"],
        stdin: b"from stdin\n",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["comment", "MAE-1", "args win"],
        stdin: b"stdin ignored",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["check"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: check needs a task ID and an item number\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: check needs a task ID and an item number\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "2", "3"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: check needs a task ID and an item number\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "0"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"0\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "-1"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"-1\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "-0"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"-0\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "+2"],
        stdin: b"",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "x"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"x\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", ""],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "+"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"+\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", " 1"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \" 1\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "1 "],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"1 \" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "1.0"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"1.0\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "0x1"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"0x1\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "1_0"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"1_0\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "\u{663}"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"\u{663}\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "99999999999999999999"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"99999999999999999999\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "9223372036854775807"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: task MAE-1: no checklist item 9223372036854775807: the checklist has 2\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "0002"],
        stdin: b"",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["check", "MAE-1", "3"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: task MAE-1: no checklist item 3: the checklist has 2\n",
    },
    Case {
        env: "home",
        args: &["check", "MAE-99", "1"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: unknown task MAE-99\n",
    },
    Case {
        env: "home",
        args: &["check", "OTH-1", "1"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: task OTH-1: no checklist item 1: the checklist has 0\n",
    },
    Case {
        env: "home",
        args: &["check", "mae-1", "1"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: invalid task ID \"mae-1\": want the form ABC-12\n",
    },
    Case {
        env: "home",
        args: &["done"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: done needs exactly one task ID\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["done", "MAE-1", "MAE-2"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: done needs exactly one task ID\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["done", "MAE-99"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: unknown task MAE-99\n",
    },
    Case {
        env: "home",
        args: &["done", "mae-1"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: invalid task ID \"mae-1\": want the form ABC-12\n",
    },
    Case {
        env: "home",
        args: &["done", "OTH-1"],
        stdin: b"",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["done", "OTH-1"],
        stdin: b"",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["waiting"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: waiting needs exactly one task ID\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["waiting", "MAE-1", "x"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: waiting needs exactly one task ID\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "home",
        args: &["waiting", "MAE-99"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: unknown task MAE-99\n",
    },
    Case {
        env: "home",
        args: &["waiting", "MAE-1"],
        stdin: b"",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["hook"],
        stdin: b"{\"session_id\":\"abc\",\"hook_event_name\":\"Stop\"}",
        code: 1,
        stdout: "",
        stderr: "maestro: hook needs exactly one task ID\n",
    },
    Case {
        env: "home",
        args: &["hook", "a", "b"],
        stdin: b"{\"session_id\":\"abc\",\"hook_event_name\":\"Stop\"}",
        code: 1,
        stdout: "",
        stderr: "maestro: hook needs exactly one task ID\n",
    },
    Case {
        env: "home",
        args: &["hook", "../x"],
        stdin: b"{\"session_id\":\"abc\",\"hook_event_name\":\"Stop\"}",
        code: 1,
        stdout: "",
        stderr: "maestro: invalid task ID \"../x\"\n",
    },
    Case {
        env: "home",
        args: &["hook", ""],
        stdin: b"{\"session_id\":\"abc\",\"hook_event_name\":\"Stop\"}",
        code: 1,
        stdout: "",
        stderr: "maestro: invalid task ID \"\"\n",
    },
    Case {
        env: "home",
        args: &["hook", "MAE-99"],
        stdin: b"{\"session_id\":\"abc\",\"hook_event_name\":\"Stop\"}",
        code: 1,
        stdout: "",
        stderr: "maestro: unknown task MAE-99\n",
    },
    Case {
        env: "home",
        args: &["hook", "MAE-99"],
        stdin: b"{\"session_id\":\"abc\",\"hook_event_name\":\"SessionEnd\"}",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["hook", "MAE-1"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: hook payload: EOF\n",
    },
    Case {
        env: "home",
        args: &["hook", "MAE-1"],
        stdin: b"Stop",
        code: 1,
        stdout: "",
        stderr: "maestro: hook payload: invalid character 'S' looking for beginning of value\n",
    },
    Case {
        env: "home",
        args: &["hook", "MAE-1"],
        stdin: b"{\"hook_event_name\":\"Stop\"",
        code: 1,
        stdout: "",
        stderr: "maestro: hook payload: unexpected EOF\n",
    },
    Case {
        env: "home",
        args: &["hook", "MAE-1"],
        stdin: b"[]",
        code: 1,
        stdout: "",
        stderr: "maestro: hook payload: json: cannot unmarshal array into Go value of type claude.Payload\n",
    },
    Case {
        env: "home",
        args: &["hook", "MAE-1"],
        stdin: b"{\"session_id\":\"abc\",\"hook_event_name\":\"SessionEnd\"}",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["hook", "MAE-1"],
        stdin: b"{\"session_id\":\"abc\",\"hook_event_name\":\"Stop\"}",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "home",
        args: &["hook", "MAE-1"],
        stdin: b"{\"session_id\":\"abc\",\"hook_event_name\":\"Stop\"}\ntrailing",
        code: 0,
        stdout: "",
        stderr: "",
    },
    Case {
        env: "none",
        args: &["help"],
        stdin: b"",
        code: 0,
        stdout: "usage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
        stderr: "",
    },
    Case {
        env: "none",
        args: &["done", "MAE-1"],
        stdin: b"",
        code: 1,
        stdout: "",
        stderr: "maestro: cannot find the maestro home: neither MAESTRO_HOME nor HOME is set\n",
    },
    Case {
        env: "none",
        args: &["check", "MAE-1", "x"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: item number \"x\" is not a number from 1\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "none",
        args: &["comment", "MAE-1"],
        stdin: b"",
        code: 2,
        stdout: "",
        stderr: "maestro: comment text is empty\nusage:\n  maestro                          open the task list\n  maestro comment <ID> [text...]   append a comment to the task (text read from stdin when omitted)\n  maestro check <ID> <N>           tick checklist item N of the task\n  maestro done <ID>                mark the task done; the TUI then closes its tab and removes its worktree\n  maestro waiting <ID>             show the task's agent as waiting for the user when its turn ends\n  maestro hook <ID>                record the task's agent state from a Claude Code hook payload on stdin\n",
    },
    Case {
        env: "none",
        args: &["comment", "MAE-1"],
        stdin: b"text",
        code: 1,
        stdout: "",
        stderr: "maestro: cannot find the maestro home: neither MAESTRO_HOME nor HOME is set\n",
    },
    Case {
        env: "none",
        args: &["hook", "MAE-1"],
        stdin: b"{\"session_id\":\"abc\",\"hook_event_name\":\"Stop\"}",
        code: 1,
        stdout: "",
        stderr: "maestro: cannot find the maestro home: neither MAESTRO_HOME nor HOME is set\n",
    },
    Case {
        env: "none",
        args: &["hook", "MAE-1"],
        stdin: b"{\"session_id\":\"abc\",\"hook_event_name\":\"SessionEnd\"}",
        code: 0,
        stdout: "",
        stderr: "",
    },
];

/// The usage text of each command newer than the Go version. The test takes it out of the output,
/// so the table keeps what Go printed.
const NEWER_USAGE: [&str; 8] = [
    "  maestro setup                    write the missing prompt files to the maestro home, to edit them there
",
    "  maestro new <project> <title> [--backlog] [--agent <CLI>] [-]
                                   create a task and print its ID (with -, its description is read from stdin)
",
    "  maestro start <ID>               launch the task with an agent that works alone, when its project allows it
",
    "  maestro review <ID>              make the review page of the task's PR, so that it is ready to show
",
    "  maestro open <URL>               show the agent tab of the task in a maestro://task/<ID> link
",
    "  maestro login todoist            keep your Todoist API token, and list your Todoist projects
",
    "  maestro web [--port <N>]         serve a web page with the tasks on this computer, until ctrl+c
",
    "  maestro hook --agent <CLI> [<ID>]
                                   the same from a hook of codex or opencode; without an ID, $MAESTRO_TASK's
",
];

#[test]
fn command_line_matches_go() {
    for usage in NEWER_USAGE {
        assert!(USAGE_TEXT.contains(usage), "{usage}");
    }
    let e = new_env();
    let task = e.store.create(
        &Project {
            name: "maestro".into(),
            repo: "/r".into(),
            prefix: "MAE".into(),
            ..Project::default()
        },
        "Task",
        "Do it.",
        Status::InProgress,
    );
    let path = e.store.task_path("maestro", &task.unwrap().id);
    let mut data = fs::read(&path).unwrap();
    data.extend_from_slice(b"\n## Checklist\n\n- [ ] First\n- [ ] Second\n");
    fs::write(&path, data).unwrap();
    e.create("other", "OTH", "B");

    for c in CLI {
        let (mut out, mut err_out) = (Vec::new(), Vec::new());
        let code = main(
            c.args,
            std::io::Cursor::new(c.stdin),
            &mut out,
            &mut err_out,
            |k| match c.env {
                "none" => String::new(),
                _ => e.getenv(k),
            },
        );
        let shown = |b| {
            let text = String::from_utf8(b).unwrap().replace(&e.home, "<home>");
            NEWER_USAGE
                .iter()
                .fold(text, |text, usage| text.replace(usage, ""))
        };
        let (out, err_out) = (shown(out), shown(err_out));
        let what = format!(
            "{} {:?} {:?}",
            c.env,
            c.args,
            c.stdin.escape_ascii().to_string()
        );
        assert_eq!((code, out.as_str()), (c.code, c.stdout), "{what}");
        if SYNTAX_GAPS.contains(&c.stdin) {
            let prefix = "maestro: hook payload: ";
            assert!(
                c.stderr.starts_with(prefix) && err_out.starts_with(prefix),
                "{what}: stderr {err_out:?}"
            );
            continue;
        }
        assert_eq!(err_out, c.stderr, "{what}");
    }
}
