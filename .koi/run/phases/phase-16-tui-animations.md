# Phase 16 — Animations

## Outcome

## Outcome

Done 2026-12-15. Animations work and their 13 tests pass. `tests/go-tests-pending.txt` and
`tests/golden-pending.txt` are empty. 342 + 2 + 3 tests pass; bar green. P17 must watch the
animations in a real terminal.

## Goal & scope

Flights, lit tabs and rows, and fades match Go frame for frame.

## Design

New module `src/tui/anim.rs`: motions in frames at 60 fps, targets, flights drawn over the
finished lines with a sine ease, lit tab and row looks, the new-task flight from the form line, and
`Cmd::Frame`, which the runtime fires on the next 1/60 s boundary of the clock, counted from Go's
zero time.

## Tasks

- [x] port `anim.go` and `anim_test.go` (13)
- [x] align frame timers to clock boundaries in `run.rs`

## Acceptance

Verification bar green. Both pending files are empty.
