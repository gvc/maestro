//! Ports of the Go tests of `internal/usage`, one file per Go test file.

mod price;
mod usage;

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::{Reader, Report, Usage};

const OPUS: &str = "claude-opus-5-5";
const REPO: &str = "/r/maestro";
const OTHER: &str = "/r/other";

/// The token use that a test transcript line reports.
#[derive(Clone, Copy, Default)]
struct Tokens {
    input: i64,
    output: i64,
    write_5m: i64,
    write_1h: i64,
    read: i64,
    searches: i64,
}

/// Returns an assistant transcript line for one content block of an API call's reply, the way
/// Claude Code writes it.
fn assistant(session: &str, cwd: &str, msg: &str, req: &str, model: &str, tk: Tokens) -> String {
    let usage = json!({
        "input_tokens": tk.input,
        "output_tokens": tk.output,
        "cache_creation_input_tokens": tk.write_5m + tk.write_1h,
        "cache_read_input_tokens": tk.read,
        "cache_creation": {
            "ephemeral_5m_input_tokens": tk.write_5m,
            "ephemeral_1h_input_tokens": tk.write_1h,
        },
        "server_tool_use": {"web_search_requests": tk.searches},
        "service_tier": "standard",
        "speed": "standard",
    });
    json_line(&json!({
        "type": "assistant",
        "sessionId": session,
        "requestId": req,
        "cwd": cwd,
        "message": {
            "id": msg, "model": model, "role": "assistant",
            "content": [{"type": "text", "text": "usage of the tool"}],
            "usage": usage,
        },
    }))
}

/// Returns a user transcript line.
fn user(session: &str, cwd: &str, text: &str) -> String {
    json_line(&json!({
        "type": "user", "sessionId": session, "cwd": cwd,
        "message": {"role": "user", "content": text},
    }))
}

fn json_line(v: &Value) -> String {
    format!("{v}\n")
}

/// Writes a transcript at `rel` inside the projects folder of the config folder `cfg`.
fn write(cfg: &TempDir, rel: &str, lines: &[String]) -> PathBuf {
    let path = cfg.path().join("projects").join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, lines.concat()).unwrap();
    path
}

fn read(r: &Reader, cfg: &str, dirs: &[&str]) -> Report {
    let dirs: Vec<String> = dirs.iter().map(|&d| d.to_owned()).collect();
    let (report, err) = r.read(cfg, &dirs);
    assert!(err.is_none(), "{err:?}");
    report
}

fn path_of(dir: &TempDir) -> &str {
    dir.path().to_str().unwrap()
}

/// The part of a [`Usage`] that tests compare exactly: sessions, input, output, cache write,
/// cache read and web searches.
fn counts(u: &Usage) -> (usize, i64, i64, i64, i64, i64) {
    (
        u.sessions,
        u.input,
        u.output,
        u.cache_write,
        u.cache_read,
        u.web_searches,
    )
}
