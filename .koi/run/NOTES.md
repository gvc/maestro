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

- Package `internal/tui`. `tui.New(store, cfg)` builds the model; `tui.Run(m, in, out)` runs it. `cli.Main` with no arguments calls it: a missing `config.yml` is allowed (filter lists projects found on disk), an invalid one exits 1.
- Deps (direct): `charm.land/bubbletea/v2` v2.2.0, `charm.land/lipgloss/v2` v2.1.1, `github.com/charmbracelet/x/ansi` v0.12.0.
- `tui.Run` passes `tea.WithWindowSize(80, 24)`. A terminal output overrides it; a non-terminal output (tests) gets a 0×0 renderer without it.
- Views live in the `views` table in `model.go` (key, name, statuses as groups). Tasks = in progress, todo; Backlog = backlog. Done tasks show nowhere yet.
- Store reads run inside a `tea.Cmd`: `Init` loads, `loadedMsg` schedules `tickMsg` after `RefreshInterval` (1s), `tickMsg` loads again. P2 writes should also run in a `Cmd` and then reload.
- Selection is a `(project, ID)` key, re-found after every load and key. If the task left the view, the row at the same index is selected.
- Screen rows: tabs, project filter, dim hints, optional red `error:` line (joined `List` errors), scrolling list, dim rule, 3 detail lines (bold title; `ID · glyph status · project`; last comment `Jan 02 15:04  first line`). Constant `chromeRows`.
- Row columns: marker 2, ID 8 + 1 gap, title (flex), project 12, created date `Jan 02` 6, gaps 2. `layout()` drops project, then date, when the title would be under 10 columns. P4 adds the agent-state column there.
- Task status glyphs: backlog `◌`, todo `○`, in progress `◐`, done `✓` (green). No yellow: yellow `●` is reserved for agent `working` (P4).
- Every line is cut to the width with `ansi.Truncate(…, "…")`. Text from task files goes through `clean()` (control characters → spaces).
- Tests: drive `Update` with `tea.KeyPressMsg`; `refresh()` runs tick → load; assert `ansi.Strip(View().Content)`. The CLI end-to-end test feeds an `io.Pipe` and types `q` only after the first frame: a `q` read before the first frame quits with nothing drawn.
