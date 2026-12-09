# Phase 03 — Rex adapter

Status: see this phase's card on the board (source of truth; not mirrored here).

## Outcome

Package `internal/rex` drives Rex through the `rex` CLI. `Client` offers `Sessions`, `Tabs(session)`, `Open(sessionLabel, tabLabel, Command)`, `Focus(Pane)`, `Split(anchor, label, Command)` and `CloseTab(Pane)`; `Pane{Session, Tab, ID}` holds the full IDs a launch record needs. Key findings: Rex has no way to set a pane's environment (CLI or API), so `Command.Env` becomes an `env K=V …` prefix. Rex silently starts a pane in `$HOME` when the cwd is missing, so the adapter refuses a relative or missing `Dir` before any call. Showing a tab in the Rex app is a client action (`rex do session.select`) that needs the app's Remote Control setting, which is off by default. `Focus` first makes the tab active in its session, then returns that action's error. Exit status 3 means "target not found": `Tabs` of a gone session is empty and `CloseTab` of a gone tab succeeds. List parsing is tested on three fixtures captured from the real Rex with read-only commands, with work names anonymized. The JSON of the create commands comes from Rex's API schemas and was not run live; P9 checks it. Tests use `testdata/fake-rex`, which logs argv NUL-separated and replays per-call replies. There are 19 tests (a table of 18 invalid inputs that must call nothing; a parallel-launch test showing one session is created). Mutation checks: removing the Open lock or the not-found mapping in `CloseTab` fails a test. Gate: `gofmt`, `go vet`, `go test ./...` (also `-race` on `internal/rex`) and `go build ./...` exit 0.

## Goal & scope

**In scope:**

- New package `internal/rex`: a `Client` that runs the `rex` binary and parses its `--json` output.
- Operations, each one `rex` invocation unless stated:
  - `Open(project, label, Command)`: open a tab named `label` in the session labelled `project`,
    running the command in `Command.Dir` with `Command.Env`. Finds the session with `rex ls --json`;
    creates it with `rex new` when missing (the tab is then its first window), else `rex window new`.
    Returns the new pane (session, window, block IDs).
  - `Focus(Pane)`: `rex window focus` (active tab in its session), then the app client action
    `rex do session.select` (show that session and tab in the Rex app).
  - `Split(anchor Pane, label, Command)`: `rex split` beside the anchor pane, right side, without
    moving focus. Returns the new pane.
  - `CloseTab(Pane)`: `rex window close`. A tab that is already gone is not an error.
  - `Tabs(session)`: `rex window ls -s <session> --json` → tabs with their IDs, labels and pane IDs.
    A session that is gone has no tabs (not an error).
- Env goes through `env K=V … <command>` because Rex has no env option (CLI or API).
- `Command.Dir` must be an absolute path to an existing directory: Rex silently falls back to the
  home directory otherwise.
- Errors carry the `rex` stderr line. Exit status 3 (target not found) maps to `rex.ErrNotFound`.
- Fixtures captured from the real Rex with read-only commands only (`rex ls --json`,
  `rex window ls -s … --json`), labels anonymized, structure unchanged.
- A fake `rex` script in `internal/rex/testdata/` that logs argv and replays canned replies.
- NOTES: Rex object model, exact commands, JSON fields read, exit codes, env workaround.

**Explicitly out:**

- Calling the adapter from the TUI or CLI (P5 launch, P6 split, P7 cleanup, P8 recovery).
- Choosing the tab name, the agent command or its env (P5).
- `--keep-open`, `--ratio`, `--interactive`, `--shell` options (add when a caller needs one).
- Choosing among several Rex apps (`-C CLIENT`); Rex picks the app when exactly one is connected.
- Remote hosts (`-S`), `rex events`, `rex capture`, `rex wait`.
- Any mutating `rex` command against the real Rex (P9 live run checks the write paths).
- Session reuse across renamed sessions; a session label match is exact.

## Port from / change

- `rex` 0.1.0-preview.23 (API revision 19): `rex skill show`; `rex new|run|split --help`;
  `rex window new|close|ls|focus --help`; `rex api describe session.create|session.new_window|session.new_split`;
  `rex block types --json` (terminal block options: no env key); `rex -C <app> actions --json`
  (`session.select session_id window_id?`).
- `internal/store/store.go` — package doc, exported sentinel errors (`ErrNotFound`), `%w` wrapping.
- `internal/store/store_test.go` — `testdata/` fixtures read with `os.ReadFile(filepath.Join("testdata", …))`;
  tests never call `os.Setenv`.
- `internal/tui/model.go:265` — `exec.Command` usage.

## Approach

1. Capture fixtures: `rex ls --json` → `testdata/ls.json`; `rex window ls -s <id> --json` for a session
   with two single-pane tabs → `testdata/window-ls.json`, and for one tab with a split →
   `testdata/window-ls-split.json`. Replace label text only.
2. Write `testdata/fake-rex`: append the call to `$FAKE_REX_DIR/calls` as NUL-separated fields
   (argument count, then each argument); reply with `$FAKE_REX_DIR/<n>.out`, `<n>.err`, `<n>.code`
   for the n-th call (empty output and exit 0 when absent).
3. `internal/rex/rex.go`: `Client{Path string; Env []string}`, `Command{Args, Env []string; Dir string}`,
   `Pane{Session, Tab, ID string}`, `Tab{Session, ID, Label string; Panes []string}`, `ErrNotFound`.
   `run(ctx, args…)` runs the binary, returns stdout, maps exit 3 to `ErrNotFound`, wraps stderr.
4. Implement `Sessions`, `Tabs`, `Open`, `Focus`, `Split`, `CloseTab` with the argv in NOTES. `Open`
   holds a mutex so two launches cannot create two sessions for one project.
5. Validate inputs before calling `rex`: non-empty labels that do not start with `-`, `Dir` absolute
   and a directory, `Env` entries of the form `KEY=VALUE`, non-empty `Args`.
6. `internal/rex/rex_test.go`: per operation, assert the exact argv and the returned IDs; parse
   the three captured fixtures; not-found handling for `Tabs` and `CloseTab`; error text from stderr;
   input validation sends no call.
7. Record the Rex model and commands in NOTES.

## Risks & mitigations

- **Create-command JSON is not captured from the real Rex** (read-only rule) → parse only the fields
  the `rex skill show` guide and the API output schemas document (`session_id`,
  `initial_windows[0].window_id|block_ids`, `window_id`, `block_ids`); P9 checks them live.
- **Fake script differs from the real CLI** → argv comes from `--help` texts; fixtures for list
  output are real.
- **`session.select` needs Remote Control, off by default** → `Focus` returns that error after the
  tab is already active in its session; the caller shows it.
- **Rex runs the command through the login shell environment, not `.zshrc`** → callers pass a
  command found on that PATH or an absolute path (P5 note).
- **Fixtures could leak the user's work names** → labels anonymized before commit.

## Tests & parity gate

- `go test ./internal/rex/...` with the fake `rex`; no test runs the real binary (the Client path is
  always the fake script).
- Captured list output parses to the expected tab and pane IDs.
- Full bar: `test -z "$(gofmt -l .)"`, `go vet ./...`, `go test ./...`, `go build ./...`.

## Acceptance checklist

- [x] Fake `rex` in `internal/rex/testdata/` logs argv; every operation asserts its argv.
- [x] `Tabs` / `Sessions` parse the captured real output.
- [x] Not-found: `Tabs` of a gone session is empty; `CloseTab` of a gone tab succeeds.
- [x] Tests never call the real Rex.
- [x] NOTES records the Rex model, commands, fields and exit codes.
- [x] Full verification bar exits 0 (language gates + repo gates).
- [x] Card compacted (this phase `done` with its outcome; notes updated); committed per standing overrides.
