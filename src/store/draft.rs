//! Editing a task in the user's editor. A task with a file of its own is edited there. Any other is
//! edited as a Markdown copy, and its back-end gets the changes.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use serde::Deserialize;

use super::backend::TaskEdit;
use super::launch::check_record_key;
use super::task::{
    CHECKLIST_HEADING, COMMENTS_HEADING, ChecklistItem, body_lines, check_item, split_front_matter,
    trimmed,
};
use super::{
    AgentCli, Status, Store, Task, check_status, check_title, create_dir_all, create_temp, yaml,
};
use crate::error::{Error, Result, quote};
use crate::gotime::format_rfc3339;

/// The directory, inside the maestro home, that holds the copies of tasks that are open in an
/// editor, and those that could not be saved.
pub const EDITS_DIR: &str = "edits";

/// A task that is open in the user's editor.
#[derive(Debug)]
pub struct Draft {
    /// The file to edit.
    pub path: PathBuf,
    /// The task that `path` is a copy of. `None` when `path` is the task's own file.
    copy_of: Option<Task>,
}

impl Draft {
    /// Reports whether the file is a copy, which [`Store::save_draft`] must save.
    pub fn is_copy(&self) -> bool {
        self.copy_of.is_some()
    }
}

impl Store {
    /// Returns the file to open in an editor to edit task `id` of `project`: its own, or a new copy.
    pub fn draft(&self, project: &str, id: &str) -> Result<Draft> {
        check_record_key(project, id)?;
        let backend = self.tasks_of(project);
        if let Some(path) = backend.file(project, id) {
            return Ok(Draft {
                path,
                copy_of: None,
            });
        }
        let task = backend.get(project, id)?;
        let text = render(&task);
        // A text that reads back as another one would be saved as a change that the user did not
        // make.
        if !read(text.as_bytes(), &task).is_ok_and(|same| same.same_text(&task)) {
            return Err(Error::other(format!(
                "{id} has text that a Markdown copy cannot hold"
            )));
        }
        let dir = self.home.join(EDITS_DIR);
        create_dir_all(&dir)?;
        let (mut file, path) = create_temp(&dir, &format!("{id}-"), ".md")?;
        file.write_all(text.as_bytes())
            .map_err(|e| Error::path("write", &path, &e))?;
        Ok(Draft {
            path,
            copy_of: Some(task),
        })
    }

    /// Saves what the user changed in the copy `draft`, then deletes it. A failed editor, whose
    /// error is `editor`, saves nothing. On an error, a copy with changes stays, and the error names
    /// it.
    pub fn save_draft(&self, draft: &Draft, editor: Option<String>) -> Result<()> {
        let editor = editor.map_or(Ok(()), |err| Err(Error::other(err)));
        let Some(task) = &draft.copy_of else {
            return editor;
        };
        let text = fs::read(&draft.path).map_err(|e| Error::path("open", &draft.path, &e))?;
        let changed = text != render(task).as_bytes();
        if changed {
            editor
                .and_then(|()| self.save_text(task, &text))
                .map_err(|err| {
                    let path = self.tilde(&draft.path.to_string_lossy());
                    err.wrap(format_args!("your edit is in {path}"))
                })?;
        } else {
            let _ = fs::remove_file(&draft.path);
            return editor;
        }
        fs::remove_file(&draft.path).map_err(|e| Error::path("remove", &draft.path, &e))
    }

    /// Gives the back-end of `task` the changes that `text`, an edited copy of it, makes.
    fn save_text(&self, task: &Task, text: &[u8]) -> Result<()> {
        let edit = TaskEdit::between(task, &read(text, task)?);
        if edit.is_empty() {
            return Ok(());
        }
        self.check_agent_change(&task.project, &task.id, &edit)?;
        self.tasks_of(&task.project)
            .edit(&task.project, &task.id, &edit)
    }

    /// Writes `path` with "~" for the user's home folder.
    pub(crate) fn tilde(&self, path: &str) -> String {
        let home = &self.user_home;
        if home.is_empty() {
            return path.into();
        }
        if path == home {
            return "~".into();
        }
        match path.strip_prefix(&format!("{home}/")) {
            Some(rest) => format!("~/{rest}"),
            None => path.into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrontMatter {
    title: String,
    status: String,
    #[serde(default)]
    agent: Option<String>,
}

/// Returns the Markdown copy of `t`.
fn render(t: &Task) -> String {
    let agent = t.agent.map_or("", AgentCli::name);
    let mut out = format!(
        "---\n# {} in {}. Comments are read-only.\ntitle: {}\nstatus: {} # {}\nagent: {agent}{}# {}; empty: the project's\n---\n",
        t.id,
        t.project,
        yaml::scalar(&t.title),
        yaml::scalar(t.status.as_str()),
        Status::ALL.each_ref().map(Status::as_str).join(" | "),
        if agent.is_empty() { "" } else { " " },
        AgentCli::ALL.map(AgentCli::name).join(" | "),
    );
    if !t.description.is_empty() {
        out.push_str(&format!("\n{}\n", t.description));
    }
    if !t.checklist.is_empty() {
        out.push_str(&format!("\n{CHECKLIST_HEADING}\n\n"));
        for item in &t.checklist {
            let mark = if item.done { 'x' } else { ' ' };
            out.push_str(&format!("- [{mark}] {}\n", item.text));
        }
    }
    let comments = render_comments(t);
    if !comments.is_empty() {
        out.push_str(&format!("\n{comments}"));
    }
    out
}

/// Returns the comments section of the copy of `t`, or an empty string without comments.
fn render_comments(t: &Task) -> String {
    if t.comments.is_empty() {
        return String::new();
    }
    let mut out = format!("{COMMENTS_HEADING}\n");
    for c in &t.comments {
        let by = match c.author.as_str() {
            "" => String::new(),
            login => format!(" by {login}"),
        };
        out.push_str(&format!(
            "\n### {}{by}\n\n{}\n",
            format_rfc3339(&c.time),
            c.text
        ));
    }
    out
}

/// Reads `text`, an edited copy of `task`, as the task that the user wants. In a task file, the
/// description ends at any `## ` heading. Here it ends at the checklist or the comments, because
/// the text of a service has headings of its own. What the copy cannot change is an error, so that
/// no text gets lost.
fn read(text: &[u8], task: &Task) -> Result<Task> {
    let (fm_start, fm_end, body_start) = split_front_matter(text)?;
    let front = std::str::from_utf8(&text[fm_start..fm_end])
        .map_err(|e| Error::other(e.to_string()))
        .and_then(|yaml| {
            serde_norway::from_str::<FrontMatter>(yaml).map_err(|e| Error::other(e.to_string()))
        })
        .map_err(|e| e.wrap("front matter"))?;
    let title = front.title.trim();
    let status = Status::parse(&front.status);
    let agent = match front.agent.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(name) => Some(AgentCli::parse(name).map_err(|e| e.wrap("front matter"))?),
    };
    if title != task.title {
        check_title(title)?;
    }
    if status != task.status {
        check_status(&status)?;
    }

    let body = &text[body_start..];
    let mut off = 0;
    let mut description_end = body.len();
    let mut comments_start = body.len();
    let mut in_checklist = false;
    let mut checklist = Vec::new();
    let mut wrong = None;
    body_lines(body, |line, outside| {
        let start = off;
        off += line.len() + 1;
        let heading = if outside && line.starts_with(b"## ") {
            trimmed(line)
        } else {
            String::new()
        };
        if heading == COMMENTS_HEADING {
            comments_start = start;
            description_end = description_end.min(start);
            return false; // comments run to the end
        }
        if in_checklist {
            match check_item(line).filter(|_| outside) {
                Some((mark, text)) => checklist.push(ChecklistItem {
                    text: String::from_utf8_lossy(text).into_owned(),
                    done: line[mark] != b' ',
                }),
                None if trimmed(line).is_empty() => {}
                None => {
                    wrong = Some(trimmed(line));
                    return false;
                }
            }
        } else if heading == CHECKLIST_HEADING {
            in_checklist = true;
            description_end = start;
        }
        true
    });
    if let Some(line) = wrong {
        return Err(Error::other(format!(
            "checklist line {} is not an item, as in \"- [ ] text\"",
            quote(&line)
        )));
    }
    if trimmed(&body[comments_start..]) != render_comments(task).trim() {
        return Err(Error::other("comments cannot change in an edit"));
    }
    Ok(Task {
        title: title.to_owned(),
        status,
        description: trimmed(&body[..description_end]),
        checklist,
        agent,
        ..task.clone()
    })
}
