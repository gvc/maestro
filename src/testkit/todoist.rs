//! A fake curl that answers the calls of Todoist's API from tasks that it remembers.
//!
//! As the fake gh, it is a script that runs this test binary again, for [`serve`] alone.

use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::script_dir;
use crate::todoist::Client;

/// Names, for [`serve`], the directory of the call to answer.
const CALL_ENV: &str = "FAKE_TODOIST_CALL";

const SCRIPT: &str = r#"#!/bin/sh
set -eu
dir=$(cd "$(dirname "$0")" && pwd -P)
call=$(mktemp -d "$dir/call.XXXXXX")
printf '%s\0' "$@" >"$call/args"
cat >"$call/in"
FAKE_TODOIST_CALL="$call" "@TEST_BINARY@" --exact testkit::todoist::serve >"$call/log" 2>&1 || {
	cat "$call/log" >&2
	exit 70
}
cat "$call/out"
cat "$call/err" >&2
exit "$(cat "$call/code")"
"#;

/// The token that the fake takes.
pub const TOKEN: &str = "0123abcd";

/// The user of the token.
const ME: &str = "100";

/// The time of the fake Todoist: 2026-12-08 18:30 at -03:00.
const NOW: &str = "2026-12-08T21:30:00.000000Z";

/// A fake curl with a Todoist of its own.
pub struct Todoist {
    tmp: TempDir,
    path: String,
}

impl Todoist {
    /// Makes a Todoist with the projects `projects`, whose IDs are their names.
    pub fn new(projects: &[&str]) -> Todoist {
        let binary = env::current_exe().unwrap();
        let script = SCRIPT.replace("@TEST_BINARY@", binary.to_str().unwrap());
        let (tmp, path) = script_dir("curl", &script);
        fs::write(tmp.path().join("token"), TOKEN).unwrap();
        let projects: Vec<Value> = projects
            .iter()
            .map(|id| {
                json!({"id": id, "name": format!("Project {id}"),
                    "created_at": "2026-03-01T00:00:00Z", "rev": 1})
            })
            .collect();
        let hub = Todoist { tmp, path };
        hub.write(&json!({
            "rev": 1, "next": 1, "calls": [], "fail": null, "refuse": null, "silent": false,
            "projects": projects, "sections": [], "items": [], "notes": [],
            "collaborators": [{"id": "200", "full_name": "Ana Silva", "rev": 1}],
        }));
        hub
    }

    pub fn client(&self) -> Client {
        Client {
            path: self.path.clone(),
            token_file: self.tmp.path().join("token"),
        }
    }

    /// Makes curl fail with `message`, or work again.
    pub fn fail(&self, message: Option<&str>) {
        self.change(|s| s["fail"] = json!(message));
    }

    /// Makes the commands of the type `kind` fail, or none any more.
    pub fn refuse(&self, kind: Option<&str>) {
        self.change(|s| s["refuse"] = json!(kind));
    }

    /// Leaves what changed out of the answer to commands.
    pub fn silent(&self) {
        self.change(|s| s["silent"] = json!(true));
    }

    /// Returns the calls so far, in order: the path, or the types of the commands.
    pub fn calls(&self) -> Vec<String> {
        serde_json::from_value(self.state()["calls"].take()).unwrap()
    }

    /// Returns the task with the title `content` as Todoist has it.
    pub fn item(&self, content: &str) -> Value {
        let state = self.state();
        let mut items = state["items"].as_array().unwrap().iter();
        items.find(|i| i["content"] == content).unwrap().clone()
    }

    /// Returns the name of the section of the task with the title `content`.
    pub fn section(&self, content: &str) -> Option<String> {
        let id = self.item(content)["section_id"].take();
        let state = self.state();
        let mut sections = state["sections"].as_array().unwrap().iter();
        let section = sections.find(|s| s["id"] == id)?;
        Some(section["name"].as_str().unwrap().to_owned())
    }

    /// The user adds a task in an app, with `fields` on top of the usual ones. Returns its ID.
    pub fn add(&self, project: &str, content: &str, fields: Value) -> String {
        let mut id = String::new();
        self.change(|s| {
            id = add_item(s, project, content);
            set(s, "items", &id, &fields).unwrap();
        });
        id
    }

    pub fn add_section(&self, project: &str, name: &str) -> String {
        let mut id = String::new();
        self.change(|s| {
            let section = json!({"name": name, "project_id": project});
            id = add(s, "sections", "S", section);
        });
        id
    }

    /// Changes the fields of the task with the ID `id` in an app.
    pub fn set(&self, id: &str, fields: Value) {
        self.change(|s| set(s, "items", id, &fields).unwrap());
    }

    /// The user with the ID `who` comments on a task.
    pub fn comment(&self, id: &str, who: &str, text: &str) {
        self.change(|s| {
            let note = json!({"item_id": id, "content": text, "posted_uid": who, "posted_at": NOW});
            add(s, "notes", "N", note);
        });
    }

    fn state(&self) -> Value {
        read_state(self.tmp.path())
    }

    fn change(&self, change: impl FnOnce(&mut Value)) {
        let _lock = lock(self.tmp.path());
        let mut state = self.state();
        change(&mut state);
        self.write(&state);
    }

    fn write(&self, state: &Value) {
        write_state(self.tmp.path(), state);
    }
}

fn lock(dir: &Path) -> File {
    let file = File::create(dir.join("lock")).unwrap();
    file.lock().unwrap();
    file
}

fn read_state(dir: &Path) -> Value {
    serde_json::from_slice(&fs::read(dir.join("state.json")).unwrap()).unwrap()
}

fn write_state(dir: &Path, state: &Value) {
    let tmp = dir.join("state.json.tmp");
    fs::write(&tmp, serde_json::to_vec(state).unwrap()).unwrap();
    fs::rename(tmp, dir.join("state.json")).unwrap();
}

/// Answers the call of the fake curl that [`CALL_ENV`] names. In a normal run of the tests it does
/// nothing.
#[test]
fn serve() {
    let Some(call) = env::var_os(CALL_ENV).map(PathBuf::from) else {
        return;
    };
    let dir = call.parent().unwrap();
    let args = fs::read_to_string(call.join("args")).unwrap();
    assert_eq!(args, "-q\0-sS\0--config\0-\0", "the arguments of curl");
    let request = Request::parse(&fs::read_to_string(call.join("in")).unwrap());

    let _lock = lock(dir);
    let mut state = read_state(dir);
    let (out, err) = if let Some(message) = state["fail"].as_str() {
        (String::new(), format!("curl: {message}\n"))
    } else {
        let (code, body) = match answer(&mut state, &request) {
            Ok(body) => (200, body),
            Err((code, message)) => (code, json!({ "error": message })),
        };
        (format!("{body}\n{code}"), String::new())
    };
    write_state(dir, &state);
    fs::write(call.join("out"), out).unwrap();
    fs::write(call.join("code"), if err.is_empty() { "0" } else { "6" }).unwrap();
    fs::write(call.join("err"), err).unwrap();
}

/// What the config file of curl asks for.
struct Request {
    path: String,
    token: String,
    fields: Vec<(String, String)>,
}

impl Request {
    fn parse(config: &str) -> Request {
        let mut request = Request {
            path: String::new(),
            token: String::new(),
            fields: Vec::new(),
        };
        for line in config.lines().filter(|l| *l != "get") {
            let (name, value) = line.split_once(" = ").unwrap();
            // The escapes that maestro writes are those of JSON too.
            let value: String = serde_json::from_str(value).unwrap();
            match name {
                "url" => {
                    let path = value.strip_prefix("https://api.todoist.com/api/v1/");
                    request.path = path.unwrap().to_owned();
                }
                "header" => {
                    let token = value.strip_prefix("Authorization: Bearer ").unwrap();
                    request.token = token.to_owned();
                }
                "data-urlencode" => {
                    let (name, value) = value.split_once('=').unwrap();
                    request.fields.push((name.to_owned(), value.to_owned()));
                }
                "proto" | "write-out" => {}
                _ => panic!("unexpected option {name}"),
            }
        }
        request
    }

    fn field(&self, name: &str) -> &str {
        let field = self.fields.iter().find(|(n, _)| n == name);
        field.map(|(_, value)| value.as_str()).unwrap_or_default()
    }
}

fn answer(state: &mut Value, request: &Request) -> Result<Value, (u16, String)> {
    let commands: Vec<Value> = match request.field("commands") {
        "" => Vec::new(),
        text => serde_json::from_str(text).unwrap(),
    };
    let call = if commands.is_empty() {
        request.path.clone()
    } else {
        let kinds = commands.iter().map(|c| c["type"].as_str().unwrap());
        kinds.collect::<Vec<_>>().join(" ")
    };
    state["calls"].as_array_mut().unwrap().push(json!(call));
    if request.token != TOKEN {
        return Err((401, "Unauthorized".into()));
    }
    match request.path.as_str() {
        "sync" => Ok(sync(state, request, &commands)),
        "tasks/completed/by_completion_date" => {
            let (since, until) = (request.field("since"), request.field("until"));
            let of = |i: &Value| {
                let at = i["completed_at"].as_str().unwrap_or_default();
                i["checked"] == true
                    && i["project_id"] == request.field("project_id")
                    && since <= at
                    && at < until
            };
            Ok(page(state, "items", "items", request, of))
        }
        "comments" => {
            let of = |n: &Value| n["item_id"] == request.field("task_id");
            Ok(page(state, "notes", "results", request, of))
        }
        path => Err((404, format!("no {path}"))),
    }
}

/// Returns a page of the objects `kind` that `of` takes. A page has two, so that the tests read
/// several.
fn page(
    state: &Value,
    kind: &str,
    name: &str,
    request: &Request,
    of: impl Fn(&Value) -> bool,
) -> Value {
    let all = state[kind].as_array().unwrap().iter();
    let all: Vec<&Value> = all.filter(|v| v["is_deleted"] != true && of(v)).collect();
    let start: usize = request.field("cursor").parse().unwrap_or(0);
    let end = (start + 2).min(all.len());
    let next = (end < all.len()).then(|| end.to_string());
    json!({name: all[start..end], "next_cursor": next})
}

fn sync(state: &mut Value, request: &Request, commands: &[Value]) -> Value {
    let mut results = json!({});
    let mut made = json!({});
    for command in commands {
        let result = run(state, command, &mut made);
        results[command["uuid"].as_str().unwrap()] = match result {
            Ok(()) => json!("ok"),
            Err(message) => json!({"error": message, "http_code": 400}),
        };
    }

    let types: Vec<String> = serde_json::from_str(request.field("resource_types")).unwrap();
    let since = request.field("sync_token").strip_prefix("rev");
    let full = since.is_none();
    let since: u64 = since.map_or(0, |rev| rev.parse().unwrap());
    let silent = state["silent"] == true && !commands.is_empty();
    let mut answer = json!({"full_sync": full});
    for kind in ["items", "notes", "sections", "projects", "collaborators"] {
        let all = state[kind].as_array().unwrap();
        let open = |id: &Value| {
            let items = state["items"].as_array().unwrap();
            items.iter().any(|i| i["id"] == *id && i["checked"] != true)
        };
        let shown = all.iter().filter(|v| {
            // A full answer has only what is active.
            let active = v["is_deleted"] != true
                && match kind {
                    "items" => v["checked"] != true,
                    "notes" => open(&v["item_id"]),
                    _ => true,
                };
            v["rev"].as_u64().unwrap() > since && (!full || active)
        });
        let shown: Vec<&Value> = shown.filter(|_| !silent).collect();
        if types.iter().any(|t| t == kind) {
            answer[kind] = json!(shown);
        }
    }
    if full {
        answer["user"] = json!({"id": ME, "full_name": "Guila", "email": "me@example.com"});
    }
    let rev = if silent {
        since
    } else {
        state["rev"].as_u64().unwrap()
    };
    answer["sync_token"] = json!(format!("rev{rev}"));
    answer["sync_status"] = results;
    answer["temp_id_mapping"] = made;
    answer
}

fn run(state: &mut Value, command: &Value, made: &mut Value) -> Result<(), String> {
    let kind = command["type"].as_str().unwrap();
    if state["refuse"] == kind {
        return Err("Invalid argument value".into());
    }
    let mut args = command["args"].clone();
    for value in args.as_object_mut().unwrap().values_mut() {
        if let Some(id) = value.as_str().and_then(|v| made.get(v)) {
            *value = id.clone();
        }
    }
    let id = args["id"].as_str().unwrap_or_default().to_owned();
    let new = match kind {
        "item_add" => {
            let project = args["project_id"].as_str().unwrap();
            let id = add_item(state, project, args["content"].as_str().unwrap());
            let description = json!({"description": args["description"]});
            set(state, "items", &id, &description)?;
            id
        }
        "section_add" => {
            assert!(args["name"].is_string() && args["project_id"].is_string());
            add(state, "sections", "S", args)
        }
        "note_add" => {
            args["posted_uid"] = json!(ME);
            args["posted_at"] = json!(NOW);
            add(state, "notes", "N", args)
        }
        "item_update" => return set(state, "items", &id, &args),
        "item_complete" => {
            let done = json!({"checked": true, "completed_at": NOW});
            return set(state, "items", &id, &done);
        }
        "item_uncomplete" => {
            let open = json!({"checked": false, "completed_at": null});
            return set(state, "items", &id, &open);
        }
        "item_move" => {
            let to = match args["section_id"].as_str() {
                None => json!({"project_id": args["project_id"], "section_id": null}),
                Some(section) => {
                    let mut sections = state["sections"].as_array().unwrap().iter();
                    let found = sections.find(|s| s["id"] == section);
                    let project = &found.ok_or("Section not found")?["project_id"];
                    json!({"project_id": project, "section_id": section})
                }
            };
            return set(state, "items", &id, &to);
        }
        _ => return Err(format!("unknown command {kind}")),
    };
    made[command["temp_id"].as_str().unwrap()] = json!(new);
    Ok(())
}

fn add_item(state: &mut Value, project: &str, content: &str) -> String {
    let item = json!({
        "project_id": project, "content": content, "description": "", "section_id": null,
        "parent_id": null, "checked": false, "completed_at": null, "added_at": NOW,
        "responsible_uid": null, "labels": [], "due": null,
    });
    add(state, "items", "T", item)
}

/// Adds `object` to the list `kind` with a new ID, which starts with `letter`.
fn add(state: &mut Value, kind: &str, letter: &str, mut object: Value) -> String {
    let next = state["next"].as_u64().unwrap();
    state["next"] = json!(next + 1);
    let id = format!("{letter}{next:04}");
    object["id"] = json!(id);
    object["is_deleted"] = json!(false);
    state[kind].as_array_mut().unwrap().push(object);
    set(state, kind, &id, &json!({})).unwrap();
    id
}

/// Changes `fields` of an object, and dates the change.
fn set(state: &mut Value, kind: &str, id: &str, fields: &Value) -> Result<(), String> {
    let rev = state["rev"].as_u64().unwrap() + 1;
    let mut objects = state[kind].as_array_mut().unwrap().iter_mut();
    let object = objects.find(|o| o["id"] == id).ok_or("Task not found")?;
    for (name, value) in fields.as_object().unwrap() {
        object[name] = value.clone();
    }
    object["rev"] = json!(rev);
    state["rev"] = json!(rev);
    Ok(())
}
