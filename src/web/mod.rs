//! `maestro web`: a web page that shows and drives the tasks and the projects, beside the TUI.
//!
//! ```text
//!  browser ──HTTP──> routes ──> Board ──┬──> Store     tasks, projects, records
//!     ^                           │     └──> Launcher  Rex, git, gh
//!     └────── /api/events ────────┘
//! ```
//!
//! The [`Board`] reads the store every second, and the server sends the browser the whole page as
//! JSON when it changes. The app in `web/` draws it and posts what the user does.

mod assets;
mod board;
mod guard;
mod page;
mod routes;
#[cfg(test)]
mod tests;

use std::io::{self, Write};
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::thread;

use tokio::net::TcpListener;

use crate::error::{Error, Result, reason};
use crate::launch::Launcher;
use board::Board;

/// The port without `--port`.
pub const DEFAULT_PORT: u16 = 4127;

/// What the server needs.
pub struct Options {
    /// The port on 127.0.0.1.
    pub port: u16,
    pub launcher: Launcher,
    /// The command that brings the Rex app to the front, which the browser covers. Empty runs none.
    pub show_rex: Vec<String>,
}

/// Serves the web page on 127.0.0.1 until the process ends. It prints the address on `stdout` once
/// the server takes connections.
pub fn serve(options: Options, stdout: &mut dyn Write) -> Result<()> {
    let failed = |e: &io::Error| Error::other(format!("web server: {}", reason(e)));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_io()
        .enable_time()
        .build()
        .map_err(|e| failed(&e))?;
    runtime.block_on(async {
        // Only programs on this computer reach this address.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, options.port))
            .await
            .map_err(|e| match e.kind() {
                io::ErrorKind::AddrInUse => Error::other(format!(
                    "port {} is in use: another maestro web may run, and --port takes another port",
                    options.port
                )),
                _ => failed(&e),
            })?;
        let port = listener.local_addr().map_err(|e| failed(&e))?.port();

        let board = Board::new(options.launcher, options.show_rex);
        let watched = Arc::clone(&board);
        thread::spawn(move || watched.run());
        writeln!(stdout, "maestro web: http://127.0.0.1:{port}")
            .and_then(|()| stdout.flush())
            .map_err(|e| failed(&e))?;
        axum::serve(listener, routes::router(board, port))
            .await
            .map_err(|e| failed(&e))
    })
}
