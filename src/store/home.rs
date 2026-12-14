//! The maestro home: where config, tasks, launch records and agent files live.

use std::path::PathBuf;

use crate::error::{Error, Result};
use crate::filepath;

/// The environment variable that overrides the maestro home.
pub const HOME_ENV: &str = "MAESTRO_HOME";

/// Returns the maestro home directory: `$MAESTRO_HOME` when set, otherwise `$HOME/.maestro`.
/// `getenv` returns an empty string for a variable that is not set.
pub fn home(getenv: impl Fn(&str) -> String) -> Result<PathBuf> {
    let home = getenv(HOME_ENV);
    if !home.is_empty() {
        return Ok(PathBuf::from(filepath::clean(&home)));
    }
    let user_home = getenv("HOME");
    if user_home.is_empty() {
        return Err(Error::other(
            "cannot find the maestro home: neither MAESTRO_HOME nor HOME is set",
        ));
    }
    Ok(PathBuf::from(filepath::join(&[&user_home, ".maestro"])))
}
