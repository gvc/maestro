# Design note — go-tui

**Reference: cited findings.** Observable patterns only; no load-bearing product decisions.

**Source:** the Go TUI at commit `c0de052` (`internal/tui/`) and `docs/maestro.md` › Keys, Theme,
Animations. Parent palette: `~/code/dotfiles/midori/midori.toml`, `midori/MIDORI.md`.

## Findings

- **Screen frame.** Alt screen, window title `maestro`, focus reporting on. Every line is cut to the
  terminal width with `…`. Default size 80×24 until the terminal reports one (`view.go` `View`,
  `model.go` `defaultWidth`/`defaultHeight`).
- **Vertical stack, top to bottom:** tabs row; hints row; optional red `error: …` row; the list
  (fills the rest, at least 1 row); a `─` rule across the width in `faint`; 4 detail rows, or the
  open form when one is open (`view.go` `render`, `model.go` `headerRows`, `detailRows`).
- **Tabs row:** ` 1 Tasks `, ` 2 Backlog `, ` 3 Done `, ` 4 Stats `, joined by one space; then two
  spaces, `/ ` muted, then `all projects` muted or the project name in `green`. At the right end,
  `N new project  ? keys` muted; when too narrow `N` drops first, then `?`. Active tab: bold,
  `tabFg` on `tabBg`; inactive tabs muted (`view.go` `tabsLine`, `tab`).
- **List rows:** group heading `<glyph> <Heading> <count>` (count muted). Row columns: marker 2
  (`›` when selected), ID 8 muted + 1, title (rest), gap 2 + project 12 muted, gap 2 + agent 11
  (glyph in its role color, word in ink), gap 2 + date 6 `Jan 02` muted. Under a 10-column title,
  project drops, then date, then agent. Selected row: `surface` background on every cell, title
  bold (`view.go` `layout`, `row`).
- **Details (4 rows):** bold title; meta `ID · <glyph> <status word> · project · <agent>` with ` · `
  muted; work line (branch, PR, stopped worktree or cleanup); last comment `Jan 02 15:04  <first
  line>` or `No comments` muted (`view.go` `detailLines`).
- **Glyphs, never color alone:** status `◌ backlog`, `○ todo`, `◐ in progress`, `✓ done` (moss);
  agent `● working` (gold), `◆ waiting`, `✓ ready` (moss), `■ stopped`; PR `◌ draft`, `○ open`,
  `✓ merged` (moss), `✕ closed` (`style.go` `lookOf`, `agentLook`, `prLook`).
- **Color roles (dark / light):** ink `#cfe3d4`/`#33372a`, muted `#7a9a86`/`#5b5f4c`, faint
  `#557461`/`#767961`, green `#3fd49a`/`#1c6941`, moss `#a8d468`/`#416620`, gold `#f2b84b`/`#77580a`,
  red `#ff4d5e`/`#ac2e39`, surface `#15221b`/`#ddd9c7`, tab `#3dff6e` on `#1f4a33` / `#e7e4d6` on
  `#1c6941`, badge `#0c1410` on `#3dff6e` / `#33372a` on `#6fcf5a`. 24-bit foregrounds; the terminal
  keeps its background (`style.go`).
- **Mode:** dark until the terminal reports a light background; asked at start and on each focus gain
  (`model.go` `Init`, `Update` `FocusMsg`).
- **Forms:** below the rule; label column 13 after the 2-column marker; text fields wrap at 80
  columns (or the screen edge), up to 6 rows, `…` where lines hide; cursor shown, not blinking, only
  in a text field (`view.go` `fieldWidth`, `formLines`; `model.go` `maxFieldRows`).
- **Motion:** 60 fps. Tab flight 0.5 s, lit 0.6 s with the last 0.2 s in the tab look; row flight
  0.25 s, lit 0.3 s, fade 0.1 s; path eased with `(1 − cos πt) / 2`, rounded to cells; badge
  `<glyph> <ID>` in the badge look; frames on 1/60 s clock boundaries; timer runs only while
  animating. Spinner: braille `⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏` at 12 fps in green, then `launching` / `resuming`
  (`anim.go`, `spinner.go`).
- **Key help (`?`):** replaces list and details; sections in two columns when they fit, else one;
  scrolls with `↑↓`/`kj` (`help.go`).

## Citations

- `internal/tui/style.go` — palette, roles, glyph looks.
- `internal/tui/view.go` — layout, columns, tabs, hints, details, forms.
- `internal/tui/anim.go`, `internal/tui/spinner.go` — motion timings and easing.
- `internal/tui/model.go` — views table, refresh intervals, row budget.
- `docs/maestro.md` › Keys, Project filter, Animations, Theme — documented behavior and contrast.

## Open gaps

- How a ratatui/crossterm program asks for the terminal background (OSC 11) and re-asks on focus
  gain without racing the input reader: research in the TUI shell phase.
