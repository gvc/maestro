//! Moving a task to another project.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;

use super::config::{PREFIX_PATTERN, PROJECT_NAME_PATTERN, valid_prefix, valid_project_name};
use super::launch::{check_record_key, launched_error};
use super::{
    DirLock, Project, Status, Store, Task, create_dir_all, edit, highest_number, parse, read_task,
    write_atomic,
};
use crate::error::{Error, ErrorKind, Result, quote};

impl Store {
    /// Moves the todo or backlog task `id` from project `from` to project `to`, and returns the
    /// task under its new ID: `to`'s prefix followed by one more than the highest number in use
    /// there. The file keeps every byte but its project line. Go names this `Move`; `move` is a
    /// Rust keyword.
    ///
    /// A task with a launch record does not move: its worktree, branch and agent state are filed
    /// under its old ID.
    pub fn move_task(&self, from: &str, id: &str, to: &Project) -> Result<Task> {
        check_record_key(from, id)?;
        if !valid_project_name(&to.name) {
            return Err(Error::other(format!(
                "project name {} must match {PROJECT_NAME_PATTERN}",
                quote(&to.name)
            )));
        }
        if !valid_prefix(&to.prefix) {
            return Err(Error::other(format!(
                "prefix {} must match {PREFIX_PATTERN}",
                quote(&to.prefix)
            )));
        }
        if to.name == from {
            return Err(Error::other(format!("{id} is already in project {from}")));
        }
        let path = self.task_path(from, id);
        if let Err(e) = fs::metadata(&path)
            && e.kind() == io::ErrorKind::NotFound
        {
            return Err(Error::new(
                ErrorKind::NotFound,
                format!("unknown task {id} in project {from}"),
            ));
        }
        let dst = self.project_dir(&to.name);
        create_dir_all(&dst)?;
        // Lock both folders in path order, so two moves in opposite directions cannot wait on
        // each other.
        let mut dirs = [self.project_dir(from), dst.clone()];
        dirs.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
        let _locks = dirs
            .iter()
            .map(|dir| DirLock::new(dir))
            .collect::<Result<Vec<_>>>()?;

        let launch = self.launch_path(from, id);
        match fs::symlink_metadata(&launch) {
            Ok(_) => return Err(launched_error(id)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(Error::path("lstat", &launch, &e)),
        }
        let perm = fs::metadata(&path)
            .map_err(|e| Error::path("stat", &path, &e))?
            .permissions()
            .mode()
            & 0o777;
        let raw = fs::read(&path).map_err(|e| Error::path("open", &path, &e))?;
        let t = parse(id, &raw)?;
        if t.status != Status::Todo && t.status != Status::Backlog {
            return Err(Error::other(format!(
                "{id} is {}: only todo and backlog tasks change project",
                t.status
            )));
        }
        let out = edit::set_field(&raw, "project", &to.name)
            .map_err(|e| e.wrap(format_args!("task {id}")))?;

        let n = highest_number(&dst, &to.prefix)?;
        // Go's int wraps past its maximum; so does this.
        let new_id = format!("{}-{}", to.prefix, n.wrapping_add(1));
        let new_path = dst.join(format!("{new_id}.md"));
        if fs::metadata(&new_path).is_ok() {
            return Err(Error::other(format!(
                "task file {} already exists",
                new_path.display()
            )));
        }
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
