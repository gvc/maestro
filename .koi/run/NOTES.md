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
- Views live in the `views` table in `model.go` (key, name, statuses as groups). Tasks = in progress, todo, done (P7: a done task shows only while it has a launch record); Backlog = backlog.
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
- Hints are contextual, no task count (P6 also dropped `1/2 view`; see PR (P6)): `←→ project  ↑↓ select  n new` + for a selected task `enter launch` (todo/backlog, no record) or `enter focus` (record; none while launching), the view's move key only when the task has the view's `moveFrom` status, `e edit`; then `q quit`. Longest at 80: todo in Tasks, 79 columns. P7 `d done` goes on in-progress tasks, where `b backlog` is absent.
- A record without a pane (crash between `CreateLaunch` and `SaveLaunch`) → Focus shows `the launch record has no Rex tab: <path>`; P8 `Check` and `Resume` refuse it (`the launch record has no Rex pane: <path>`). Resume: see Recovery (P8).
- `internal/testkit` (tests only): `NewRex(t)` (fake rex: logs calls; default answers for `ls`, `new`, `window new`, `split` with IDs `session:<n>`, `window:<n>`, `block:<n>` for call n; `Reply`, `Fail`; runs the command after `--` in the `-c` dir under `env -i HOME=<fake dir> PATH FAKE_REX_DIR`, output in `<n>.pane`), `NewClaude(t)` (records `Args`, `Dir`, `Env` per run), `GitRepo(t)` (one commit on `main`, symlinks resolved), `Git`, `GitEnv` (`GIT_CONFIG_GLOBAL=/dev/null`, `GIT_CONFIG_NOSYSTEM=1`). The `env -i` matters: the test process may have `CLAUDE_CONFIG_DIR` set.
- Not run live (P9): Claude Code workspace trust of `.claude/worktrees/<ID>`, hooks given by inline `--settings`, the prompt and JSON passing through Rex argv intact, `rex new` JSON shape.

### PR (P6)

- Package `internal/gh`: `Client{Path, Env}` (zero value runs `gh` from PATH); `PR{Number, State, URL, Title, IsDraft, HeadRefName, HeadRefOid}`, states `OPEN`, `CLOSED`, `MERGED`. `PRForBranch(ctx, dir, branch)` = `gh pr view <branch> --json number,state,url,title,isDraft,headRefName,headRefOid` with `cmd.Dir = dir`; stderr containing `no pull requests found` = no PR (false, nil). Errors: `gh <sub> <sub>: <first stderr line>` (exit 1 failure, 4 auth). `Merge(ctx, dir, url, headOid)`. `Bin()` = absolute path.
- Lookup runs in the record's worktree with the record's branch. gh 2.106.1 docs: `pr view [<number> | <url> | <branch>]`. Not run live: that a branch with only a merged PR returns it (P9).
- Merge method: `gh pr merge <url> --squash --match-head-commit <headRefOid>` in the worktree (`gh.MergeMethod`). Squash because PR titles end with the task ID. No `--delete-branch` (it also deletes and switches local branches; P7 cleans up). A push after the last check makes GitHub refuse; the error shows and the next check refreshes.
- PR pane: `rex split -s <session> -b <agent block> --split=right --focus=false --label=PR #<n> -c <worktree> --keep-open --json -- <abs gh> pr view <url> --comments`. Record gets `"pr": {"number", "pane"}` through `Store.UpdateLaunch(project, id, edit)` (read, edit and write under the lock). `Launcher.OpenPR`: when `rec.PR.Number` is this PR and its pane is still in the agent's tab (`rex window ls`), it focuses the tab; else it splits again.
- `rex.Command.KeepOpen` adds `--keep-open` (`new`, `window new`, `split`); the P3 "no `--keep-open`" note is obsolete.
- Launcher: `GH *gh.Client` (nil refuses PR actions: `gh is not set up`); `PR`, `OpenPR`, `Merge`. `cli.runTUI` sets `GH: &gh.Client{}`.
- TUI checks: `tui.PRInterval` = 30 s. A launched task is due when never checked, checked ≥ 30 s ago, or its agent is `ready` and its agent record differs from the one at the last check. `sameAgent` compares state, event, session and `Since.Equal` (never `==` on parsed times). Tasks in `m.prChecking` or `m.merging` are skipped. One command checks every due task in order (project, ID), 30 s timeout each, and returns `prsMsg`. Results live only in memory (`m.prs`); nothing is written.
- Auto-open after a check: agent `ready`, PR `OPEN` (drafts too), `rec.PR.Number` ≠ PR number, and `m.prOpened[k]` ≠ PR number (this session's tries, failures included: no automatic retry). Errors: `PR pane <ID>: …` on the error line. P8: also the task is not done and its last agent check (for the record's pane) says running; it is tried after both PR results and agent check results, since the two run in parallel.
- Keys: `p` opens or focuses the PR pane (errors: `<ID> is not launched`, `<ID>: its PR is not checked yet`, `<ID> has no PR`). `m` asks `merge PR #N with squash? · y merge  n cancel` (hints row; question in text color) for an open, non-draft PR; `y` merges; any other key cancels (`ctrl+c` quits). Refusals: `<ID>: PR #N is merged|closed`, `… is a draft`, `… is merging`. `wroteMsg.merged` drops the task's PR state, so the next read checks again.
- Detail area is 4 rows (`detailRows`): title, metadata, work line, last comment. The form fills the first 3 and a blank row. Work line: `Not launched` (muted); `<branch>` (not checked yet); `<branch> · no PR`; `<branch> · PR check failed: …` (red; background errors stay off the error line); `PR #N · <glyph> <word> · <url>`. PR looks: open `○`, draft `◌`, merged green `✓`, closed `✕`.
- Hints: `←→ project  ↑↓ select  n new`, then `enter launch|focus`, `p pr` (PR known), `m merge` (open, not draft, not merging), the view's move key, `e edit`, `q quit`. Widest at 80: in progress with an open PR, 72 columns; P7 `d done` (+8) fits at 80.
- `gh event listen` exists in gh 2.106.1 (waits for PR review, merge, close); maestro polls. P7 may detect merges from `m.prs[k].pr.State == MERGED`.
- Tests: `run(t, m, cmd, timer)` runs batches and follow-up commands (timer true drops fired ticks; set `m.interval` small). `startPR`, `prModel.poll`, `.later` (moves the injected clock `m.now` by `PRInterval`), `.press`. `testkit.NewGH(t)`: logs argv and physical cwd; answers per call number (`"3"`) or per subcommand (`"pr-view"`, `"pr-merge"`, sticky) via `Reply`, `Fail`, `Clear`; default `pr view` = no PR; finds its log dir from `$0`, so it also works inside a fake rex pane (`env -i`).
- Go time: `time.Parse` returns `time.Local` when the offset matches the local zone, and `FixedZone` caches unnamed whole-hour zones. A test of parsed-time comparison needs a non-local, non-whole-hour offset (`+05:45`).

### Done and cleanup (P7)

- Record: `Launch.Cleanup` = `"cleanup": {"tab_closed", "worktree_removed", "kept"}` (`omitzero`; each field `omitempty`). `kept` is the reason the worktree stays, e.g. `uncommitted changes in 2 files`. `Store.RemoveAgent(project, id)` (missing is fine).
- `Launcher.Cleanup(ctx, p, id)` (`internal/launch/cleanup.go`), serialized by `Launcher.cleanMu` (a `Launcher` must not be copied). Reads the task and the record fresh; refuses a task that is not done (`MAE-1 is in-progress: only done tasks are cleaned up`), a task of another project, a relative repo. Steps, progress saved with `UpdateLaunch` after each:
  1. `rex.CloseTab` (gone = success; a record without a tab skips it), then `RemoveAgent`; `tab_closed`.
  2. Worktree: registered + folder present → `git -C <wt> status --porcelain`; N lines → `kept`, return nil (stop). Clean, or registered with the folder gone → `git -C <repo> worktree remove <wt>` (no `--force`; git refuses changes made after the check). Not registered + missing → removed. Not registered + present → error. Then `worktree_removed`, `kept` cleared.
  3. Branch: `git branch -D` only when `refs/heads/<branch>` exists, gh (`PRForBranch` in the **repo** dir) says `MERGED`, `headRefOid` is 40/64 hex, and `git merge-base --is-ancestor refs/heads/<branch> <oid>` exits 0. Else kept, silently: no PR, open PR, gh error or no gh, a commit after the merge, a head not fetched. `-D` because squash merges are not ancestors of main.
  4. `RemoveLaunch`.
- Git facts (2.56.1): ignored files neither show in `status --porcelain` nor block `worktree remove`; untracked files do both; `worktree remove` of a registered worktree whose folder is gone exits 0; `branch -D` refuses a branch checked out in any worktree.
- `worktree_removed` saves a git call only: the step is idempotent (mutation check: skipping the flag is an equivalent mutant).
- TUI: `Launcher.Cleanup` in the interface. Done triggers: a PR check that returns `MERGED` for a task not done → `markDone` (`SetStatus` in a command, `wroteMsg`); `d` on an in-progress task (not launching) asks `mark <ID> done and close its tab? · y done  n cancel` (`mark <ID> done? …` without a record); `maestro done` (or any external status edit) is seen on the next read.
- Cleanup trigger: after every read, `startCleanups` runs `Cleanup` (one command per task, 2 min timeout) for each done task with a record that is not in `m.cleaning` and not in `m.cleanups`. `m.cleanups map[taskKey]error` = tried in this session, with the error; pruned on each read for keys without a record. No automatic retry: `d` on a done task with a record runs it again (`<ID> is cleaning up` while one runs). An unconfigured project sets the error without a command. Pending cleanups therefore run at TUI start (P8 gets this for free).
- Done tasks: no PR checks, no auto PR pane, `enter` / `p` / `m` refused with `<ID> is done`. The Tasks view has a Done group last (`✓ Done N`).
- Work line of a done task with a record: `<branch> · cleaning up`; `<branch> · cleanup failed: …` (red; never on the error line); `worktree kept: <reason> · <worktree>` (cut at the width); `<branch> · cleanup pending`.
- Questions: `question{kind, key, rec, pr, launched}` replaces `mergeConfirm` (`noQuestion`, `mergeQuestion`, `doneQuestion`; `open()`); `answer` dispatches `y`.
- Hints: `d done` on in-progress tasks (widest: in progress with an open PR, exactly 80 columns); `d clean up` on done tasks with a record when no cleanup runs; no `enter` / `p` / `m` on done tasks.
- Not handled: waiting for an idle agent before closing its tab (the `d` question warns); a force-remove key; remote branch deletion. P9: check whether Claude Code leaves untracked files in a worktree (e.g. `.claude/settings.local.json`), which would keep every worktree.
- Tests: `internal/launch/cleanup_test.go` (`doneTask` launches for real, commits, marks done; `mergedPR`, `hasBranch`, `hasWorktree`; tests run with `t.Parallel`), `internal/tui/done_test.go` (fake launcher `cleaned`, `cleanErr`, `kept`; `TestDoneFlowWithGitAndRex` end to end). `TestPRFlowWithGHAndRex` now uses a real worktree and ends cleaned up.

### Recovery (P8)

- Start-up reconcile is the first read: PR checks (merged → done → cleanup), pending cleanups (both P7) and agent checks. Nothing resumes or opens on its own.
- `launch.Check{Running, WorktreeMissing, Changes}`; `Launcher.Check(ctx, rec)` (`internal/launch/recover.go`): no pane → error; `paneAlive(rec.Rex, rec.Rex.Pane)` (`rex window ls -s <session>`; a gone session has no tabs). Running → stop there (no git). Else the worktree: missing → `WorktreeMissing`; present → `git rev-parse --show-toplevel` must be the worktree (`samePath`), else `<path> is not a git worktree` (a plain folder inside the main checkout would make git report the main checkout); then `git status --porcelain` line count.
- `Launcher.Resume(ctx, p, id)`: refuses another project and done tasks (`MAE-1 is done: done tasks do not resume`). Inside one `UpdateLaunch` (the project's launch-record flock, also between goroutines of one process): no pane → error; session ID not a UUID → `the launch record has no Claude session ID`; agent pane alive → `MAE-1: its agent is still running` (`launch.ErrAgentRunning`); worktree missing → `MAE-1: its worktree is missing: <path>`; then `rex.Open` (session label = project, tab label = `TabLabel`), `Dir` = worktree, env = `agentEnv(p)`, argv `<abs claude> --resume <session_id> --settings <hooks JSON> [--permission-mode m]` (no prompt). The record gets the new pane; `pr` and `cleanup` reset to zero; `session_id`, `launched` kept. Todo/backlog → in progress after the write. Launch and Resume share `agentArgs(p, id)` and `agentEnv(p)`.
- `claude --help` 2.1.339: `--resume <id>` keeps the session ID (`--fork-session` would make a new one), so the record's ID stays right across resumes. Not handled: `/clear` inside the agent starts a new session ID; resume then reopens the pre-clear session (the agent file's `session_id` has the new one).
- TUI: `Launcher` interface gains `Check`, `Resume`. `tui.AgentInterval` = 5 s. `checkAgents` (after every read): each record whose task is loaded and not done, not launching, resuming or being checked, is due when never checked, when the check's pane ≠ the record's `Rex`, or after the interval. One command, tasks in (project, ID) order, 15 s timeout each → `checksMsg`. `m.checks map[taskKey]agentCheck{check, err, at, pane}`; in memory only.
- `stopped(k)`: last check without error, for the record's current pane, not running. `running(k)`: same, running. `agentState(k)` = `stopped` (TUI-only `agentStopped`, look `■ stopped`, text color) over the hook state. A check of an old pane says nothing.
- Work line, launched and not done: check error → `<branch> · agent check failed: …` (red); stopped + missing → `worktree missing: <path>` (red); stopped → `<branch> · N uncommitted file(s)` / `no uncommitted changes` (muted) + ` · PR #N <glyph> <word>` when a PR is known; else the P6 PR line.
- Keys: `enter` on stopped → `Resume` in a command (2 min; `resume <ID>: …`; `m.resuming`); stopped + missing → `<ID>: its worktree is missing: <path>`; check error or unchecked → focus as before. While resuming, `enter` and `d` say `<ID> is resuming`. `p` on stopped → `<ID>: its agent is stopped: enter resumes it`. `wroteMsg.resume` drops the task's check (re-check at once, also after a refused resume) and its `prOpened` (the PR pane opens again in the new tab at the next PR check).
- Hints: `enter resume` on stopped with a worktree; no `enter` with it missing or while resuming/launching; no `p pr` on stopped. Widest stopped: `… enter resume  m merge  d done  e edit  q quit`, 75 columns.
- Not handled: closing the old tab when only the agent pane is gone (e.g. it holds the PR pane); finding the tab of a record without a pane by label; a manual `claude --resume` outside maestro; PR lookup from the repo when the worktree is missing (the PR check then fails); a CLI `maestro done` racing a resume. Pruning `m.checks` for removed records (a new record has a new pane, so the old check never applies).
- P9: does a Rex pane close when its command exits (no `--keep-open`), and the tab with it when it was the only pane? `stopped` relies on the pane leaving `window ls`.
- Fake rex (`internal/testkit`) is stateful: `panes` file of `<session> <tab> <pane>`; default `new`, `window new`, `split` add a line, `window close` drops the tab, default `window ls` lists the session from it (a pane stays listed after its command ends). `AddPane`, `ClosePane`. Replies still win (no state change). TUI tests filter agent checks with `actions(calls)`; a test with a hand-made record calls `AddPane` so its agent runs.
- Tests: `internal/launch/recover_test.go` (`launchedTask`: real launch, agent = `session:2`/`window:2`/`block:2`), `internal/tui/recover_test.go` (`record`, `rowOf`, `selectTask`; `TestStartReconcilesEveryRecord`, `TestRecoveryWithGitAndRex` end to end), `internal/testkit/testkit_test.go`. Mutation checks: 22 of 22 guards killed.

### Live run (P9)

- Run on 2026-12-09: scratch repo `gvc/maestro-test-repo` (private; clone `~/code/maestro-test-repo`), project `maestro-test`, prefix `MTR`, `claude_config_dir: ~/.claude-personal`, no `permission_mode`. Real `~/.maestro/` keeps `config.yml`, `MTR-1.md` (done) and the `.lock` files.
- Answered live (Rex 0.1.0-preview.23, Claude Code 2.1.339, gh 2.106.1):
  - `rex new` and `rex window new` JSON (`.session_id`, `.window_id`, `.block_ids[0]`) and `rex split` JSON match the adapter.
  - `rex window close` on a gone tab exits 3 (`Error: window target "<id>" not found`).
  - A pane started without `--keep-open` closes when its command exits, and its tab closes with it when it is the only pane. `stopped` detection holds.
  - Hooks given by inline `--settings` fire; the prompt and the hooks JSON pass through Rex argv intact.
  - Workspace trust: the first launch in a repo shows Claude's trust dialog for `.claude/worktrees/<ID>`; it says "yes" trusts the whole repository. No hook runs and no agent file exists until it is answered. Later worktrees of the same repo do not ask.
  - Claude left no untracked or ignored files in the worktree; `worktree remove` succeeded without `--force`.
  - `gh pr view <branch>` returns a merged PR (the TUI saw `MERGED`; cleanup deleted the local branch).
  - `rex window focus` + `rex do session.select` returned no error (Rex Remote Control is on here). The failure text is still unseen.
  - The agent ran in Claude's auto mode (a `~/.claude-personal` setting), so no permission prompt appeared and `waiting` was not seen live.
- Left after cleanup: the remote branch on GitHub; the Rex session `maestro-test` with no windows (the next launch reuses it by label); an empty `.claude/worktrees/` folder (ignored).
- Local `main` of the repo is not updated after a merge: the next launch branches from the stale `HEAD` (no fetch). See the P9 follow-ups.
- `rex capture -b <block>` needs `-s <session>` for a block in another session (tooling note; maestro does not capture).
