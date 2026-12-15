# Phase 15 — Stats view

## Outcome

## Outcome

Done 2026-12-15. The Stats view works and its 11 tests and the `stats` screens match Go. The
golden pending list is empty. 329 + 2 + 3 tests pass; bar green.

## Goal & scope

The Stats view renders like Go.

## Design

New module `src/tui/stats.rs`: `with_usage`, a read on open and every 10 s, the project and config
rows, filter splits, the Total row, column drops, count and cost formats, the unpriced line, and
scrolling. `cli.rs` gives the TUI a `usage::Reader`.

## Tasks

- [x] port `stats.go` and `stats_test.go` (11)
- [x] `stats` golden state

## Acceptance

Verification bar green. 11 ledger lines leave the pending list; golden pending is empty.
