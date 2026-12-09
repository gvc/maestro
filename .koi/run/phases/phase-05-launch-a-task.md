# Phase 05 — Launch a task

Status: see this phase's card on the board (source of truth; not mirrored here).

## Outcome

Enter on a todo or backlog task launches it; Enter on a task with a launch record focuses its Rex tab and never launches again. `internal/launch.Launcher.Launch` creates or reuses the worktree `<repo>/.claude/worktrees/<ID>` on branch `<user>/<id>-<title slug>` (from the repo's `HEAD`), writes `~/.maestro/launches/<project>/<ID>.json` (Claude session UUID, worktree, branch) before the agent starts, opens a Rex tab `<ID> <title>` in the session labelled with the project name running `<abs claude> --session-id <uuid> --settings <hooks JSON> [--permission-mode <mode>] <prompt>` with `MAESTRO_HOME` and, only when configured, `CLAUDE_CONFIG_DIR`, saves the Rex pane in the record, then sets the task in progress. A failed Rex open removes the record and keeps the worktree for the retry. The launch prompt carries description, numbered checklist, comments and the work rules; a new `maestro check <ID> <N>` command ticks checklist items. The TUI hints now list only the keys of the selected task (task count dropped), which leaves room for `enter launch`/`enter focus` and P7's `d done`. New `internal/testkit`: fake rex that runs the pane command under `env -i` (the test process has `CLAUDE_CONFIG_DIR` set), fake claude that records argv/cwd/env, real temp git repos. Tests: store records and check; launch package against a real repo (worktree, branch, record, rex argv, claude argv/env/cwd, permission flag only when configured, rex failure and retry, branch and worktree reuse); TUI with a fake launcher and an end-to-end launch-then-focus with the real launcher. Mutation checks: always setting `CLAUDE_CONFIG_DIR` and ignoring the record on Enter each fail tests. Gate: `gofmt`, `go vet`, `go test ./...` (also `-race` on store, launch, tui, cli) and `go build ./...` exit 0.

## Goal & scope

**In scope:**

- Store: launch records, one JSON file per task at `~/.maestro/launches/<project>/<ID>.json`
  (`session_id`, `worktree`, `branch`, `rex` {`session`, `tab`, `pane`}, `launched`).
  `CreateLaunch` refuses an existing record (`ErrLaunched`); `SaveLaunch`, `GetLaunch`,
  `RemoveLaunch`, `Launches`. Agent and launch files share one record reader/writer.
- Store + CLI: `maestro check <ID> <N>` ticks checklist item N (the launch prompt's "tick checklist
  items" rule goes through the CLI, per the locked "agent writes" decision).
- New package `internal/launch`: `Launcher.Launch(ctx, project, id)` and `Launcher.Focus(ctx, record)`.
  Launch order: read the task (todo or backlog only) → build the agent command → git worktree and
  branch → create the launch record → `rex.Open` → save the Rex pane in the record → status
  in progress. A failed `Open` removes the record and keeps the worktree.
- Naming: worktree `<repo>/.claude/worktrees/<ID>`; branch `<user>/<id lower>-<title slug>`; Rex
  session label = project name; tab label = `<ID> <title>`.
- Worktree reuse: a registered worktree at the path is reused with its branch; an existing branch is
  checked out in a new worktree; else `git worktree add -b <branch> <path>` from the repo's `HEAD`.
- Agent command: `claude --session-id <uuid> --settings <hooks JSON> [--permission-mode <mode>]
  <prompt>`, `claude` resolved to an absolute path; env `MAESTRO_HOME=<home>` and, only when the
  project sets it, `CLAUDE_CONFIG_DIR`.
- Launch prompt: title, description, numbered checklist, comments, work rules (one PR, task ID at
  the end of commit and PR titles, tick items with `maestro check`, summary + PR link with
  `maestro comment`), with the absolute maestro path.
- TUI: `enter` launches a todo/backlog task with no record, focuses the tab of a recorded task;
  refuses a task already launching. Records load with tasks and agents. Hints show only the keys
  that apply to the selected task (task count dropped from the hints row).
- CLI: `runTUI` wires a `launch.Launcher` (`os.Executable()`, `$USER`, default `rex.Client`).
- Test kit `internal/testkit`: fake `rex` that answers and runs the pane command with a clean env,
  fake `claude` that records argv, cwd and env, and a real temporary git repo.
- NOTES: record layout, naming, launch order, failure rules, hints scheme.

**Explicitly out:**

- Reconciling records with Rex, `stopped`, resume, a record without a pane (P8). P5 treats any
  record as a live agent: Enter focuses; a record with no pane shows an error naming its file.
- Cleanup of worktrees, branches, tabs, records (P7); PR split pane (P6).
- Multi-launch (`x` mark), a "launching" indicator or `N working` header.
- `git fetch` or branching from `origin/<default>`; editing the repo's `.gitignore` or
  `info/exclude` for `.claude/worktrees/`.
- Claude Code workspace trust of the worktree; running the real `claude` or `rex` (P9).
- Branch or worktree naming settings in `config.yml`.
- Showing branch or worktree in the detail area.

## Port from / change

- `.koi/run/researches/01-alto.md` — launch prompt rules, worktree path, branch name.
- `internal/rex/rex.go` — `Client.Open`, `Focus`, `Command{Args, Env, Dir}`, `Pane`.
- `internal/claude/claude.go` — `Settings(maestro, home, id)`.
- `internal/store/agent.go` — record file, lock, atomic write, listing (pattern for launches).
- `internal/store/edit.go`, `task.go` — byte edits, `bodyLines`, `checkItemRE`, sections.
- `internal/cli/cli.go` — command switch, `runTUI`.
- `internal/tui/model.go` — key switch, `wroteMsg` path, `loadTasks`; `view.go` — `hintsLine`.
- `internal/rex/testdata/fake-rex` — logging fake (pattern for the test kit's fake).

## Approach

1. `internal/store/record.go`: `readRecord`, `writeRecord` (indent JSON + newline, atomic, 0644),
   `records[T]` lister; switch `agent.go` to them.
2. `internal/store/launch.go`: `Launch`, `RexPane`, `LaunchesDir`, `ErrLaunched`, `LaunchPath`,
   `CreateLaunch`, `SaveLaunch`, `GetLaunch`, `RemoveLaunch`, `Launches`.
3. `internal/store/edit.go`: `setChecked(raw, n, done)`; `Store.SetChecked(id, n, done)`;
   CLI `check <ID> <N>`.
4. `internal/launch`: `git.go` (worktree list/add, branch exists), `name.go` (`BranchName`,
   `WorktreePath`, `TabLabel`, slug with Latin accent folding), `prompt.go` (`Prompt`),
   `launch.go` (`Launcher`, `Launch`, `Focus`, UUID v4).
5. `internal/testkit`: `NewRex`, `NewClaude`, `GitRepo`, `GitEnv`.
6. TUI: `Launcher` interface; `New(s, cfg, editor, launcher)`; `launches` map; `launching` list;
   `enter` handling through the `wroteMsg` path; contextual hints.
7. CLI wiring in `runTUI`; usage text.
8. Tests: store launch + check; launch package (real git, fake rex, fake claude); TUI with a fake
   launcher and one end-to-end test with the real launcher; CLI check.
9. NOTES: P5 section.

## Risks & mitigations

- **Double launch** (two Enters, two TUIs) → TUI `launching` list; `CreateLaunch` is exclusive
  under the launches lock; any record → focus, never launch.
- **Launch fails half-way** → Open failure removes the record; worktree reused on retry; status set
  last.
- **Test env leaks `CLAUDE_CONFIG_DIR`** (the user runs tests from Claude Code) → fake rex runs the
  pane command under `env -i`, like a fresh login environment.
- **User git config in tests** (hooks path, signing) → `GitEnv` sets `GIT_CONFIG_GLOBAL=/dev/null`,
  `GIT_CONFIG_NOSYSTEM=1`.
- **macOS `/var` → `/private/var` symlink** → compare worktree paths after `EvalSymlinks`.
- **Prompt or settings JSON broken by a shell** → Rex runs argv directly (`--shell` "none starts it
  directly"; default is the login environment); P9 checks live.
- **Hints row over 80 columns** → contextual keys, no count; test at 80 for each selection kind.

## Tests & parity gate

All four Verification bar commands. Proof for this slice: `go test ./internal/store
./internal/launch ./internal/tui ./internal/cli` covers record writes, the real git worktree, the
argv/env/cwd that fake claude saw, and the TUI's launch-then-focus flow.

## Acceptance checklist

- [x] Test with a real temp git repo, fake rex, fake claude asserts worktree, branch, record,
      argv and env (`CLAUDE_CONFIG_DIR` set when configured; no permission flag unless configured).
- [x] Second Enter focuses (`window focus`, `do session.select`) and does not relaunch.
- [x] Rex failure removes the record; retry reuses the worktree.
- [x] `maestro check` ticks one item and keeps every other byte.
- [x] Hints fit 80 columns for every selection kind.
- [x] NOTES records layout, naming, launch order and failure rules.
- [x] Full verification bar exits 0.
- [ ] Card compacted; committed on `main`.
