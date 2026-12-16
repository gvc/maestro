//! Moving a task file to another project.

use std::fs;
use std::io;

use super::backend::{check_movable, next_id};
use super::files::{Files, new_file, permissions, read_task};
use super::{DirLock, Project, Task, create_dir_all, edit, parse, write_atomic};
use crate::error::{Error, ErrorKind, Result};

impl Files {
    /// Moves the todo or backlog task `id` from project `from` to project `to`, and returns the
    /// task under its new ID: `to`'s prefix followed by one more than the highest number in use
    /// there. The file keeps every byte but its project line.
    pub fn move_file(&self, from: &str, id: &str, to: &Project) -> Result<Task> {
        let path = self.path(from, id);
        if let Err(e) = fs::metadata(&path)
            && e.kind() == io::ErrorKind::NotFound
        {
            return Err(Error::new(
                ErrorKind::NotFound,
                format!("unknown task {id} in project {from}"),
            ));
        }
        let dst = self.dir(&to.name);
        create_dir_all(&dst)?;
        // Lock both folders in path order, so two moves in opposite directions cannot wait on
        // each other.
        let mut dirs = [self.dir(from), dst.clone()];
        dirs.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
        let _locks = dirs
            .iter()
            .map(|dir| DirLock::new(dir))
            .collect::<Result<Vec<_>>>()?;

        let perm = permissions(&path)?;
        let raw = fs::read(&path).map_err(|e| Error::path("open", &path, &e))?;
        check_movable(&parse(id, &raw)?)?;
        let out = edit::set_field(&raw, "project", &to.name)
            .map_err(|e| e.wrap(format_args!("task {id}")))?;

        let new_id = next_id(&self.used_ids(&to.name)?, &to.prefix);
        let new_path = new_file(&dst, &new_id)?;
        // Write the new file before removing the old one: a crash in between leaves the task in
        // both projects, never in neither.
        write_atomic(&new_path, &out, perm)?;
        if let Err(e) = fs::remove_file(&path) {
            let _ = fs::remove_file(&new_path);
            return Err(Error::path("remove", &path, &e));
        }
        read_task(&new_path, &new_id, &to.name)
    }
}
