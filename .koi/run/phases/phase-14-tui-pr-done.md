# Phase 14 — Pull requests, done, cleanup and the Done view

## Outcome

## Outcome

Done 2026-12-14. 21 tests ported and the four PR and cleanup screens match Go. The ports found no
defect. 318 + 2 + 3 tests pass; bar green.

## Goal & scope

PR checks, the PR pane, merge, done, cleanup and the Done view behave like Go.

## Design

The code landed with P10. This phase ports its tests.

## Tasks

- [x] port `pr_test.go` (9), `done_test.go` (10), `doneview_test.go` (2)
- [x] `pr`, `merge`, `cleanup-kept`, `cleanup-failed` golden states

## Acceptance

Verification bar green. 21 ledger lines leave the pending list.
