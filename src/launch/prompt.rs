//! The first prompt of a task's agent. Its text is in four files, in `prompts/` of the maestro
//! home, where the user can edit them:
//!
//! - `task.md`: the prompt of a task;
//! - `temp.md`: the prompt of a task of the built-in project;
//! - `issue.md`: what `task.md` gets at its end for a GitHub issue in the project's repository;
//! - `issue-other-repo.md`: the same for an issue in another repository.
//!
//! The defaults are compiled in from `prompts/` of the repository. maestro writes them to the
//! home when it starts, and never over a file that is there.

use std::fmt::Write;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::gotime;
use crate::store::Task;
use crate::template;

/// The folder of the prompts in the maestro home.
pub const PROMPTS_DIR: &str = "prompts";

/// A file of the prompts.
struct File {
    name: &'static str,
    default: &'static str,
    /// The placeholders that it may have.
    known: &'static [&'static str],
    /// Whether it must have `{{task}}`: without it the agent does not learn its task.
    needs_task: bool,
}

const TASK: File = File {
    name: "task.md",
    default: include_str!("../../prompts/task.md"),
    known: &["task", "maestro", "id", "branch"],
    needs_task: true,
};

const TEMP: File = File {
    name: "temp.md",
    default: include_str!("../../prompts/temp.md"),
    known: &["task", "maestro", "id", "folder"],
    needs_task: true,
};

const ISSUE: File = File {
    name: "issue.md",
    default: include_str!("../../prompts/issue.md"),
    known: &["maestro", "id", "url", "number"],
    needs_task: false,
};

const ISSUE_OTHER_REPO: File = File {
    name: "issue-other-repo.md",
    default: include_str!("../../prompts/issue-other-repo.md"),
    known: ISSUE.known,
    needs_task: false,
};

impl File {
    /// Reads the file from the maestro home `home`. A missing file gives the default.
    fn read(&self, home: &Path) -> Result<String> {
        let path = home.join(PROMPTS_DIR).join(self.name);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(self.default.to_owned()),
            Err(e) => return Err(Error::path("open", &path, &e)),
        };
        let bad = |why: String| Error::other(format!("{}: {why}", path.display()));
        let blank: Vec<(&str, &str)> = self.known.iter().map(|name| (*name, "")).collect();
        template::fill(&text, &blank).map_err(bad)?;
        if self.needs_task && !text.contains("{{task}}") {
            return Err(bad("no {{task}}: the agent would not get its task".into()));
        }
        Ok(text)
    }
}

/// Writes the prompts that are missing in the maestro home `home`, with their default text.
/// Returns the path of each prompt, and whether this call wrote it.
pub fn write_missing_prompts(home: &Path) -> Result<Vec<(PathBuf, bool)>> {
    let dir = home.join(PROMPTS_DIR);
    fs::create_dir_all(&dir).map_err(|e| Error::path("mkdir", &dir, &e))?;
    let mut files = Vec::new();
    for file in [TASK, TEMP, ISSUE, ISSUE_OTHER_REPO] {
        let path = dir.join(file.name);
        if fs::symlink_metadata(&path).is_ok() {
            files.push((path, false));
            continue;
        }
        // A link puts the whole text in place in one step, and fails when a file is there by now.
        let tmp = dir.join(format!(".{}.{}", file.name, std::process::id()));
        fs::write(&tmp, file.default).map_err(|e| Error::path("write", &tmp, &e))?;
        let linked = fs::hard_link(&tmp, &path);
        let _ = fs::remove_file(&tmp);
        match linked {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
                return Err(Error::path("write", &path, &e));
            }
            linked => files.push((path, linked.is_ok())),
        }
    }
    Ok(files)
}

/// The text of the prompts, with their placeholders.
pub struct Prompts {
    task: String,
    temp: String,
    issue: String,
    issue_other_repo: String,
}

impl Prompts {
    /// Reads the prompts from the maestro home `home`. A missing file gives its default. An unknown
    /// placeholder is an error, and so is a `task.md` or `temp.md` without `{{task}}`.
    pub fn load(home: &Path) -> Result<Prompts> {
        Ok(Prompts {
            task: TASK.read(home)?,
            temp: TEMP.read(home)?,
            issue: ISSUE.read(home)?,
            issue_other_repo: ISSUE_OTHER_REPO.read(home)?,
        })
    }

    /// Returns the first prompt of a task's agent. `maestro` is the absolute path of the maestro
    /// binary, which the agent runs to write back to the task.
    pub fn task(&self, t: &Task, branch: &str, maestro: &str) -> String {
        let cli = shell_word(maestro);
        let mut b = render(
            &self.task,
            &[
                ("task", &task_text(t)),
                ("maestro", &cli),
                ("id", &t.id),
                ("branch", branch),
            ],
        );
        if let Some(issue) = &t.issue {
            let text = if issue.in_repo {
                &self.issue
            } else {
                &self.issue_other_repo
            };
            b.push_str(&render(
                text,
                &[
                    ("maestro", &cli),
                    ("id", &t.id),
                    ("url", &issue.url),
                    ("number", &issue.number.to_string()),
                ],
            ));
        }
        b
    }

    /// Returns the first prompt of the agent of a task of the built-in project, which works in the
    /// empty folder `folder`, with no git. `maestro` is the absolute path of the maestro binary.
    pub fn temp(&self, t: &Task, folder: &str, maestro: &str) -> String {
        render(
            &self.temp,
            &[
                ("task", &task_text(t)),
                ("maestro", &shell_word(maestro)),
                ("id", &t.id),
                ("folder", folder),
            ],
        )
    }
}

/// Fills `text` and makes it end with one line break. Blank text gives nothing.
fn render(text: &str, values: &[(&str, &str)]) -> String {
    let text = text.trim_end();
    if text.is_empty() {
        return String::new();
    }
    // The placeholders were checked when the file was read.
    let mut b = template::fill(text, values).unwrap_or_default();
    b.push('\n');
    b
}

/// Returns the task as the first prompt gives it: its ID, project and title, then its
/// description, numbered checklist and comments. It has no line break at its end.
fn task_text(t: &Task) -> String {
    let mut b = format!(
        "Work on task {} of the project {}: {}\n",
        t.id, t.project, t.title
    );
    // Writing to a String cannot fail.
    if !t.description.is_empty() {
        let _ = write!(b, "\n{}\n", t.description);
    }
    if !t.checklist.is_empty() {
        b.push_str("\nChecklist:\n");
        for (i, item) in t.checklist.iter().enumerate() {
            let mark = if item.done { "x" } else { " " };
            let _ = writeln!(b, "{}. [{mark}] {}", i + 1, item.text);
        }
    }
    if !t.comments.is_empty() {
        b.push_str("\nComments:\n");
        for c in &t.comments {
            let time = gotime::format_rfc3339(&c.time);
            let by = match c.author.as_str() {
                "" => String::new(),
                login => format!(", by {login}"),
            };
            let _ = write!(b, "\n{time}{by}:\n{}\n", c.text);
        }
    }
    b.truncate(b.trim_end().len());
    b
}

/// Returns `s` as one shell word: unchanged when it holds only safe characters, else
/// single-quoted.
pub(crate) fn shell_word(s: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "/._-+:@".contains(c);
    if !s.is_empty() && s.chars().all(safe) {
        return s.to_owned();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}
