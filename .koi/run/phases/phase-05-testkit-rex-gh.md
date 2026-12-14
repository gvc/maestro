# Phase 05 — Test kit, Rex client and gh client

Status: see this phase's card on the board (source of truth; not mirrored here).

> **How-to contract** for one slice. **Explicitly out** is the scope guard.

## Outcome

`src/rex/`, `src/gh.rs`, `src/exec.rs` and the test kit `src/testkit.rs` are in. All 33 ledger
lines left pending (243 → 210). `Deadline` stands for Go's `context` deadline: it kills the child.
Exec error texts match Go 1.27.5 (missing binary, missing dir, deadline, signal). Gate: all five
sensors exit 0.

## Goal & scope

**In scope:**

- `src/testkit.rs` (`#[cfg(test)]`): Go's `internal/testkit/testkit.go`.
- `src/rex/mod.rs`, `src/rex/status.rs`: Go's `rex.go`, `status.go`.
- `src/gh.rs`: Go's `gh.go`.
- `src/exec.rs`: what both clients need from Go's `os/exec` and `context`: a `Deadline` that kills
  the child, `look_path`, and Go's error texts for start failures.
- Tests: `testkit_test.go` (1), `rex_test.go` (24), `status_test.go` (3), `gh_test.go` (5).

**Explicitly out:** launcher, git, callers of the clients, `rexIcon` (TUI phase), any Go change.

## Port from / change

- `internal/{testkit,rex,gh}`. Patterns: `src/claude.rs` + `src/claude/tests.rs`, `src/error.rs`,
  `store::record::go_json_text`.

## Approach

1. Scratch Go program prints the error texts of missing binaries, missing dirs and deadlines.
2. `src/exec.rs`.
3. `ErrorKind::Rex(code)`; `rex` and `gh` with serde structs.
4. `src/testkit.rs` with the Go shell scripts byte for byte.
5. Port the tests; delete the 33 ledger lines.
6. Run the bar.

## Risks & mitigations

- **A deadline leaves a child running** → kill, then wait; unit test with a sleeping script.
- **serde differs from `encoding/json`** → only machine output is read; record the gaps.

## Tests & parity gate

Ported tests plus `exec` tests that pin the Go texts. CONTEXT verification bar.

## Acceptance checklist

- [x] Bar green
- [x] 33 ledger lines left pending
- [x] No test runs real rex, claude or gh
