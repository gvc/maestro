# Phase 17 — Terminal parity sweep

## Outcome

## Outcome

Done 2026-12-15. `sh tests/tmux-parity.sh` runs 63 steps at each of 80×24 and 120×40 and finds no
difference in text, styles or cursor. Go had no new commit since c0de052. The Rust code needed no fix.

## Goal & scope

In a real terminal, the Rust and Go binaries look and act the same.

## Design

`tests/tmux-parity.sh` builds both binaries and gives each a copy of one temporary home, fake rex,
claude and gh, and a fake `$EDITOR`. It runs them in tmux panes of equal size and sends both the
same keys. After each step it compares the text, the styles and the cursor of both panes.
`tests/tmux-cells.py` turns a styled pane into cell runs so that equal screens compare equal.

## Tasks

- [x] check `git log c0de052..origin/main -- cmd internal go.mod go.sum`: no commit
- [x] write the script and the cell reader; sizes 80×24 and 120×40
- [x] smoke check of a flight in a real terminal

## Acceptance

Bar green; `sh tests/tmux-parity.sh` exits 0.
