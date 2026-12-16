//! The locks between maestro processes: a TUI and a web server can run at the same time.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::thread;
use std::time::Duration;

use super::{Store, create_dir_all};
use crate::error::{Error, Result, reason};
use crate::exec::Deadline;

/// The file, inside the maestro home, that each open TUI holds a shared lock on.
const TUI_LOCK: &str = "tui.lock";
/// The file, inside the maestro home, that a cleanup holds a lock on.
const CLEANUP_LOCK: &str = "cleanup.lock";

/// How long to wait before the next try to get a lock.
const RETRY: Duration = Duration::from_millis(50);

/// A lock on a file of the maestro home. It ends on drop, and when the process ends.
#[derive(Debug)]
pub struct HomeLock {
    _file: File,
}

impl Store {
    /// Says that a TUI is open, until the lock drops. Several TUIs can hold it.
    pub fn lock_tui(&self) -> Result<HomeLock> {
        create_dir_all(&self.home)?;
        let path = self.home.join(TUI_LOCK);
        let file = open(&path)?;
        file.lock_shared()
            .map_err(|e| Error::path("lock", &path, &e))?;
        Ok(HomeLock { _file: file })
    }

    /// Whether a TUI is open on this home, in any process.
    pub fn tui_open(&self) -> bool {
        // No file: no TUI ever ran here.
        let Ok(file) = fs::File::open(self.home.join(TUI_LOCK)) else {
            return false;
        };
        // The lock, if it comes, ends here, so a TUI that starts now waits for an instant at most.
        matches!(file.try_lock(), Err(TryLockError::WouldBlock))
    }

    /// Waits until no other process cleans up a task, and keeps them waiting until the lock drops.
    pub(crate) fn lock_cleanup(&self, deadline: Deadline) -> Result<HomeLock> {
        create_dir_all(&self.home)?;
        let path = self.home.join(CLEANUP_LOCK);
        let file = open(&path)?;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(HomeLock { _file: file }),
                Err(TryLockError::WouldBlock) if !deadline.passed() => thread::sleep(RETRY),
                Err(TryLockError::WouldBlock) => {
                    return Err(Error::other("another maestro is still cleaning up"));
                }
                Err(TryLockError::Error(e)) => {
                    return Err(Error::other(format!(
                        "lock {}: {}",
                        path.display(),
                        reason(&e)
                    )));
                }
            }
        }
    }
}

fn open(path: &Path) -> Result<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o644)
        .open(path)
        .map_err(|e| Error::path("open", path, &e))
}
