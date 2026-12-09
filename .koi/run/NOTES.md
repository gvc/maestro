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
- Row columns: marker 2, ID 8 + 1 gap, title (flex), project 12, agent state 9 (P4), created date `Jan 02` 6, gaps 2. `layout()` drops project, then date, then agent state, when the title would be under 10 columns.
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
- Hints row budget: replaced in P5 by contextual hints (see Launch (P5) › TUI).
- Tests: `key()` builds named keys (`enter`, `esc`, `tab`, `shift+tab`, `backspace`); `typeText`; `pressRun`/`settle` run a write to the end and fail if it starts a timer; `fakeEditor` writes a logging script; `runNow` replaces `tea.ExecProcess`. `tea.ExecProcess` cannot run in tests with a pipe input (the cancel reader cannot stop a pipe read): suspend and resume are checked by hand under `script`.

### Rex adapter (P3)

- Package `internal/rex`. `rex.Client{Path, Env}`: the zero value runs `rex` from PATH; `Env` exists for tests (fake). A `*Client` must not be copied. Every method takes a `context.Context`.
- Rex 0.1.0-preview.23, API revision 19. Model: a **session** holds **windows** (app tabs); a window holds **blocks** (app panes). IDs: `session:<uuid>`, `window:<uuid>`, `block:<uuid>`. The adapter says `Tab` for a window and `Pane` for a block. `rex.Pane{Session, Tab, ID}` is what P5 records as "Rex tab".
- Always pass full IDs: rex also matches labels and ID suffixes. An empty `-s` means the caller's own session (`$REX_BLOCK`), so the adapter refuses empty IDs and labels that start with `-`.
- Exact commands:
  - `Sessions`: `rex ls --json` → `.sessions[].session_id`, `.label`.
  - `Tabs(session)`: `rex window ls -s <session> --json` → `.session_id`, `.windows[].window_id`, `.label`, `.windows[].layers[].blocks[].block_id`. A gone session (exit 3) gives an empty list. `window ls -A --json` is refused by rex: it needs one session.
  - `Open(sessionLabel, tabLabel, cmd)`: `rex ls --json`; first session whose label equals `sessionLabel` → `rex window new -s <id> -c <dir> --focus=false --json <tabLabel> -- <argv>` (`.window_id`, `.block_ids[0]`). No match → `rex new -c <dir> --window=<tabLabel> --json <sessionLabel> -- <argv>` (`.session_id`, `.initial_windows[0].window_id`, `.block_ids[0]`). A mutex on the Client serializes Open, so parallel launches create one session.
  - `Focus(pane)`: `rex window focus -s <session> <window>`, then `rex do session.select --timeout=5s session_id=<session> window_id=<window>`. The second is a Rex app client action: it needs the app's Remote Control setting (off by default) and exactly one connected app. Its error comes back after the tab is already active in its session.
  - `Split(anchor, label, cmd)`: `rex split -s <session> -b <block> --split=right --focus=false --label=<label> -c <dir> --json -- <argv>` → `.block_ids[0]`.
  - `CloseTab(pane)`: `rex window close -s <session> <window>`. Exit 3 (already gone) is success.
- Env: Rex has no env option in the CLI or the API (terminal block options: `shell`, `command`, `args`, `login`, `interactive`, `cwd`, `path_prepend`, `size`, `theme`, `exit`, `initial_input`). `Command.Env` becomes `env K=V … <program> <args>`. Names must match `^[A-Za-z_][A-Za-z0-9_]*$`.
- Rex runs a command through the login shell's environment (profile, not `~/.zshrc`). P5: `claude` must be on that PATH, or pass its absolute path.
- Rex starts a pane in `$HOME` when its cwd is missing, without an error. `Command.Dir` must be an absolute path to an existing directory, or no rex call is made.
- Exit codes seen: 0 ok, 2 usage, 3 target not found (`Error: window target "<id>" not found`). Errors are `*rex.Error{Command, Code, Message}` (`rex window close: <first stderr line>`); `errors.Is(err, rex.ErrNotFound)` for code 3.
- Not run live (read-only rule): the JSON of `rex new|window new|split` (taken from the API output schemas and `rex skill show`), exit 3 from `window close` on a gone tab, and the `session.select` failure text. P9 checks them.
- `rex window new --help` (seen in P5) lists `--keep-open`, `--shell SHELL` (`none` starts the command directly; default: the login environment) and `--interactive` (also reads `~/.zshrc`). The adapter has no `KeepOpen` field yet. P6: `gh pr view` exits at once and its pane closes; add `KeepOpen` to `Command` (check `rex split --help` has it) or run a long-lived command.
- The session label is the caller's choice (P5 decides; the plain project name joins any session the user already has with that label).
- Fake: `internal/rex/testdata/fake-rex`, driven by `FAKE_REX_DIR` (passed via `Client.Env`, never `os.Setenv`). Calls log to `calls` as NUL-terminated fields: argc, then each argument. Call n replies with `n.out`, `n.err`, `n.code`. Test helpers `newFake`, `reply`, `replyFixture`, `fail`, `calls`, `wantCalls` live in `rex_test.go`; other packages need their own copy or a shared test helper.
- Fixtures: `ls.json`, `window-ls.json` (two one-pane tabs), `window-ls-split.json` (one tab, horizontal split). Captured from the real Rex; work names in labels replaced, structure unchanged.

### Agent state (P4)

- Store (`internal/store/agent.go`): `AgentState` = `working` | `waiting` | `ready` (`AgentStates`, `Valid()`). One file per task: `~/.maestro/agents/<project>/<ID>.json` = `{"state", "event", "session_id", "since"}`. `since` is when the agent entered the state. An unknown state is kept as written.
- `Store.SetAgent(id, state, event, sessionID)`: `Find` gives the project; flock on `agents/<project>/.lock`; no write when state and session are unchanged; a missing or broken file is (re)written; temp file + rename, mode 0644. `Store.Agents()` lists every file (skips names that are not `<ID>.json` and dirs; parse errors joined as `agent state <ID>: …`). `Store.AgentPath(project, id)`.
- How the hook knows its task: the generated command carries the ID and the home: `MAESTRO_HOME='<home>' '<abs maestro path>' hook <ID>`. Hooks inherit Claude's environment, not the TUI's, so the home is set in the command. Shell form (Claude Code runs a command hook with bash), single-quote escaping.
- `claude.Settings(maestro, home, id) ([]byte, error)` (`internal/claude`): JSON with only the `hooks` key; one matcher group per event, one handler, `"timeout": 10`. Refuses a relative maestro path, a relative home, an invalid ID. Writes no file. P5: pass the bytes as the `--settings` value (the flag takes a file path or inline JSON) and `os.Executable()` as maestro.
- Event map (`rules` in `internal/claude/claude.go`; first match wins; `Settings` registers exactly these events, with a matcher only where every rule of the event names a value):

  | Event | Condition | State |
  |---|---|---|
  | `SessionStart` | source `startup`, `resume`, `clear` (matcher `startup\|resume\|clear`) | ready |
  | `UserPromptSubmit` | — | working |
  | `PreToolUse` | tool `AskUserQuestion` | waiting |
  | `PreToolUse` | any other tool | working |
  | `PermissionRequest` | — | waiting |
  | `PostToolUse`, `PostToolUseFailure` | — | working |
  | `Elicitation` | — | waiting |
  | `ElicitationResult` | — | working |
  | `Notification` | type `idle_prompt` (matcher) | ready |
  | `Stop` | — | ready |
  | `StopFailure` | — (API error) | waiting |

  Unmapped (no write): `SessionStart` `compact`/`fork`, other notification types, `SessionEnd`, `SubagentStop`, every other event.
- `maestro hook <ID>`: decodes the payload (`claude.Payload`: `session_id`, `hook_event_name`, `source`, `tool_name`, `notification_type`), drains stdin, maps, writes. Unmapped event: exit 0, no write. Never writes stdout (Claude Code adds the stdout of `UserPromptSubmit` and `SessionStart` hooks to the agent's context). Every error exits 1, usage mistakes included; never 2 (exit 2 blocks `UserPromptSubmit` / `PreToolUse` and keeps `Stop` from stopping).
- Claude Code facts (hooks reference read 2026-12-08; installed `claude` 2.1.339): hook entries merge across settings levels; the same handler in several files runs once; matching hooks of one event run in parallel; hooks wait for workspace trust in interactive sessions (P5/P9: check trust of the worktree); `disableAllHooks` in a project's settings turns maestro's hooks off; `Stop` does not fire on a user interrupt (hence `idle_prompt`).
- Known gaps: parallel tool calls can let a `PostToolUse` (working) land after another call's `PermissionRequest` (waiting); P9 observes. A background subagent's tool calls after `Stop` set working. `SessionEnd` is unmapped: the last state stays after `claude` exits; P8 shows `stopped` from Rex. Agent files are never deleted: P7 cleanup removes `agents/<project>/<ID>.json`.
- TUI: `loadTasks` reads `List` and `Agents` in one command (`loadedMsg.agents`; errors joined); `Model.agents map[taskKey]store.Agent`. Agent column between project and date: glyph (1, colored) + space + word. Detail metadata: `MAE-2 · ◐ in progress · maestro · ● working` (agent part only when a file exists). `agentLook`: working yellow `●`, waiting `◆` in the text color (DESIGN.md has no color role for it), ready green `✓`, unknown `?` + word.
- Tests: `cmd/maestro/main_test.go` turns the test binary into maestro (`MAESTRO_TEST_AS_MAESTRO=1` in `TestMain`), symlinks it under a path with a space and a quote, runs each generated command with `bash -c` (payload on stdin, env = `HOME`, `PATH` only) and requires empty stdout and stderr and an empty `HOME`.

### Launch (P5)

- Store (`internal/store/launch.go`): one record per task at `~/.maestro/launches/<project>/<ID>.json` = `{"session_id", "worktree", "branch", "rex": {"session", "tab", "pane"}, "launched"}`. `rex` is absent until the pane opens (`omitzero`). API: `CreateLaunch` (fails with `ErrLaunched` when a record exists; flock on `launches/<project>/.lock`), `SaveLaunch`, `GetLaunch` (missing wraps `fs.ErrNotExist`), `RemoveLaunch` (missing is fine), `Launches`, `LaunchPath`. Agents and launches share `record.go` (`readRecord`, `writeRecord`, `lockRecords`, `records[T]`).
- Package `internal/launch`: `Launcher{Store, Rex, Maestro, Claude, User, GitEnv, Now}`; `Launch(ctx, project, id) (store.Launch, error)`, `Focus(ctx, record)`.
- Launch order: `Get` → status todo or backlog → no record → absolute repo → claude path, `claude.Settings`, UUID v4 → worktree → `CreateLaunch` → `rex.Open` → `SaveLaunch` with the pane → `SetStatus(in-progress)`. `Open` fails → record removed, worktree kept. A failure after `Open` leaves the record with its pane (Enter focuses).
- Worktree `<repo>/.claude/worktrees/<ID>` (ID as is). Branch `<user>/<id lower>-<title slug>`: slug = ASCII letters and digits, Latin accents folded (`navegação` → `navegacao`), words joined with `-`, whole words up to 40 bytes; user slug up to 20 bytes, from `$USER`, else `user.Current()`; no user → no `<user>/`. New branches start at the repo's `HEAD` (no fetch). Reuse: a registered worktree at the path keeps its own branch; an existing branch is checked out with `git worktree add <path> <branch>`; a non-worktree at the path is an error. Paths compared after `EvalSymlinks`.
- `.claude/worktrees/` shows as untracked in the main checkout unless the repo ignores it. maestro does not edit `.gitignore` or `info/exclude`; the docs must say to add it.
- Rex: session label = project name; tab label = `<ID> <title>` (title whitespace collapsed, control characters removed, cut to 40 runes with `…`). `rex.Command`: `Dir` = worktree; `Env` = `MAESTRO_HOME=<home>` always, `CLAUDE_CONFIG_DIR=<dir>` only when the project sets it; `Args` = `<abs claude> --session-id <uuid> --settings <hooks JSON> [--permission-mode <mode>] <prompt>`.
- `claude` is resolved with `exec.LookPath` in the TUI's PATH when `Launcher.Claude` is empty, then made absolute. `Maestro` = `os.Executable()` (`cli.runTUI`): a `go run` binary is deleted on exit, so hooks and the prompt need an installed maestro.
- Prompt (`launch.Prompt`): `Work on task <ID> of the project <p>: <title>`, description, `Checklist:` numbered `N. [ ] text`, `Comments:` (`<RFC3339>:` + text), `Work rules:` one PR; commit and PR titles end with `(<ID>)`; `<maestro> check <ID> <N>`; `<maestro> comment <ID> "<summary and link>"` or stdin. The maestro path is shell-quoted only when needed.
- `maestro check <ID> <N>`: ticks checklist item N (from 1, `Parse` order; items in other sections and in fences do not count). Only the box character changes; ticking twice succeeds. `Store.SetChecked(id, n, done)`. Bad N is a usage error (exit 2).
- TUI: `tui.New(store, cfg, editor, launcher)`; `tui.Launcher` interface (`Launch`, `Focus`); nil refuses launches (`launching is not set up`). `loadTasks` also reads `Launches` (`Model.launches`). `enter`: a task in `m.launching` → `<ID> is launching`; a record → `Focus` (any record counts as a live agent); else todo or backlog with a configured project → `Launch`. Both run in a `tea.Cmd` (timeouts 2 min launch, 15 s focus) and return `wroteMsg` (`launch` field clears `m.launching`). Errors: `launch <ID>: …`, `focus <ID>: …`. `m.launching` is a slice cloned on every change (no shared map between model copies).
- Hints are contextual, no task count: `←→ project  ↑↓ select  1/2 view  n new` + for a selected task `enter launch` (todo/backlog, no record) or `enter focus` (record; none while launching), the view's move key only when the task has the view's `moveFrom` status, `e edit`; then `q quit`. Longest at 80: todo in Tasks, 79 columns. P7 `d done` goes on in-progress tasks, where `b backlog` is absent.
- P8: a record without a pane (crash between `CreateLaunch` and `SaveLaunch`) → Focus shows `the launch record has no Rex tab: <path>`. A gone tab → `focus` shows the rex error. Resume = `claude --resume <session_id>` in `worktree`.
- `internal/testkit` (tests only): `NewRex(t)` (fake rex: logs calls; default answers for `ls`, `new`, `window new`, `split` with IDs `session:<n>`, `window:<n>`, `block:<n>` for call n; `Reply`, `Fail`; runs the command after `--` in the `-c` dir under `env -i HOME=<fake dir> PATH FAKE_REX_DIR`, output in `<n>.pane`), `NewClaude(t)` (records `Args`, `Dir`, `Env` per run), `GitRepo(t)` (one commit on `main`, symlinks resolved), `Git`, `GitEnv` (`GIT_CONFIG_GLOBAL=/dev/null`, `GIT_CONFIG_NOSYSTEM=1`). The `env -i` matters: the test process may have `CLAUDE_CONFIG_DIR` set.
- Not run live (P9): Claude Code workspace trust of `.claude/worktrees/<ID>`, hooks given by inline `--settings`, the prompt and JSON passing through Rex argv intact, `rex new` JSON shape.
