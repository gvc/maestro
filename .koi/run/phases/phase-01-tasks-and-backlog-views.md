# Phase 01 — Tasks and Backlog views (read-only)

Status: see this phase's card on the board (source of truth; not mirrored here).

## Outcome

Shipped `internal/tui` (Bubble Tea v2.2.0, Lip Gloss v2.1.1) and wired it into `cli.Main`: `maestro` with no arguments opens the read-only TUI in the alt screen. It has views `1 Tasks` (in progress, todo) and `2 Backlog`, a wrapping project filter on left/right, and clamped up/down selection with scrolling. Below one dim rule, the detail area shows the title, `ID · glyph status · project` and the last comment. The store reloads every second inside a `tea.Cmd`. The selection is a `(project, ID)` key that survives reloads, and falls back to the same index when the task leaves the view. Rendering follows DESIGN.md: 4-bit ANSI only, fixed columns that drop project and then date on narrow screens, `…` truncation, a final width cut on every line, and control characters in task text replaced with spaces. Key finding: a non-terminal output gives Bubble Tea a 0×0 renderer, so `tui.Run` passes `tea.WithWindowSize(80, 24)`, which a real terminal overrides. Gate: `gofmt`, `go vet`, `go test ./...` (also `-race` and `-count=1`) and `go build ./...` exit 0. 16 model tests and a CLI end-to-end test pass, and a manual run under `script` (pseudo-terminal) drew the task list and quit on `q`.

## Goal & scope

**In scope:**

- `maestro` with no arguments starts the Bubble Tea v2 TUI (alt screen) through `cli.Main`.
- New package `internal/tui`: model, key handling, store reload on a tick, View.
- Views `1 Tasks` (groups: in progress, todo) and `2 Backlog` (group: backlog).
- Project filter: `All` plus the sorted union of config projects and task projects; left/right cycles it with wrap-around.
- Selection by task ID; up/down moves it and clamps at the ends; the list scrolls to keep it visible.
- Detail area under one dim rule: bold title; dim ID, status (glyph + word) and project; last comment (date + first line).
- Store reload every second, off the Update goroutine. The selected ID stays selected; if it left the view, the row at the same index is selected.
- A store read error shows as one red line; the TUI keeps running with the tasks it could read.
- Model tests at 80 columns; one CLI test that starts the real program with scripted input.

**Explicitly out:**

- Any write from the TUI: create, move, launch, done (P2, P5, P7).
- Agent state column and the `working` / `ready` glyphs on rows (P4).
- Agent count in the tabs row (P4).
- Views other than Tasks and Backlog; `/` text filter; `x` marks; `i` details; `?` help.
- Showing `done` tasks anywhere (P7 decides).
- Reloading `config.yml` while the TUI runs.
- Mouse support.

## Port from / change

Greenfield UI. Contract: `.koi/run/DESIGN.md` (binding), `.koi/run/designs/01-alto-tui.md` (layout reference).
Code it builds on:

- `internal/store/store.go` — `Store.List()` (tasks sorted by project, then ID; bad files skipped, errors joined).
- `internal/store/config.go` — `LoadConfig(home, userHome)`; missing file wraps `fs.ErrNotExist`.
- `internal/cli/cli.go` — `run` returns `usageError{"missing command"}` for no args today; `openStore(getenv)`.
- Bubble Tea v2.2.0 (`View() tea.View`, `tea.KeyPressMsg`, `tea.Tick`); Lip Gloss v2.1.1 4-bit constants (`lipgloss.Blue`, `lipgloss.BrightBlack`); `github.com/charmbracelet/x/ansi` (`Truncate`, `StringWidth`, `Strip`).

## Approach

1. Add `charm.land/bubbletea/v2` v2.2.0 and `charm.land/lipgloss/v2` v2.1.1 to `go.mod`.
2. `internal/tui/style.go`: every style from DESIGN.md as 4-bit ANSI or attribute (dim, bold, blue, green, red, bright-black background). Status glyphs: backlog `◌`, todo `○`, in progress `◐`, done `✓` (green).
3. `internal/tui/model.go`: `Model{store, configProjects, tasks, loadErr, view, filter, selected, selIndex, offset, width, height, interval}`; `New(store, cfg)`; `Init` loads now and starts the tick; messages `tickMsg`, `loadedMsg{tasks, err}`.
4. `Update`: `1`/`2` switch view; `left`/`right` cycle filter; `up`/`down` move selection; `q`/`ctrl+c` quit; `tea.WindowSizeMsg` sets size; `tickMsg` returns the load command; `loadedMsg` replaces tasks, reselects, schedules the next tick. Every change ends with `reselect` and `clampScroll`.
5. `internal/tui/view.go`: rows top to bottom: tabs, filter, dim hints (`N tasks · ←/→ project · ↑/↓ select · 1/2 view · q quit`), optional red error line, list window, dim rule, 3 detail lines. Size defaults to 80×24 before the first `WindowSizeMsg`.
6. Task row: `› ` marker, ID (8, dim), title (flex, `…`), project (12, dim, `…`), created date `Jan 02` (6, dim). Drop project, then date, when the title would be under 10 columns. Selected row: bright-black background on every cell, bold title. Each line is finally cut to the width with `ansi.Truncate(…, "…")`.
7. `internal/tui/tui.go`: `Run(m, opts...)` runs the program; `View` sets `AltScreen`.
8. `internal/cli/cli.go`: no arguments → load config (missing file allowed), build the model, run it with `tea.WithInput(stdin)` and `tea.WithOutput(stdout)`. Usage text gains the no-argument line.
9. Tests (`internal/tui/model_test.go`): temp-home store; drive `KeyPressMsg`; assert `ansi.Strip(View)` for grouping and counts, Backlog view, filter cycling with wrap, selection marker and detail, clamp at ends, `…` truncation, every line width ≤ 80 and ≤ 40, no 256-color or true-color SGR, refresh keeps the selected ID after store writes, refresh falls back to the same index when the task leaves, scroll keeps the selection visible at small heights, error line on a broken task file.
10. CLI test: no arguments, stdin `q`, exit 0, output contains `1 Tasks`. Replace the old "missing command" case.
11. Record in NOTES: TUI package layout, glyph map, column widths, reload interval, entry path.

## Risks & mitigations

- **Bubble Tea opens `/dev/tty` in tests** → always pass `tea.WithInput(stdin)`; with a non-file reader it reads the reader only.
- **Wide characters in titles break columns** → truncate and pad with `ansi.Truncate` / `ansi.StringWidth` (grapheme width), then cut each whole line to the width.
- **Refresh races the Update goroutine** → the store is read inside a `tea.Cmd`; Update only swaps the result in.
- **Selection jumps on refresh** → selection is an ID, re-found after every load.
- **Yellow `●` used for task status would clash with agent `working` in P4** → task status glyphs carry no yellow.

## Tests & parity gate

CONTEXT › Verification bar, all four commands, from the repo root. Passing means the tui model tests and the CLI no-argument test pass under `t.TempDir()` homes.

## Acceptance checklist

- [x] `maestro` with no arguments starts the TUI (CLI test with scripted `q`).
- [x] Model tests assert grouping, filter, selection and truncation at 80 columns.
- [x] A store change during a test refreshes the list and keeps the selected ID.
- [x] No rendered line is wider than the terminal (80 and 40 columns).
- [x] Only 4-bit ANSI colors in the output.
- [x] Full verification bar exits 0.
- [x] Card compacted (this phase `done` with its outcome; notes updated); committed per standing overrides.
