# Phase 08 — Recovery on start

Status: see this phase's card on the board (source of truth; not mirrored here).

## Outcome

The TUI now reconciles every launch record on start and keeps doing so while it runs. The first read starts PR checks (a merged PR marks the task done and its cleanup runs, from P7), pending cleanups (P7) and the new agent checks. `Launcher.Check` asks Rex whether the record's agent pane is still in its tab (`rex window ls`; a gone session counts as gone). When it is not, it reports whether the worktree is there and how many files have uncommitted changes. It refuses a folder that is not its own git worktree (`rev-parse --show-toplevel`), because git would then report the main checkout. The TUI checks each launched task that is not done: on sight, when its record names a new pane, and every 5 s (`AgentInterval`). A task whose last check (for its current pane) says the agent is gone shows `■ stopped` in its row and detail, over the hook state. Its work line shows `<branch> · N uncommitted files` (+ ` · PR #N ○ open` when known), or `worktree missing: <path>` in red. A failed check shows `agent check failed: …` in red. `enter` on a stopped task runs `Launcher.Resume`. Resume re-checks Rex and opens a new tab with `claude --resume <recorded session ID> --settings <hooks JSON> [--permission-mode]` (no prompt) in the same worktree, with the launch env. It writes the new pane into the record, resetting the PR pane and cleanup progress, all under the project's launch-record lock. A task with a live agent never gets a second one: Resume refuses with `ErrAgentRunning`, and the TUI focuses running or unchecked agents. A refused resume is re-checked at once. While resuming, `enter` and `d` are refused. On a stopped task, `p` is refused and its PR pane does not auto-open. After a resume, the pane opens again in the new tab. An ordering bug found by the start-up test: PR checks and agent checks run in parallel, so a PR result arriving first could open a PR pane beside a dead agent. Auto-open now requires a running check and is tried after both kinds of result. The fake rex in `internal/testkit` became stateful (panes it opened, `window ls` answered from them, `AddPane`, `ClosePane`); older end-to-end tests filter the extra `window ls` calls. Tests: launcher `Check` (running, three ways of being gone, change count, missing worktree, non-worktree folder, rex error, no pane) and `Resume` (argv, dir, env, record, reset, second resume refused, running agent refused with only the check call, todo → in progress, six refusals leaving the record untouched). TUI with the fake launcher: start-up over live, gone, missing-worktree, merged-PR and cut-short-cleanup records; resume flow and PR re-open; running agent focused, never resumed; keys while resuming; check due rules; stale check of an old pane; check failure; unconfigured project. One end-to-end run with the real launcher (live agent focused → agent exits → `stopped · 1 uncommitted file` → `enter` → `--resume <id>` in the worktree → running → focus). Mutation checks: 22 of 22 guards killed. Gate: `gofmt`, `go vet`, `go test ./...` (plus `-race` on tui, launch, testkit, store) and `go build ./...` exit 0.

## Goal & scope

**In scope:**

- Launcher (`internal/launch/recover.go`):
  - `Check` type: `Running` (the agent pane is in its Rex tab), `WorktreeMissing`, `Changes`
    (uncommitted files). `Launcher.Check(ctx, rec)`:
    - reads the tabs of `rec.Rex.Session` (`rex.Tabs`; a gone session has none). The agent runs
      when `rec.Rex.Pane` is in tab `rec.Rex.Tab`. A record without a pane is an error.
    - Only when the agent does not run: worktree folder missing → `WorktreeMissing`. Present →
      `git rev-parse --show-toplevel` must be the worktree itself (else an error: git would read
      the main checkout), then `git status --porcelain` line count → `Changes`.
  - `Launcher.Resume(ctx, p, id) (store.Launch, error)`: refuses a done task, a task of another
    project, a record without a Rex pane or a Claude session ID, a missing worktree, and a running
    agent (`ErrAgentRunning`). The running check, the new tab and the record write happen inside
    one `UpdateLaunch`, under the project's record lock, so two resumes never both open a tab.
    Command: `<abs claude> --resume <session_id> --settings <hooks JSON> [--permission-mode m]`,
    no prompt, same `Dir` (worktree) and env as a launch, same tab label. The record gets the new
    pane; `pr` and `cleanup` reset to zero (the PR pane stays in the old tab). A todo or backlog
    task becomes in progress, as after a launch.
  - Launch and Resume share the agent's base arguments and env (one helper; launch argv order
    unchanged).
- `internal/testkit` fake rex keeps the panes it created (`new`, `window new`, `split`; `window
  close` drops a tab) and answers `window ls` from them by default. Helpers `AddPane`,
  `ClosePane`. Replies set with `Reply` still win.
- TUI:
  - `Launcher` interface gains `Check` and `Resume`.
  - Agent checks: after every read, each launched task that is not done, launching or resuming is
    checked when never checked, when its record's pane changed since the check, or every
    `AgentInterval` (5 s). One command checks every due task in order; results in memory.
  - A task whose last check (for its current pane) says not running is **stopped**: agent column
    and detail show `■ stopped` (text color; no color role in DESIGN.md), over the hook state.
  - Work line, not done, launched: agent check error → `<branch> · agent check failed: …` (red);
    stopped + worktree missing → `worktree missing: <path>` (red); stopped →
    `<branch> · N uncommitted files` or `<branch> · no uncommitted changes`, then
    ` · PR #N <glyph> <word>` when a PR is known; else the PR line as today.
  - `enter` on a stopped task resumes it (`resume <ID>: …` errors; `<ID> is resuming` while it
    runs); on a stopped task with its worktree missing it refuses. A running or unchecked agent
    keeps `enter focus`.
  - Hints: `enter resume` on a stopped task with its worktree; no `enter` with it missing or while
    resuming. No `p pr` on a stopped task, and `p` refuses (`<ID>: its agent is stopped: enter
    resumes it`); no PR pane opens on its own for a stopped task.
  - After a resume: the task is checked again, and its PR pane may open on its own again.
- Start-up reconcile = the first read: PR checks (merged → done → cleanup, from P7), pending
  cleanups (P7) and agent checks (new).
- NOTES: Check, Resume, stopped, the fake rex state.

**Explicitly out:**

- Closing a leftover old tab (e.g. one that holds only the PR pane) when resuming.
- Finding the tab of a record without a Rex pane (crash inside `Launch`) by its label.
- Following a session ID that changed inside Claude (`/clear`); resume uses the record's ID.
- A manual `claude --resume` outside maestro: the TUI cannot see it.
- PR lookup from the repo when the worktree is missing.
- Changing the agent state file on stop or resume (hooks write it).
- Running the real `rex`, `gh` or `claude` (P9).

## Port from / change

- `internal/launch/launch.go` — `Launch` (argv, env, `TabLabel`, `claudePath`,
  `claude.Settings`), `OpenPR` / `paneAlive` (`rex.Tabs`), `UpdateLaunch` use.
- `internal/launch/cleanup.go` — status checks and refusals, `git status --porcelain` count,
  `plural`.
- `internal/launch/git.go` — `git`, `samePath`.
- `internal/rex/rex.go` — `Tabs` (gone session = no tabs), `Open`.
- `internal/store/launch.go` — `UpdateLaunch` (edit under the lock).
- `internal/testkit/testkit.go` — `fakeRex` default answers.
- `internal/tui/model.go` — `checkPRs` / `prsMsg` / `prState` pattern for checks;
  `enterSelected`, `openPRSelected`, `autoOpenPR`, `wroteMsg`, `launching`. `view.go` —
  `row`, `detailLines`, `workLine`, `hintsLine`; `style.go` — `agentLook`.
- Tests: `internal/launch/launch_test.go` (`newEnv`), `cleanup_test.go` (`doneTask`);
  `internal/tui/launch_test.go` (`fakeLauncher`, real-launcher test), `pr_test.go`
  (`startPR`, `prModel`), `done_test.go` (end-to-end).
- `claude --help` (2.1.339): `--resume <id>` reuses the session ID; `--fork-session` would make a
  new one.

## Approach

1. `launch`: extract the agent's base arguments and env from `Launch`; add `Check`, `Resume`,
   `ErrAgentRunning`.
2. `testkit`: stateful fake rex (`panes` file), `AddPane`, `ClosePane`.
3. `launch` tests: `Check` (running, tab gone, pane gone in a live tab, session gone, rex error,
   no pane, worktree missing, dirty, clean, folder that is not a worktree); `Resume` (argv with
   the recorded session ID and no prompt, dir, env, permission mode, record update, PR and
   cleanup reset, todo → in progress; refusals: running agent with no tab opened, done, other
   project, missing worktree, no pane, no record).
4. TUI: interface, `AgentInterval`, check state and messages, stopped look, work line, hints,
   `enter` resume, `p` refusal, auto-open skip, resume message handling.
5. TUI tests with the fake launcher: the reconciled view at start for each case (live tab, gone
   tab, missing worktree, merged PR with pending cleanup, done task with cleanup progress);
   checks due on sight, on pane change and on interval; resume flow; a running agent is focused,
   never resumed; a stale stopped check meets a running agent; refusals and widths.
6. TUI end-to-end with the real launcher, a real repo and the fake rex: launch, restart with the
   agent gone, `stopped` shown with the change count, `enter` resumes with `--resume <id>` in the
   worktree, the next check says running. Update older real-launcher tests for the extra
   `window ls` calls.
7. NOTES: P8 section; P5 note on records without a pane updated.

## Risks & mitigations

- **Two agents on one session** → `Resume` re-checks Rex under the record lock right before it
  opens the tab; the TUI resumes only on a check for the record's current pane; one resume per
  task at a time.
- **git reading the main checkout** when the worktree folder is no longer a worktree →
  `--show-toplevel` must equal the worktree path.
- **Rex down or slow** → the check error shows in red in the work line; nothing resumes on an
  unknown state.
- **Rex call load** → one `window ls` per launched task every 5 s; done tasks skipped.
- **Older tests counting rex calls** → the fake answers `window ls` from its state; tests filter
  those calls where they count others.

## Tests & parity gate

All four Verification bar commands. Proof: `go test ./internal/launch ./internal/testkit
./internal/tui` covers Check and Resume against a real temporary repo and the stateful fake rex,
the reconciled TUI view for each record case, and the no-second-agent rule at both levels.

## Acceptance checklist

- [x] Records for each case (live tab, gone tab, missing worktree, merged PR with pending cleanup)
      give the expected reconciled view at start.
- [x] Resume argv is `claude --resume <recorded session ID> --settings …` in the same worktree,
      with the same env; the record holds the new pane.
- [x] A task with a live agent never gets a second one (launcher re-check; TUI focuses).
- [x] NOTES records Check, Resume, stopped and the fake rex state.
- [x] Full verification bar exits 0.
- [x] Card compacted; committed on `main`.
