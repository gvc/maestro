//! Reads and changes GitHub issues through `gh api graphql`.
//!
//! The subcommands of `gh issue` take several requests for one change, and print no result. One
//! GraphQL mutation makes a change whole or not at all, and answers with the issue as it is then.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::Client;
use crate::error::{Error, Result};
use crate::exec::Deadline;
use crate::gojson::{self, or_default};

/// The [`Issue::state`] of an open issue.
pub const ISSUE_OPEN: &str = "OPEN";
/// The [`Issue::state`] of a closed issue.
pub const ISSUE_CLOSED: &str = "CLOSED";

/// How many closed issues one read gets, the last changed first. A page has at most 100.
pub const CLOSED_PAGE: usize = 100;

/// An issue, as GitHub's GraphQL API writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Issue {
    pub id: String,
    pub number: i64,
    pub url: String,
    pub title: String,
    /// In Markdown. Text that was edited on the website has CRLF line ends.
    pub body: String,
    /// [`ISSUE_OPEN`] or [`ISSUE_CLOSED`].
    pub state: String,
    /// The times are RFC 3339 in UTC, so they compare as text.
    pub created_at: String,
    #[serde(deserialize_with = "or_default")]
    pub closed_at: String,
    /// The last change of the issue, its labels or its comments.
    pub updated_at: String,
    /// The user wrote the issue.
    pub viewer_did_author: bool,
    pub labels: Nodes<Label>,
    /// The last 100 comments, oldest first.
    pub comments: Nodes<Comment>,
    /// Only the answer to [`Client::create_issue`] has them.
    #[serde(skip_serializing)]
    pub assignees: Nodes<User>,
}

/// A list in an answer of the GraphQL API.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Nodes<T: Default> {
    #[serde(bound(deserialize = "T: Deserialize<'de>"))]
    pub nodes: Vec<T>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Label {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct User {
    pub id: String,
    pub login: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Comment {
    /// Empty when GitHub deleted the account.
    #[serde(deserialize_with = "or_default")]
    pub author: User,
    /// What the author is to the repository, such as `OWNER`, `MEMBER` or `NONE`.
    pub author_association: String,
    /// The user wrote the comment.
    pub viewer_did_author: bool,
    pub created_at: String,
    pub body: String,
}

/// Where issues are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// `OWNER/REPO`. Empty means the GitHub repository of the git repository in `dir`.
    pub repo: String,
    pub dir: String,
}

/// What maestro must know of a repository to change its issues.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Repo {
    pub id: String,
    /// `OWNER/REPO`.
    pub name: String,
    /// The user of gh.
    pub me: User,
    /// The IDs of the labels [`LABELS`] that the repository has, by name.
    pub labels: BTreeMap<String, String>,
}

/// The label of an open issue that nobody plans to start yet.
pub const BACKLOG: &str = "backlog";
/// The label of an open issue that somebody works on.
pub const IN_PROGRESS: &str = "in-progress";

/// The labels that maestro uses, each with its color and its description.
const LABELS: [(&str, &str, &str); 2] = [
    (BACKLOG, "C5DEF5", "Not planned yet"),
    (IN_PROGRESS, "FBCA04", "Somebody works on it"),
];

/// The issues that one read found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub repo: Repo,
    /// Every open issue of the user.
    pub open: Vec<Issue>,
    /// The [`CLOSED_PAGE`] closed issues of the user that changed last, the newest first.
    pub closed: Vec<Issue>,
}

/// The changes to an issue. `None` leaves a field as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub title: Option<String>,
    pub body: Option<String>,
    /// The IDs of all its labels.
    pub labels: Option<Vec<String>>,
    /// [`ISSUE_OPEN`] or [`ISSUE_CLOSED`].
    pub state: Option<&'static str>,
}

impl Update {
    pub fn is_empty(&self) -> bool {
        *self == Update::default()
    }
}

/// The fields of [`Repo`].
const REPO: &str = "id nameWithOwner backlog:label(name:\"backlog\"){id} \
                    progress:label(name:\"in-progress\"){id}";

/// The fields of [`Issue`].
const ISSUE: &str = "fragment I on Issue{id number url title body state createdAt closedAt \
     updatedAt viewerDidAuthor labels(first:50){nodes{id name}} comments(last:100){nodes{\
     author{login} authorAssociation viewerDidAuthor createdAt body}}}";

/// The answer of every query and mutation here, with the fields that the request asked for.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Answer {
    data: Data,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Data {
    viewer: User,
    repository: Repository,
    create_issue: Changed,
    update_issue: Changed,
    transfer_issue: Changed,
    add_comment: Commented,
    create_label: Labelled,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Repository {
    id: String,
    name_with_owner: String,
    #[serde(deserialize_with = "or_default")]
    backlog: Label,
    #[serde(deserialize_with = "or_default")]
    progress: Label,
    #[serde(deserialize_with = "or_default")]
    issue: Issue,
    open: Page,
    closed: Nodes<Issue>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Page {
    page_info: PageInfo,
    nodes: Vec<Issue>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    #[serde(deserialize_with = "or_default")]
    end_cursor: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Changed {
    issue: Issue,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Commented {
    subject: Issue,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Labelled {
    label: Label,
}

impl Data {
    fn repo(&self) -> Repo {
        let r = &self.repository;
        let labels = [(BACKLOG, &r.backlog), (IN_PROGRESS, &r.progress)];
        Repo {
            id: r.id.clone(),
            name: r.name_with_owner.clone(),
            me: self.viewer.clone(),
            labels: labels
                .into_iter()
                .filter(|(_, label)| !label.id.is_empty())
                .map(|(name, label)| (name.to_owned(), label.id.clone()))
                .collect(),
        }
    }
}

impl Client {
    /// Returns the repository at `at`, and who the user of gh is.
    pub fn issue_repo(&self, deadline: Deadline, at: &Place) -> Result<Repo> {
        let query = format!(
            "query Repo($owner:String!,$name:String!){{viewer{{id login}} \
             repository(owner:$owner,name:$name){{{REPO}}}}}"
        );
        let data = self.graphql(deadline, at, &query, &place(at))?;
        Ok(data.repo())
    }

    /// Returns the issues at `at` that are assigned to the user `me`.
    pub fn issues(&self, deadline: Deadline, at: &Place, me: &str) -> Result<Found> {
        let query = format!(
            "query Issues($owner:String!,$name:String!,$me:String!,$after:String){{\
             viewer{{id login}} repository(owner:$owner,name:$name){{{REPO} \
             open:issues(states:OPEN,first:100,after:$after,filterBy:{{assignee:$me}}){{\
             pageInfo{{hasNextPage endCursor}} nodes{{...I}}}} \
             closed:issues(states:CLOSED,first:{CLOSED_PAGE},filterBy:{{assignee:$me}},\
             orderBy:{{field:UPDATED_AT,direction:DESC}}){{nodes{{...I}}}}}}}} {ISSUE}"
        );
        let mut found = Found::default();
        let mut after = String::new();
        loop {
            let mut args = place(at);
            args.extend(text("me", me));
            if !after.is_empty() {
                args.extend(text("after", &after));
            }
            let mut data = self.graphql(deadline, at, &query, &args)?;
            let first = found.repo.id.is_empty();
            found.repo = data.repo();
            found.open.append(&mut data.repository.open.nodes);
            if first {
                found.closed = data.repository.closed.nodes;
            }
            let page = data.repository.open.page_info;
            if !page.has_next_page || page.end_cursor.is_empty() {
                return Ok(found);
            }
            after = page.end_cursor;
        }
    }

    /// Returns issue `number` as it is now, and its repository.
    pub fn issue(&self, deadline: Deadline, at: &Place, number: i64) -> Result<(Issue, Repo)> {
        let query = format!(
            "query Issue($owner:String!,$name:String!,$number:Int!){{viewer{{id login}} \
             repository(owner:$owner,name:$name){{{REPO} issue(number:$number){{...I}}}}}} {ISSUE}"
        );
        let mut args = place(at);
        args.extend(["-F".into(), format!("number={number}")]);
        let data = self.graphql(deadline, at, &query, &args)?;
        let repo = data.repo();
        Ok((known(data.repository.issue)?, repo))
    }

    /// Makes an issue in `repo` with the label IDs `labels`, assigned to the user.
    pub fn create_issue(
        &self,
        deadline: Deadline,
        repo: &Repo,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<Issue> {
        let query = format!(
            "mutation CreateIssue($repo:ID!,$title:String!,$body:String!,$me:[ID!],$labels:[ID!]){{\
             createIssue(input:{{repositoryId:$repo,title:$title,body:$body,assigneeIds:$me,\
             labelIds:$labels}}){{issue{{...I assignees(first:20){{nodes{{id login}}}}}}}}}} {ISSUE}"
        );
        let mut args = text("repo", &repo.id);
        args.extend(text("title", title));
        args.extend(text("body", body));
        args.extend(text("me[]", &repo.me.id));
        args.extend(list("labels", labels));
        let data = self.graphql(deadline, &Place::default(), &query, &args)?;
        known(data.create_issue.issue)
    }

    /// Makes the changes `update` to the issue with the ID `id`, and returns it with them.
    pub fn update_issue(&self, deadline: Deadline, id: &str, update: &Update) -> Result<Issue> {
        // GitHub reads a null as "remove it", so the request names only the fields that change.
        let mut vars = String::from("$id:ID!");
        let mut input = String::from("id:$id");
        let mut args = text("id", id);
        let mut set = |name: &str, kind: &str, field: &str, value: Vec<String>| {
            vars.push_str(&format!(",${name}:{kind}"));
            input.push_str(&format!(",{field}:${name}"));
            args.extend(value);
        };
        if let Some(title) = &update.title {
            set("title", "String!", "title", text("title", title));
        }
        if let Some(body) = &update.body {
            set("body", "String!", "body", text("body", body));
        }
        if let Some(labels) = &update.labels {
            set("labels", "[ID!]!", "labelIds", list("labels", labels));
        }
        if let Some(state) = update.state {
            set("state", "IssueState!", "state", text("state", state));
        }
        let query = format!(
            "mutation UpdateIssue({vars}){{updateIssue(input:{{{input}}}){{issue{{...I}}}}}} {ISSUE}"
        );
        let data = self.graphql(deadline, &Place::default(), &query, &args)?;
        known(data.update_issue.issue)
    }

    /// Adds a comment to the issue with the ID `id`, and returns the issue with it.
    pub fn comment_issue(&self, deadline: Deadline, id: &str, body: &str) -> Result<Issue> {
        let query = format!(
            "mutation CommentIssue($id:ID!,$body:String!){{\
             addComment(input:{{subjectId:$id,body:$body}}){{subject{{...I}}}}}} {ISSUE}"
        );
        let mut args = text("id", id);
        args.extend(text("body", body));
        let data = self.graphql(deadline, &Place::default(), &query, &args)?;
        known(data.add_comment.subject)
    }

    /// Unassigns the user from the issue with the ID `id`. With `close`, it first closes the issue
    /// as not planned.
    pub fn drop_issue(&self, deadline: Deadline, id: &str, me: &str, close: bool) -> Result<()> {
        let closing = if close {
            "closeIssue(input:{issueId:$id,stateReason:NOT_PLANNED}){clientMutationId} "
        } else {
            ""
        };
        let query = format!(
            "mutation DropIssue($id:ID!,$me:[ID!]!){{{closing}\
             removeAssigneesFromAssignable(input:{{assignableId:$id,assigneeIds:$me}})\
             {{clientMutationId}}}}"
        );
        let mut args = text("id", id);
        args.extend(text("me[]", me));
        self.graphql(deadline, &Place::default(), &query, &args)?;
        Ok(())
    }

    /// Moves the issue with the ID `id` to `repo`, and returns it as it is there.
    pub fn transfer_issue(&self, deadline: Deadline, id: &str, repo: &Repo) -> Result<Issue> {
        let query = format!(
            "mutation TransferIssue($id:ID!,$repo:ID!){{\
             transferIssue(input:{{issueId:$id,repositoryId:$repo,createLabelsIfMissing:true}})\
             {{issue{{...I}}}}}} {ISSUE}"
        );
        let mut args = text("id", id);
        args.extend(text("repo", &repo.id));
        let data = self.graphql(deadline, &Place::default(), &query, &args)?;
        known(data.transfer_issue.issue)
    }

    /// Makes the label `name`, one of [`LABELS`], in `repo`, and returns its ID.
    pub fn create_label(&self, deadline: Deadline, repo: &Repo, name: &str) -> Result<String> {
        let label = LABELS.iter().find(|(label, ..)| *label == name);
        let Some((name, color, about)) = label else {
            return Err(Error::other(format!("maestro has no label {name}")));
        };
        let query = "mutation CreateLabel($repo:ID!,$label:String!,$color:String!,$about:String!){\
             createLabel(input:{repositoryId:$repo,name:$label,color:$color,description:$about})\
             {label{id name}}}";
        let mut args = text("repo", &repo.id);
        args.extend(text("label", name));
        args.extend(text("color", color));
        args.extend(text("about", about));
        let data = self.graphql(deadline, &Place::default(), query, &args)?;
        Ok(data.create_label.label.id)
    }

    /// Sends `query` with the variables in `args`. gh runs in the directory of `at`, where it finds
    /// the values of `{owner}` and `{repo}`.
    fn graphql(
        &self,
        deadline: Deadline,
        at: &Place,
        query: &str,
        args: &[String],
    ) -> Result<Data> {
        let dir = if at.repo.is_empty() { &at.dir } else { "" };
        let query = format!("query={query}");
        let mut all = vec!["api", "graphql", "-f", query.as_str()];
        all.extend(args.iter().map(String::as_str));
        let answer: Answer = decode(&self.run(deadline, dir, &all)?)?;
        Ok(answer.data)
    }
}

fn decode<T: DeserializeOwned + Default>(out: &[u8]) -> Result<T> {
    gojson::decode(out).map_err(|e| e.wrap("gh api graphql: parse output"))
}

/// Returns `issue`, or an error when an answer has none.
fn known(issue: Issue) -> Result<Issue> {
    if issue.id.is_empty() || issue.number <= 0 {
        return Err(Error::other("gh api graphql: no issue in output"));
    }
    Ok(issue)
}

/// Returns the arguments for the variables `owner` and `name` of a query.
fn place(at: &Place) -> Vec<String> {
    match at.repo.split_once('/') {
        Some((owner, name)) => [text("owner", owner), text("name", name)].concat(),
        // Only -F fills in the braces.
        None => ["-F", "owner={owner}", "-F", "name={repo}"]
            .map(String::from)
            .to_vec(),
    }
}

/// Returns the arguments for a variable that is a text. -F would read a text such as `@file` or
/// `true` as something else.
fn text(name: &str, value: &str) -> Vec<String> {
    vec!["-f".into(), format!("{name}={value}")]
}

/// Returns the arguments for a variable that is a list of texts.
fn list(name: &str, values: &[String]) -> Vec<String> {
    if values.is_empty() {
        return vec!["-f".into(), format!("{name}[]")];
    }
    let name = format!("{name}[]");
    values.iter().flat_map(|v| text(&name, v)).collect()
}
