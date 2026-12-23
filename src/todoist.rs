//! Reads and changes Todoist through its Sync API, which maestro calls with curl.
//!
//! One request carries a batch of commands and answers with everything that changed since the last
//! one. Todoist's MCP server has no such answer: it shortens long descriptions and needs a request
//! for the comments of each task.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command as Process;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::exec::{self, Deadline};
use crate::gojson::{self, or_default};

const API: &str = "https://api.todoist.com/api/v1/";

/// The token that asks for everything, in place of the changes since an answer.
pub const FULL: &str = "*";

/// How many entries a page of [`Client::completed`] and [`Client::comments`] has at most.
const PAGE: &str = "200";

/// Runs curl. The default runs `curl` from `PATH`.
#[derive(Clone, Debug, Default)]
pub struct Client {
    /// The curl binary. Empty means `curl`, looked up in `PATH`.
    pub path: String,
    /// The file that holds the API token of the user.
    pub token_file: PathBuf,
}

/// A task, as the Sync API writes it. The times are RFC 3339 in UTC, so they compare as text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    #[serde(deserialize_with = "or_default")]
    pub project_id: String,
    /// Empty for a task outside the sections.
    #[serde(deserialize_with = "or_default")]
    pub section_id: String,
    /// Empty for a task that is not a subtask.
    #[serde(deserialize_with = "or_default")]
    pub parent_id: String,
    /// The title.
    pub content: String,
    #[serde(deserialize_with = "or_default")]
    pub description: String,
    /// The task is completed.
    #[serde(deserialize_with = "or_default")]
    pub checked: bool,
    #[serde(deserialize_with = "or_default")]
    pub added_at: String,
    #[serde(deserialize_with = "or_default")]
    pub completed_at: String,
    /// The user that the task is assigned to. Empty for nobody.
    #[serde(deserialize_with = "or_default")]
    pub responsible_uid: String,
    #[serde(skip_serializing, deserialize_with = "or_default")]
    pub is_deleted: bool,
}

/// A comment of a task.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Note {
    pub id: String,
    #[serde(deserialize_with = "or_default")]
    pub item_id: String,
    #[serde(deserialize_with = "or_default")]
    pub content: String,
    #[serde(deserialize_with = "or_default")]
    pub posted_uid: String,
    #[serde(deserialize_with = "or_default")]
    pub posted_at: String,
    #[serde(skip_serializing, deserialize_with = "or_default")]
    pub is_deleted: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Section {
    pub id: String,
    pub name: String,
    #[serde(deserialize_with = "or_default")]
    pub project_id: String,
    #[serde(skip_serializing, deserialize_with = "or_default")]
    pub is_deleted: bool,
    #[serde(skip_serializing, deserialize_with = "or_default")]
    pub is_archived: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Project {
    pub id: String,
    pub name: String,
    #[serde(deserialize_with = "or_default")]
    pub created_at: String,
    #[serde(deserialize_with = "or_default")]
    pub is_deleted: bool,
    #[serde(deserialize_with = "or_default")]
    pub is_archived: bool,
}

/// The user of the token, or a person who shares a project with them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct User {
    pub id: String,
    #[serde(deserialize_with = "or_default")]
    pub full_name: String,
}

/// One change. Todoist applies the commands of a request in order, and goes on after one that
/// fails.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Command {
    #[serde(rename = "type")]
    kind: &'static str,
    uuid: String,
    /// Stands for the ID of the new object in the later commands of the request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temp_id: Option<String>,
    args: Value,
}

impl Command {
    pub fn new(kind: &'static str, args: Value) -> Command {
        Command {
            kind,
            uuid: Uuid::new_v4().to_string(),
            temp_id: None,
            args,
        }
    }

    /// Returns a command that makes an object, and the ID that stands for the object.
    pub fn making(kind: &'static str, args: Value) -> (Command, String) {
        let id = Uuid::new_v4().to_string();
        let mut command = Command::new(kind, args);
        command.temp_id = Some(id.clone());
        (command, id)
    }
}

/// The answer to a sync.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Answer {
    /// Asks for the changes after this answer.
    pub sync_token: String,
    /// The answer has everything that is active, and not only what changed.
    pub full_sync: bool,
    pub items: Vec<Item>,
    pub notes: Vec<Note>,
    pub sections: Vec<Section>,
    pub projects: Vec<Project>,
    #[serde(deserialize_with = "or_default")]
    pub user: User,
    pub collaborators: Vec<User>,
    /// The result of each command by its UUID: "ok" or an error.
    sync_status: BTreeMap<String, Value>,
    /// The ID of each new object by the one that stood for it.
    pub temp_id_mapping: BTreeMap<String, String>,
}

impl Answer {
    /// Returns the error of the first of `commands` that failed.
    pub fn check(&self, commands: &[Command]) -> Result<()> {
        for command in commands {
            let status = self.sync_status.get(&command.uuid);
            if status.is_some_and(|s| s == "ok") {
                continue;
            }
            let why = status.and_then(|s| s["error"].as_str());
            return Err(Error::other(format!(
                "todoist {}: {}",
                command.kind,
                why.unwrap_or("no result")
            )));
        }
        Ok(())
    }
}

/// A page of a list. The completed tasks are in `items`, and the comments in `results`.
#[derive(Deserialize)]
#[serde(default)]
struct Page<T> {
    #[serde(alias = "results")]
    items: Vec<T>,
    #[serde(deserialize_with = "or_default")]
    next_cursor: String,
}

impl<T> Default for Page<T> {
    fn default() -> Page<T> {
        Page {
            items: Vec::new(),
            next_cursor: String::new(),
        }
    }
}

impl Client {
    /// Runs `commands`, and returns what changed since the answer with the token `since`, those
    /// commands included. [`FULL`] asks for everything that is active.
    pub fn sync(&self, deadline: Deadline, since: &str, commands: &[Command]) -> Result<Answer> {
        let types = [
            "items",
            "notes",
            "sections",
            "projects",
            "user",
            "collaborators",
        ];
        self.sync_as(&self.token()?, deadline, since, &types, commands)
    }

    /// Returns the user of `token`, and their active projects by name.
    pub fn account(&self, deadline: Deadline, token: &str) -> Result<(User, Vec<Project>)> {
        check_token(token)?;
        let answer = self.sync_as(token, deadline, FULL, &["user", "projects"], &[])?;
        let mut projects = answer.projects;
        projects.retain(|p| !p.is_deleted && !p.is_archived);
        projects.sort_by(|a, b| a.name.cmp(&b.name));
        Ok((answer.user, projects))
    }

    fn sync_as(
        &self,
        token: &str,
        deadline: Deadline,
        since: &str,
        types: &[&str],
        commands: &[Command],
    ) -> Result<Answer> {
        let mut fields = vec![
            ("sync_token", since.to_owned()),
            ("resource_types", json!(types).to_string()),
        ];
        if !commands.is_empty() {
            fields.push(("commands", json!(commands).to_string()));
        }
        self.request(token, deadline, "sync", false, &fields)
    }

    /// Returns the tasks of `project` that were completed from `since` to `until`, two RFC 3339
    /// times at most three months apart.
    pub fn completed(
        &self,
        deadline: Deadline,
        project: &str,
        since: &str,
        until: &str,
    ) -> Result<Vec<Item>> {
        let fields = [("project_id", project), ("since", since), ("until", until)];
        let mut items: Vec<Item> =
            self.pages(deadline, "tasks/completed/by_completion_date", &fields)?;
        // The docs show a completed task in this list that is not checked.
        items.iter_mut().for_each(|i| i.checked = true);
        Ok(items)
    }

    /// Returns the comments of the task with the ID `item`.
    pub fn comments(&self, deadline: Deadline, item: &str) -> Result<Vec<Note>> {
        self.pages(deadline, "comments", &[("task_id", item)])
    }

    fn pages<T: DeserializeOwned>(
        &self,
        deadline: Deadline,
        path: &str,
        fields: &[(&str, &str)],
    ) -> Result<Vec<T>> {
        let token = self.token()?;
        let mut all = Vec::new();
        let mut cursor = String::new();
        loop {
            let mut fields: Vec<_> = fields.iter().map(|(n, v)| (*n, (*v).to_owned())).collect();
            fields.push(("limit", PAGE.to_owned()));
            if !cursor.is_empty() {
                fields.push(("cursor", cursor));
            }
            let page: Page<T> = self.request(&token, deadline, path, true, &fields)?;
            all.extend(page.items);
            if page.next_cursor.is_empty() {
                return Ok(all);
            }
            cursor = page.next_cursor;
        }
    }

    fn token(&self) -> Result<String> {
        let text = match fs::read_to_string(&self.token_file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::other(
                    "not logged in to Todoist: run maestro login todoist",
                ));
            }
            Err(e) => return Err(Error::path("open", &self.token_file, &e)),
        };
        let token = text.trim();
        check_token(token)?;
        Ok(token.to_owned())
    }

    /// Sends `fields` to `path`, in the address with `get`, else as a form.
    ///
    /// curl reads the whole request from its stdin: every user of the computer can see the
    /// arguments of a process.
    fn request<T: DeserializeOwned + Default>(
        &self,
        token: &str,
        deadline: Deadline,
        path: &str,
        get: bool,
        fields: &[(&str, String)],
    ) -> Result<T> {
        let mut config = String::new();
        let mut set = |name: &str, value: &str| {
            config.push_str(&format!("{name} = {}\n", quoted(value)));
        };
        set("url", &format!("{API}{path}"));
        set("proto", "=https");
        set("header", &format!("Authorization: Bearer {token}"));
        set("write-out", "\n%{http_code}");
        for (name, value) in fields {
            set("data-urlencode", &format!("{name}={value}"));
        }
        if get {
            config.push_str("get\n");
        }

        let program = if self.path.is_empty() {
            "curl"
        } else {
            &self.path
        };
        let mut cmd = Process::new(program);
        // -q comes first: it keeps the user's .curlrc out.
        cmd.args(["-q", "-sS", "--config", "-"]);
        let failed = |msg: String| Error::other(format!("todoist: {msg}"));
        let out = exec::output_with_input(&mut cmd, deadline, config.into_bytes())
            .map_err(|e| failed(e.to_string()))?;
        if !out.status.success() {
            let mut msg = exec::first_line(&out.stderr);
            if msg.is_empty() {
                msg = exec::exit_text(out.status);
            }
            return Err(failed(msg));
        }
        let end = out.stdout.iter().rposition(|b| *b == b'\n').unwrap_or(0);
        let (body, code) = out.stdout.split_at(end);
        match String::from_utf8_lossy(code).trim() {
            "200" => gojson::decode(body).map_err(|e| e.wrap("todoist: parse answer")),
            "401" => Err(failed(
                "the token is not valid: run maestro login todoist".into(),
            )),
            code => {
                let answer: Value = serde_json::from_slice(body).unwrap_or_default();
                let why = answer["error"].as_str().unwrap_or("no reason given");
                Err(failed(format!("{why} (HTTP {code})")))
            }
        }
    }
}

/// Refuses a token that is no token, before it goes into a header.
fn check_token(token: &str) -> Result<()> {
    let valid = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    if token.is_empty() || !token.bytes().all(valid) {
        return Err(Error::other("this is not a Todoist API token"));
    }
    Ok(())
}

/// Returns `value` as a quoted value of a curl config file.
fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests;
