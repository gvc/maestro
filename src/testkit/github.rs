//! A fake gh that answers `gh api graphql` from issues that it remembers.
//!
//! The fake is a script, as those of the other programs. A shell cannot hold the state, so the
//! script runs this test binary again, for [`serve`] alone, which answers the one call.

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::script_dir;
use crate::gh;

/// Names, for [`serve`], the directory of the call to answer.
const CALL_ENV: &str = "FAKE_GITHUB_CALL";

/// The file in a git repository that names its GitHub repository, in place of a remote.
const REPO_FILE: &str = ".fake-github";

const SCRIPT: &str = r#"#!/bin/sh
set -eu
dir=$(cd "$(dirname "$0")" && pwd -P)
call=$(mktemp -d "$dir/call.XXXXXX")
printf '%s\0' "$@" >"$call/args"
FAKE_GITHUB_CALL="$call" "@TEST_BINARY@" --exact testkit::github::serve >"$call/log" 2>&1 || {
	cat "$call/log" >&2
	exit 70
}
cat "$call/out"
cat "$call/err" >&2
exit "$(cat "$call/code")"
"#;

/// The user of the fake gh.
const ME: &str = "gvc";

/// The time of the fake GitHub: 2026-12-08 18:30 at -03:00. The n-th change after the start has
/// its `updatedAt` n seconds later.
const NOW: &str = "2026-12-08T21:30:00Z";

/// A fake gh with a GitHub of its own.
pub struct Github {
    tmp: TempDir,
    path: String,
}

impl Github {
    /// Makes a GitHub with the repositories `repos`, each as `OWNER/REPO`.
    pub fn new(repos: &[&str]) -> Github {
        let binary = env::current_exe().unwrap();
        let script = SCRIPT.replace("@TEST_BINARY@", binary.to_str().unwrap());
        let (tmp, path) = script_dir("gh", &script);
        let repos: BTreeMap<&str, Value> = repos
            .iter()
            .map(|r| {
                (
                    *r,
                    json!({"id": format!("R_{r}"), "labels": ["bug"], "next": 1, "issues": []}),
                )
            })
            .collect();
        let hub = Github { tmp, path };
        hub.write(&json!({"changes": 0, "calls": [], "fail": null, "repos": repos}));
        hub
    }

    pub fn client(&self) -> gh::Client {
        gh::Client {
            path: self.path.clone(),
            ..gh::Client::default()
        }
    }

    /// Makes `dir` a git repository of `repo`, as its remote would.
    pub fn link(dir: &Path, repo: &str) {
        fs::write(dir.join(REPO_FILE), repo).unwrap();
    }

    /// Makes every call fail with `message`, or none any more.
    pub fn fail(&self, message: Option<&str>) {
        self.change(|s| s["fail"] = json!(message));
    }

    /// Returns the names of the queries and mutations so far, in order.
    pub fn calls(&self) -> Vec<String> {
        let calls = read_state(self.tmp.path())["calls"].take();
        serde_json::from_value(calls).unwrap()
    }

    /// Returns issue `number` of `repo` as GitHub has it.
    pub fn issue(&self, repo: &str, number: i64) -> Value {
        let mut state = read_state(self.tmp.path());
        find(&mut state["repos"][repo], number).unwrap().clone()
    }

    /// Returns the names of the labels of issue `number`.
    pub fn labels(&self, repo: &str, number: i64) -> Vec<String> {
        let issue = self.issue(repo, number);
        let labels = issue["labels"]["nodes"].as_array().unwrap();
        labels
            .iter()
            .map(|l| l["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Another person, `login`, opens an issue. It is assigned to the user when `mine`.
    pub fn open(&self, repo: &str, login: &str, title: &str, body: &str, mine: bool) -> i64 {
        let mut number = 0;
        self.change(|s| {
            let assignees: &[&str] = if mine { &[ME] } else { &[] };
            number = add_issue(s, repo, login, title, body, assignees, &[]);
        });
        number
    }

    /// Uses the next number of `repo` for a pull request.
    pub fn open_pr(&self, repo: &str) {
        self.change(|s| {
            let next = &mut s["repos"][repo]["next"];
            *next = json!(next.as_i64().unwrap() + 1);
        });
    }

    /// Changes the fields of issue `number` on the website.
    pub fn set(&self, repo: &str, number: i64, fields: Value) {
        self.change(|s| {
            touch(s, repo, number, |issue| {
                for (name, value) in fields.as_object().unwrap() {
                    issue[name] = value.clone();
                }
            });
        });
    }

    /// Adds a comment of `login`, who is `association` to the repository.
    pub fn comment(&self, repo: &str, number: i64, login: &str, association: &str, text: &str) {
        self.change(|s| {
            touch(s, repo, number, |issue| {
                let comments = issue["comments"]["nodes"].as_array_mut().unwrap();
                comments.push(comment(login, association, text));
            });
        });
    }

    fn change(&self, change: impl FnOnce(&mut Value)) {
        let _lock = lock(self.tmp.path());
        let mut state = read_state(self.tmp.path());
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

/// Answers the call of the fake gh that [`CALL_ENV`] names. In a normal run of the tests it does
/// nothing.
#[test]
fn serve() {
    let Some(call) = env::var_os(CALL_ENV).map(PathBuf::from) else {
        return;
    };
    let dir = call.parent().unwrap();
    let args = fs::read_to_string(call.join("args")).unwrap();
    let args: Vec<&str> = args
        .strip_suffix('\0')
        .unwrap_or(&args)
        .split('\0')
        .collect();

    let _lock = lock(dir);
    let mut state = read_state(dir);
    let (answer, err) = match answer(&mut state, &args) {
        Ok(data) => (json!({ "data": data }), String::new()),
        Err(message) => (
            json!({"data": null, "errors": [{"message": message}]}),
            format!("gh: {message}\n"),
        ),
    };
    write_state(dir, &state);
    fs::write(call.join("out"), answer.to_string()).unwrap();
    fs::write(call.join("code"), if err.is_empty() { "0" } else { "1" }).unwrap();
    fs::write(call.join("err"), err).unwrap();
}

fn answer(state: &mut Value, args: &[&str]) -> Result<Value, String> {
    let ["api", "graphql", fields @ ..] = args else {
        return Err(format!("unexpected call {args:?}"));
    };
    let mut vars = variables(fields)?;
    let query = vars.remove("query").ok_or("no query")?;
    let query = query.as_str().unwrap();
    check_query(query, &vars)?;
    let name = query
        .split([' ', '('])
        .nth(1)
        .ok_or("no operation name")?
        .to_owned();
    state["calls"].as_array_mut().unwrap().push(json!(name));
    if let Some(message) = state["fail"].as_str() {
        return Err(message.to_owned());
    }

    let text = |name: &str| vars.get(name).and_then(Value::as_str).unwrap_or_default();
    let texts = |name: &str| -> Vec<String> {
        let list = vars.get(name).and_then(Value::as_array);
        let list = list.into_iter().flatten();
        list.map(|v| v.as_str().unwrap().to_owned()).collect()
    };
    let viewer = json!({"id": user_id(ME), "login": ME});
    let repo = format!("{}/{}", text("owner"), text("name"));
    let data = match name.as_str() {
        "Repo" | "Issue" | "Issues" => {
            let found = &mut state["repos"][&repo];
            if found.is_null() {
                return Err(format!(
                    "Could not resolve to a Repository with the name '{repo}'."
                ));
            }
            let label = |name: &str| {
                let labels = found["labels"].as_array().unwrap();
                let known = labels.iter().any(|l| l == name);
                known.then(|| json!({"id": label_id(&repo, name)}))
            };
            let mut out = json!({
                "id": found["id"],
                "nameWithOwner": repo,
                "backlog": label("backlog"),
                "progress": label("in-progress"),
            });
            if name == "Issue" {
                let number = vars["number"].as_i64().unwrap();
                let issue = find(found, number).ok_or_else(|| no_issue(number))?;
                out["issue"] = shown(issue, query);
            }
            if name == "Issues" {
                let issues = |state: &str| -> Vec<Value> {
                    let all = found["issues"].as_array().unwrap().iter();
                    all.filter(|i| i["state"] == state && assigned(i, text("me")))
                        .map(|i| shown(i, query))
                        .collect()
                };
                // Two open issues a page, so that the tests read several.
                let open = issues("OPEN");
                let after: usize = text("after").parse().unwrap_or(0);
                let end = (after + 2).min(open.len());
                out["open"] = json!({
                    "pageInfo": {"hasNextPage": end < open.len(), "endCursor": end.to_string()},
                    "nodes": open[after..end],
                });
                let mut closed = issues("CLOSED");
                closed.sort_by_key(|i| std::cmp::Reverse(i["updatedAt"].to_string()));
                closed.truncate(gh::issue::CLOSED_PAGE);
                out["closed"] = json!({ "nodes": closed });
            }
            json!({"viewer": viewer, "repository": out})
        }
        "CreateIssue" => {
            let repo = repo_of_id(state, text("repo"))?;
            let me = texts("me").contains(&user_id(ME));
            let assignees: &[&str] = if me { &[ME] } else { &[] };
            let labels = texts("labels");
            let number = add_issue(
                state,
                &repo,
                ME,
                text("title"),
                text("body"),
                assignees,
                &labels,
            );
            let issue = find(&mut state["repos"][&repo], number).unwrap();
            json!({"createIssue": {"issue": shown(issue, query)}})
        }
        "UpdateIssue" => {
            let (repo, number) = issue_of_id(text("id"))?;
            let issue = touch(state, &repo, number, |issue| {
                for field in ["title", "body"] {
                    if let Some(value) = vars.get(field) {
                        issue[field] = value.clone();
                    }
                }
                if vars.contains_key("labels") {
                    issue["labels"] = labels(&texts("labels"));
                }
                if let Some(to) = vars.get("state") {
                    issue["closedAt"] = json!((to == "CLOSED").then_some(NOW));
                    issue["state"] = to.clone();
                }
            });
            json!({"updateIssue": {"issue": shown(&issue, query)}})
        }
        "CommentIssue" => {
            let (repo, number) = issue_of_id(text("id"))?;
            let issue = touch(state, &repo, number, |issue| {
                let comments = issue["comments"]["nodes"].as_array_mut().unwrap();
                comments.push(comment(ME, "OWNER", text("body")));
            });
            json!({"addComment": {"subject": shown(&issue, query)}})
        }
        "DropIssue" => {
            let (repo, number) = issue_of_id(text("id"))?;
            touch(state, &repo, number, |issue| {
                if query.contains("closeIssue(") {
                    issue["state"] = json!("CLOSED");
                    issue["stateReason"] = json!("NOT_PLANNED");
                    issue["closedAt"] = json!(NOW);
                }
                let gone = texts("me");
                let assignees = issue["assignees"]["nodes"].as_array_mut().unwrap();
                assignees.retain(|u| !gone.iter().any(|id| u["id"] == **id));
            });
            json!({})
        }
        "TransferIssue" => {
            let (from, number) = issue_of_id(text("id"))?;
            let to = repo_of_id(state, text("repo"))?;
            let old = find(&mut state["repos"][&from], number).unwrap().clone();
            let issues = state["repos"][&from]["issues"].as_array_mut().unwrap();
            issues.retain(|i| i["number"] != number);
            let number = add_issue(state, &to, ME, "", "", &[], &[]);
            let issue = touch(state, &to, number, |issue| {
                for field in [
                    "title",
                    "body",
                    "state",
                    "comments",
                    "assignees",
                    "viewerDidAuthor",
                ] {
                    issue[field] = old[field].clone();
                }
                let names = old["labels"]["nodes"].as_array().unwrap().iter();
                let ids: Vec<String> = names
                    .map(|l| label_id(&to, l["name"].as_str().unwrap()))
                    .collect();
                issue["labels"] = labels(&ids);
            });
            json!({"transferIssue": {"issue": shown(&issue, query)}})
        }
        "CreateLabel" => {
            let repo = repo_of_id(state, text("repo"))?;
            let known = state["repos"][&repo]["labels"].as_array_mut().unwrap();
            if known.iter().any(|l| l == text("label")) {
                return Err("Name has already been taken".into());
            }
            known.push(json!(text("label")));
            let id = label_id(&repo, text("label"));
            json!({"createLabel": {"label": {"id": id, "name": text("label")}}})
        }
        _ => return Err(format!("unexpected operation {name}")),
    };
    Ok(data)
}

/// Reads the `-f` and `-F` fields as gh does.
fn variables(fields: &[&str]) -> Result<BTreeMap<String, Value>, String> {
    let mut vars = BTreeMap::new();
    for pair in fields.chunks(2) {
        let [flag @ ("-f" | "-F"), field] = pair else {
            return Err(format!("unexpected arguments {pair:?}"));
        };
        let Some((name, text)) = field.split_once('=') else {
            let name = field.strip_suffix("[]").ok_or("a field has no value")?;
            vars.insert(name.to_owned(), json!([]));
            continue;
        };
        let value = match (*flag, text) {
            ("-F", "{owner}" | "{repo}") => {
                let repo = fs::read_to_string(REPO_FILE).map_err(|_| "no git remotes found")?;
                let (owner, name) = repo.split_once('/').unwrap();
                json!(if text == "{owner}" { owner } else { name })
            }
            ("-F", text) => text.parse::<i64>().map_or(json!(text), |n| json!(n)),
            _ => json!(text),
        };
        match name.strip_suffix("[]") {
            Some(name) => {
                let list = vars.entry(name.to_owned()).or_insert(json!([]));
                list.as_array_mut().unwrap().push(value);
            }
            None => {
                vars.insert(name.to_owned(), value);
            }
        }
    }
    Ok(vars)
}

/// Checks what GitHub checks first: the braces, and that the variables are those of the operation.
fn check_query(query: &str, vars: &BTreeMap<String, Value>) -> Result<(), String> {
    for (open, close) in [('{', '}'), ('(', ')'), ('[', ']')] {
        if query.matches(open).count() != query.matches(close).count() {
            return Err(format!("Parse error: {open} without {close} in {query}"));
        }
    }
    let declared = query.split_once('(').unwrap().1.split_once("){").unwrap().0;
    let mut known = Vec::new();
    for var in declared.split(',') {
        let (name, kind) = var.split_once(':').unwrap();
        let name = name.strip_prefix('$').unwrap();
        if kind.ends_with('!') && !vars.contains_key(name) {
            return Err(format!("Variable ${name} was provided invalid value"));
        }
        known.push(name);
    }
    match vars.keys().find(|name| !known.contains(&name.as_str())) {
        Some(name) => Err(format!("Variable ${name} is not declared")),
        None => Ok(()),
    }
}

fn no_issue(number: i64) -> String {
    format!("Could not resolve to an Issue with the number of {number}.")
}

fn user_id(login: &str) -> String {
    format!("U_{login}")
}

fn label_id(repo: &str, name: &str) -> String {
    format!("L_{repo}#{name}")
}

fn labels(ids: &[String]) -> Value {
    let label = |id: &String| json!({"id": id, "name": id.split_once('#').unwrap().1});
    json!({"nodes": ids.iter().map(label).collect::<Vec<_>>()})
}

fn comment(login: &str, association: &str, text: &str) -> Value {
    json!({
        "author": {"login": login},
        "authorAssociation": association,
        "viewerDidAuthor": login == ME,
        "createdAt": NOW,
        "body": text,
    })
}

fn assigned(issue: &Value, login: &str) -> bool {
    let assignees = issue["assignees"]["nodes"].as_array().unwrap();
    assignees.iter().any(|u| u["login"] == login)
}

/// Returns `issue` with the fields that `query` asks for.
fn shown(issue: &Value, query: &str) -> Value {
    let mut issue = issue.clone();
    if !query.contains("assignees(") {
        issue.as_object_mut().unwrap().remove("assignees");
    }
    issue
}

fn find(repo: &mut Value, number: i64) -> Option<&mut Value> {
    let issues = repo["issues"].as_array_mut()?;
    issues.iter_mut().find(|i| i["number"] == number)
}

fn repo_of_id(state: &Value, id: &str) -> Result<String, String> {
    let name = id.strip_prefix("R_").unwrap_or(id);
    if state["repos"][name].is_null() {
        return Err(format!(
            "Could not resolve to a node with the global id of '{id}'."
        ));
    }
    Ok(name.to_owned())
}

/// The ID of an issue is `I_<repository>#<number>`.
fn issue_of_id(id: &str) -> Result<(String, i64), String> {
    let parts = id.strip_prefix("I_").and_then(|id| id.split_once('#'));
    let (repo, number) = parts.ok_or("no issue ID")?;
    Ok((repo.to_owned(), number.parse().unwrap()))
}

fn add_issue(
    state: &mut Value,
    repo: &str,
    login: &str,
    title: &str,
    body: &str,
    assignees: &[&str],
    label_ids: &[String],
) -> i64 {
    let number = state["repos"][repo]["next"].as_i64().unwrap();
    state["repos"][repo]["next"] = json!(number + 1);
    let users: Vec<Value> = assignees
        .iter()
        .map(|login| json!({"id": user_id(login), "login": login}))
        .collect();
    let issue = json!({
        "id": format!("I_{repo}#{number}"),
        "number": number,
        "url": format!("https://github.com/{repo}/issues/{number}"),
        "title": title,
        "body": body,
        "state": "OPEN",
        "createdAt": NOW,
        "closedAt": null,
        "viewerDidAuthor": login == ME,
        "labels": labels(label_ids),
        "comments": {"nodes": []},
        "assignees": {"nodes": users},
    });
    let issues = state["repos"][repo]["issues"].as_array_mut().unwrap();
    issues.push(issue);
    touch(state, repo, number, |_| {});
    number
}

/// Changes issue `number` of `repo`, dates the change, and returns the issue.
fn touch(state: &mut Value, repo: &str, number: i64, change: impl FnOnce(&mut Value)) -> Value {
    let changes = state["changes"].as_u64().unwrap() + 1;
    state["changes"] = json!(changes);
    let issue = find(&mut state["repos"][repo], number).expect("no such issue");
    change(issue);
    let (minute, second) = (30 + changes / 60, changes % 60);
    issue["updatedAt"] = json!(format!("2026-12-08T21:{minute:02}:{second:02}Z"));
    issue.clone()
}
