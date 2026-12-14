# Phase 07 — Launcher: recovery and cleanup

Status: see this phase's card on the board (source of truth; not mirrored here).

> **How-to contract** for one slice. **Explicitly out** is the scope guard.

## Outcome

`src/launch/recover.rs` and `cleanup.rs` are in. 16 ledger lines left pending (180 → 164). Gate:
all five sensors exit 0.

## Goal & scope

**In scope:** `src/launch/{recover,cleanup}.rs` as Go's `recover.go`, `cleanup.go`; tests
`recover_test.go` (9) and `cleanup_test.go` (7).

**Explicitly out:** callers in `cli` and the TUI; any Go change.

## Port from / change

- `internal/launch/`. Patterns: `src/launch/mod.rs`, `src/launch/tests/`.

## Approach

1. `ErrorKind::AgentRunning` for Go's `ErrAgentRunning`.
2. Port the two files; the cleanup lock is a `Mutex<()>` in `Launcher`.
3. Port the tests; delete the 16 ledger lines.
4. Run the bar.

## Risks & mitigations

- **Cleanup deletes work** → same guards in the same order; every refusal has a test.

## Tests & parity gate

Ported tests with fakes and real temporary repos. CONTEXT verification bar.

## Acceptance checklist

- [x] Bar green
- [x] 16 ledger lines left pending
