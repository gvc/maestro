//! maestro is a terminal command center for coding agents.
//!
//! This crate is the Rust port of the Go binary at commit `c0de052`. Its modules mirror the Go
//! packages that commit has under `internal/`; the `// go:` markers on the tests name Go tests there.

pub mod agents;
pub mod claude;
pub mod cli;
pub mod codex;
pub mod error;
pub mod exec;
mod filepath;
pub mod gh;
mod gojson;
mod gotime;
pub mod launch;
pub mod opencode;
pub mod plugin;
pub mod review;
pub mod rex;
mod rules;
pub mod scena;
pub mod store;
mod template;
#[cfg(test)]
mod testkit;
pub mod todoist;
pub mod tui;
pub mod usage;
mod watch;
pub mod web;
