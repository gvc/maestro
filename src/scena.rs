//! Opens pages in scena, which shows an HTML file with comments beside it.

use std::path::Path;
use std::process::Command;

use serde::Deserialize;

use crate::error::{Error, Result};
use crate::exec::{self, Deadline};
use crate::gojson::{self, or_default};

/// The `--json` output of `scena open`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Opened {
    #[serde(deserialize_with = "or_default")]
    launcher_url: String,
}

/// Gives the page at `file` to the scena at `bin` and returns the link that opens it. scena keeps
/// one review per path: for a path it knows, the open review shows the new page and keeps its
/// comments.
pub fn open(deadline: Deadline, bin: &str, file: &Path) -> Result<String> {
    let mut cmd = Command::new(bin);
    cmd.args(["open", "--no-browser", "--json"]).arg(file);
    // With it, scena would use a server instead of this computer.
    cmd.env_remove("SCENA_REMOTE");
    let failed = |msg: String| Error::other(format!("scena open: {msg}"));
    let out = exec::output(&mut cmd, deadline).map_err(|e| failed(e.to_string()))?;
    if !out.status.success() {
        let line = exec::first_line(&out.stderr);
        let msg = line.strip_prefix("Error: ").unwrap_or(&line);
        return Err(failed(if msg.is_empty() {
            exec::exit_text(out.status)
        } else {
            msg.to_owned()
        }));
    }
    let opened: Opened =
        gojson::decode(&out.stdout).map_err(|e| e.wrap("scena open: parse output"))?;
    if opened.launcher_url.is_empty() {
        return Err(failed("no launcher URL in output".into()));
    }
    Ok(opened.launcher_url)
}
