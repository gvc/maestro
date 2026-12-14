//! The error every maestro operation returns, with the text the Go binary printed.
//!
//! Go code reports errors as text and tests a few of them with `errors.Is`. [`Error`] keeps that
//! text in its message and the tested identity in its [`ErrorKind`]. Wrapping (Go's
//! `fmt.Errorf("…: %w", err)`) prefixes the message and keeps the kind.

use std::fmt;
use std::io;
use std::path::Path;

/// A `Result` whose error is [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// What an [`Error`] is, for the checks Go made with `errors.Is`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// A task ID that is not of the form `ABC-12` (Go `store.ErrInvalidID`).
    InvalidId,
    /// A task ID that no project holds (Go `store.ErrNotFound`).
    NotFound,
    /// A task ID that several projects hold (Go `store.ErrAmbiguous`).
    Ambiguous,
    /// A task that already has a launch record (Go `store.ErrLaunched`).
    Launched,
    /// A file or directory that does not exist (Go `fs.ErrNotExist`).
    NotExist,
    /// A rex command that exited with this status (Go `*rex.Error`); -1 when a signal ended it.
    Rex(i32),
    /// The agent of a task still runs, so it does not resume (Go `launch.ErrAgentRunning`).
    AgentRunning,
    /// Anything else.
    Other,
}

/// An error with the message the Go binary printed for it.
#[derive(Debug)]
pub struct Error {
    kind: ErrorKind,
    message: String,
}

impl Error {
    /// Returns an error of the given kind.
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Error {
        Error {
            kind,
            message: message.into(),
        }
    }

    /// Returns an error of kind [`ErrorKind::Other`], as Go's `errors.New`.
    pub fn other(message: impl Into<String>) -> Error {
        Error::new(ErrorKind::Other, message)
    }

    /// Returns the error of a file operation, worded as Go's `*fs.PathError`:
    /// `<op> <path>: <reason>`. A missing file has kind [`ErrorKind::NotExist`].
    pub fn path(op: &str, path: &Path, err: &io::Error) -> Error {
        Error::new(
            io_kind(err),
            format!("{op} {}: {}", path.display(), reason(err)),
        )
    }

    /// Returns the error of a rename, worded as Go's `*os.LinkError`:
    /// `rename <old> <new>: <reason>`.
    pub fn rename(old: &Path, new: &Path, err: &io::Error) -> Error {
        Error::new(
            io_kind(err),
            format!(
                "rename {} {}: {}",
                old.display(),
                new.display(),
                reason(err)
            ),
        )
    }

    /// Returns `errs` as one error, as Go's `errors.Join`: the messages on separate lines. One
    /// error is returned as it is; none gives `None`.
    pub fn join(mut errs: Vec<Error>) -> Option<Error> {
        match errs.len() {
            0 => None,
            1 => errs.pop(),
            _ => {
                let lines: Vec<&str> = errs.iter().map(|e| e.message.as_str()).collect();
                Some(Error::other(lines.join("\n")))
            }
        }
    }

    /// Prefixes the message with `context` and `: `, keeping the kind, as Go's
    /// `fmt.Errorf("<context>: %w", err)`.
    #[must_use]
    pub fn wrap(self, context: impl fmt::Display) -> Error {
        Error {
            kind: self.kind,
            message: format!("{context}: {}", self.message),
        }
    }

    /// Returns what the error is.
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

fn io_kind(err: &io::Error) -> ErrorKind {
    if err.kind() == io::ErrorKind::NotFound {
        ErrorKind::NotExist
    } else {
        ErrorKind::Other
    }
}

/// Returns the reason of an I/O error as Go words it: the C library's text with a lowercase first
/// letter (`no such file or directory`), without Rust's ` (os error N)` suffix.
pub(crate) fn reason(err: &io::Error) -> String {
    let text = err.to_string();
    let text = match err.raw_os_error() {
        Some(code) => text
            .strip_suffix(&format!(" (os error {code})"))
            .unwrap_or(&text)
            .to_owned(),
        None => text,
    };
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => text,
    }
}

/// Returns `s` as a double-quoted string, escaped as Go's `strconv.Quote` (the `%q` verb).
///
/// A character Go's `unicode.IsPrint` accepts prints as it is: letters, marks, numbers,
/// punctuation, symbols and the ASCII space. Others are escaped. Unassigned code points are the
/// one gap: Go escapes them, this prints them.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            _ if is_print(c) => out.push(c),
            '\x07' => out.push_str("\\a"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x0b' => out.push_str("\\v"),
            _ if c < ' ' || c == '\x7f' => out.push_str(&format!("\\x{:02x}", u32::from(c))),
            _ if u32::from(c) < 0x10000 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            _ => out.push_str(&format!("\\U{:08x}", u32::from(c))),
        }
    }
    out.push('"');
    out
}

/// Reports whether Go's `unicode.IsPrint` accepts `c`, except for unassigned code points.
fn is_print(c: char) -> bool {
    if c.is_ascii() {
        return (' '..='~').contains(&c);
    }
    let n = u32::from(c);
    let format = matches!(
        n,
        0xAD | 0x600..=0x605
            | 0x61C
            | 0x6DD
            | 0x70F
            | 0x890..=0x891
            | 0x8E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    );
    let private_use = matches!(n, 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD);
    let noncharacter = matches!(n, 0xFDD0..=0xFDEF) || n & 0xFFFE == 0xFFFE;
    !(c.is_control() || c.is_whitespace() || format || private_use || noncharacter)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Inputs and the output of Go's `strconv.Quote` for them (Go 1.27.5).
    const QUOTED: &[(&str, &str)] = &[
        ("", "\"\""),
        ("MAE-7", "\"MAE-7\""),
        ("mae-7", "\"mae-7\""),
        ("../MAE-7", "\"../MAE-7\""),
        ("a\"b", "\"a\\\"b\""),
        ("a\\b", "\"a\\\\b\""),
        ("tab\t", "\"tab\\t\""),
        ("nl\n", "\"nl\\n\""),
        ("cr\r", "\"cr\\r\""),
        ("\x07\x08\x0c\x0b", "\"\\a\\b\\f\\v\""),
        ("\0", "\"\\x00\""),
        ("\x1b", "\"\\x1b\""),
        ("\x7f", "\"\\x7f\""),
        ("caf\u{e9}", "\"caf\u{e9}\""),
        ("\u{65e5}\u{672c}", "\"\u{65e5}\u{672c}\""),
        ("\u{1f41b}", "\"\u{1f41b}\""),
        ("\u{a0}", "\"\\u00a0\""),
        ("\u{85}", "\"\\u0085\""),
        ("\u{2028}", "\"\\u2028\""),
        ("\u{200b}", "\"\\u200b\""),
        ("\u{feff}", "\"\\ufeff\""),
        ("\u{ad}", "\"\\u00ad\""),
        ("\u{e000}", "\"\\ue000\""),
        ("\u{f0000}", "\"\\U000f0000\""),
        ("\u{fffe}", "\"\\ufffe\""),
        ("\u{3000}", "\"\\u3000\""),
        ("\u{1680}", "\"\\u1680\""),
        ("\u{2000}", "\"\\u2000\""),
        ("\u{202f}", "\"\\u202f\""),
        ("\u{600}", "\"\\u0600\""),
        ("\u{e0001}", "\"\\U000e0001\""),
        ("\u{301}", "\"\u{301}\""),
        ("a\u{301}", "\"a\u{301}\""),
        ("\u{61c}", "\"\\u061c\""),
    ];

    #[test]
    fn quote_matches_go() {
        for (input, want) in QUOTED {
            assert_eq!(quote(input), *want, "quote({input:?})");
        }
    }

    #[test]
    fn reason_reads_like_go() {
        let err = io::Error::from_raw_os_error(2);
        assert_eq!(reason(&err), "no such file or directory");
        let err = Error::path("open", Path::new("/x/MAE-1.md"), &err);
        assert_eq!(
            err.to_string(),
            "open /x/MAE-1.md: no such file or directory"
        );
        assert_eq!(err.kind(), ErrorKind::NotExist);
    }

    #[test]
    fn wrap_keeps_the_kind() {
        let err = Error::new(ErrorKind::NotFound, "unknown task MAE-1").wrap("task MAE-1");
        assert_eq!(err.to_string(), "task MAE-1: unknown task MAE-1");
        assert_eq!(err.kind(), ErrorKind::NotFound);
    }
}
