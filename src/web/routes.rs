//! The addresses of the server. Each action of the page is a POST with a JSON body, and answers when
//! the action is done. A failure is `{"error": "…"}` with a status of 400 or more.

use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, Uri, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::WatchStream;

use super::board::{Board, Failure, Outcome};
use super::{assets, guard};
use crate::launch::Skill;
use crate::store::{AgentCli, Change, ChecklistItem, Look, Project, ProjectEdit, Status, TaskEdit};

type Shared = State<Arc<Board>>;

pub(super) fn router(board: Arc<Board>, port: u16) -> Router {
    Router::new()
        .route("/api/events", get(events))
        .route("/api/tasks", post(create))
        .route("/api/tasks/{id}/edit", post(edit))
        .route("/api/tasks/{id}/status", post(set_status))
        .route("/api/tasks/{id}/check", post(check))
        .route("/api/tasks/{id}/comment", post(comment))
        .route("/api/tasks/{id}/move", post(move_task))
        .route("/api/tasks/{id}/start", post(start))
        .route("/api/tasks/{id}/sleep", post(sleep))
        .route("/api/tasks/{id}/pr", get(pr))
        .route("/api/tasks/{id}/merge", post(merge))
        .route("/api/tasks/{id}/done", post(done))
        .route("/api/tasks/{id}/cleanup", post(clean_up))
        .route("/api/tasks/{id}/discard", post(discard))
        .route("/api/tasks/{id}/delete", post(delete))
        .route("/api/look", post(set_look))
        .route("/api/projects", post(add_project))
        .route("/api/projects/{name}/edit", post(edit_project))
        .fallback(get(asset))
        .layer(middleware::from_fn_with_state(port, guard::check))
        .with_state(board)
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            Failure::NotFound(why) => (StatusCode::NOT_FOUND, why),
            Failure::Refused(why) => (StatusCode::CONFLICT, why),
            Failure::Failed(why) => (StatusCode::INTERNAL_SERVER_ERROR, why),
        };
        (status, Json(serde_json::json!({ "error": error }))).into_response()
    }
}

/// Does `work`, which blocks, on a thread of its own, and answers with its result. The work goes on
/// when the browser leaves.
async fn run<T: Serialize + Send + 'static>(
    board: Arc<Board>,
    work: impl FnOnce(&Board) -> Outcome<T> + Send + 'static,
) -> Response {
    match spawn_blocking(move || work(&board)).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(failure)) => failure.into_response(),
        Err(_) => Failure::Failed("maestro failed: its terminal says why".into()).into_response(),
    }
}

/// Sends the page as it is now, and again each time it changes.
async fn events(State(board): Shared) -> impl IntoResponse {
    let pages = WatchStream::new(board.pages());
    let events = pages.map(|page| Ok::<_, Infallible>(Event::default().data(&*page)));
    Sse::new(events).keep_alive(KeepAlive::default())
}

async fn asset(uri: Uri) -> Response {
    let Some(asset) = assets::get(uri.path()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let cache = if asset.hashed {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let headers = [
        (header::CONTENT_TYPE, asset.content_type),
        (header::CACHE_CONTROL, cache),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'self'",
        ),
    ];
    (headers, asset.body).into_response()
}

#[derive(Deserialize)]
struct NewTask {
    project: String,
    title: String,
    #[serde(default)]
    description: String,
    /// The texts of the items.
    #[serde(default)]
    checklist: Vec<String>,
    status: String,
    /// The agent CLI of the task. None, or the project's, follows the project.
    #[serde(default)]
    agent: Option<AgentCli>,
}

async fn create(State(board): Shared, Json(new): Json<NewTask>) -> Response {
    run(board, move |board| {
        let status = Status::parse(&new.status);
        board.create(
            &new.project,
            &new.title,
            &new.description,
            &new.checklist,
            status,
            new.agent,
        )
    })
    .await
}

/// A field that the user changed, and what it was when they started.
#[derive(Deserialize)]
struct Edited<T> {
    from: T,
    to: T,
}

impl<T> Edited<T> {
    fn change<U>(self, into: impl Fn(T) -> U) -> Change<U> {
        Change {
            from: into(self.from),
            to: into(self.to),
        }
    }
}

#[derive(Deserialize)]
struct Item {
    text: String,
    done: bool,
}

#[derive(Deserialize)]
struct Edit {
    title: Option<Edited<String>>,
    description: Option<Edited<String>>,
    checklist: Option<Edited<Vec<Item>>>,
    /// The task's own agent CLI; null follows the project.
    agent: Option<Edited<Option<AgentCli>>>,
}

async fn edit(State(board): Shared, Path(id): Path<String>, Json(edit): Json<Edit>) -> Response {
    run(board, move |board| {
        let trimmed = |text: String| text.trim().to_owned();
        let items = |items: Vec<Item>| -> Vec<ChecklistItem> {
            let item = |i: Item| ChecklistItem {
                text: trimmed(i.text),
                done: i.done,
            };
            items.into_iter().map(item).collect()
        };
        let edit = TaskEdit {
            title: edit.title.map(|e| e.change(trimmed)),
            status: None,
            description: edit.description.map(|e| e.change(trimmed)),
            checklist: edit.checklist.map(|e| e.change(items)),
            agent: edit.agent.map(|e| e.change(|cli| cli)),
        };
        board.edit(&id, &edit)
    })
    .await
}

#[derive(Deserialize)]
struct NewStatus {
    status: String,
}

async fn set_status(
    State(board): Shared,
    Path(id): Path<String>,
    Json(new): Json<NewStatus>,
) -> Response {
    run(board, move |board| {
        board.set_status(&id, Status::parse(&new.status))
    })
    .await
}

#[derive(Deserialize)]
struct Tick {
    /// The place of the item, from 1.
    item: usize,
    text: String,
    done: bool,
}

async fn check(State(board): Shared, Path(id): Path<String>, Json(t): Json<Tick>) -> Response {
    run(board, move |board| {
        board.check(&id, t.item, &t.text, t.done)
    })
    .await
}

#[derive(Deserialize)]
struct NewComment {
    text: String,
}

async fn comment(
    State(board): Shared,
    Path(id): Path<String>,
    Json(new): Json<NewComment>,
) -> Response {
    run(board, move |board| board.comment(&id, &new.text)).await
}

#[derive(Deserialize)]
struct Target {
    project: String,
}

async fn move_task(
    State(board): Shared,
    Path(id): Path<String>,
    Json(to): Json<Target>,
) -> Response {
    run(board, move |board| board.move_task(&id, &to.project)).await
}

#[derive(Deserialize)]
struct Start {
    skill: Option<StartSkill>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum StartSkill {
    Grilling,
    Junji,
}

async fn start(State(board): Shared, Path(id): Path<String>, Json(how): Json<Start>) -> Response {
    run(board, move |board| {
        let skill = how.skill.map(|skill| match skill {
            StartSkill::Grilling => Skill::Grilling,
            StartSkill::Junji => Skill::Junji,
        });
        board.start(&id, skill)
    })
    .await
}

#[derive(Deserialize)]
struct Sleep {
    /// The user knows that the agent may be in the middle of a turn.
    #[serde(default)]
    sure: bool,
}

async fn sleep(State(board): Shared, Path(id): Path<String>, Json(how): Json<Sleep>) -> Response {
    run(board, move |board| board.sleep(&id, how.sure)).await
}

#[derive(Deserialize)]
struct NewLook {
    look: Look,
}

async fn set_look(State(board): Shared, Json(new): Json<NewLook>) -> Response {
    run(board, move |board| board.set_look(new.look)).await
}

/// How the browser shows the page of a PR.
#[derive(Deserialize)]
struct Shown {
    #[serde(default)]
    look: Look,
    #[serde(default)]
    mode: String,
}

/// The page of the PR, for a frame. It runs no script and loads nothing.
async fn pr(State(board): Shared, Path(id): Path<String>, Query(q): Query<Shown>) -> Response {
    let page = spawn_blocking(move || board.pr_page(&id, q.look, q.mode != "light")).await;
    match page {
        Ok(Ok(html)) => {
            let headers = [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
                (
                    header::CONTENT_SECURITY_POLICY,
                    "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'self'",
                ),
            ];
            (headers, html).into_response()
        }
        Ok(Err(failure)) => failure.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[derive(Deserialize)]
struct Merge {
    /// The last commit that the user saw.
    head: String,
}

async fn merge(State(board): Shared, Path(id): Path<String>, Json(m): Json<Merge>) -> Response {
    run(board, move |board| board.merge(&id, &m.head)).await
}

/// An empty JSON body. A form of another site cannot send JSON.
#[derive(Deserialize)]
struct Empty {}

async fn done(
    State(board): Shared,
    Path(id): Path<String>,
    Json(Empty {}): Json<Empty>,
) -> Response {
    run(board, move |board| board.done(&id)).await
}

async fn clean_up(
    State(board): Shared,
    Path(id): Path<String>,
    Json(Empty {}): Json<Empty>,
) -> Response {
    run(board, move |board| board.clean_up(&id, false)).await
}

async fn discard(
    State(board): Shared,
    Path(id): Path<String>,
    Json(Empty {}): Json<Empty>,
) -> Response {
    run(board, move |board| board.discard(&id)).await
}

async fn delete(
    State(board): Shared,
    Path(id): Path<String>,
    Json(Empty {}): Json<Empty>,
) -> Response {
    run(board, move |board| board.delete(&id)).await
}

/// The entry of a new project, as the user typed it. An edit adds its other settings.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewProject {
    name: String,
    repo: String,
    #[serde(default)]
    prefix: String,
    #[serde(default)]
    agent: AgentCli,
    #[serde(default)]
    claude_config_dir: String,
    #[serde(default)]
    permission_mode: String,
}

async fn add_project(State(board): Shared, Json(new): Json<NewProject>) -> Response {
    run(board, move |board| {
        board.add_project(Project {
            name: new.name.trim().into(),
            repo: new.repo.trim().into(),
            prefix: new.prefix.trim().to_uppercase(),
            agent: new.agent,
            claude_config_dir: new.claude_config_dir.trim().into(),
            permission_mode: new.permission_mode.trim().into(),
            ..Project::default()
        })
    })
    .await
}

/// The settings that the user changed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    repo: Option<String>,
    prefix: Option<String>,
    agent: Option<AgentCli>,
    claude_config_dir: Option<String>,
    permission_mode: Option<String>,
    model: Option<String>,
    keep_done_days: Option<i64>,
    archived: Option<bool>,
}

async fn edit_project(
    State(board): Shared,
    Path(name): Path<String>,
    Json(s): Json<Settings>,
) -> Response {
    run(board, move |board| {
        let text = |text: Option<String>| text.map(|t| t.trim().to_owned());
        let edit = ProjectEdit {
            repo: text(s.repo),
            prefix: text(s.prefix).map(|p| p.to_uppercase()),
            agent: s.agent,
            claude_config_dir: text(s.claude_config_dir),
            permission_mode: text(s.permission_mode),
            model: text(s.model),
            keep_done_days: s.keep_done_days,
            archived: s.archived,
        };
        board.edit_project(&name, edit)
    })
    .await
}
