//! An issue as a task: its status, its text and its comments.
//!
//! The text of an issue is the description with a `## Checklist` section in it, as in a task file.
//! An issue has no front matter and no comments in its text, and its description can have headings
//! of its own, because people write issues on the website too.

use std::collections::BTreeMap;

use jiff::{ZonedDateTime, tz::TimeZone};

use super::backend::TaskEdit;
use super::task::{CHECKLIST_HEADING, COMMENTS_HEADING, ChecklistItem, body_lines, check_item};
use super::task::{IssueRef, trimmed};
use super::{Comment, Project, Status, Task, edit};
use crate::error::{Error, Result};
use crate::gh::issue::{self, BACKLOG, IN_PROGRESS, Issue};
use crate::gotime::parse_rfc3339;

/// Who may comment on a task, besides the user. Anyone can comment on a public issue, and an agent
/// reads the comments of its task, so strangers and bots are left out.
const INSIDERS: [&str; 3] = ["OWNER", "MEMBER", "COLLABORATOR"];

/// The author of a comment whose account is gone, as the website names it.
const GHOST: &str = "ghost";

/// Returns `issue` as the task `id` of project `p`.
pub(super) fn task(issue: &Issue, id: &str, p: &Project) -> Task {
    let status = status(issue);
    let text = Text::of(&issue.body);
    Task {
        id: id.to_owned(),
        title: issue.title.trim().to_owned(),
        project: p.name.clone(),
        created: local_time(&issue.created_at),
        done: match status {
            Status::Done => local_time(&issue.closed_at),
            _ => None,
        },
        status,
        description: text.description,
        checklist: text.checklist,
        comments: comments(issue),
        agent: None,
        issue: Some(IssueRef {
            number: issue.number,
            url: issue.url.clone(),
            mine: issue.viewer_did_author,
            in_repo: p.issues_repo.is_empty(),
        }),
        link: None,
        raw: Vec::new(),
    }
}

/// A closed issue is done, whatever its labels are. An open one without a label of maestro is todo.
fn status(issue: &Issue) -> Status {
    let has = |name: &str| has_label(issue, name);
    if issue.state == issue::ISSUE_CLOSED {
        Status::Done
    } else if has(IN_PROGRESS) {
        Status::InProgress
    } else if has(BACKLOG) {
        Status::Backlog
    } else {
        Status::Todo
    }
}

/// GitHub compares the names of labels without case.
fn has_label(issue: &Issue, name: &str) -> bool {
    let mut labels = issue.labels.nodes.iter();
    labels.any(|l| l.name.eq_ignore_ascii_case(name))
}

/// Returns the label of an open issue with `status`, if it has one.
pub(super) fn label_of(status: &Status) -> Option<&'static str> {
    match status {
        Status::Backlog => Some(BACKLOG),
        Status::InProgress => Some(IN_PROGRESS),
        _ => None,
    }
}

/// Returns the changes that give `issue` the status `to`. `ids` has the ID of its label. A done
/// issue keeps its label, as it does when a pull request closes it.
pub(super) fn status_update(
    issue: &Issue,
    to: &Status,
    ids: &BTreeMap<String, String>,
) -> issue::Update {
    let mut update = issue::Update::default();
    let state = match to {
        Status::Done => issue::ISSUE_CLOSED,
        _ => issue::ISSUE_OPEN,
    };
    if issue.state != state {
        update.state = Some(state);
    }
    let label = label_of(to);
    if *to == Status::Done
        || [BACKLOG, IN_PROGRESS]
            .iter()
            .all(|name| has_label(issue, name) == (label == Some(*name)))
    {
        return update;
    }
    let other =
        |name: &str| !name.eq_ignore_ascii_case(BACKLOG) && !name.eq_ignore_ascii_case(IN_PROGRESS);
    let mut labels: Vec<String> = issue
        .labels
        .nodes
        .iter()
        .filter(|l| other(&l.name))
        .map(|l| l.id.clone())
        .collect();
    labels.extend(label.and_then(|name| ids.get(name)).cloned());
    update.labels = Some(labels);
    update
}

fn comments(issue: &Issue) -> Vec<Comment> {
    let comments = issue.comments.nodes.iter();
    comments
        .filter(|c| c.viewer_did_author || INSIDERS.contains(&c.author_association.as_str()))
        .filter_map(|c| {
            Some(Comment {
                time: local_time(&c.created_at)?,
                author: if c.viewer_did_author {
                    String::new()
                } else if c.author.login.is_empty() {
                    GHOST.into()
                } else {
                    c.author.login.clone()
                },
                text: unix_lines(&c.body).trim().to_owned(),
            })
        })
        .collect()
}

/// GitHub writes times in UTC. The TUI shows a time in the zone that it has.
pub(super) fn local_time(time: &str) -> Option<ZonedDateTime> {
    parse_rfc3339(time).map(|t| t.with_time_zone(TimeZone::system()))
}

fn unix_lines(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// The parts of the text of an issue.
pub(super) struct Text {
    /// Everything outside the checklist sections, without the blank space around it.
    pub description: String,
    /// The checklist sections, with their headings.
    sections: String,
    pub checklist: Vec<ChecklistItem>,
}

impl Text {
    pub fn of(body: &str) -> Text {
        let body = unix_lines(body);
        let mut description: Vec<&[u8]> = Vec::new();
        let mut sections: Vec<&[u8]> = Vec::new();
        let mut checklist = Vec::new();
        let (mut in_checklist, mut ended) = (false, false);
        body_lines(body.as_bytes(), |line, outside| {
            if outside && line.starts_with(b"## ") {
                let heading = trimmed(line);
                // The edits of the checklist stop at this heading, as in a task file.
                ended |= heading == COMMENTS_HEADING;
                in_checklist = !ended && heading == CHECKLIST_HEADING;
            }
            if !in_checklist {
                description.push(line);
                return true;
            }
            sections.push(line);
            if outside && let Some((mark, text)) = check_item(line) {
                checklist.push(ChecklistItem {
                    text: String::from_utf8_lossy(text).into_owned(),
                    done: line[mark] != b' ',
                });
            }
            true
        });
        Text {
            description: trimmed(&description.join(&b'\n')),
            sections: trimmed(&sections.join(&b'\n')),
            checklist,
        }
    }
}

/// Starts a task file with no front matter. The edits of task files work on the text of an issue
/// that follows it.
const NO_FRONT_MATTER: &[u8] = b"---\n---\n";

/// Changes the text `body` of an issue with an edit of task files.
fn edit_as_file(body: &str, edit: impl FnOnce(&[u8]) -> Result<Vec<u8>>) -> Result<String> {
    let body = unix_lines(body);
    let out = edit(&[NO_FRONT_MATTER, body.as_bytes()].concat())?;
    let text = out.get(NO_FRONT_MATTER.len()..).unwrap_or_default();
    Ok(String::from_utf8_lossy(text).trim_matches('\n').to_owned())
}

/// Returns the text `body` with checklist item `n` ticked or cleared.
pub(super) fn set_checked(body: &str, n: usize, done: bool) -> Result<String> {
    edit_as_file(body, |raw| edit::set_checked(raw, n, done))
}

/// Returns the text `body` with the description and the checklist of `edit`. `want` is the task
/// after the edit. A text that would read back as something else is an error.
pub(super) fn edited_body(body: &str, edit: &TaskEdit, want: &Task) -> Result<String> {
    let mut out = body.to_owned();
    if let Some(description) = &edit.description {
        let parts = [description.to.as_str(), &Text::of(&out).sections];
        out = parts.join("\n\n").trim().to_owned();
    }
    if let Some(checklist) = &edit.checklist {
        out = edit_as_file(&out, |raw| edit::set_checklist(raw, &checklist.to))?;
    }
    let got = Text::of(&out);
    if got.description != want.description || got.checklist != want.checklist {
        return Err(Error::other("the text cannot hold this edit"));
    }
    Ok(out)
}
