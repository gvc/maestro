# Phase 01 — Golden screens captured from Go

Status: see this phase's card on the board (source of truth; not mirrored here).

> **How-to contract** for one slice: not an essay, not a tutorial. **Explicitly out** is the scope
> guard.

## Outcome

`internal/tui/golden_test.go` (`TestGolden`) builds 19 states, each from a builder whose doc
comment is its Rust recipe, and renders them at 80×24, 60×20 and 120×40 into 57 files under
`tests/golden/`. File format: the screen lines with styles stripped and trailing spaces removed,
one per row, each ended by `\n` (exactly H lines). Every state starts from `goldenStart`: clock
fixed at `fixedNow`, first read and every following command run, refresh ticks dropped. The test
fails on a `.txt` in `tests/golden/` that is no state. `tests/golden-pending.txt` lists the 19
state names. Checked: every 80×24 screen shows its recipe; the test passes under `TZ=UTC` and
`TZ=Asia/Tokyo` and with `-count=5`; a planted stale file failed it. No other Go file changed.
Gate: all five sensors exit 0. Process note: the code came before this plan and the card moves in
this window; the plan records what was built.

## Goal & scope

**In scope:** `internal/tui/golden_test.go`, the one Go change of the port: `TestGolden` builds 19
named states with the existing test helpers, renders each at 80×24, 60×20 and 120×40, and writes
`tests/golden/<state>-<W>x<H>.txt` when `MAESTRO_GOLDEN_UPDATE=1` or compares with those files
otherwise. The 57 golden files, and `tests/golden-pending.txt` with the 19 state names.

**Explicitly out:**

- Any other Go change: no edit to an existing Go file or helper.
- Colors and the cursor: the golden files are plain text. Rust tests check colors per theme role
  and the cursor in the ported tests.
- Animation frames (flights, lights) and the done question: the ported anim and done tests cover
  them.
- A Rust golden test (P10) and any Rust code.
- A ledger line for `TestGolden`: the ledger is the 316 tests at `c0de052`; the Rust golden test
  replaces this one.

## Port from / change

- Helpers reused as they are: `fixture`, `newStore`, `create`, `press`, `typeText`, `screen`,
  `checkWidths`, `update`, `key`, `filterTo` (`model_test.go`, `write_test.go`, `filter_test.go`);
  `prModel` and its `press`, `run` (`pr_test.go`, `write_test.go`); `fakeLauncher`
  (`launch_test.go`); `fakeUsage`, `statsConfig`, `statsReports`, `userHome`, `work`
  (`stats_test.go`); `setAgent` (`agent_test.go`); `record`, `selectTask` (`recover_test.go`);
  `pr12` (`pr_test.go`).
- Pattern followed: `startPR` (`pr_test.go`) for a model with a fixed clock that runs its first
  read and every command after it; `openPR` for a launched MAE-2; `openStats` for the Stats view;
  `TestKeptWorktreeShowsWhy`, `TestCleanupFailureShowsInTheWorkLine`,
  `TestPendingCleanupRunsOnStart` (`done_test.go`) for the cleanup work lines;
  `TestSpinnerWhileLaunching` (`spinner_test.go`) for the first spinner frame.
- Clock reads to pin: `m.now` in `model.go` (agent and PR checks, Done keep period) and
  `stats.go` (`Read at`). Times print in the zone the store wrote them (`formatTime`), so the
  screens do not depend on `TZ`.

## Approach

1. Add `goldenStart(t, m, width, height)`: `startPR` at any size; the clock stays at `fixedNow`.
2. Add one builder per state, each with a doc comment that is its recipe (store, config,
   launcher, keys): `tasks`, `backlog`, `done`, `stats`, `scrolled`, `filter`, `empty`, `error`,
   `task-form`, `project-form`, `move-form`, `filter-form`, `help`, `agents` (working, waiting,
   ready, stopped, launching spinner), `stopped`, `pr`, `merge`, `cleanup-kept`,
   `cleanup-failed`.
3. Add `TestGolden`: for each state and size, `checkWidths`, then write or compare
   `goldenText` (screen lines, styles stripped, trailing spaces removed, each ended by `\n`).
   Fail on a `.txt` file in `tests/golden/` that is no state.
4. Run with `MAESTRO_GOLDEN_UPDATE=1` to write the 57 files; read every 80×24 screen and the
   narrow and wide sizes of the help, stats, form and agent states to confirm each shows its
   recipe.
5. Write `tests/golden-pending.txt`: the 19 state names, one per line, in `goldenStates` order.
6. Run the bar; run `TestGolden` under `TZ=UTC` and `TZ=Asia/Tokyo`, with `-count=5`, and with a
   planted stale file (checked, then removed).

## Risks & mitigations

- **Screens that depend on the wall clock** (Done keep period, `Read at`) → every state starts
  with the clock at `fixedNow`; checked under two other time zones.
- **Ratatui buffers hold every cell, Go lines do not** → the golden format drops trailing
  spaces, so both sides compare the same text.
- **Commands with real timers in `run`** (spinner tick, refresh tick) → `goldenStart` sets the
  refresh interval to 1 ms and `run` drops refresh ticks, as `startPR` does.

## Tests & parity gate

`go test ./internal/tui -run Golden` passes without the env var; the full bar (`cargo fmt
--check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`, `go vet
./...`, `go test ./...`) exits 0.

## Acceptance checklist

- [x] `internal/tui/golden_test.go` builds 19 states with documented recipes; no other Go file
  changes.
- [x] `tests/golden/` holds 57 files (19 states × 3 sizes); each 80×24 screen shows its recipe.
- [x] `tests/golden-pending.txt` lists the 19 states.
- [x] `go test ./internal/tui -run Golden` passes without `MAESTRO_GOLDEN_UPDATE`, under other
  time zones and on repeat runs; a stale file fails it.
- [x] Full verification bar exits 0 (language gates + repo gates).
- [x] Card compacted (this phase `done` with its outcome; notes updated); committed and pushed.
