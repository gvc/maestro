# Phase 13 — Launch, recovery, agent states and spinner

## Outcome

## Outcome

Done 2026-12-14. 27 tests ported and the `agents` and `stopped` screens match Go. Two of the tests
run the real launcher on a git repository with the fake rex, claude and gh. The ports found no
defect. 297 + 2 + 3 tests pass; bar green.

## Goal & scope

Launch, focus, resume, agent checks and the spinner behave like Go.

## Design

The code landed with P10. This phase ports its tests, a fake launcher and a model with a test clock.

## Tasks

- [x] port `launch_test.go` (8), `recover_test.go` (9), `agent_test.go` (5), `spinner_test.go` (5)
- [x] `agents`, `stopped` golden states

## Acceptance

Verification bar green. 27 ledger lines leave the pending list.
