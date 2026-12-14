//! The Program Status Protocol lets a program tell Rex what it is doing, with an OSC 7501 escape
//! sequence written to its own terminal. Its app key names the program, and Rex shows its icon
//! for that name on the pane and its tab. Rex has a fixed set of icons, for names such as claude
//! or terraform, and no way to add one. See
//! <https://www.superlogical.com/rex/docs/build/program-status>.

use std::io::Write;

use crate::error::{self, Error, Result};

/// Writes to `w`, the terminal of a Rex pane, that the program `app` is idle: it is waiting for
/// the user. Rex then shows its icon for `app` on the pane until [`clear_status`], the program's
/// exit or the next shell prompt.
pub fn report_app(w: &mut dyn Write, app: &str) -> Result<()> {
    let name = |b: u8| b.is_ascii_alphanumeric() || b"_.+-".contains(&b);
    if !(1..=32).contains(&app.len()) || !app.bytes().all(name) {
        return Err(Error::other(format!(
            "rex: app name {} is not 1 to 32 letters, digits or _.+-",
            error::quote(app)
        )));
    }
    write!(w, "\x1b]7501;state=idle:app={app}\x1b\\").map_err(|e| Error::other(error::reason(&e)))
}

/// Writes to `w`, the terminal of a Rex pane, a report that removes every status the pane's
/// programs reported, the one [`report_app`] wrote too.
pub fn clear_status(w: &mut dyn Write) -> Result<()> {
    w.write_all(b"\x1b]7501;state=clear\x1b\\")
        .map_err(|e| Error::other(error::reason(&e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    // go: internal/rex TestReportApp
    #[test]
    fn test_report_app() {
        let mut out = Vec::new();
        report_app(&mut out, "claude").unwrap();
        assert_eq!(out, b"\x1b]7501;state=idle:app=claude\x1b\\");
    }

    // go: internal/rex TestReportAppRejectsBadName
    #[test]
    fn test_report_app_rejects_bad_name() {
        let long = "0123456789012345678901234567890123";
        for app in ["", "claude code", "a:b", "a;b", long] {
            let mut out = Vec::new();
            assert!(report_app(&mut out, app).is_err(), "{app:?}");
            assert!(out.is_empty(), "{app:?}");
        }
    }

    // go: internal/rex TestClearStatus
    #[test]
    fn test_clear_status() {
        let mut out = Vec::new();
        clear_status(&mut out).unwrap();
        assert_eq!(out, b"\x1b]7501;state=clear\x1b\\");
    }
}
