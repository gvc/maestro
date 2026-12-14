# Phase 06 — Launcher: names, prompt, git, launch, PR actions

Status: see this phase's card on the board (source of truth; not mirrored here).

> **How-to contract** for one slice. **Explicitly out** is the scope guard.

## Outcome

`src/launch/` is in (`mod`, `name`, `prompt`, `git`). Prompt and grilling texts are Go's bytes.
30 ledger lines left pending (210 → 180). `exec` gained Go's `WaitDelay`. Gate: all five sensors
exit 0.

## Goal & scope

**In scope:** `src/launch/{mod,name,prompt,git}.rs` as Go's `launch.go`, `name.go`, `prompt.go`,
`git.go`; `exec` gains Go's `WaitDelay` for remote git; tests `launch_test.go` (24) and
`pr_test.go` (6).

**Explicitly out:** `recover.go`, `cleanup.go` (P7); callers in `cli` and the TUI; any Go change.

## Port from / change

- `internal/launch/`. Patterns: `src/rex/mod.rs`, `src/exec.rs`, `src/store/`.

## Approach

1. Add `uuid` (locked list) and `libc` (for `setsid`; std's is unstable).
2. `exec::output_with_wait_delay`.
3. Port the four files.
4. Port the tests; delete the 30 ledger lines.
5. Run the bar.

## Risks & mitigations

- **Lower-casing differs** → map one rune to one rune, as Go's `ToLower`.
- **A password prompt over the TUI** → remote git runs in a new session.

## Tests & parity gate

Ported tests with fakes and real temporary repos. CONTEXT verification bar.

## Acceptance checklist

- [x] Bar green
- [x] 30 ledger lines left pending
- [x] No test runs real rex, claude or gh
