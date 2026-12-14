# Phase 10 — TUI list screens

## Outcome

## Outcome

Done 2026-12-14. The list screens render as Go's: 21 golden screens (seven states, three sizes)
match, and the 19 `model_test.go` tests are ported. 215 + 2 + 3 tests pass; bar green. This phase
also wrote the form, help, spinner, launch, recovery, PR and cleanup code, which P11–P14 test.

## Goal & scope

Tasks, Backlog and Done render as the Go TUI renders them.

## Design

The golden `filter` and `error` screens need the filter form and the launch keys, so this phase
writes the form, help and launcher code of `model.go` and `view.go` too. P11–P14 port their tests.

## Tasks

- [x] list, detail, hints and error rows
- [x] golden test for every state not in `tests/golden-pending.txt`
- [x] port `model_test.go` (19)

## Acceptance

Verification bar green. 19 ledger lines leave the pending list; the seven list states pass at three
sizes.
