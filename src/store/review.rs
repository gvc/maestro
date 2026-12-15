//! Review pages: the HTML pages that show the pull requests of tasks.

use std::fs;
use std::io;
use std::path::PathBuf;

use super::launch::check_record_key;
use super::{Store, write_atomic};
use crate::error::{Error, Result};

/// The directory, inside the maestro home, that holds one directory of review pages per project.
pub const REVIEWS_DIR: &str = "reviews";

impl Store {
    /// Returns the path of the review page of task `id` in `project`. The file may not exist.
    pub fn review_path(&self, project: &str, id: &str) -> PathBuf {
        self.home
            .join(REVIEWS_DIR)
            .join(project)
            .join(format!("{id}.html"))
    }

    /// Writes the review page of task `id` in `project`, readable by its owner only, and returns
    /// its path.
    pub fn save_review(&self, project: &str, id: &str, page: &str) -> Result<PathBuf> {
        check_record_key(project, id)?;
        let _lock = self.lock_records(REVIEWS_DIR, project)?;
        let path = self.review_path(project, id);
        write_atomic(&path, page.as_bytes(), 0o600)?;
        Ok(path)
    }

    /// Returns the review page of task `id` in `project`, or `None` when there is none.
    pub fn read_review(&self, project: &str, id: &str) -> Result<Option<String>> {
        check_record_key(project, id)?;
        let path = self.review_path(project, id);
        match fs::read(&path) {
            Ok(page) => Ok(Some(String::from_utf8_lossy(&page).into_owned())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::path("read", &path, &e)),
        }
    }

    /// Deletes the review page of task `id` in `project`. A missing page is not an error.
    pub fn remove_review(&self, project: &str, id: &str) -> Result<()> {
        check_record_key(project, id)?;
        let path = self.review_path(project, id);
        match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(Error::path("remove", &path, &e)),
            _ => Ok(()),
        }
    }
}
