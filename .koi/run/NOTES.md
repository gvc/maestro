## Carry-forward decisions

### Module and layout (P0)

- Module path `maestro`; Go 1.27.4. Binary: `cmd/maestro`. Packages: `internal/store`, `internal/cli`.
- YAML library: `go.yaml.in/yaml/v3` v3.0.6 (maintained fork; `gopkg.in/yaml.v3` is archived).
- `cli.Main(args, stdin, stdout, stderr, getenv) int` is the entry point. P1 hooks the TUI into it for the no-argument case (today: usage error, exit 2).
- Exit codes: 0 success, 1 runtime error (`maestro: <err>` on stderr), 2 usage error (message + usage).

### Home and tests (P0)

- `MAESTRO_HOME` overrides the home; else `$HOME/.maestro` (`store.Home(getenv)`).
- Tests never call `os.Setenv`: pass a `getenv` func and use `t.TempDir()` homes. `store.Store.Now` injects the clock.

### config.yml schema (P0)

```yaml
projects:
  <name>:                       # dir name under projects/; ^[A-Za-z0-9][A-Za-z0-9._-]*$
    repo: ~/code/maestro         # required; ~/ expanded
    prefix: MAE                  # optional; default = first 3 letters of name, upper-cased; unique
    claude_config_dir: ~/.claude-personal   # optional; EMPTY = do not set CLAUDE_CONFIG_DIR
    permission_mode: acceptEdits # optional; passed as --permission-mode when set
```

- Unknown keys are an error (`KnownFields`). `store.LoadConfig(home, userHome)`; a missing file wraps `fs.ErrNotExist`.
- P5: never set `CLAUDE_CONFIG_DIR` when `claude_config_dir` is empty. `CLAUDE_CONFIG_DIR=~/.claude` is not the same as unset: Claude then reads `.claude.json` inside the dir instead of `~/.claude.json`.

### Task file format (P0)

- Path `projects/<project>/<ID>.md`. ID = file name, `^[A-Z][A-Z0-9]*-[1-9][0-9]*$`; not stored in front matter. The directory is the task's project (wins over the `project:` key).
- Front matter: `title`, `status`, `project`, `created` (RFC3339). Other keys are kept untouched.
- Status values: `backlog`, `todo`, `in-progress`, `done`. `Parse` keeps an unknown status as written; `Status.Valid()` checks it.
- Body: description (before the first `## ` heading), `## Checklist` (`- [ ]` / `- [x]` lines), `## Comments`. Comments run to the end of the file; each starts with `### <RFC3339>`. Headings inside code fences are ignored.
- New IDs: project prefix + (highest number with that prefix in the dir) + 1.

### Writes (P0)

- Every write holds `flock` on `projects/<project>/.lock`, re-reads the file, edits bytes, writes a temp file `.<ID>.md.tmp-*` in the same dir, then renames. Permissions are kept.
- Status edits touch only the `status:` line; comments append to the file tail. Never re-render a whole task file (hand edits must survive).
- Hidden files (`.lock`, temp files) live in project dirs; listing code must skip names that are not `<ID>.md`.
- Store API: `Find`, `Get`, `List` (all projects; bad files skipped, errors joined), `Create(project, title, description, status)`, `SetStatus`, `AddComment`.

### TUI (P1)

- Package `internal/tui`. `tui.New(store, cfg, editor)` builds the model (P2 added `editor`); `tui.Run(m, in, out)` runs it. `cli.Main` with no arguments calls it: a missing `config.yml` is allowed (filter lists projects found on disk), an invalid one exits 1.
- Deps (direct): `charm.land/bubbletea/v2` v2.2.0, `charm.land/lipgloss/v2` v2.1.1, `github.com/charmbracelet/x/ansi` v0.12.0.
- `tui.Run` passes `tea.WithWindowSize(80, 24)`. A terminal output overrides it; a non-terminal output (tests) gets a 0×0 renderer without it.
- Views live in the `views` table in `model.go` (key, name, statuses as groups). Tasks = in progress, todo; Backlog = backlog. Done tasks show nowhere yet.
- Store reads run inside a `tea.Cmd`: `Init` loads, a timer `loadedMsg` schedules `tickMsg` after `RefreshInterval` (1s), `tickMsg` loads again. Writes follow the P2 rule below.
- Selection is a `(project, ID)` key, re-found after every load and key. If the task left the view, the row at the same index is selected.
- Screen rows: tabs, project filter, dim hints, optional red `error:` line (joined `List` errors), scrolling list, dim rule, 3 detail lines (bold title; `ID · glyph status · project`; last comment `Jan 02 15:04  first line`). Constant `chromeRows`.
- Row columns: marker 2, ID 8 + 1 gap, title (flex), project 12, created date `Jan 02` 6, gaps 2. `layout()` drops project, then date, when the title would be under 10 columns. P4 adds the agent-state column there.
- Task status glyphs: backlog `◌`, todo `○`, in progress `◐`, done `✓` (green). No yellow: yellow `●` is reserved for agent `working` (P4).
- Every line is cut to the width with `ansi.Truncate(…, "…")`. Text from task files goes through `clean()` (control characters → spaces).
- Tests: drive `Update` with `tea.KeyPressMsg`; `refresh()` runs tick → load; assert `ansi.Strip(View().Content)`. The CLI end-to-end test feeds an `io.Pipe` and types `q` only after the first frame: a `q` read before the first frame quits with nothing drawn.

### TUI writes (P2)

- Keys: `n` opens the new-task form; `b` (Tasks view) moves a todo task to backlog; `t` (Backlog view) moves a backlog task to todo; `e` opens the task file in the editor. The `views` table carries `newStatus`, `moveKey`, `moveFrom`, `moveTo`. A move key works only in its view; any other status gets a red error line.
- Every write runs in a `tea.Cmd` and returns `wroteMsg{err, create, task}`. `Update` bumps `m.gen` and requests a read with `tick: false`. `loadedMsg{gen, tick}`: only `tick` reads schedule the next tick (no second timer chain); a read with `gen < m.gen` is dropped (requested before the write finished). P5 launch and P7 done writes must use the same path.
- `m.actionErr`: refused keys and failed writes. It shares the red error line with load errors (`errText()`) and clears on the next key press.
- Form (`form.go`): Title, Project, Description, one line each, drawn in the 3 detail rows. Projects: `config.yml` only (needed for prefix and repo). Preselect: filter's project if configured, else selected task's project if configured, else the first. No configured project: `n` shows an error. Keys: text and paste (`tea.PasteMsg`, newlines → spaces), `backspace` (one grapheme, `rivo/uniseg`), `tab`/`↓`, `shift+tab`/`↑`, `←`/`→` on Project, `enter` create, `esc` cancel, `ctrl+c` quit. `busy` ignores keys until the create returns; on error the form stays open. After a create, the new task is selected and a filter on another project switches to the task's project.
- Form cursor: `View().Cursor` (real terminal cursor, `Blink: false`) after the focused text; nil on the Project field and with the form closed. Long text shows its end after `…`.
- Editor: `$EDITOR`, `vi` when blank. Run as `sh -c '<editor> "$1"' sh <task path>` through `m.execProcess` (default `tea.ExecProcess`). Exit status ≠ 0 shows `error: editor: exit status N`; the TUI re-reads in every case. vi exits 1 when the session showed an error message.
- `store.TaskPath(project, id)` gives the task file path.
- Hints row budget: Tasks hints are 77 columns (`3 tasks · ←/→ project  ↑/↓ select  1/2 view  n new  b backlog  e edit  q quit`). P5 `enter launch` and P7 `d done` do not fit at 80: they need a new scheme (for example keys by the selected task's status).
- Tests: `key()` builds named keys (`enter`, `esc`, `tab`, `shift+tab`, `backspace`); `typeText`; `pressRun`/`settle` run a write to the end and fail if it starts a timer; `fakeEditor` writes a logging script; `runNow` replaces `tea.ExecProcess`. `tea.ExecProcess` cannot run in tests with a pipe input (the cancel reader cannot stop a pipe read): suspend and resume are checked by hand under `script`.
