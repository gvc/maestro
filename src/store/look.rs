//! The look the user chose for the TUI, the web page and the review pages: plain, or cyber.

use std::fs;
use std::io;

use serde::{Deserialize, Serialize};

use super::{DirLock, Store, create_dir_all, write_atomic};
use crate::error::{Error, Result};

/// The file, inside the maestro home, that holds the chosen look. maestro writes it, so it is not a
/// key of `config.yml`, which the user edits.
pub const LOOK_FILE: &str = "look";

/// How maestro draws the TUI, the web page and the review pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    #[default]
    Plain,
    Cyber,
}

impl Look {
    fn as_str(self) -> &'static str {
        match self {
            Look::Plain => "plain",
            Look::Cyber => "cyber",
        }
    }
}

impl Store {
    /// Returns the look that [`Store::set_look`] saved. No file, or text it does not know, is the
    /// plain look.
    pub fn look(&self) -> Result<Look> {
        let path = self.home.join(LOOK_FILE);
        match fs::read_to_string(&path) {
            Ok(text) if text.trim() == Look::Cyber.as_str() => Ok(Look::Cyber),
            Ok(_) => Ok(Look::Plain),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Look::Plain),
            Err(e) => Err(Error::path("read", &path, &e)),
        }
    }

    /// Saves `look` for the next start of the TUI, the web page and the next review page.
    pub fn set_look(&self, look: Look) -> Result<()> {
        create_dir_all(&self.home)?;
        let _lock = DirLock::new(&self.home)?;
        let text = format!("{}\n", look.as_str());
        write_atomic(&self.home.join(LOOK_FILE), text.as_bytes(), 0o644)
    }
}
