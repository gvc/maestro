# Phase 02 — Create and move tasks in the TUI

Status: see this phase's card on the board (source of truth; not mirrored here).

## Outcome

The TUI now writes. `n` opens a form in the detail area (Title, Project from `config.yml`, Description, one line each). It creates the task in the status of the active view, then selects it. `b` in Tasks moves a todo task to backlog; `t` in Backlog moves it back; an in-progress task gets a red error line. `e` runs `$EDITOR` (`vi` when blank) on the task file through `tea.ExecProcess` with `sh -c '<editor> "$1"'`, then re-reads. Every write runs in a `tea.Cmd` and returns `wroteMsg`. A write bumps a generation counter and requests one read that starts no timer. Timer reads requested before the write are dropped, so a stale read cannot undo a write and no second refresh chain starts. The hints row lists each mode's keys and fits 80 columns, with 3 columns to spare. The form follows DESIGN.md: `›` focus, accent project, dim placeholders, and a steady real cursor. Key findings: `tea.ExecProcess` cannot run under a pipe input in tests, so the model takes an injectable `execProcess`, and suspend/resume was checked by hand under `script` with real `vi` (create → edit → re-read → `b` → quit). P5 and P7 keys will not fit in the hints row; NOTES records this. Gate: `gofmt`, `go vet`, `go test ./...` (also `-race`, `-count=1`) and `go build ./...` exit 0. There are 19 new tui tests (35 in total). Mutation checks confirmed that the stale-read guard and the no-second-timer rule are tested.

## Goal & scope

**In scope:**

- `n` opens an inline form in the detail area: Title, Project, Description (one line each).
  The task is created in the status of the active view: Tasks → todo, Backlog → backlog.
- The form offers the projects of `config.yml` only. Preselected: the filter's project if it is
  configured, else the selected task's project if configured, else the first configured project.
  No configured project → `n` shows an error line and no form.
- Form keys: typed text and paste go to the focused text field; `backspace` deletes one grapheme;
  `tab` / `↓` next field, `shift+tab` / `↑` previous field; `←` / `→` cycle the project on the
  Project field; `enter` creates; `esc` cancels; `ctrl+c` quits.
- After a create, the new task is selected. A filter on another project switches to the task's project.
- `b` (Tasks view) moves the selected todo task to backlog. `t` (Backlog view) moves the selected
  backlog task to todo. An in-progress task refuses `b` with an error line. Only the `status:`
  line of the file changes (`store.SetStatus`).
- `e` opens the selected task's file in `$EDITOR` (`vi` when unset) through `tea.ExecProcess`:
  the TUI suspends, the editor runs, the TUI resumes and re-reads the store.
- The hints row lists every key of the current mode. Tasks view shows `b backlog`; Backlog view
  shows `t todo`; the form shows its own keys.
- Writes run in a `tea.Cmd`. After a write, the TUI reloads; a load started before the write is discarded.

**Explicitly out:**

- Multi-line descriptions in the form (use `e`).
- Cursor movement inside a field (←/→ in text fields, home/end, word deletion).
- Moving tasks to or from in progress or done (P5, P7).
- Creating tasks for projects missing from `config.yml`.
- Delete, rename or reorder tasks from the TUI.
- Undo.
- A `?` help screen or a second hints row.
- `$VISUAL`, `$GIT_EDITOR` or other editor variables.

## Port from / change

- `internal/tui/model.go` — `Update` key switch (l. 108-126), `loadTasks` (l. 94-99), `loadedMsg`
  handling (l. 127-134), `New` (l. 62-69), `listHeight` (l. 281-288).
- `internal/tui/view.go` — `render` (l. 68-90), `hintsLine` (l. 122-129), `detailLines` (l. 191-207),
  `choice` (l. 113-119).
- `internal/store/store.go` — `Create` (l. 157), `SetStatus` (l. 242), `projectDir` (l. 48).
- `internal/cli/cli.go` — `runTUI` (l. 99-110).
- Bubble Tea v2.2.0: `tea.ExecProcess(*exec.Cmd, ExecCallback)`, `tea.View.Cursor` / `tea.NewCursor`,
  `tea.PasteMsg`; `Key.String()` returns `Text` for printable keys except space.
- `.koi/run/DESIGN.md` — `›` marks the focused field, accent for the chosen project, dim labels,
  red error line, no boxes, no animation (cursor does not blink).

## Approach

1. `store`: add `(*Store).TaskPath(project, id string) string`.
2. `tui.New(s, cfg, editor string)`: keep the config projects (`[]store.Project`); `editor` empty → `vi`.
   Add `exec func(*exec.Cmd, tea.ExecCallback) tea.Cmd` on the model, default `tea.ExecProcess`.
3. Reload ordering: `loadedMsg` carries `gen` and `tick`. Only `tick` loads schedule the next tick.
   `wroteMsg{err, created *store.Task}` bumps `m.gen` and requests a non-tick load. A `loadedMsg`
   with `gen < m.gen` is dropped.
4. `m.actionErr`: set by failed writes and refused keys; cleared on the next key press. The error
   line shows the load error and the action error joined.
5. Move keys: `b` in Tasks, `t` in Backlog → `SetStatus` in a `Cmd` → `wroteMsg`.
6. Editor key `e`: `sh -c '<editor> "$1"' sh <path>` through `m.exec`; the callback returns `wroteMsg`.
7. Form state in `form.go`: fields, focus, project index, status, `busy`. `n` opens it; `enter`
   validates the title, sets `busy`, runs `Create` in a `Cmd`. `wroteMsg` with `created` closes the
   form and selects the task; with an error, the form stays open.
8. `view.go`: the form replaces the 3 detail lines: `› Title        <text>`, `  Project      a  b  c`
   (chosen one accent), `  Description  <text>`. Empty fields show dim `required` / `optional`.
   Long text shows its tail after `…`. `View().Cursor` sits after the focused text, no blink;
   nil when the form is closed or the Project field is focused.
9. Hints: `N tasks · ←/→ project  ↑/↓ select  1/2 view  n new  b backlog  e edit  q quit` (Tasks),
   `t todo` instead of `b backlog` (Backlog); form: `new <status> task · tab field  ←/→ project
   enter create  esc cancel`. Fits 80 columns.
10. `cli.runTUI` passes `getenv("EDITOR")`.
11. Tests: create in Tasks and Backlog (file front matter: title, status, project, created; body
    description); empty title refused; esc cancels and writes nothing; project preselect and cycling;
    `b` / `t` change only the status line of a hand-written file; `b` refused on in progress; editor
    round trip with a fake `$EDITOR` script (argv logged, file rewritten, model shows the new title)
    and an editor with an argument; stale load dropped after a write; no double tick chain; hints per
    mode within 80 columns; form widths at 80 and 24 columns; cursor position; paste.
12. NOTES: keys, form, editor command, reload generation rule, hints budget at 80 columns.

## Risks & mitigations

- **Two tick chains after writes** → only `tick` loads reschedule; test that a write's load returns no tick.
- **Stale tick load overwrites a write** → generation counter; test drops an old `loadedMsg`.
- **ExecProcess cannot run in model tests** → injected `exec`; tests run the command synchronously.
  Suspend and resume are checked by hand in a pseudo-terminal (`script`).
- **`q` typed into the title quits** → the form handles keys before the quit case.
- **Hints overflow 80 columns** → view-specific move key; test the width at 80.
- **`$EDITOR` with arguments** → run through `sh -c` with the path as `$1`.

## Tests & parity gate

CONTEXT › Verification bar, all four commands, from the repo root. Passing means the new tui tests
pass under `t.TempDir()` homes with a fake editor script, and the existing 16 model tests and CLI
tests still pass.

## Acceptance checklist

- [x] Model test creates a task from the form and finds its file with the expected front matter.
- [x] `b` and `t` rewrite only the `status:` line (byte comparison on a hand-written file).
- [x] Editor round trip with a fake `$EDITOR`: argv is the task path; the TUI re-reads the edited file.
- [x] Every key appears in the hints row of its mode; hints fit 80 columns.
- [x] Form obeys DESIGN.md: `›` focus, accent project, dim placeholders, no 256-color or true-color SGR.
- [x] Manual run in a pseudo-terminal: `e` suspends, the editor runs, the TUI comes back.
- [x] Full verification bar exits 0.
- [x] Card compacted (this phase `done` with its outcome; notes updated); committed per standing overrides.
