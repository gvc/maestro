# Phase 18 — Cutover

Status: see this phase's card on the board.

**Authorization:** on 2026-12-15 the user answered the cutover request: they named the scratch repo
`~/code/maestro-test-repo`, closed the Go TUI and confirmed a running Go-launched agent.

## Outcome

Done 2026-12-15. The Rust binary is `~/bin/maestro`; the last Go build is `~/bin/maestro-go`. The Go
tree is deleted. Language and ledger gates exit 0 (342 + 2 + 3 tests).

Live loop on `~/code/maestro-test-repo` with real Rex, Claude Code and `gh`:

| Step | Result | Seen by |
|---|---|---|
| Hook of EXT-5, an agent Go launched | ready → working → ready | state file |
| Create MTR-2, launch with `enter` | worktree, launch record, agent `working` | state files |
| Create MTR-3, launch with `g` | agent asked first, `waiting` | state file |
| Agent opens a PR and comments it | PR #2, comment through the Rust CLI | task file |
| PR pane, focus | worked | user |
| Merge PR #2 | squash-merged | `gh` |
| Cleanup of MTR-2 | tab, worktree, local branch, launch record and agent file gone | Rex, git, files |
| TUI closed and opened again | MTR-3 still shows as waiting | user |

MTR-3 was still open at the seal: its PR, merge and cleanup did not run. No Rust defect came up.

## Goal & scope

**In scope:** the Rust binary becomes `~/bin/maestro`, the live loop passes, the Go tree goes.

**Explicitly out:** new behavior; `docs/maestro.md` (consolidate changes it); merging PR #23.

## Port from / change

`Makefile`; `cmd/`, `internal/`, `go.mod`, `go.sum`; `tests/tmux-parity.sh`;
`.koi/run/CONTEXT.md` › Verification bar.

## Approach

1. Confirm that `c0de052..origin/main` has no Go commit.
2. Compare both binaries on a copy of the real `~/.maestro`, with fake rex, claude, gh and git.
3. Back up the Go binary to `~/bin/maestro-go`.
4. Point the Makefile at cargo. Install through a new file and a rename, because agents call the
   binary while it changes.
5. Confirm that a hook from a Go-launched agent records its state through the Rust binary.
6. The user runs the live loop on the scratch repo: create, launch, `g`, agent states, TUI kill and
   restart, PR pane, merge, cleanup, focus switching to the Rex app.
7. Only after the loop passes: delete the Go tree, build the Go side of `tests/tmux-parity.sh` from
   `c0de052`, and remove the Go gates from CONTEXT.
8. Run the cutover gates, seal, push, mark PR #23 ready for review.

## Risks & mitigations

- **Five real agents call the binary in their hooks** → steps 2 and 4; the backup restores Go with
  `cp ~/bin/maestro-go ~/bin/maestro.new && mv ~/bin/maestro.new ~/bin/maestro`.

## Tests & parity gate

`test ! -s` on both pending ledgers, plus the three language gates.

## Acceptance checklist

- [x] No Go commit since `c0de052`
- [x] On the copy of the real data: 119 hook and CLI calls and 27 screens, no difference
- [x] Rust binary installed at `~/bin/maestro`
- [x] A hook from a Go-launched agent records its state
- [x] Live loop passes; results in the Outcome
- [x] Go tree deleted; cutover gates exit 0
- [x] Pushed; PR #23 ready for review
