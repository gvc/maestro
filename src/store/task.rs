//! Task files: their statuses, IDs and parsing.

use std::fmt;

use jiff::ZonedDateTime;
use serde::Deserialize;

use super::AgentCli;
use crate::error::{Error, Result};
use crate::gotime::parse_rfc3339;

/// Where a task is: backlog, todo, in progress or done.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Backlog,
    Todo,
    InProgress,
    Done,
    /// A status outside the four above, kept as the file wrote it.
    Other(String),
}

impl Status {
    /// Every valid status in workflow order.
    pub const ALL: [Status; 4] = [
        Status::Backlog,
        Status::Todo,
        Status::InProgress,
        Status::Done,
    ];

    /// Returns the status a task file writes as `s`.
    pub fn parse(s: &str) -> Status {
        match s {
            "backlog" => Status::Backlog,
            "todo" => Status::Todo,
            "in-progress" => Status::InProgress,
            "done" => Status::Done,
            _ => Status::Other(s.to_owned()),
        }
    }

    /// Returns the status as a task file writes it.
    pub fn as_str(&self) -> &str {
        match self {
            Status::Backlog => "backlog",
            Status::Todo => "todo",
            Status::InProgress => "in-progress",
            Status::Done => "done",
            Status::Other(s) => s,
        }
    }

    /// Reports whether the status is one of [`Status::ALL`].
    pub fn valid(&self) -> bool {
        !matches!(self, Status::Other(_))
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One `- [ ]` line of a task's checklist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChecklistItem {
    pub text: String,
    pub done: bool,
}

/// One entry of a task's comments section.
#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub time: ZonedDateTime,
    /// The GitHub login of another person who wrote it. Empty for the user and their agents.
    pub author: String,
    pub text: String,
}

/// The GitHub issue that holds a task.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IssueRef {
    pub number: i64,
    pub url: String,
    /// The user wrote the issue.
    pub mine: bool,
    /// The issue is in the repository of the project, where a pull request can close it.
    pub in_repo: bool,
}

/// A task, as its back-end holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub status: Status,
    pub project: String,
    pub created: Option<ZonedDateTime>,
    /// When the task became done, from the done key. For a done task without that key, written
    /// before maestro kept it, the store reads its file's modification time instead. `None` for
    /// other tasks.
    pub done: Option<ZonedDateTime>,
    pub description: String,
    pub checklist: Vec<ChecklistItem>,
    pub comments: Vec<Comment>,
    /// The CLI that runs the task's agent in place of its project's. `None` follows the project.
    pub agent: Option<AgentCli>,
    /// The issue that the task is. `None` for a task in a file.
    pub issue: Option<IssueRef>,
    /// The address of the task in Todoist. `None` for a task that is not there.
    pub link: Option<String>,
    /// The file content the task was parsed from. Empty when its back-end has no file for it.
    pub raw: Vec<u8>,
}

impl Task {
    /// Reports whether `other` has the same title, status, description, checklist, comments and
    /// agent.
    pub(super) fn same_text(&self, other: &Task) -> bool {
        self.title == other.title
            && self.status == other.status
            && self.description == other.description
            && self.checklist == other.checklist
            && self.comments == other.comments
            && self.agent == other.agent
    }

    /// The CLI that runs the agent of the task, which is in project `p`: its own, else `p`'s.
    pub fn agent_cli(&self, p: &super::Project) -> AgentCli {
        self.agent.unwrap_or(p.agent)
    }
}

/// Section headings of a task body.
pub(crate) const CHECKLIST_HEADING: &str = "## Checklist";
pub(crate) const COMMENTS_HEADING: &str = "## Comments";

/// Ends the ID of an issue whose number a task file of the project has already, as in MAE-12G.
pub(super) const ISSUE_SUFFIX: char = 'G';

/// Reports whether `id` has the form PREFIX-N, as in MAE-12, or that form with [`ISSUE_SUFFIX`]
/// (`^([A-Z][A-Z0-9]*)-([1-9][0-9]*)G?$`).
pub fn valid_id(id: &str) -> bool {
    split_id(id).is_some()
}

/// Splits a valid ID into its prefix and its number's digits.
pub(crate) fn split_id(id: &str) -> Option<(&str, &str)> {
    let (prefix, number) = id.split_once('-')?;
    let number = number.strip_suffix(ISSUE_SUFFIX).unwrap_or(number);
    let prefix_ok = prefix
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_uppercase)
        && prefix
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    let number_ok = matches!(number.as_bytes().first(), Some(b'1'..=b'9'))
        && number.bytes().all(|b| b.is_ascii_digit());
    (prefix_ok && number_ok).then_some((prefix, number))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct FrontMatter {
    title: Option<String>,
    status: Option<String>,
    project: Option<String>,
    created: Option<String>,
    done: Option<String>,
    agent: Option<String>,
}

/// Parses the content of the task file for `id`. The front matter holds title, status, project,
/// created, for a done task done, and for a task with an agent CLI of its own agent; other keys are
/// ignored. An agent that is not one of [`AgentCli::ALL`] is an error. The body holds the description,
/// then a "## Checklist" section, then "## Comments", which runs to the end of the file. A status
/// outside [`Status::ALL`] is kept as written.
pub fn parse(id: &str, data: &[u8]) -> Result<Task> {
    let (fm_start, fm_end, body_start) =
        split_front_matter(data).map_err(|e| e.wrap(format_args!("task {id}")))?;
    let fm = front_matter(&data[fm_start..fm_end])
        .map_err(|e| e.wrap(format_args!("task {id}: front matter")))?;
    let agent = match fm.agent.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(name) => Some(
            AgentCli::parse(name).map_err(|e| e.wrap(format_args!("task {id}: front matter")))?,
        ),
    };
    let status = Status::parse(fm.status.as_deref().unwrap_or_default());
    let created = fm.created.as_deref().and_then(parse_rfc3339);
    let done = match status {
        Status::Done => fm.done.as_deref().and_then(parse_rfc3339),
        _ => None,
    };
    let mut task = Task {
        id: id.to_owned(),
        title: fm.title.unwrap_or_default(),
        status,
        project: fm.project.unwrap_or_default(),
        created,
        done,
        description: String::new(),
        checklist: Vec::new(),
        comments: Vec::new(),
        agent,
        issue: None,
        link: None,
        raw: data.to_vec(),
    };
    parse_body(&mut task, &data[body_start..]);
    Ok(task)
}

fn front_matter(yaml: &[u8]) -> Result<FrontMatter> {
    let text = std::str::from_utf8(yaml).map_err(|e| Error::other(e.to_string()))?;
    serde_norway::from_str(text).map_err(|e| Error::other(e.to_string()))
}

/// Returns the byte offsets of the front matter content (start, end) and of the body. The file
/// must start with a "---" line and the front matter must end with another "---" line.
pub(crate) fn split_front_matter(data: &[u8]) -> Result<(usize, usize, usize)> {
    const DELIM: &[u8] = b"---";
    if !data.starts_with(b"---\n") {
        return Err(Error::other("file must start with a --- line"));
    }
    let fm_start = DELIM.len() + 1;
    let mut off = fm_start;
    while off < data.len() {
        let (line, next) = match data[off..].iter().position(|&b| b == b'\n') {
            Some(end) => (&data[off..off + end], off + end + 1),
            None => (&data[off..], data.len()),
        };
        if line == DELIM {
            return Ok((fm_start, off, next));
        }
        off = next;
    }
    Err(Error::other("front matter has no closing --- line"))
}

/// Calls `f` for each line of `body` with whether the line is outside a fenced code block. It
/// stops when `f` returns false.
pub(crate) fn body_lines<'a>(body: &'a [u8], mut f: impl FnMut(&'a [u8], bool) -> bool) {
    let mut in_fence = false;
    for line in body.split(|&b| b == b'\n') {
        let start = line.iter().position(|&b| b != b' ').unwrap_or(line.len());
        let trimmed = &line[start..];
        let is_fence = trimmed.starts_with(b"```") || trimmed.starts_with(b"~~~");
        if is_fence {
            in_fence = !in_fence;
        }
        if !f(line, !in_fence && !is_fence) {
            return;
        }
    }
}

/// Returns `line` as text with Go's `strings.TrimSpace`. Invalid UTF-8 reads as U+FFFD.
pub(crate) fn trimmed(line: &[u8]) -> String {
    String::from_utf8_lossy(line).trim().to_owned()
}

/// Matches a checklist line (Go `^\s*[-*] \[([ xX])\] (.*)$`) and returns the offset of the
/// character between the brackets and the item's text.
pub(crate) fn check_item(line: &[u8]) -> Option<(usize, &[u8])> {
    let indent = line
        .iter()
        .take_while(|b| matches!(b, b'\t' | b'\n' | b'\x0c' | b'\r' | b' '))
        .count();
    match &line[indent..] {
        [
            b'-' | b'*',
            b' ',
            b'[',
            b' ' | b'x' | b'X',
            b']',
            b' ',
            text @ ..,
        ] => Some((indent + 3, text)),
        _ => None,
    }
}

fn parse_body(task: &mut Task, body: &[u8]) {
    enum Section {
        Description,
        Checklist,
        Other,
        Comments,
    }
    let mut section = Section::Description;
    let mut description: Vec<&[u8]> = Vec::new();
    let mut current: Option<(ZonedDateTime, Vec<&[u8]>)> = None;
    let comments = &mut task.comments;
    let mut flush = |current: &mut Option<(ZonedDateTime, Vec<&[u8]>)>| {
        if let Some((time, lines)) = current.take() {
            comments.push(Comment {
                time,
                author: String::new(),
                text: trimmed(&lines.join(&b'\n')),
            });
        }
    };
    body_lines(body, |line, outside| {
        if let Section::Comments = section {
            if let Some(time) = comment_header(line, outside) {
                flush(&mut current);
                current = Some((time, Vec::new()));
            } else if let Some((_, lines)) = &mut current {
                lines.push(line);
            }
            return true;
        }
        if outside && line.starts_with(b"## ") {
            section = match trimmed(line).as_str() {
                COMMENTS_HEADING => Section::Comments,
                CHECKLIST_HEADING => Section::Checklist,
                _ => Section::Other,
            };
            return true;
        }
        match section {
            Section::Description => description.push(line),
            Section::Checklist if outside => {
                if let Some((mark, text)) = check_item(line) {
                    task.checklist.push(ChecklistItem {
                        text: String::from_utf8_lossy(text).into_owned(),
                        done: line[mark] != b' ',
                    });
                }
            }
            _ => {}
        }
        true
    });
    flush(&mut current);
    task.description = trimmed(&description.join(&b'\n'));
}

/// Parses a "### <RFC 3339 time>" line that starts a comment.
fn comment_header(line: &[u8], outside_fence: bool) -> Option<ZonedDateTime> {
    if !outside_fence {
        return None;
    }
    let rest = line.strip_prefix(b"### ")?;
    parse_rfc3339(&trimmed(rest))
}
