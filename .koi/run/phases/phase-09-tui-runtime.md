# Phase 9 — TUI runtime and theme

## Outcome

## Outcome

Done 2026-12-14. `maestro` opens the Rust TUI: Midori theme, `update`/`Cmd` runtime, keys, piped
input, background query on the reader thread, editor suspend (`Cmd::Exec`), Rex status. 195 + 2 + 3
tests pass; bar green. Checked by hand in tmux with a temporary home: select, view switch, colors,
quit. Frame alignment to 1/60 s boundaries moves to P16, which adds the first frame timer.

## Goal & scope

`maestro` with no arguments opens a Rust TUI: theme, runtime loop, keys, and the list screen's
selection and view tabs. Full list screens and their golden files belong to P10.

## Design

- `tui::Model::update(Msg) -> Vec<Cmd>`; `tui::run` performs the commands. Std threads and one mpsc
  channel; timers are deadlines of the loop.
- The screen is a list of styled `ratatui` lines, as the Go view is a list of styled strings.
- `tui::Input` tells a terminal from a pipe. A pipe is read byte by byte into keys and draws 80×24.
- Background query: see `researches/02-terminal-queries.md`.

## Tasks

- [x] theme, text helpers, keys
- [x] model, view, run
- [x] cli wiring: Rex status, launcher, user name
- [x] tests: theme (2), `TestNoArgs*` (4), key names

## Acceptance

Verification bar green. Six ledger lines leave the pending list.
